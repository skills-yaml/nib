use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use chrono::Utc;
use nib::config::{
    config_paths, load_nib_config_full_with_source, load_project_settings, project_settings_path,
    update_project_settings, update_user_config, user_config_path, LlmApiMode, NibConfig,
    ProviderEntry, ReasoningEffort,
};
use nib::context::select_profile_skills;
use nib::daemons::cron::Cron;
use nib::daemons::curator::{Curator, CuratorPolicy};
use nib::integrations::mcp::McpManager;
use nib::llm::factory::{provider_diagnostics, provider_ready, validate_provider_endpoints};
use nib::profile::ProfileRegistry;
use nib::sandbox;
use nib::state_migration::relink::StateLinkKind;
use nib::tools::executor::ApprovalHandler;
use nib::tools::models::ApprovalDecision;
use nib::tools::{PermissionLevel, ToolCall, ToolExecutor};
use serde_json::{json, Value};

struct DoctorDenyApproval {
    called: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl ApprovalHandler for DoctorDenyApproval {
    async fn handle_approval(&self, _call: &ToolCall, _level: PermissionLevel) -> ApprovalDecision {
        self.called.store(true, Ordering::SeqCst);
        ApprovalDecision::denied()
    }
}

/// The configured permission mode under its current name, with the AC-8
/// migration notice for an old `approvals.mode` value (T080).
fn permission_mode_line(configured: &str) -> String {
    let Some(mode) = nib::tools::executor::permission_mode_from_name(configured) else {
        return format!("Permission mode: unknown approvals.mode {configured:?}");
    };
    let name = nib::tools::executor::permission_mode_label(mode);
    if configured.trim().eq_ignore_ascii_case(name) {
        format!("Permission mode: {name}")
    } else {
        format!(
            "Permission mode: {name} (approvals.mode = {configured:?} is an old name; set it to {name:?})"
        )
    }
}

/// The sandbox level after project instructions and how this platform
/// enforces it (T080 phase 6).
fn sandbox_level_line(posture: &nib::tools::executor::EffectiveExecutionPosture) -> String {
    use nib::sandbox::{SandboxExecutionRoute, SandboxLevel};
    let level = posture.sandbox.as_str();
    let enforcement = match (posture.sandbox, &posture.sandbox_route) {
        (SandboxLevel::FullAccess, _) => {
            "WARNING: commands run on this machine without a sandbox".to_string()
        }
        (_, SandboxExecutionRoute::Bwrap) => {
            "enforced by bwrap: read-only Git metadata, masked .nib and $HOME".to_string()
        }
        (_, SandboxExecutionRoute::Direct) if posture.safe_commands_direct => {
            "enforced by bwrap except for commands classified safe, which run directly".to_string()
        }
        (SandboxLevel::ReadOnly, SandboxExecutionRoute::Direct) => {
            "not enforceable here; only read-only commands run".to_string()
        }
        (_, SandboxExecutionRoute::Direct) => {
            "not enforceable here; commands run directly".to_string()
        }
        (_, SandboxExecutionRoute::FailClosed(error)) => {
            format!("unavailable; commands fail closed: {error}")
        }
    };
    match posture.sandbox_note {
        Some(note) => {
            format!("Sandbox level: {level} ({enforcement}; full-access is not applied: {note})")
        }
        None => format!("Sandbox level: {level} ({enforcement})"),
    }
}

#[derive(clap::Args, Debug, Default)]
pub struct DoctorArgs {
    /// Apply narrowly scoped, deterministic configuration repairs before validation
    #[arg(long)]
    pub fix: bool,

    /// Attest that every prior nib binary is stopped and disabled, then migrate legacy subagent locks
    #[arg(long, requires = "fix")]
    pub confirm_no_legacy_processes: bool,

    /// Move the nib state of the folder this project was moved from (its old
    /// path, or the state key doctor lists) to this folder
    #[arg(long, value_name = "OLD_FOLDER", requires = "fix")]
    pub relink: Option<String>,
}

#[cfg(test)]
pub fn run_doctor(project: &Path) -> bool {
    run_doctor_with_args(project, &DoctorArgs::default())
}

pub fn run_doctor_with_args(project: &Path, args: &DoctorArgs) -> bool {
    println!("nib doctor");
    println!("==========");
    println!("Build: {}", crate::version::version_display());
    println!("LLM runtime: native Rust");
    if let Some(from) = &args.relink {
        print!("Re-linking nib state of {from}... ");
        match nib::state_migration::relink::relink(project, from) {
            Ok(outcome) => {
                println!(
                    "FIXED ({} sessions moved; state in {})",
                    outcome.sessions_moved,
                    outcome.state_dir.display()
                );
                for replaced in &outcome.replaced {
                    println!(
                        "  This folder's own earlier state was kept in {}",
                        replaced.display()
                    );
                }
                if let Some(receipts) = &outcome.receipts {
                    println!(
                        "  Worktree receipts naming the old folder were kept in {}",
                        receipts.display()
                    );
                }
                if let Some(repair) = &outcome.worktree_repair {
                    println!("  {repair}");
                }
            }
            Err(error) => {
                println!("FAILED ({error})");
                println!("==========");
                println!("Doctor summary: Some checks FAILED.");
                return false;
            }
        }
    }
    run_doctor_inner(project, args.fix, args.confirm_no_legacy_processes)
}

#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
fn run_doctor_inner(project: &Path, fix: bool, confirm_no_legacy_processes: bool) -> bool {
    if fix {
        print!("Applying requested fixes... ");
        match repair_openai_transport(project) {
            Ok(true) => println!("FIXED (OpenAI now uses Responses)"),
            Ok(false) => println!("OK (no eligible fixes needed)"),
            Err(error) => {
                println!("FAILED ({error})");
                println!("==========");
                println!("Doctor summary: Some checks FAILED.");
                return false;
            }
        }
    }

    if confirm_no_legacy_processes {
        print!("Migrating offline legacy subagent locks... ");
        match nib::tools::delegation::confirm_no_legacy_subagent_processes(project) {
            Ok(artifacts) => println!(
                "FIXED ({artifacts} legacy artifacts reconciled; fixed-stripe locking active)"
            ),
            Err(error) => {
                println!("FAILED ({error})");
                println!("==========");
                println!("Doctor summary: Some checks FAILED.");
                return false;
            }
        }
    }

    let mut all_passed = true;

    let paths = config_paths(project);
    // 1. Full Config Validation
    print!("Checking config... ");
    let nib_cfg = match load_nib_config_full_with_source(project) {
        Ok((config, source)) => {
            println!("OK ({})", source.as_str());
            let active_provider = config.llm.get_active_provider();
            match active_provider_diagnostic_lines(&config) {
                Ok(lines) => {
                    println!("  Effective LLM configuration:");
                    for line in lines {
                        println!("    {line}");
                    }
                }
                Err(error) => {
                    println!("  FAILED: {error}");
                    all_passed = false;
                }
            }
            if openai_transport_repair_needed(&config) {
                println!(
                    "  FAILED: OpenAI agent transport is not ready: canonical Chat Completions with provider-default or enabled reasoning can reject nib's required function tools"
                );
                println!(
                    "  Action: Run `nib doctor --fix` to switch this provider to the Responses API, then retry in a new agent turn"
                );
                all_passed = false;
            }
            for provider in nib::llm::registry::PROVIDERS {
                let name = provider.id;
                let ready = provider_ready(config.llm.get_provider(Some(name)), name);
                println!(
                    "  Provider {name}: {}",
                    if ready { "ready" } else { "missing key" }
                );
            }
            if !provider_ready(
                config.llm.get_provider(Some(&active_provider)),
                &active_provider,
            ) {
                println!("  FAILED: active provider '{active_provider}' has no credentials");
                all_passed = false;
            }
            println!(
                "  Agent max turns: {} (tool enforcement: {})",
                config.agent.max_turns, config.agent.tool_use_enforcement
            );
            let escalation = &config.agent.escalation;
            match escalation.model.as_deref() {
                Some(model) if escalation.enabled() => println!(
                    "  Escalation: {}/{model}, up to {} per run",
                    escalation
                        .provider
                        .clone()
                        .unwrap_or_else(|| config.llm.get_active_provider()),
                    escalation.max_per_run
                ),
                _ => println!("  Escalation: off"),
            }
            println!(
                "  Terminal: {} (timeout: {}s)",
                config.terminal.backend, config.terminal.timeout
            );
            println!("  {}", permission_mode_line(&config.approvals.mode));
            config
        }
        Err(e) => {
            println!("FAILED ({})", e);
            println!("  Config path: {}", paths.toml.display());
            println!("==========");
            println!("Doctor summary: Some checks FAILED.");
            return false;
        }
    };

    println!(
        "  Config path: {} (exists: {})",
        paths.toml.display(),
        paths.toml.exists()
    );
    for (label, path) in [
        ("User config", user_config_path()),
        ("Project user settings", project_settings_path(project)),
    ] {
        match path {
            Some(path) => println!("  {label}: {} (exists: {})", path.display(), path.exists()),
            None => println!("  {label}: unavailable (set NIB_HOME, HOME or USERPROFILE)"),
        }
    }

    // 2. Git / Worktree availability
    print!("Checking git/worktree... ");
    let git_available = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    let git_status = Command::new("git")
        .current_dir(project)
        .arg("rev-parse")
        .arg("--is-inside-work-tree")
        .output();
    match (git_available, git_status) {
        (true, Ok(out)) if out.status.success() => println!("OK (inside git worktree)"),
        (false, _) => {
            println!("FAILED (git executable is unavailable)");
            all_passed = false;
        }
        _ => {
            println!("FAILED (project is not inside a git worktree)");
            all_passed = false;
        }
    }
    print!("Checking managed session worktrees... ");
    match check_managed_session_worktrees(project) {
        Ok(checked) => println!("OK ({checked} owned receipts)"),
        Err(error) => {
            println!("FAILED ({error})");
            all_passed = false;
        }
    }

    // 3. MCP servers
    print!("Checking MCP configs... ");
    if !nib_cfg.mcp.client_enabled {
        println!(
            "OK (client disabled; server exposure: {})",
            nib_cfg.mcp.server_enabled
        );
    } else if nib_cfg.mcp.servers.is_empty() {
        println!(
            "None configured (server exposure: {})",
            nib_cfg.mcp.server_enabled
        );
    } else {
        println!(
            "{} servers configured (server exposure: {})",
            nib_cfg.mcp.servers.len(),
            nib_cfg.mcp.server_enabled
        );
        let mut commands_available = true;
        for (name, server) in &nib_cfg.mcp.servers {
            match mcp_command_available(project, server) {
                Ok(()) => {
                    println!("  Server '{}' command '{}' found", name, server.command);
                }
                Err(error) => {
                    println!("  Server '{name}' FAILED: {error}");
                    all_passed = false;
                    commands_available = false;
                }
            }
        }
        if commands_available {
            match check_mcp_reachability(
                project,
                &nib_cfg.mcp.servers,
                &nib_cfg.public_session_sensitive_values(),
            ) {
                Ok(tool_count) => println!("  Protocol initialize/list OK ({tool_count} tools)"),
                Err(error) => {
                    println!("  MCP protocol FAILED: {error}");
                    all_passed = false;
                }
            }
        }
    }

    // 4. Profiles and isolated stores
    print!("Checking profiles... ");
    let profile_registry = match ProfileRegistry::load(project, &nib_cfg.profiles) {
        Ok(registry) => {
            let mut profile_error = None;
            for profile in registry.all() {
                if let Err(error) = profile.ensure_state_dirs() {
                    profile_error = Some(error.to_string());
                    break;
                }
                if let Err(error) = profile.memory_store().load_result() {
                    profile_error = Some(format!(
                        "profile {} memory is invalid: {error}",
                        profile.id()
                    ));
                    break;
                }
            }
            if let Some(error) = profile_error {
                println!("FAILED ({error})");
                println!("==========");
                println!("Doctor summary: Some checks FAILED.");
                return false;
            } else {
                println!(
                    "OK ({} profiles; default: {})",
                    registry.all().count(),
                    registry.default_profile().id()
                );
                registry
            }
        }
        Err(error) => {
            println!("FAILED ({error})");
            print_layout(project, &nib_cfg, None);
            println!("==========");
            println!("Doctor summary: Some checks FAILED.");
            return false;
        }
    };

    print_layout(project, &nib_cfg, Some(&profile_registry));

    // 5. Skills Discoverability
    print!("Checking Skills discoverability... ");
    let mut shared_skill_paths = BTreeSet::new();
    for configured in &nib_cfg.skills.paths {
        shared_skill_paths.insert(resolve_path(project, configured));
    }
    if let Some(home) = nib::paths::NibPaths::home_dir() {
        shared_skill_paths.insert(home.join(".config").join("nib").join("skills"));
    }
    let mut skill_paths = shared_skill_paths.clone();
    for profile in profile_registry.all() {
        skill_paths.extend(profile.skill_paths().iter().cloned());
        skill_paths.insert(profile.managed_skills_dir().to_path_buf());
    }
    let skills_found = skill_paths.iter().filter(|path| path.is_dir()).count();
    let mut missing_active_skills = Vec::new();
    let mut invalid_skills = Vec::new();
    for profile in profile_registry.all() {
        match select_profile_skills(profile.root_path(), &nib_cfg, profile, "doctor validation") {
            Ok(selected) => {
                let selected_names = selected
                    .iter()
                    .map(|skill| skill.frontmatter.name.to_ascii_lowercase())
                    .collect::<BTreeSet<_>>();
                for skill in profile.active_skills() {
                    if !selected_names.contains(&skill.to_ascii_lowercase()) {
                        missing_active_skills.push(format!("{}:{skill}", profile.id()));
                    }
                }
            }
            Err(error) => invalid_skills.push(format!("{}: {error}", profile.id())),
        }
    }
    if skills_found > 0 {
        println!("OK ({skills_found} skill directories found)");
    } else if nib_cfg.skills.enabled {
        println!("WARNING (no configured skills directories found)");
    } else {
        println!("OK (skills disabled)");
    }
    if !missing_active_skills.is_empty() {
        println!(
            "  FAILED: active skills not found: {}",
            missing_active_skills.join(", ")
        );
        all_passed = false;
    }
    if !invalid_skills.is_empty() {
        println!("  FAILED: {}", invalid_skills.join("; "));
        all_passed = false;
    }

    // 6. Session and profile-store permissions
    print!("Checking persistence layer... ");
    match nib::session::SessionStore::for_project(project) {
        Ok(session_store) => {
            let test_file = session_store.sessions_dir().join(".doctor_write_test");
            let writable = if std::fs::write(&test_file, "ok").is_ok() {
                let _ = std::fs::remove_file(&test_file);
                true
            } else {
                false
            };
            match (writable, session_store.list_result()) {
                (true, Ok(session_ids)) => {
                    println!("OK (writable)");
                    match session_store.database_path() {
                        Some(database) => println!(
                            "  Sessions: {} in {} (session directory {})",
                            session_ids.len(),
                            database.display(),
                            session_store.sessions_dir().display()
                        ),
                        None => println!(
                            "  Sessions: {} in {}",
                            session_ids.len(),
                            session_store.sessions_dir().display()
                        ),
                    }
                }
                (writable, listing) => {
                    println!("FAILED");
                    if !writable {
                        println!("  Cannot write to selected profile sessions directory");
                    }
                    if let Err(error) = listing {
                        println!("  Cannot enumerate selected profile sessions: {error}");
                    }
                    all_passed = false;
                }
            }
        }
        Err(error) => {
            println!("FAILED ({error})");
            all_passed = false;
        }
    }

    for profile in profile_registry.all() {
        let test_file = profile.state_dir().join(".doctor_write_test");
        if std::fs::write(&test_file, "ok").is_ok() {
            let _ = std::fs::remove_file(&test_file);
        } else {
            println!("  FAILED: profile {} state is not writable", profile.id());
            all_passed = false;
        }
    }

    // 7. Permission layer functional smoke (read-only passes, destructive asks and denies)
    print!("Checking permission layer... ");
    match check_permission_layer(&nib_cfg, &profile_registry, project) {
        Ok(()) => println!("OK (read-only allowed; destructive denial enforced)"),
        Err(error) => {
            println!("FAILED ({error})");
            all_passed = false;
        }
    }

    // 8. Maintenance daemon readiness (no cleanup is executed by doctor)
    print!("Checking maintenance daemons... ");
    match validate_daemons(&nib_cfg, &profile_registry) {
        Ok(summary) => println!("OK ({summary})"),
        Err(error) => {
            println!("FAILED ({error})");
            all_passed = false;
        }
    }

    // 9. Command shell and sandbox
    print!("Checking command shell... ");
    match sandbox::check_command_shell() {
        Ok(shell) => println!("OK ({})", shell.display()),
        Err(error) => {
            println!("FAILED ({error})");
            all_passed = false;
        }
    }

    print!("Checking sandbox... ");
    let capabilities = sandbox::detect_capabilities();
    let report = sandbox::doctor_report();
    if !capabilities.bwrap_available {
        if nib_cfg.execution.provider == "bwrap" {
            println!("FAILED");
            println!("  {}", report);
            all_passed = false;
        } else {
            println!("WARNING");
            println!("  {}", report);
        }
    } else {
        println!("OK");
        println!("  {}", report);
    }

    println!(
        "Execution provider: {} (profile: {})",
        nib_cfg.execution.provider, nib_cfg.execution.default_profile
    );
    let posture = nib::tools::executor::ToolExecutor::effective_execution_posture(
        project,
        nib_cfg.execution.clone(),
        &nib_cfg.approvals,
    );
    println!("{}", sandbox_level_line(&posture));

    println!("==========");
    if all_passed {
        println!("Doctor summary: Everything looks good!");
    } else {
        println!("Doctor summary: Some checks FAILED.");
    }

    all_passed
}

/// Reports where this project's nib files are (T082): the user home, the
/// session database, the runtime state, older files left in the project and
/// other states this folder may belong to. Nothing here fails the doctor.
fn print_layout(project: &Path, config: &NibConfig, registry: Option<&ProfileRegistry>) {
    print!("Checking nib layout... ");
    let report = match nib::state_migration::relink::layout_report(project) {
        Ok(report) => without_configured_state(report, project, config),
        Err(error) => {
            println!("WARNING ({error})");
            return;
        }
    };
    let older_memory = registry.and_then(|registry| registry.unused_project_memory(project));
    let pending = report.user_home.is_some() && !report.state_in_user_home;
    let interrupted = report.state_status.as_deref() == Some("moving");
    let attention = pending
        || interrupted
        || !report.not_imported.is_empty()
        || !report.unmoved.is_empty()
        || !report.replaced.is_empty()
        || older_memory.is_some()
        || report.candidates.iter().any(|candidate| {
            matches!(
                candidate.kind,
                StateLinkKind::Moved | StateLinkKind::Interrupted
            )
        });
    println!("{}", if attention { "WARNING" } else { "OK" });
    match &report.user_home {
        Some(home) => println!("  User home: {} (NIB_HOME overrides)", home.display()),
        None => println!("  User home: unavailable (set NIB_HOME, HOME or USERPROFILE)"),
    }
    match (&report.database, report.sessions) {
        (Some(database), Some(sessions)) => println!(
            "  Session database: {} ({sessions} sessions of this folder)",
            database.display()
        ),
        (Some(database), None) => println!("  Session database: {}", database.display()),
        (None, _) => println!("  Session database: not created yet"),
    }
    println!(
        "  Runtime state: {}{}",
        report.state_dir.display(),
        if pending {
            " (the project's .nib; it moves to the user home once it is idle)"
        } else if interrupted {
            " (an interrupted move resumes the next time nib starts)"
        } else {
            ""
        }
    );
    for line in &report.legacy {
        println!("  Legacy: {line}");
    }
    print_unused_copies(&report);
    if let Some((older, new)) = &older_memory {
        print_unused_memory(older, new, &report.state_dir);
    }
    print_kept_files(&report);
    // States of deleted folders accumulate; name a few of them.
    const MAX_ORPHANED_LINES: usize = 3;
    let orphaned = report
        .candidates
        .iter()
        .filter(|candidate| candidate.kind == StateLinkKind::Orphaned)
        .count();
    let mut orphaned_listed = 0;
    for candidate in &report.candidates {
        if candidate.kind == StateLinkKind::Orphaned {
            orphaned_listed += 1;
            if orphaned_listed > MAX_ORPHANED_LINES {
                continue;
            }
        }
        let root = candidate.recorded_root.display();
        match candidate.kind {
            StateLinkKind::Moved | StateLinkKind::Orphaned => println!(
                "  {} {root} no longer exists; its nib state ({}, {} sessions) is still in {}. If this project was moved from there, run `nib doctor --fix --relink {root}`.",
                if candidate.kind == StateLinkKind::Moved {
                    "Moved?"
                } else {
                    "Orphaned:"
                },
                candidate.key,
                candidate.sessions,
                candidate.state_dir.display()
            ),
            StateLinkKind::Copied => println!(
                "  Copy of {root}? nib keeps separate state for each folder; this one has its own."
            ),
            StateLinkKind::Interrupted => println!(
                "  A re-link from {} to this folder was interrupted: run `nib doctor --fix --relink {}` to finish it.",
                candidate.state_dir.display(),
                candidate.key
            ),
        }
    }
    if orphaned > MAX_ORPHANED_LINES {
        println!(
            "  ... and {} more states of folders that no longer exist",
            orphaned - MAX_ORPHANED_LINES
        );
    }
}

/// The layout report without the state directories the configuration keeps in
/// the project: nib uses them there.
fn without_configured_state(
    mut report: nib::state_migration::relink::LayoutReport,
    project: &Path,
    config: &NibConfig,
) -> nib::state_migration::relink::LayoutReport {
    let configured: Vec<PathBuf> = config
        .profiles
        .active
        .iter()
        .filter_map(|profile| {
            let root = project.join(&profile.root).canonicalize().ok()?;
            Some(root.join(profile.state_dir.as_ref()?))
        })
        .collect();
    report
        .unmoved
        .retain(|entry| !configured.iter().any(|kept| entry.old.starts_with(kept)));
    report
}

/// The copies nib does not use although they hold data, from the layout
/// report, and how to use them.
fn print_unused_copies(report: &nib::state_migration::relink::LayoutReport) {
    for entry in report
        .unmoved
        .iter()
        .filter(|entry| entry.both_hold_content)
    {
        let (old, new) = (entry.old.display(), entry.new.display());
        println!(
            "  Not used: {old} was not moved because {new} also holds data. nib uses {new}. To use the old copy instead: stop nib, move {new} to a folder outside {}, then start nib again.",
            report.state_dir.display()
        );
    }
    for folder in &report.replaced {
        println!(
            "  Kept aside: {} holds data written while nib replaced an unused folder. Move it elsewhere once you have checked it.",
            folder.display()
        );
    }
}

/// The project memory from before profiles that no profile uses, and how to use
/// it. With current memory the steps swap the two, so the text says so.
fn print_unused_memory(older: &Path, new: &Path, state: &Path) {
    let (state, has_memory) = (state.display(), std::fs::symlink_metadata(new).is_ok());
    let (older, new) = (older.display(), new.display());
    print!("  Not used: {older} holds project memory from before profiles that no profile uses. ");
    if has_memory {
        println!("nib uses the current memory in {new} and does not combine the two. To use the older memory instead of the current one: stop nib, move {new} to a folder outside {state}, move {older} to {new}, then start nib again; nib then no longer uses the current memory. To keep the current memory, move only {older} to a folder outside {state}.");
    } else {
        println!("To use it: stop nib, move {older} to {new}, then start nib again. If you do not need it, move {older} to a folder outside {state}.");
    }
}

/// The session files the migration could not import and the states a
/// re-link kept aside, from the layout report.
fn print_kept_files(report: &nib::state_migration::relink::LayoutReport) {
    const MAX_NOT_IMPORTED_LINES: usize = 5;
    for path in report.not_imported.iter().take(MAX_NOT_IMPORTED_LINES) {
        println!(
            "  Not imported: {} is not in the session database; it is kept only in this legacy copy",
            path.display()
        );
    }
    if report.not_imported.len() > MAX_NOT_IMPORTED_LINES {
        println!(
            "  ... and {} more session files that were not imported",
            report.not_imported.len() - MAX_NOT_IMPORTED_LINES
        );
    }
    for aside in &report.asides {
        let key = aside
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        println!(
            "  Kept aside: {} holds the state this folder had before a re-link replaced it. To bring it back, run `nib doctor --fix --relink {key}`.",
            aside.display()
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CanonicalOpenAiBase {
    RegisteredDefault,
    Root,
    ChatCompletions,
}

fn canonical_openai_base(entry: &ProviderEntry) -> Option<CanonicalOpenAiBase> {
    let Some(configured) = entry.base_url.as_deref() else {
        return Some(CanonicalOpenAiBase::RegisteredDefault);
    };
    let parsed = reqwest::Url::parse(configured.trim()).ok()?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("api.openai.com")
        || parsed.port_or_known_default() != Some(443)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return None;
    }
    match parsed.path().trim_end_matches('/') {
        "/v1" => Some(CanonicalOpenAiBase::Root),
        "/v1/chat/completions" => Some(CanonicalOpenAiBase::ChatCompletions),
        _ => None,
    }
}

fn openai_transport_repair_needed(config: &NibConfig) -> bool {
    if config.llm.get_active_provider() != "openai" {
        return false;
    }
    let Some(entry) = config.llm.providers.get("openai") else {
        return false;
    };
    entry.resolved_api_mode() == LlmApiMode::ChatCompletions
        && entry.reasoning_effort != Some(ReasoningEffort::None)
        && canonical_openai_base(entry).is_some()
}

fn check_managed_session_worktrees(project: &Path) -> Result<usize, String> {
    let directory = nib::paths::NibPaths::project_state(project).join("worktree-ownership");
    match fs::symlink_metadata(&directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        _ => return Err("ownership receipt directory is not a real directory".to_string()),
    }
    let git_common = Command::new("git")
        .current_dir(project)
        .args(["rev-parse", "--git-common-dir"])
        .output()
        .map_err(|_| "could not inspect the common Git directory".to_string())?;
    if !git_common.status.success() {
        return Err("could not inspect the common Git directory".to_string());
    }
    let git_common = String::from_utf8_lossy(&git_common.stdout);
    let git_common = project
        .join(git_common.trim())
        .canonicalize()
        .map_err(|_| "could not resolve the common Git directory".to_string())?;
    let mut scanned = 0usize;
    let mut checked = 0usize;
    for entry in fs::read_dir(directory).map_err(|_| "could not list ownership receipts")? {
        scanned += 1;
        if scanned > 512 {
            return Err("ownership receipt inventory exceeds the doctor limit".to_string());
        }
        let entry = entry.map_err(|_| "could not read an ownership receipt entry")?;
        if entry
            .path()
            .extension()
            .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())
            .map_err(|_| "could not inspect an ownership receipt")?;
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err("ownership receipt is not a regular file".to_string());
        }
        let mut data = Vec::new();
        fs::File::open(entry.path())
            .map_err(|_| "could not read an ownership receipt")?
            .take(64 * 1024 + 1)
            .read_to_end(&mut data)
            .map_err(|_| "could not read an ownership receipt")?;
        if data.len() > 64 * 1024 {
            return Err("ownership receipt exceeds the doctor limit".to_string());
        }
        let receipt: Value = serde_json::from_slice(&data)
            .map_err(|_| "ownership receipt contains invalid JSON".to_string())?;
        if receipt["kind"] == "session" && receipt["phase"] == "owned" {
            check_owned_session_receipt(project, &git_common, &receipt)?;
            checked += 1;
        }
    }
    Ok(checked)
}

fn check_owned_session_receipt(
    project: &Path,
    git_common: &Path,
    receipt: &Value,
) -> Result<(), String> {
    let session = receipt["logical_id"]
        .as_str()
        .filter(|id| {
            id.len() <= 128
                && id
                    .chars()
                    .all(|char| char.is_ascii_alphanumeric() || char == '-')
        })
        .ok_or("owned session receipt has an invalid identifier")?;
    let paths = [
        (
            "worktree",
            "worktree_path",
            "worktree_identity",
            // Legacy session worktrees stay in `<project>/.nib/worktrees`.
            nib::paths::NibPaths::session_worktree_roots(project),
            true,
        ),
        (
            "Git registration",
            "registration_path",
            "registration_identity",
            vec![git_common.join("worktrees")],
            true,
        ),
    ];
    for (label, path_key, identity_key, parents, directory) in paths {
        let path = receipt[path_key]
            .as_str()
            .ok_or_else(|| format!("session {session}: {label} path is missing"))?;
        let path = Path::new(path);
        if !parents.iter().any(|parent| path.starts_with(parent))
            || path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
        {
            return Err(format!(
                "session {session}: {label} path is outside its expected directory"
            ));
        }
        check_receipt_artifact(session, label, path, &receipt[identity_key], directory)?;
    }
    let reference = receipt["branch_reference"]
        .as_str()
        .ok_or("owned session receipt has no branch reference")?;
    let relative = reference
        .strip_prefix("refs/heads/nib/session/")
        .ok_or("owned session receipt has an unexpected branch")?;
    let relative = Path::new(relative);
    if relative
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return Err(format!("session {session}: branch reference is unsafe"));
    }
    check_receipt_artifact(
        session,
        "branch",
        &git_common.join("refs/heads/nib/session").join(relative),
        &receipt["branch_identity"],
        false,
    )
}

fn check_receipt_artifact(
    session: &str,
    label: &str,
    path: &Path,
    identity: &Value,
    directory: bool,
) -> Result<(), String> {
    let metadata =
        fs::symlink_metadata(path).map_err(|_| format!("session {session}: {label} is missing"))?;
    if metadata.file_type().is_symlink()
        || (directory && !metadata.is_dir())
        || (!directory && !metadata.is_file())
    {
        return Err(format!("session {session}: {label} has an unexpected type"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if identity["device"].as_u64() != Some(metadata.dev())
            || identity["inode"].as_u64() != Some(metadata.ino())
        {
            return Err(format!("session {session}: {label} identity changed"));
        }
    }
    Ok(())
}

/// Switches the effective OpenAI provider to the Responses API where its
/// transport is configured: the user's settings for this project when they
/// configure OpenAI, else the user configuration. A project's own
/// preferences cannot hold a transport (T082).
fn repair_openai_transport(project: &Path) -> Result<bool, String> {
    let (config, _) =
        load_nib_config_full_with_source(project).map_err(|error| error.to_string())?;
    if !openai_transport_repair_needed(&config) {
        return Ok(false);
    }
    let entry = config
        .llm
        .providers
        .get("openai")
        .ok_or_else(|| "active OpenAI provider disappeared during repair".to_string())?;
    let base = canonical_openai_base(entry)
        .ok_or_else(|| "OpenAI endpoint changed during repair".to_string())?;
    let base_url = (base == CanonicalOpenAiBase::ChatCompletions)
        .then(|| "https://api.openai.com/v1".to_string());
    let settings = load_project_settings(project).map_err(|error| error.to_string())?;
    if settings.llm.providers.contains_key("openai") {
        update_project_settings(project, move |settings| {
            let openai = settings
                .llm
                .providers
                .entry("openai".to_string())
                .or_default();
            openai.api = Some(LlmApiMode::Responses);
            if base_url.is_some() {
                openai.base_url = base_url;
            }
            Ok(())
        })
    } else {
        let model = entry.model.clone();
        update_user_config(move |config| {
            let openai = config
                .llm
                .providers
                .entry("openai".to_string())
                .or_insert_with(|| ProviderEntry {
                    model,
                    ..ProviderEntry::default()
                });
            openai.api = Some(LlmApiMode::Responses);
            if base_url.is_some() {
                openai.base_url = base_url;
            }
            Ok(())
        })
    }
    .map_err(|error| error.to_string())?;
    Ok(true)
}

fn active_provider_diagnostic_lines(config: &NibConfig) -> Result<Vec<String>, String> {
    validate_provider_endpoints(&config.llm)?;
    provider_diagnostics(&config.llm, None)
        .map(|diagnostics| diagnostics.redacted_lines(&config.sensitive_values()))
}

fn resolve_path(project: &Path, configured: &Path) -> PathBuf {
    if configured.is_absolute() {
        return configured.to_path_buf();
    }
    if let Ok(relative) = configured.strip_prefix("~") {
        if let Some(home) = nib::paths::NibPaths::home_dir() {
            return home.join(relative);
        }
    }
    project.join(configured)
}

fn mcp_command_available(
    project: &Path,
    server: &nib::config::McpServerEntry,
) -> Result<(), String> {
    let cwd = server
        .cwd
        .as_deref()
        .map(|path| resolve_path(project, path))
        .unwrap_or_else(|| project.to_path_buf());
    if !cwd.is_dir() {
        return Err(format!(
            "configured cwd is not a directory: {}",
            cwd.display()
        ));
    }

    let command_path = Path::new(&server.command);
    if command_path.is_absolute() || command_path.components().count() > 1 {
        let command_path = if command_path.is_absolute() {
            command_path.to_path_buf()
        } else {
            cwd.join(command_path)
        };
        if command_path.is_file() {
            return Ok(());
        }
        return Err(format!(
            "command path not found: {}",
            command_path.display()
        ));
    }

    let locator = if cfg!(windows) { "where.exe" } else { "which" };
    let found = Command::new(locator)
        .current_dir(cwd)
        .envs(&server.env)
        .arg(&server.command)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false);
    if found {
        Ok(())
    } else {
        Err(format!("command '{}' not found in PATH", server.command))
    }
}

fn check_mcp_reachability(
    project: &Path,
    configured: &std::collections::HashMap<String, nib::config::McpServerEntry>,
    sensitive_values: &[String],
) -> Result<usize, String> {
    let mut servers = configured.clone();
    for server in servers.values_mut() {
        if let Some(cwd) = server.cwd.as_mut() {
            if !cwd.is_absolute() {
                *cwd = project.join(&*cwd);
            }
        }
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("failed to initialize async runtime: {error}"))?;
    let sensitive_values = sensitive_values.to_vec();
    runtime.block_on(async move {
        let manager = McpManager::new(&servers, &sensitive_values)
            .await
            .map_err(|error| error.to_string())?;
        manager
            .list_tools()
            .await
            .map(|tools| tools.len())
            .map_err(|error| error.to_string())
    })
}

fn check_permission_layer(
    config: &NibConfig,
    profiles: &ProfileRegistry,
    project: &Path,
) -> Result<(), String> {
    let profile = profiles
        .for_workspace(project)
        .unwrap_or_else(|| profiles.default_profile());
    let called = Arc::new(AtomicBool::new(false));
    let handler = Arc::new(DoctorDenyApproval {
        called: called.clone(),
    });
    let mut execution = config.execution.clone();
    execution.plan_mode = false;
    let mut executor = ToolExecutor::new(profile.root_path().to_path_buf(), execution)
        .with_terminal_config(&config.terminal)
        .with_approval_handler(handler)
        .with_environment(profile.custom_env())
        .with_sensitive_values(config.public_session_sensitive_values());
    let root = profile.root_path().to_path_buf();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| format!("failed to initialize async runtime: {error}"))?;
    runtime.block_on(async move {
        let read = executor
            .execute(
                ToolCall {
                    invocation_id: nib::tools::ToolInvocationId::new(),
                    tool_name: "list_directory".to_string(),
                    arguments: json!({"path": "."}),
                    session_id: None,
                    project_root: Some(root.clone()),
                },
                None,
            )
            .await;
        if !read.success {
            return Err(format!(
                "read-only permission smoke failed: {}",
                read.error.as_deref().unwrap_or("unknown error")
            ));
        }

        let destructive = executor
            .execute(
                ToolCall {
                    invocation_id: nib::tools::ToolInvocationId::new(),
                    tool_name: "apply_patch".to_string(),
                    arguments: json!({"patch": "invalid", "dry_run": true}),
                    session_id: None,
                    project_root: Some(root),
                },
                None,
            )
            .await;
        if destructive.success
            || destructive.approval_source.as_deref() != Some("denied")
            || !called.load(Ordering::SeqCst)
        {
            return Err("destructive approval denial was not enforced".to_string());
        }
        Ok(())
    })
}

fn validate_daemons(config: &NibConfig, profiles: &ProfileRegistry) -> Result<String, String> {
    if !config.daemons.cron_enabled && !config.daemons.curator_enabled {
        return Ok("disabled".to_string());
    }

    if config.daemons.cron_enabled {
        let mut cron = Cron::new();
        cron.schedule_every("curator", config.daemons.interval_seconds, Utc::now())?;
        for profile in profiles.all() {
            Cron::at_dir(profile.daemon_dir())
                .map_err(|error| format!("profile {}: {error}", profile.id()))?;
        }
    }

    if config.daemons.curator_enabled {
        let policy = CuratorPolicy {
            allow_destructive_cleanup: config.daemons.allow_destructive_cleanup,
        };
        for profile in profiles.all() {
            Curator::at_profile_paths(
                profile.sessions_dir().to_path_buf(),
                profile.memory_path().to_path_buf(),
                profile.managed_skills_dir().to_path_buf(),
                profile.daemon_dir().to_path_buf(),
                config.daemons.retention_days,
                policy,
            )
            .validate_state()
            .map_err(|error| format!("profile {}: {error}", profile.id()))?;
        }
    }

    Ok(format!(
        "cron={}, curator={}, cleanup_authorized={}",
        config.daemons.cron_enabled,
        config.daemons.curator_enabled,
        config.daemons.allow_destructive_cleanup
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nib::config::{
        config_paths, save_nib_config_full, LlmApiMode, NibConfig, ProviderEntry, ReasoningEffort,
    };
    use tempfile::tempdir;

    fn initialize_git(path: &Path) {
        let status = Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(path)
            .status()
            .expect("git init");
        assert!(status.success());
    }

    #[test]
    #[serial_test::serial]
    fn configured_home_paths_use_the_user_folder_without_home() {
        let names = ["HOME", "USERPROFILE"];
        let previous = names.map(std::env::var_os);
        let user_folder = tempdir().expect("user folder");
        std::env::remove_var("HOME");
        std::env::set_var("USERPROFILE", user_folder.path());

        let resolved = resolve_path(Path::new("project"), Path::new("~/skills"));

        for (name, value) in names.into_iter().zip(previous) {
            match value {
                Some(value) => std::env::set_var(name, value),
                None => std::env::remove_var(name),
            }
        }
        assert_eq!(resolved, user_folder.path().join("skills"));
    }

    #[test]
    fn doctor_names_the_permission_mode_with_the_old_name_notice() {
        assert_eq!(permission_mode_line("ask"), "Permission mode: ask");
        assert_eq!(permission_mode_line("policy"), "Permission mode: policy");
        assert_eq!(
            permission_mode_line("manual"),
            "Permission mode: ask (approvals.mode = \"manual\" is an old name; set it to \"ask\")"
        );
        assert_eq!(
            permission_mode_line("off"),
            "Permission mode: auto (approvals.mode = \"off\" is an old name; set it to \"auto\")"
        );
    }

    #[test]
    fn doctor_reports_the_sandbox_level_and_its_enforcement() {
        use nib::sandbox::{SandboxExecutionRoute, SandboxLevel};
        let posture = |sandbox, route| nib::tools::executor::EffectiveExecutionPosture {
            configured_approval_preset: "ask".to_string(),
            effective_approval_mode: "ask",
            provider: "hybrid".to_string(),
            profile: "restricted".to_string(),
            network: "restricted".to_string(),
            sandbox,
            sandbox_note: None,
            safe_commands_direct: false,
            mutation_plan_gate: true,
            mutation_owned_worktree_gate: false,
            instruction_posture: nib::tools::executor::InstructionExecutionPosture::Configured,
            sandbox_route: route,
            broad_or_off: false,
        };
        let line = sandbox_level_line(&posture(
            SandboxLevel::WorkspaceWrite,
            SandboxExecutionRoute::Bwrap,
        ));
        assert!(
            line.starts_with("Sandbox level: workspace-write (enforced by bwrap"),
            "{line}"
        );
        let line = sandbox_level_line(&posture(
            SandboxLevel::ReadOnly,
            SandboxExecutionRoute::Direct,
        ));
        assert!(line.contains("only read-only commands run"), "{line}");
        let line = sandbox_level_line(&posture(
            SandboxLevel::FullAccess,
            SandboxExecutionRoute::Direct,
        ));
        assert!(line.contains("WARNING"), "{line}");
    }

    #[test]
    fn doctor_accepts_healthy_default_runtime() {
        let dir = tempdir().expect("tempdir");
        initialize_git(dir.path());
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        save_nib_config_full(dir.path(), &mut config).expect("save config");

        assert!(run_doctor(dir.path()));
        let root = dir.path().canonicalize().expect("project");
        assert!(nib::paths::NibPaths::profile_sessions(&root, "default").is_dir());
        assert!(!dir.path().join(".nib/sessions").exists());
        assert!(!dir.path().join(".nib/profiles").exists());
        let store = nib::session::SessionStore::for_project(dir.path()).expect("session store");
        let session_ids = store.list_result().expect("doctor audit sessions");
        assert_eq!(session_ids.len(), 1);
        let session = store
            .load_result(&session_ids[0])
            .expect("load doctor audit")
            .expect("doctor audit session");
        assert_eq!(session.tool_calls.len(), 2);
        assert_eq!(
            session.tool_calls[0].tool_name.as_deref(),
            Some("list_directory")
        );
        assert_eq!(
            session.tool_calls[1].tool_name.as_deref(),
            Some("apply_patch")
        );
        assert_eq!(
            session.tool_calls[1].result.as_ref().unwrap()["approval"]["source"],
            "denied"
        );
    }

    #[test]
    fn doctor_reports_missing_owned_session_worktree_without_repairing_it() {
        let dir = tempdir().expect("tempdir");
        initialize_git(dir.path());
        let receipts = nib::paths::NibPaths::project_state(dir.path()).join("worktree-ownership");
        std::fs::create_dir_all(&receipts).expect("receipt directory");
        let receipt = json!({
            "kind": "session",
            "phase": "owned",
            "logical_id": "stale-session",
            "worktree_path": nib::paths::NibPaths::project_state(dir.path()).join("worktrees/sessions/stale-session"),
            "worktree_identity": {"device": 1, "inode": 1},
        });
        let path = receipts.join("stale.json");
        let bytes = serde_json::to_vec(&receipt).expect("receipt JSON");
        std::fs::write(&path, &bytes).expect("receipt");

        let error = check_managed_session_worktrees(dir.path()).expect_err("stale receipt");
        assert!(
            error.contains("stale-session: worktree is missing"),
            "{error}"
        );
        assert_eq!(std::fs::read(path).expect("receipt preserved"), bytes);
    }

    #[test]
    fn doctor_permission_smoke_is_independent_of_configured_approval_mode() {
        for mode in ["policy", "off"] {
            let dir = tempdir().expect("tempdir");
            initialize_git(dir.path());
            let mut config = NibConfig::default();
            config.skills.enabled = false;
            config.approvals.mode = mode.to_string();
            save_nib_config_full(dir.path(), &mut config).expect("save config");

            assert!(run_doctor(dir.path()), "approval mode {mode}");
        }
    }

    #[test]
    fn doctor_rejects_missing_active_provider_credentials() {
        let dir = tempdir().expect("tempdir");
        initialize_git(dir.path());
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            nib::config::ProviderEntry {
                model: "gpt-4o".to_string(),
                models: None,
                api_key: None,
                api_keys: Vec::new(),
                base_url: None,
                api: None,
                reasoning_effort: None,
                prompt_cache: None,
            },
        );
        save_nib_config_full(dir.path(), &mut config).expect("save config");

        if std::env::var_os("OPENAI_API_KEY").is_none() {
            assert!(!run_doctor(dir.path()));
        }
    }

    #[test]
    fn doctor_rejects_malformed_discovered_skill() {
        let dir = tempdir().expect("tempdir");
        initialize_git(dir.path());
        let mut config = NibConfig::default();
        save_nib_config_full(dir.path(), &mut config).expect("save config");
        let skill = dir.path().join(".nib/skills/broken/SKILL.md");
        std::fs::create_dir_all(skill.parent().unwrap()).expect("skill dir");
        std::fs::write(skill, "not frontmatter").expect("bad skill");

        assert!(!run_doctor(dir.path()));
    }

    #[test]
    fn doctor_rejects_invalid_full_config() {
        let dir = tempdir().expect("tempdir");
        let paths = config_paths(dir.path());
        std::fs::create_dir_all(&paths.nib_dir).expect("config dir");
        std::fs::write(&paths.toml, "[agent]\nmax_turns = 0\n").expect("invalid config");

        assert!(!run_doctor(dir.path()));
    }

    #[test]
    fn doctor_rejects_corrupt_daemon_state() {
        let dir = tempdir().expect("tempdir");
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        save_nib_config_full(dir.path(), &mut config).expect("save config");
        let pins = dir.path().join(".nib/profiles/default/daemons/pins.json");
        std::fs::create_dir_all(pins.parent().unwrap()).expect("daemon dir");
        std::fs::write(pins, "not json").expect("corrupt pins");

        assert!(!run_doctor(dir.path()));
    }

    #[test]
    fn doctor_rejects_corrupt_persisted_cron_schedule() {
        let dir = tempdir().expect("tempdir");
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        save_nib_config_full(dir.path(), &mut config).expect("save config");
        let cron = dir.path().join(".nib/profiles/default/daemons/cron.json");
        std::fs::create_dir_all(cron.parent().unwrap()).expect("daemon dir");
        std::fs::write(cron, "not json").expect("corrupt cron");

        assert!(!run_doctor(dir.path()));
    }

    /// A project with one session in the session database, and a raw
    /// connection to that database with the session's scope.
    fn project_with_database_session(
        id: &str,
    ) -> (tempfile::TempDir, rusqlite::Connection, String) {
        let dir = tempdir().expect("tempdir");
        initialize_git(dir.path());
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        save_nib_config_full(dir.path(), &mut config).expect("save config");
        let store = nib::session::SessionStore::for_project(dir.path()).expect("session store");
        store.create_session_with_id(id);
        let (key, profile) = nib::paths::NibPaths::database_session_scope(store.sessions_dir())
            .expect("database session scope");
        let connection =
            rusqlite::Connection::open(nib::paths::NibPaths::session_database().expect("nib.db"))
                .expect("session database");
        (
            dir,
            connection,
            format!("projects/{key}/profiles/{profile}/sessions"),
        )
    }

    #[test]
    fn doctor_rejects_unreadable_session_listing() {
        let (dir, connection, scope) = project_with_database_session("listed-session");
        connection
            .execute(
                "UPDATE sessions SET id = 'invalid session id' WHERE scope = ?1",
                [&scope],
            )
            .expect("invalid session id");

        assert!(!run_doctor(dir.path()));
    }

    #[test]
    fn doctor_rejects_valid_named_corrupt_session() {
        let (dir, connection, scope) = project_with_database_session("corrupt-session");
        connection
            .execute(
                "UPDATE sessions SET document = 'not json' WHERE scope = ?1",
                [&scope],
            )
            .expect("corrupt session");

        assert!(!run_doctor(dir.path()));
    }

    #[test]
    fn doctor_diagnostics_report_effective_openai_transport_without_credentials() {
        let mut config = NibConfig::default();
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            ProviderEntry {
                model: "gpt-5.6-luna".to_string(),
                api: Some(LlmApiMode::Responses),
                reasoning_effort: Some(ReasoningEffort::Medium),
                ..ProviderEntry::default()
            },
        );

        let lines = active_provider_diagnostic_lines(&config)
            .expect("effective provider diagnostics")
            .join("\n");
        assert!(lines.contains("Provider: openai"));
        assert!(lines.contains("Model: gpt-5.6-luna"));
        assert!(lines.contains("Implementation: openai"));
        assert!(lines.contains("Transport: responses"));
        assert!(lines.contains(
            "Adapter capabilities: complete=true, stream=true, tools=true, tool_continuation=true, parallel_tools=true, reasoning=configurable_effort, endpoint_shape=api_root_or_transport_endpoint, terminal_form=responses_status, refusal_form=responses_output_item, in_band_error_form=responses_error_event, retry_statuses=408/425/429/500/502/503/504, retry_after_statuses=429/503, credential_rotation_statuses=429"
        ));
        assert!(lines.contains("API mode: responses"));
        assert!(lines.contains("Endpoint path: /v1/responses"));
        assert!(lines.contains("Reasoning effort: medium"));
        assert!(
            lines.contains("Prompt cache: auto (stable prefix; implicit provider caching only)")
        );
        assert!(!lines.contains("api_key"));
    }

    #[test]
    fn doctor_diagnostics_warn_for_canonical_openai_chat_and_reject_unsafe_urls() {
        let mut config = NibConfig::default();
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            ProviderEntry {
                model: "unknown-doctor-secret-model".to_string(),
                api_key: Some("doctor-secret".to_string()),
                api: Some(LlmApiMode::ChatCompletions),
                ..ProviderEntry::default()
            },
        );
        let lines = active_provider_diagnostic_lines(&config)
            .expect("Chat diagnostics")
            .join("\n");
        assert!(lines.contains("consider api = \"responses\""));
        assert!(!lines.contains("gpt-"));
        assert!(lines.contains("Model: <redacted>"));
        assert!(!lines.contains("doctor-secret"));

        config.llm.providers.get_mut("openai").unwrap().base_url =
            Some("https://user:doctor-secret@example.test/v1".to_string());
        let error =
            active_provider_diagnostic_lines(&config).expect_err("embedded URL credentials");
        assert!(error.contains("embedded credentials"), "{error}");
        assert!(!error.contains("doctor-secret"), "{error}");
    }

    #[test]
    fn doctor_transport_repair_predicate_is_narrow_and_model_agnostic() {
        let mut config = NibConfig::default();
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            ProviderEntry {
                model: "future-model-without-family-heuristics".to_string(),
                api: None,
                reasoning_effort: None,
                ..ProviderEntry::default()
            },
        );
        assert!(openai_transport_repair_needed(&config));

        config
            .llm
            .providers
            .get_mut("openai")
            .unwrap()
            .reasoning_effort = Some(ReasoningEffort::None);
        assert!(!openai_transport_repair_needed(&config));

        let entry = config.llm.providers.get_mut("openai").unwrap();
        entry.reasoning_effort = Some(ReasoningEffort::Medium);
        entry.base_url = Some("https://gateway.example.test/v1".to_string());
        assert!(!openai_transport_repair_needed(&config));

        let entry = config.llm.providers.get_mut("openai").unwrap();
        entry.base_url = Some("https://api.openai.com/v1/chat/completions".to_string());
        entry.api = Some(LlmApiMode::Responses);
        assert!(!openai_transport_repair_needed(&config));
    }

    #[test]
    fn doctor_transport_repair_is_atomic_preserving_and_idempotent() {
        let dir = tempdir().expect("tempdir");
        let mut config = NibConfig::default();
        config.skills.enabled = false;
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            ProviderEntry {
                model: "gpt-5.6-luna".to_string(),
                models: Some(vec![
                    "gpt-5.6-luna".to_string(),
                    "private-model".to_string(),
                ]),
                api_key: Some("doctor-fix-secret".to_string()),
                api_keys: vec!["rotating-doctor-fix-secret".to_string()],
                base_url: Some("https://api.openai.com/v1/chat/completions".to_string()),
                api: None,
                reasoning_effort: Some(ReasoningEffort::Medium),
                prompt_cache: None,
            },
        );
        save_nib_config_full(dir.path(), &mut config).expect("save legacy config");
        let before_revision = config.revision;

        assert!(repair_openai_transport(dir.path()).expect("repair config"));
        let repaired = nib::config::load_nib_config_full(dir.path()).expect("repaired config");
        let entry = &repaired.llm.providers["openai"];
        assert_eq!(entry.api, Some(LlmApiMode::Responses));
        assert_eq!(entry.base_url.as_deref(), Some("https://api.openai.com/v1"));
        assert_eq!(entry.model, "gpt-5.6-luna");
        assert_eq!(
            entry.models.as_deref(),
            Some(["gpt-5.6-luna".to_string(), "private-model".to_string()].as_slice())
        );
        assert_eq!(entry.api_key.as_deref(), Some("doctor-fix-secret"));
        assert_eq!(entry.api_keys, ["rotating-doctor-fix-secret".to_string()]);
        assert_eq!(entry.reasoning_effort, Some(ReasoningEffort::Medium));
        // The transport lives in the user's settings for the project, so the
        // project's preferences, and their revision, are untouched (T082).
        assert_eq!(repaired.revision, before_revision);
        let project_file =
            std::fs::read_to_string(config_paths(dir.path()).toml).expect("project preferences");
        assert!(
            !project_file.contains("doctor-fix-secret"),
            "{project_file}"
        );
        assert!(!project_file.contains("base_url"), "{project_file}");
        let settings = load_project_settings(dir.path()).expect("project settings");
        assert_eq!(
            settings.llm.providers["openai"].api,
            Some(LlmApiMode::Responses)
        );

        let settings_path = project_settings_path(dir.path()).expect("settings path");
        let settings_before = std::fs::read(&settings_path).expect("settings file");
        assert!(!repair_openai_transport(dir.path()).expect("idempotent repair"));
        let unchanged = nib::config::load_nib_config_full(dir.path()).expect("unchanged config");
        assert_eq!(unchanged.revision, repaired.revision);
        assert_eq!(
            std::fs::read(&settings_path).expect("settings file"),
            settings_before
        );
    }

    #[test]
    fn doctor_transport_repair_never_writes_custom_gateways() {
        let dir = tempdir().expect("tempdir");
        let mut config = NibConfig::default();
        config.llm.active_provider = Some("openai".to_string());
        config.llm.providers.insert(
            "openai".to_string(),
            ProviderEntry {
                model: "gateway-model".to_string(),
                api: Some(LlmApiMode::ChatCompletions),
                reasoning_effort: Some(ReasoningEffort::Medium),
                base_url: Some("https://gateway.example.test/v1".to_string()),
                ..ProviderEntry::default()
            },
        );
        save_nib_config_full(dir.path(), &mut config).expect("save custom gateway");
        let revision = config.revision;

        assert!(!repair_openai_transport(dir.path()).expect("skip custom gateway"));
        let unchanged = nib::config::load_nib_config_full(dir.path()).expect("unchanged config");
        assert_eq!(unchanged.revision, revision);
        assert_eq!(
            unchanged.llm.providers["openai"].api,
            Some(LlmApiMode::ChatCompletions)
        );
        assert_eq!(
            unchanged.llm.providers["openai"].base_url.as_deref(),
            Some("https://gateway.example.test/v1")
        );
    }
}
