//! T043 split.

use super::*;
use crate::sandbox::SandboxLevel;

pub fn format_interaction_chrome(
    project_root: &Path,
    runtime_profile_id: &str,
    session: Option<&Session>,
    session_id: &str,
    lifecycle: &str,
    queued: usize,
) -> Result<(String, String), String> {
    let config = load_nib_config_full(project_root)
        .map_err(|error| bounded_status_value(&error.to_string()))?;
    let sensitive_values = config.public_session_sensitive_values();
    let diagnostics = provider_diagnostics(&config.llm, None).map_err(|error| {
        format!(
            "failed resolving LLM transport: {}",
            bounded_sensitive_status_value(&error, &sensitive_values)
        )
    })?;
    let provider = bounded_sensitive_status_value(&diagnostics.provider, &sensitive_values);
    let model = bounded_sensitive_status_value(&diagnostics.model, &sensitive_values);
    let transport = diagnostics.transport;
    let reasoning =
        bounded_sensitive_status_value(&diagnostics.reasoning_effort, &sensitive_values);
    let name = session
        .and_then(|session| session.display_name.as_deref())
        .unwrap_or("");
    let name = if name.is_empty() {
        String::new()
    } else {
        format!(
            " \"{}\"",
            bounded_sensitive_status_value(name, &sensitive_values)
        )
    };
    let origin = if session.is_some_and(|session| session.forked_from.is_some()) {
        "forked"
    } else if session.is_some_and(|session| !session.messages.is_empty()) {
        "resumed"
    } else {
        "local"
    };
    let workspace = super::workspace::workspace_label(project_root, session, session_id)?;
    let workspace = bounded_sensitive_status_value(&workspace, &sensitive_values);
    let project = bounded_sensitive_status_value(
        project_root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("project"),
        &sensitive_values,
    );
    let session_id = bounded_sensitive_status_value(session_id, &sensitive_values);
    let runtime_profile_id = bounded_sensitive_status_value(runtime_profile_id, &sensitive_values);
    let header = format!(
        "{project}  ·  profile {runtime_profile_id}  ·  sess {session_id}{name}  ·  {origin}  ·  {workspace}"
    );
    let plan = session
        .and_then(|session| session.plan.as_ref())
        .map(|plan| {
            let current = plan.current_step_index.min(plan.steps.len());
            let title = plan
                .steps
                .get(plan.current_step_index)
                .map(|step| step.description.as_str())
                .unwrap_or("complete");
            format!(
                "  ·  plan {current}/{} {}",
                plan.steps.len(),
                bounded_sensitive_status_value(title, &sensitive_values)
            )
        })
        .unwrap_or_default();
    let context_used = persisted_context_usage(session, config.llm.context_length);
    let execution_status = match session_execution_posture(project_root, &config, session) {
        Ok(posture) => format!(
            "effective {}/{}:{} net {} sandbox {} ({}){}",
            posture.effective_approval_mode,
            bounded_sensitive_status_value(&posture.provider, &sensitive_values),
            bounded_sensitive_status_value(&posture.profile, &sensitive_values),
            bounded_sensitive_status_value(&posture.network, &sensitive_values),
            sandbox_level_label(&posture),
            sandbox_posture_label(&posture),
            if posture.effective_approval_mode == "auto" {
                " · Approval prompts skipped"
            } else {
                ""
            },
        ),
        Err(refusal) => refusal.to_string(),
    };
    let status = format!(
        "{}  ·  {provider}/{model} transport {transport} reasoning {reasoning}  ·  {execution_status}  ·  context ~{context_used}/{}  ·  queue {queued}{plan}",
        bounded_sensitive_status_value(lifecycle, &sensitive_values),
        config.llm.context_length,
    );
    Ok((header, status))
}

pub fn format_session_status(
    project_root: &Path,
    runtime_profile_id: &str,
    store: &SessionStore,
    session_id: &str,
    lifecycle: &str,
) -> Result<String, String> {
    let session = store
        .load_result(session_id)
        .map_err(|error| format!("failed to load session {session_id}: {error}"))?;
    let queued = session
        .as_ref()
        .map(|session| session.queued_follow_ups.len())
        .unwrap_or(0);
    let (header, status) = format_interaction_chrome(
        project_root,
        runtime_profile_id,
        session.as_ref(),
        session_id,
        lifecycle,
        queued,
    )?;
    let config = load_nib_config_full(project_root)
        .map_err(|error| bounded_status_value(&error.to_string()))?;
    let escalation = crate::agent::r#loop::format_escalation_status(&config, session.as_ref());
    let posture = session_execution_posture(project_root, &config, session.as_ref());
    Ok(format!(
        "{header}\n{status}\n{}\n{escalation}\n{}\n{}",
        format_effective_execution_posture(&config.approvals, posture),
        format_verification_status(session.as_ref(), store.public_sensitive_values()),
        format_current_plan(session.as_ref(), store.public_sensitive_values()),
    ))
}

/// `/escalate`: records a request the current or next run consumes at its next
/// safe boundary. Escalation stays off unless a model is configured.
pub(crate) fn request_escalation(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    note: Option<&str>,
) -> Result<String, String> {
    let config = load_nib_config_full(project_root)
        .map_err(|error| bounded_status_value(&error.to_string()))?;
    if !config.agent.escalation.enabled() {
        return Ok(
            "Escalation is off: set agent.escalation.model in the nib configuration to enable it."
                .to_string(),
        );
    }
    crate::agent::r#loop::record_user_escalation_request(store, session_id, note)?;
    Ok(format!(
        "Escalation requested ({}). The run asks for advice at its next safe point; a request after earlier advice becomes a one-turn takeover.",
        crate::agent::r#loop::escalation_config_line(&config)
    ))
}

pub(crate) fn format_context_monitor(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    details: bool,
) -> Result<String, String> {
    let config = load_nib_config_full(project_root).map_err(|error| error.to_string())?;
    let session = store
        .load_result(session_id)
        .map_err(|error| format!("failed to load session {session_id}: {error}"))?;
    let snapshot = session
        .as_ref()
        .and_then(crate::context::snapshot::latest_from_session);
    let Some(session) = session.as_ref() else {
        return Ok(crate::context::snapshot::occupancy_indicator(
            0,
            config.llm.context_length,
            crate::context::snapshot::OccupancyStyle::Compact,
        ));
    };
    let mut output = crate::context::snapshot::inspect_text(session, snapshot.as_ref(), details);
    let latest_resources = session
        .events
        .iter()
        .rev()
        .find(|event| event.kind == "agent_resource_usage")
        .map(|event| {
            let number = |key: &str| {
                event
                    .details
                    .get(key)
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0)
            };
            format!(
                "Latest run: generations {} · tools {} · input tokens total ~{} · max ~{} · compressions {} · repeated questions {}",
                number("generation_requests"),
                number("tool_attempts"),
                number("approximate_context_tokens_total"),
                number("approximate_context_tokens_max"),
                number("compression_requests"),
                number("repeated_questions"),
            )
        })
        .unwrap_or_else(|| "Latest run: no resource evidence yet".to_string());
    if details {
        output = format!("{output}\n{latest_resources}");
    }
    Ok(bounded_public_text(
        &output,
        &config.public_session_sensitive_values(),
        MAX_PUBLIC_PRESENTATION_BYTES,
        true,
    ))
}

pub(crate) fn session_background_tasks(
    session_store: &SessionStore,
    session_id: &str,
) -> Result<Vec<crate::daemons::workload::SessionOwnedDurableTask>, String> {
    let store =
        crate::daemons::workload::DurableTaskStore::from_sessions_dir(session_store.sessions_dir())
            .map_err(|error| bounded_status_value(&error))?;
    let mut tasks = store
        .list_for_session(session_id)
        .map_err(|error| bounded_status_value(&error))?;
    tasks.sort_by(|left, right| {
        right
            .created_at
            .cmp(&left.created_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(tasks)
}

pub(crate) fn format_session_background_tasks(
    session_store: &SessionStore,
    session_id: &str,
    stoppable_only: bool,
) -> Result<String, String> {
    let tasks = session_background_tasks(session_store, session_id)?;
    let total = tasks
        .iter()
        .filter(|task| {
            !stoppable_only || !matches!(task.status.as_str(), "completed" | "failed" | "cancelled")
        })
        .count();
    let mut shown = 0usize;
    let mut output = if stoppable_only {
        "Session-owned running background work:".to_string()
    } else {
        "Session-owned background work:".to_string()
    };
    for task in tasks.iter().filter(|task| {
        !stoppable_only || !matches!(task.status.as_str(), "completed" | "failed" | "cancelled")
    }) {
        if shown >= MAX_INTERACTIVE_BACKGROUND_TASKS {
            break;
        }
        output.push_str(&format!(
            "\n  - {} | {} | {} | updated {}",
            bounded_status_value(&task.id),
            bounded_status_value(&task.kind),
            bounded_status_value(&task.status),
            task.updated_at.to_rfc3339(),
        ));
        shown += 1;
    }
    if shown == 0 {
        output.push_str("\n  (none)");
    }
    if total > shown {
        output.push_str(&format!(
            "\n  ... {} additional tasks omitted",
            total - shown
        ));
    }
    if stoppable_only {
        output.push_str("\nUse /stop <task-id> to request cancellation of exactly one task.");
    }
    Ok(output)
}

pub(crate) fn stop_session_background_task(
    session_store: &SessionStore,
    session_id: &str,
    task_id: &str,
) -> Result<String, String> {
    let store =
        crate::daemons::workload::DurableTaskStore::from_sessions_dir(session_store.sessions_dir())
            .map_err(|error| bounded_status_value(&error))?;
    let task = store
        .cancel_for_session(task_id, session_id)
        .map_err(|error| bounded_status_value(&error))?;
    Ok(format!(
        "Background task {} cancellation reconciled with status {}.",
        bounded_status_value(&task.id),
        bounded_status_value(&task.status),
    ))
}

pub fn path_completions(project_root: &Path, input: &str) -> Vec<InteractiveCompletion> {
    const MAX_PATHS: usize = 32;
    let Some(at) = input.rfind('@') else {
        return Vec::new();
    };
    if input[..at].contains(['\n', '\r']) {
        return Vec::new();
    }
    let prefix = &input[at + 1..];
    if prefix.contains([' ', '\n', '\r']) {
        return Vec::new();
    }
    let mut matches = Vec::new();
    collect_project_paths(project_root, project_root, prefix, 0, &mut matches);
    matches.sort();
    matches.truncate(MAX_PATHS);
    matches
        .into_iter()
        .map(|path| InteractiveCompletion {
            insertion: format!("{}@{path}", &input[..at]),
            usage: "@path",
            summary: "Attach a project path",
        })
        .collect()
}

pub(crate) fn collect_project_paths(
    root: &Path,
    current: &Path,
    prefix: &str,
    depth: usize,
    out: &mut Vec<String>,
) {
    if depth > 3 || out.len() >= 64 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .symlink_metadata()
            .is_ok_and(|meta| meta.file_type().is_symlink())
        {
            continue;
        }
        let Ok(relative) = path.strip_prefix(root) else {
            continue;
        };
        let relative = relative.to_string_lossy().replace('\\', "/");
        if relative.starts_with('.')
            || relative.starts_with("target/")
            || relative == "target"
            || relative.starts_with("node_modules/")
        {
            continue;
        }
        if relative.starts_with(prefix) {
            out.push(relative.clone());
        }
        if path.is_dir() {
            collect_project_paths(root, &path, prefix, depth + 1, out);
        }
    }
}

pub(crate) const MAX_PATH_ATTACHMENTS: usize = 8;

/// Resolve `@path` mentions into structured project attachments.
///
/// The returned text keeps the original mentions and does not expand file
/// contents into the prompt. Unsafe or escaped paths fail closed.
pub fn resolve_path_attachments(
    project_root: &Path,
    input: &str,
) -> Result<(String, Vec<PathAttachment>), String> {
    let Ok(root) = project_root.canonicalize() else {
        return Ok((input.to_string(), Vec::new()));
    };
    let mut attachments = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for token in path_mention_tokens(input) {
        if token.contains('\0') || token.starts_with('/') || token.contains("..") {
            return Err(format!(
                "path attachment '{token}' is outside the readable project root"
            ));
        }
        if token
            .split('/')
            .any(|segment| segment.starts_with('.') || segment.is_empty())
        {
            return Err(format!(
                "path attachment '{token}' is outside the readable project root"
            ));
        }
        let candidate = root.join(token);
        let metadata = match candidate.symlink_metadata() {
            Ok(metadata) => metadata,
            Err(_) => {
                return Err(format!(
                    "path attachment '{token}' was not found in the project"
                ))
            }
        };
        if metadata.file_type().is_symlink() || !metadata.is_file() {
            return Err(format!(
                "path attachment '{token}' is not a readable project file"
            ));
        }
        let canonical = candidate.canonicalize().map_err(|_| {
            format!("path attachment '{token}' is outside the readable project root")
        })?;
        if !canonical.starts_with(&root) {
            return Err(format!(
                "path attachment '{token}' is outside the readable project root"
            ));
        }
        if !seen.insert(token.to_string()) {
            continue;
        }
        if attachments.len() >= MAX_PATH_ATTACHMENTS {
            return Err(format!(
                "at most {MAX_PATH_ATTACHMENTS} project path attachments are allowed"
            ));
        }
        attachments.push(PathAttachment {
            path: token.to_string(),
        });
    }
    Ok((input.to_string(), attachments))
}

pub(crate) fn path_mention_tokens(input: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'@' && (index == 0 || bytes[index - 1].is_ascii_whitespace()) {
            let start = index + 1;
            let mut end = start;
            while end < bytes.len()
                && matches!(
                    bytes[end],
                    b'A'..=b'Z'
                        | b'a'..=b'z'
                        | b'0'..=b'9'
                        | b'_'
                        | b'.'
                        | b'/'
                        | b'-'
                )
            {
                end += 1;
            }
            if end > start {
                if let Ok(token) = std::str::from_utf8(&bytes[start..end]) {
                    tokens.push(token);
                }
            }
            index = end;
            continue;
        }
        index += 1;
    }
    tokens
}

pub(crate) fn bounded_workspace_diff(
    project_root: &Path,
    sensitive_values: &[String],
) -> Result<String, String> {
    let output =
        crate::sandbox::worktree::run_git_bounded_sync(project_root, ["diff", "--no-color"])
            .map_err(|error| {
                let diagnostic = bounded_public_text(
                    &error.to_string(),
                    sensitive_values,
                    MAX_ACTIVITY_LABEL_BYTES,
                    false,
                );
                format!("failed to read bounded git diff: {diagnostic}")
            })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let diagnostic = bounded_public_text(
            stderr
                .trim()
                .lines()
                .next()
                .unwrap_or("repository unavailable"),
            sensitive_values,
            MAX_ACTIVITY_LABEL_BYTES,
            false,
        );
        return Err(format!("git diff failed: {diagnostic}"));
    }
    let raw_diff = String::from_utf8_lossy(&output.stdout);
    if raw_diff.len() > MAX_DIFF_REDACTION_INPUT_BYTES && !sensitive_values.is_empty() {
        return Ok("[REDACTED]".to_string());
    }
    let mut redaction_end = raw_diff.len().min(MAX_DIFF_REDACTION_INPUT_BYTES);
    while redaction_end > 0 && !raw_diff.is_char_boundary(redaction_end) {
        redaction_end -= 1;
    }
    let mut diff = bounded_public_text(
        &raw_diff[..redaction_end],
        sensitive_values,
        MAX_DIFF_REDACTION_INPUT_BYTES,
        true,
    );
    if diff.trim().is_empty() {
        return Ok("No workspace diff.".to_string());
    }
    if diff.len() > MAX_DIFF_BYTES {
        let mut end = MAX_DIFF_BYTES;
        while end > 0 && !diff.is_char_boundary(end) {
            end -= 1;
        }
        diff.truncate(end);
        diff.push_str("\n[diff truncated]");
    }
    Ok(diff)
}

/// The diff of the session's workspace: its worktree when it works in one,
/// otherwise the folder (T080 phase 5c).
pub(crate) fn bounded_session_workspace_diff(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    sensitive_values: &[String],
) -> Result<String, String> {
    if super::workspace::stored_session_workspace(project_root, store, session_id).is_worktree() {
        if let Some(diff) = crate::integrations::worktree::with_validated_session_worktree(
            project_root,
            session_id,
            |worktree| bounded_workspace_diff(worktree, sensitive_values),
        )? {
            return Ok(diff);
        }
    }
    bounded_workspace_diff(project_root, sensitive_values)
}

pub(crate) fn format_current_plan(
    session: Option<&Session>,
    sensitive_values: &[String],
) -> String {
    match session.and_then(|session| session.plan.as_ref()) {
        Some(plan) => plan_activity(plan, sensitive_values).render_line(),
        None => "No plan in the active session.".to_string(),
    }
}

pub(crate) fn latest_assistant_output(session: Option<&Session>) -> Result<String, String> {
    session
        .and_then(|session| {
            session.messages.iter().rev().find(|message| {
                message.role.eq_ignore_ascii_case("assistant")
                    && !crate::session::is_turn_boundary(message)
            })
        })
        .map(|message| message.content.clone())
        .filter(|content| !content.trim().is_empty())
        .ok_or_else(|| "no completed assistant output to copy".to_string())
}

pub(crate) fn fork_session(
    store: &SessionStore,
    session_id: &str,
) -> Result<(String, String), String> {
    let source = store
        .load_result(session_id)
        .map_err(|error| format!("failed to load session {session_id}: {error}"))?
        .ok_or_else(|| format!("session {session_id} no longer exists"))?;
    let created = store
        .try_create_session()
        .map_err(|error| format!("failed to fork session: {error}"))?;
    store
        .update_session(&created.id, |session| {
            session.messages = source.messages.clone();
            session.tool_calls = source.tool_calls.clone();
            session.plan = source.plan.clone();
            session.summary = source.summary.clone();
            session.summary_index = source.summary_index;
            session.events = source.events.clone();
            session.active_skills = source.active_skills.clone();
            session.skill_usage = source.skill_usage.clone();
            session.display_name = source.display_name.clone();
            session.forked_from = Some(source.id.clone());
            // A fork keeps its permission mode, except `auto`, which must be
            // chosen again explicitly.
            session.permission_mode = source.permission_mode.clone().filter(|mode| mode != "auto");
            session.sandbox = source
                .sandbox
                .clone()
                .filter(|level| SandboxLevel::parse(level) != Some(SandboxLevel::FullAccess));
            // A fork of a worktree session gets its own worktree.
            session.workspace = source.workspace.clone();
            session.queued_follow_ups.clear();
            Ok(())
        })
        .map_err(|error| format!("failed to copy forked session: {error}"))?;
    Ok((
        created.id.clone(),
        format!("Forked session {} from {session_id}.", created.id),
    ))
}

pub fn session_title_from_conversation(
    conversation: &str,
    sensitive_values: &[String],
) -> Option<String> {
    let line = conversation.lines().find_map(|line| {
        let trimmed = line.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    })?;
    if line.starts_with("Continue with approved plan") {
        return None;
    }
    let collapsed = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = bounded_public_text(&collapsed, sensitive_values, MAX_DISPLAY_NAME_BYTES, false);
    let title = title.trim();
    if title.is_empty() {
        None
    } else {
        Some(title.to_string())
    }
}

pub fn maybe_assign_session_display_name(
    store: &SessionStore,
    session_id: &str,
    conversation: &str,
) -> Result<Option<String>, String> {
    let Some(name) = session_title_from_conversation(conversation, store.public_sensitive_values())
    else {
        return Ok(None);
    };
    let mut assigned = None;
    store
        .update_session(session_id, |session| {
            if session
                .display_name
                .as_ref()
                .is_some_and(|existing| !existing.trim().is_empty())
            {
                return Ok(());
            }
            session.display_name = Some(name.clone());
            assigned = Some(name.clone());
            Ok(())
        })
        .map_err(|error| format!("failed to name session: {error}"))?;
    Ok(assigned)
}

pub(crate) fn rename_session(
    store: &SessionStore,
    session_id: &str,
    name: &str,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("usage: /rename <name>".to_string());
    }
    if name.len() > MAX_DISPLAY_NAME_BYTES {
        return Err(format!(
            "session name must be at most {MAX_DISPLAY_NAME_BYTES} bytes"
        ));
    }
    let name = bounded_public_text(
        name,
        store.public_sensitive_values(),
        MAX_DISPLAY_NAME_BYTES,
        false,
    );
    store
        .update_session(session_id, |session| {
            session.display_name = Some(name.clone());
            Ok(())
        })
        .map_err(|error| format!("failed to rename session: {error}"))?;
    Ok(format!("Renamed session {session_id} to '{name}'."))
}

fn project_permission_mode(command: &str) -> Option<&str> {
    match command {
        "manual" => Some("ask"),
        "smart" => Some("accept-edits"),
        "off" => Some("auto"),
        "ask" | "accept-edits" | "auto" | "plan" | "policy" => Some(command),
        _ => None,
    }
}

fn valid_permissions_selection(command: &str, has_rule: bool) -> bool {
    match command {
        "allow" | "deny" | "remove" => has_rule,
        "ask" => true,
        "trust" | "untrust" => !has_rule,
        _ => !has_rule && project_permission_mode(command).is_some(),
    }
}

/// The permission mode the session's next run uses: the session override set
/// with Shift+Tab or `/mode`, else the configured `approvals.mode` (T080).
pub(crate) fn effective_session_permission_mode(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
) -> (crate::tools::models::ApprovalMode, bool) {
    let session_mode = store
        .load_result(session_id)
        .ok()
        .flatten()
        .and_then(|session| session.permission_mode)
        .as_deref()
        .and_then(crate::tools::executor::permission_mode_from_name);
    if let Some(mode) = session_mode {
        return (mode, true);
    }
    let configured = load_nib_config_full(project_root)
        .map(|config| crate::tools::executor::approval_mode_from_config(&config.approvals))
        .unwrap_or_default();
    (configured, false)
}

/// Shows or sets the session permission mode. `default` clears the override.
pub(crate) fn set_session_permission_mode(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    selection: Option<&str>,
) -> Result<String, String> {
    if let Some(selection) = selection {
        let selection = selection.trim().to_ascii_lowercase();
        let stored = if selection == "default" {
            None
        } else {
            let mode = crate::tools::executor::permission_mode_from_name(&selection)
                .ok_or_else(|| format!("usage: {}", find_command_spec("mode").unwrap().usage))?;
            Some(crate::tools::executor::permission_mode_label(mode).to_string())
        };
        store
            .update_session(session_id, |session| {
                session.permission_mode = stored.clone();
                Ok(())
            })
            .map_err(|error| format!("failed to set permission mode: {error}"))?;
    }
    let (mode, from_session) = effective_session_permission_mode(project_root, store, session_id);
    let source = if from_session {
        "this session"
    } else {
        "configured default"
    };
    let detail = match mode {
        crate::tools::models::ApprovalMode::Manual => {
            "asks before file edits and commands that no rule allows"
        }
        crate::tools::models::ApprovalMode::Smart => {
            "applies file edits automatically; commands still ask"
        }
        crate::tools::models::ApprovalMode::Plan => {
            "read-only exploration; changes are refused until you switch modes"
        }
        crate::tools::models::ApprovalMode::Off => {
            "runs everything the sandbox and rules allow without asking"
        }
        crate::tools::models::ApprovalMode::Policy => {
            "project rules decide; unmatched actions ask here and are denied in headless runs"
        }
    };
    Ok(format!(
        "Permission mode: {} ({source}) - {detail}. Applies from the next request.",
        crate::tools::executor::permission_mode_label(mode)
    ))
}

/// Advances the session permission mode in Shift+Tab order and returns it.
pub(crate) fn cycle_session_permission_mode(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
) -> Result<crate::tools::models::ApprovalMode, String> {
    let (current, _) = effective_session_permission_mode(project_root, store, session_id);
    let next = crate::tools::executor::next_cycled_permission_mode(current);
    store
        .update_session(session_id, |session| {
            session.permission_mode =
                Some(crate::tools::executor::permission_mode_label(next).to_string());
            Ok(())
        })
        .map_err(|error| format!("failed to set permission mode: {error}"))?;
    Ok(next)
}

/// What refuses `full-access` in the launch folder or in the folder runs work
/// in. A profile that cannot be resolved counts as a pin.
fn sandbox_boundary_pin(
    project_root: &Path,
    config: &crate::config::NibConfig,
) -> Option<&'static str> {
    let Ok(execution_root) =
        crate::profile::ProfileRegistry::execution_root(project_root, &config.profiles)
    else {
        return Some("the profile configuration is invalid");
    };
    folder_sandbox_pin(project_root, config).or_else(|| folder_sandbox_pin(&execution_root, config))
}

fn folder_sandbox_pin(root: &Path, config: &crate::config::NibConfig) -> Option<&'static str> {
    let mut execution = config.execution.clone();
    execution.sandbox = SandboxLevel::FullAccess.as_str().to_string();
    execution.sandbox_explicit = true;
    let candidate = ToolExecutor::effective_execution_posture(root, execution, &config.approvals);
    (candidate.sandbox != SandboxLevel::FullAccess).then(|| {
        candidate
            .sandbox_note
            .unwrap_or(match candidate.instruction_posture {
                InstructionExecutionPosture::Tightened => {
                    "project instructions tighten the sandbox"
                }
                InstructionExecutionPosture::InvalidFailClosed => {
                    "an invalid project directive keeps the sandbox in force"
                }
                InstructionExecutionPosture::Configured => {
                    "the effective boundary keeps the sandbox in force"
                }
            })
    })
}

fn session_sandbox_command(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    selection: Option<&str>,
) -> Result<String, String> {
    use crate::tools::permission_rules::project_trusted;

    // An unresolvable profile is reported as a pin instead.
    let profile_root_trusted = |config: &crate::config::NibConfig| {
        crate::profile::ProfileRegistry::execution_root(project_root, &config.profiles)
            .map_or(true, |root| project_trusted(&root))
    };
    let level = match selection.map(str::to_ascii_lowercase).as_deref() {
        None | Some("default") => None,
        Some(value) => Some(
            SandboxLevel::parse(value)
                .filter(|level| level.as_str() == value)
                .ok_or_else(|| format!("usage: {}", find_command_spec("sandbox").unwrap().usage))?,
        ),
    };
    if selection.is_some() {
        let _idle = store
            .try_acquire_run_lease(session_id)
            .map_err(|error| error.to_string())?;
        if level == Some(SandboxLevel::FullAccess) {
            let config = load_nib_config_full(project_root)
                .map_err(|error| bounded_status_value(&error.to_string()))?;
            if !project_trusted(project_root) {
                return Err(
                    "Sandbox full-access requires a trusted project (/permissions trust)."
                        .to_string(),
                );
            }
            if !profile_root_trusted(&config) {
                return Err(
                    "Sandbox full-access requires a trusted project, and the profile root is not trusted (run /permissions trust from nib started in that folder)."
                        .to_string(),
                );
            }
            if let Some(reason) = sandbox_boundary_pin(project_root, &config) {
                return Err(format!("Sandbox full-access refused: {reason}."));
            }
        }
        store
            .update_session(session_id, |session| {
                session.sandbox = level.map(|level| level.as_str().to_string());
                Ok(())
            })
            .map_err(|error| format!("failed to set session sandbox: {error}"))?;
    }
    let session = store
        .load_result(session_id)
        .map_err(|error| error.to_string())?;
    let config = load_nib_config_full(project_root)
        .map_err(|error| bounded_status_value(&error.to_string()))?;
    let source = if session
        .as_ref()
        .is_some_and(|session| session.sandbox.is_some())
    {
        "this session"
    } else {
        "configured default"
    };
    let level = match session_execution_posture(project_root, &config, session.as_ref()) {
        Ok(posture) => format!("Sandbox: {} ({source})", sandbox_level_label(&posture)),
        Err(refusal) => format!("{refusal} Source: {source}."),
    };
    let trust = if project_trusted(project_root) && profile_root_trusted(&config) {
        "trusted"
    } else {
        "untrusted"
    };
    let pin = sandbox_boundary_pin(project_root, &config).unwrap_or("none");
    Ok(format!(
        "{level}\nProject trust: {trust}\nSandbox boundary pin: {pin}"
    ))
}

pub(crate) fn format_permissions(
    project_root: &Path,
    session: Option<&Session>,
) -> Result<String, String> {
    let config = load_nib_config_full(project_root)
        .map_err(|error| bounded_status_value(&error.to_string()))?;
    let posture = session_execution_posture(project_root, &config, session);
    Ok(format!(
        "{}\n{}",
        format_effective_execution_posture(&config.approvals, posture),
        format_permission_rules(project_root)
    ))
}

/// The rule layers that apply to this project (T080 phase 3).
pub(crate) fn format_permission_rules(project_root: &Path) -> String {
    use crate::tools::permission_rules::{RuleEffect, RuleLayer, RuleSet};
    let set = RuleSet::load(project_root);
    let mut lines = vec![format!(
        "Project trust: {}",
        if set.trusted {
            "trusted (allow lines in AGENTS.md and CLAUDE.md apply)"
        } else {
            "not trusted (allow lines in AGENTS.md and CLAUDE.md are ignored; /permissions trust)"
        }
    )];
    if set.rules.is_empty() {
        lines.push("Rules: none (add with /permissions allow|ask|deny <rule>)".to_string());
    } else {
        lines.push("Rules (deny beats ask beats allow):".to_string());
        for rule in &set.rules {
            let effect = match rule.effect {
                RuleEffect::Allow => "allow",
                RuleEffect::Ask => "ask",
                RuleEffect::Deny => "deny",
            };
            let layer = match rule.layer {
                RuleLayer::User => "user",
                RuleLayer::ProjectLocal => "project",
            };
            lines.push(format!(
                "  {effect:<5} {:<7} {}",
                layer,
                bounded_status_value(&rule.text)
            ));
        }
    }
    if !set.trusted {
        let ignored = crate::tools::executor::load_instruction_policy_rules(project_root)
            .iter()
            .filter(|rule| rule.effect == crate::tools::models::PolicyEffect::Allow)
            .count();
        if ignored > 0 {
            lines.push(format!(
                "  {ignored} allow line(s) in AGENTS.md or CLAUDE.md are ignored until /permissions trust"
            ));
        }
    }
    if set.unreadable {
        lines.push(
            "  warning: a rules file cannot be read, so every action asks until it is fixed"
                .to_string(),
        );
    }
    for problem in &set.problems {
        lines.push(format!("  warning: {}", bounded_status_value(problem)));
    }
    lines.join("\n")
}

/// `/permissions <mode>`, `trust`, `untrust`, `allow|ask|deny <rule>` and
/// `remove <rule>`. Rule and trust changes apply from the next request.
pub(crate) fn edit_permissions(
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
    selection: Option<&str>,
) -> Result<String, String> {
    use crate::tools::permission_rules::{
        add_project_rule, remove_project_rule, set_project_trust, RuleEffect,
    };
    let session = store
        .load_result(session_id)
        .map_err(|error| error.to_string())?;
    let Some(selection) = selection else {
        return format_permissions(project_root, session.as_ref());
    };
    let selection = selection.trim();
    let (command, rule) = selection
        .split_once(char::is_whitespace)
        .map_or((selection, ""), |(command, rule)| (command, rule.trim()));
    let command = command.to_ascii_lowercase();
    if !valid_permissions_selection(&command, !rule.is_empty()) {
        return Err(format!(
            "usage: {}",
            find_command_spec("permissions").unwrap().usage
        ));
    }
    if let Some(mode) = project_permission_mode(&command).filter(|_| rule.is_empty()) {
        // The default lives in the user's project settings (T082).
        crate::config::update_project_settings(project_root, |settings| {
            settings.approvals.mode = Some(mode.to_string());
            Ok(())
        })
        .map_err(|error| format!("failed saving permissions: {error}"))?;
        return Ok(format!(
            "Configured approval preset set to '{mode}'. Stronger controls remain in force.\n{}",
            format_permissions(project_root, session.as_ref())?
        ));
    }
    let outcome = match command.as_str() {
        "trust" | "untrust" => {
            let trusted = command == "trust";
            let changed = set_project_trust(project_root, trusted)?;
            match (trusted, changed) {
                (true, true) => "This project is now trusted.",
                (true, false) => "This project was already trusted.",
                (false, true) => "This project is no longer trusted.",
                (false, false) => "This project was not trusted.",
            }
            .to_string()
        }
        "allow" | "ask" | "deny" => {
            let effect = RuleEffect::parse(&command).ok_or("unknown rule effect")?;
            if add_project_rule(project_root, effect, rule)? {
                format!(
                    "Added project {command} rule {}.",
                    bounded_status_value(rule)
                )
            } else {
                format!(
                    "Project {command} rule {} already exists.",
                    bounded_status_value(rule)
                )
            }
        }
        "remove" => {
            if remove_project_rule(project_root, rule)? {
                format!("Removed project rule {}.", bounded_status_value(rule))
            } else {
                return Err(format!(
                    "no project rule {} (user rules live in ~/.nib/config.toml)",
                    bounded_status_value(rule)
                ));
            }
        }
        _ => unreachable!("permission selection validated above"),
    };
    Ok(format!(
        "{outcome} Changes apply from the next request.\n{}",
        format_permission_rules(project_root)
    ))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionResolution {
    Created(String),
    Resumed(String),
    RequestedMissing { requested: String, created: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamDisplay {
    Content(String),
    Status(String),
}

#[cfg(test)]
pub(crate) fn display_stream_event(event: StreamEvent) -> Option<StreamDisplay> {
    display_stream_event_with_sensitive_values(event, &[])
}

pub fn display_stream_event_with_sensitive_values(
    event: StreamEvent,
    sensitive_values: &[String],
) -> Option<StreamDisplay> {
    let display = display_stream_event_unchecked(event)?;
    Some(match display {
        StreamDisplay::Content(content) => StreamDisplay::Content(bounded_public_text(
            &content,
            sensitive_values,
            MAX_PUBLIC_PRESENTATION_BYTES,
            true,
        )),
        StreamDisplay::Status(status) => StreamDisplay::Status(bounded_public_text(
            &status,
            sensitive_values,
            MAX_PUBLIC_PRESENTATION_BYTES,
            true,
        )),
    })
}

pub(crate) fn display_stream_event_unchecked(event: StreamEvent) -> Option<StreamDisplay> {
    let display = match event {
        StreamEvent::Content(content) => StreamDisplay::Content(content),
        StreamEvent::ToolCallChunk {
            name: Some(name), ..
        } if !name.is_empty() => StreamDisplay::Status(format!("[tool call] {name}")),
        StreamEvent::ToolCallChunk { .. } => return None,
        StreamEvent::StateTransition { state } => {
            StreamDisplay::Status(format!("[state] {state}"))
        }
        StreamEvent::PlanGenerated { step_count, .. } => {
            let noun = if step_count == 1 { "step" } else { "steps" };
            StreamDisplay::Status(format!("[plan] generated {step_count} {noun}"))
        }
        StreamEvent::PlanProgress(progress) => display_plan_progress(&progress)?,
        StreamEvent::ApprovalRequired { tool_name } => {
            let tool_name = bounded_status_value(&crate::tools::executor::redact_text(&tool_name));
            StreamDisplay::Status(format!("[approval required] {tool_name}"))
        }
        StreamEvent::QuestionRequired { question, options } => {
            let options = if options.is_empty() {
                String::new()
            } else {
                format!(" (options: {})", options.join(" | "))
            };
            StreamDisplay::Status(format!("[question] {question}{options}"))
        }
        StreamEvent::ToolStarted { tool_name, .. } => {
            let tool_name = bounded_status_value(&crate::tools::executor::redact_text(&tool_name));
            StreamDisplay::Status(format!("[tool started] {tool_name}"))
        }
        StreamEvent::TerminalOutput {
            tool_name,
            stream,
            chunk,
            background_task_id,
            ..
        } => {
            let task = background_task_id
                .as_deref()
                .map(|id| format!(" task={id}"))
                .unwrap_or_default();
            StreamDisplay::Status(format!(
                "[terminal {stream}] {tool_name}{task}: {}",
                chunk.trim_end_matches(['\r', '\n'])
            ))
        }
        StreamEvent::ToolCompleted {
            tool_name,
            success,
            output,
            error,
            ..
        } => {
            let status = if success { "ok" } else { "failed" };
            let detail = match (output.as_ref(), error.as_deref()) {
                (Some(output), Some(error)) => {
                    format!("{}; error: {error}", inline_json(output))
                }
                (Some(output), None) => inline_json(output),
                (None, Some(error)) => error.to_string(),
                (None, None) => "no result".to_string(),
            };
            StreamDisplay::Status(format!(
                "[tool completed] {tool_name}: {status} - {detail}"
            ))
        }
        StreamEvent::Compression {
            before_tokens,
            after_tokens,
            summarized_through,
        } => StreamDisplay::Status(format!(
            "[compression] {before_tokens} -> {after_tokens} tokens; summarized through message {summarized_through}"
        )),
        StreamEvent::Escalation {
            kind,
            trigger,
            model,
            status,
            reason,
        } => StreamDisplay::Status(format!(
            "[escalation] {}",
            crate::agent::r#loop::escalation_status_text(
                &kind,
                &trigger,
                &model,
                &status,
                reason.as_deref(),
            )
        )),
        StreamEvent::Reconciled { outcome } => display_reconciliation_status(&outcome),
        StreamEvent::Failure {
            failure,
            session_id,
        } => StreamDisplay::Status(failure.user_report(session_id.as_deref())),
        StreamEvent::End(reason) => StreamDisplay::Status(stream_end_status_line(&reason)),
    };
    Some(display)
}

pub(crate) fn display_plan_progress(progress: &crate::llm::PlanProgress) -> Option<StreamDisplay> {
    if progress.steps.len() < 2 {
        return None;
    }
    let completed = progress
        .steps
        .iter()
        .filter(|step| step.status == "Completed")
        .count();
    let total = progress.steps.len();
    let state = if progress.complete {
        "complete".to_string()
    } else if let Some(step) = progress.steps.get(progress.current_step_index) {
        let label = bounded_status_value(&step.description);
        if step.status == "Blocked" {
            format!("blocked: {label}")
        } else if step.status == "Cancelled" {
            format!("stopped: {label}")
        } else if step.status == "InProgress" {
            format!("working on: {label}")
        } else {
            "ready".to_string()
        }
    } else {
        "ready".to_string()
    };
    Some(StreamDisplay::Status(format!(
        "[plan] {completed}/{total} done · {state}"
    )))
}

pub(crate) fn display_reconciliation_status(outcome: &str) -> StreamDisplay {
    if outcome == "verification_recovery" {
        return StreamDisplay::Status(
            "[verification] completion rejected; continuing the current step".to_string(),
        );
    }
    if outcome == "instruction_context_missing" {
        return StreamDisplay::Status(
            "[failed] Project instructions could not be loaded. Restore readable project instructions within the size limit, or increase llm.context_length, then retry the same plan.".to_string(),
        );
    }
    if outcome == "tool_scope_outside_worktree" {
        return StreamDisplay::Status(
            "[failed] A proposed tool path is outside this project. Choose a project path and retry."
                .to_string(),
        );
    }
    let reduction = reduce_interaction(
        &InteractionState::default(),
        InteractionInput::ReconciledOutcome {
            outcome,
            failure: false,
        },
    );
    let (outcome, terminal) = match reduction {
        InteractionReduction::Reconciled { outcome, terminal } => (outcome, terminal),
        _ => unreachable!("reconciliation input always has a terminal reduction"),
    };
    let message = terminal_outcome_message(&outcome);
    let label = if terminal == InteractionTerminalOutcome::Failed {
        "failed"
    } else {
        "reconciled"
    };
    StreamDisplay::Status(format!("[{label}] {}. {}", message.title, message.detail))
}

pub(crate) fn inline_json(value: &serde_json::Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| value.to_string())
}

impl SessionResolution {
    pub fn session_id(&self) -> &str {
        match self {
            Self::Created(id) | Self::Resumed(id) => id,
            Self::RequestedMissing { created, .. } => created,
        }
    }

    pub fn tui_origin(&self) -> &'static str {
        match self {
            Self::Created(_) | Self::RequestedMissing { .. } => "new",
            Self::Resumed(_) => "resumed",
        }
    }

    pub fn tui_notice(&self) -> Option<String> {
        match self {
            Self::RequestedMissing { requested, created } => Some(format!(
                "Requested session {} was not found; started {}.",
                abbreviated_session_id(requested),
                abbreviated_session_id(created),
            )),
            Self::Created(_) | Self::Resumed(_) => None,
        }
    }
}

pub fn resolve_session(
    store: &SessionStore,
    requested: Option<&str>,
) -> Result<SessionResolution, String> {
    if let Some(requested) = requested {
        if store
            .load_result(requested)
            .map_err(|error| format!("failed to load requested session {requested}: {error}"))?
            .is_some()
        {
            return Ok(SessionResolution::Resumed(requested.to_string()));
        }
        let created = store
            .try_create_session()
            .map_err(|error| format!("failed to create session: {error}"))?
            .id;
        return Ok(SessionResolution::RequestedMissing {
            requested: requested.to_string(),
            created,
        });
    }

    Ok(SessionResolution::Created(
        store
            .try_create_session()
            .map_err(|error| format!("failed to create session: {error}"))?
            .id,
    ))
}

pub fn parse_interactive_command(input: &str) -> Result<Option<InteractiveCommand>, String> {
    let Some(command_line) = input.trim().strip_prefix('/') else {
        return Ok(None);
    };
    let mut parts = command_line.split_whitespace();
    let command = parts.next().unwrap_or_default().to_ascii_lowercase();
    let arguments: Vec<String> = parts.map(ToString::to_string).collect();

    if command.is_empty() {
        return Err("empty slash command; use /help".to_string());
    }
    let Some(spec) = find_command_spec(&command) else {
        return Err(format!("unknown command: /{command}; use /help"));
    };
    if let InteractiveAvailability::Unavailable(reason) = spec.availability {
        return Err(format!("command /{} is unavailable: {reason}", spec.name));
    }
    validate_interactive_arguments(spec, &arguments)?;
    let command = spec.name;

    let parsed = match command {
        "keymap" => InteractiveCommand::Keymap { arguments },
        "quit" => InteractiveCommand::Quit,
        "help" => InteractiveCommand::Help,
        "status" => InteractiveCommand::Status,
        "context" if arguments.is_empty() => InteractiveCommand::Context { details: false },
        "context" if arguments.len() == 1 && arguments[0].eq_ignore_ascii_case("details") => {
            InteractiveCommand::Context { details: true }
        }
        "providers" => InteractiveCommand::Providers,
        "mode" => InteractiveCommand::Mode {
            selection: arguments.first().cloned(),
        },
        "permissions" => InteractiveCommand::Permissions {
            selection: (!arguments.is_empty()).then(|| arguments.join(" ")),
        },
        "sandbox" => InteractiveCommand::Sandbox {
            selection: arguments.first().cloned(),
        },
        "review" if arguments.is_empty() => InteractiveCommand::Review,
        "diff" if arguments.is_empty() => InteractiveCommand::Diff,
        "worktree" if arguments.is_empty() => InteractiveCommand::Worktree,
        "land" => InteractiveCommand::Land {
            action: parse_land_action(&arguments)?,
        },
        "rewind" => InteractiveCommand::Rewind {
            checkpoint: match arguments.first() {
                None => None,
                Some(argument) => Some(
                    argument
                        .trim_start_matches('#')
                        .parse()
                        .map_err(|_| format!("usage: {}", spec.usage))?,
                ),
            },
        },
        "compact" if arguments.is_empty() => InteractiveCommand::Compact,
        "escalate" => InteractiveCommand::Escalate {
            note: if arguments.is_empty() {
                None
            } else {
                Some(arguments.join(" "))
            },
        },
        "session" if arguments.is_empty() => InteractiveCommand::Session,
        "resume" if arguments.is_empty() => InteractiveCommand::Resume,
        "new" if arguments.is_empty() => InteractiveCommand::New,
        "clear" if arguments.is_empty() => InteractiveCommand::Clear,
        "fork" if arguments.is_empty() => InteractiveCommand::Fork,
        "rename" => InteractiveCommand::Rename {
            name: arguments.join(" "),
        },
        "copy" if arguments.is_empty() => InteractiveCommand::Copy,
        "history" => InteractiveCommand::History {
            query: if arguments.is_empty() {
                None
            } else {
                Some(arguments.join(" "))
            },
        },
        "ps" if arguments.is_empty() => InteractiveCommand::Ps,
        "stop" if arguments.len() <= 1 => InteractiveCommand::Stop {
            task_id: arguments.first().cloned(),
        },
        "model" => InteractiveCommand::Model {
            selection: if arguments.is_empty() {
                None
            } else {
                Some(arguments.join(" "))
            },
        },
        "skills" => InteractiveCommand::Skills(parse_skill_command(&arguments)?),
        "mcp" => InteractiveCommand::Mcp(parse_mcp_command(&arguments)?),
        "continue" if arguments.len() == 1 => InteractiveCommand::Continue {
            plan_id: arguments[0].clone(),
        },
        _ => return Err(format!("usage: {}", spec.usage)),
    };
    Ok(Some(parsed))
}

pub(crate) fn validate_interactive_arguments(
    spec: &InteractiveCommandSpec,
    arguments: &[String],
) -> Result<(), String> {
    let valid = match spec.arguments {
        InteractiveArgumentSchema::None => arguments.is_empty(),
        InteractiveArgumentSchema::OptionalText => true,
        InteractiveArgumentSchema::RequiredText => !arguments.is_empty(),
        InteractiveArgumentSchema::OptionalSingle => arguments.len() <= 1,
        InteractiveArgumentSchema::Permissions => {
            arguments.len() <= 1
                && arguments.first().is_none_or(|argument| {
                    spec.completion
                        .candidates
                        .iter()
                        .any(|candidate| candidate.eq_ignore_ascii_case(argument))
                })
        }
        InteractiveArgumentSchema::PermissionRules => arguments.first().is_none_or(|first| {
            valid_permissions_selection(&first.to_ascii_lowercase(), arguments.len() > 1)
        }),
        InteractiveArgumentSchema::Skills | InteractiveArgumentSchema::Mcp => true,
    };
    if valid {
        Ok(())
    } else {
        Err(format!("usage: {}", spec.usage))
    }
}

pub(crate) fn parse_skill_command(arguments: &[String]) -> Result<SkillCommand, String> {
    if arguments.is_empty() || (arguments.len() == 1 && arguments[0] == "list") {
        return Ok(SkillCommand::List);
    }
    match arguments {
        [command] if command == "clear" => Ok(SkillCommand::Manage { action: command.clone(), name: String::new() }),
        [command, name] if matches!(command.as_str(), "use" | "enable" | "disable") => Ok(SkillCommand::Manage { action: command.clone(), name: name.clone() }),
        [command, source] if command == "install" => Ok(SkillCommand::Install {
            source: source.clone(),
        }),
        [command, name] if command == "remove" => Ok(SkillCommand::Remove { name: name.clone() }),
        _ => Err(
            "usage: /skills list | /skills use <name> | /skills clear | /skills enable <name> | /skills disable <name> | /skills install <url_or_path> | /skills remove <name>"
                .to_string(),
        ),
    }
}

pub(crate) fn parse_mcp_command(arguments: &[String]) -> Result<McpCommand, String> {
    if arguments.is_empty() || (arguments.len() == 1 && arguments[0] == "list") {
        return Ok(McpCommand::List);
    }
    match arguments {
        [command, name, executable, args @ ..] if command == "add" => Ok(McpCommand::Add {
            name: name.clone(),
            command: executable.clone(),
            args: args.to_vec(),
        }),
        [command, name] if command == "remove" => Ok(McpCommand::Remove { name: name.clone() }),
        _ => Err(
            "usage: /mcp list | /mcp add <name> <command> [args...] | /mcp remove <name>"
                .to_string(),
        ),
    }
}

pub fn execute_interactive_command(
    command: InteractiveCommand,
    project_root: &Path,
    store: &SessionStore,
    session_id: &str,
) -> Result<InteractiveEffect, String> {
    execute_interactive_command_in_state(
        command,
        project_root,
        "default",
        store,
        session_id,
        "idle",
    )
}

#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
pub fn execute_interactive_command_in_state(
    command: InteractiveCommand,
    project_root: &Path,
    runtime_profile_id: &str,
    store: &SessionStore,
    session_id: &str,
    lifecycle: &str,
) -> Result<InteractiveEffect, String> {
    match command {
        InteractiveCommand::Quit => Ok(InteractiveEffect::Quit),
        InteractiveCommand::Help => Ok(InteractiveEffect::Output(interactive_help())),
        InteractiveCommand::Status => Ok(InteractiveEffect::Output(format_session_status(
            project_root,
            runtime_profile_id,
            store,
            session_id,
            lifecycle,
        )?)),
        InteractiveCommand::Context { details } => Ok(InteractiveEffect::Output(
            format_context_monitor(project_root, store, session_id, details)?,
        )),
        InteractiveCommand::Permissions { selection } => {
            edit_permissions(project_root, store, session_id, selection.as_deref())
                .map(InteractiveEffect::Output)
        }
        InteractiveCommand::Mode { selection } => {
            set_session_permission_mode(project_root, store, session_id, selection.as_deref())
                .map(InteractiveEffect::Output)
        }
        InteractiveCommand::Sandbox { selection } => {
            session_sandbox_command(project_root, store, session_id, selection.as_deref())
                .map(InteractiveEffect::Output)
        }
        InteractiveCommand::Review | InteractiveCommand::Diff => {
            Ok(InteractiveEffect::Output(bounded_session_workspace_diff(
                project_root,
                store,
                session_id,
                store.public_sensitive_values(),
            )?))
        }
        InteractiveCommand::Rewind { checkpoint: None } => Ok(InteractiveEffect::Output(
            format_checkpoints(store, session_id)?,
        )),
        InteractiveCommand::Rewind {
            checkpoint: Some(number),
        } => Ok(InteractiveEffect::Output(rewind_files(
            project_root,
            store,
            session_id,
            number,
        )?)),
        InteractiveCommand::Worktree => Ok(InteractiveEffect::Output(
            super::workspace::request_worktree(
                project_root,
                store,
                session_id,
                crate::tools::workspace::COMMAND_REASON,
            )?,
        )),
        InteractiveCommand::Land { action } => Ok(InteractiveEffect::Output(land(
            project_root,
            store,
            session_id,
            &action,
        )?)),
        InteractiveCommand::Compact => Ok(InteractiveEffect::Compact),
        InteractiveCommand::Escalate { note } => Ok(InteractiveEffect::Output(request_escalation(
            project_root,
            store,
            session_id,
            note.as_deref(),
        )?)),
        InteractiveCommand::Ps => Ok(InteractiveEffect::Output(format_session_background_tasks(
            store, session_id, false,
        )?)),
        InteractiveCommand::Stop { task_id: None } => Ok(InteractiveEffect::Output(
            format_session_background_tasks(store, session_id, true)?,
        )),
        InteractiveCommand::Stop {
            task_id: Some(task_id),
        } => Ok(InteractiveEffect::Output(stop_session_background_task(
            store, session_id, &task_id,
        )?)),
        InteractiveCommand::Resume | InteractiveCommand::Session => Ok(
            InteractiveEffect::SelectSession(interactive_session_selection(store, session_id)?),
        ),
        InteractiveCommand::New | InteractiveCommand::Clear => {
            let new_session = store
                .try_create_session()
                .map_err(|error| format!("failed to create session: {error}"))?;
            Ok(InteractiveEffect::SessionChanged {
                output: format!("Started fresh session {}.", new_session.id),
                session_id: new_session.id,
            })
        }
        InteractiveCommand::Fork => {
            let (session_id, output) = fork_session(store, session_id)?;
            Ok(InteractiveEffect::SessionChanged { session_id, output })
        }
        InteractiveCommand::Rename { name } => Ok(InteractiveEffect::Output(rename_session(
            store, session_id, &name,
        )?)),
        InteractiveCommand::Copy => {
            let session = store
                .load_result(session_id)
                .map_err(|error| format!("failed to load session {session_id}: {error}"))?;
            Ok(InteractiveEffect::Output(latest_assistant_output(
                session.as_ref(),
            )?))
        }
        InteractiveCommand::Keymap { arguments } => Ok(InteractiveEffect::Output(
            crate::config::keymap::keymap_command(project_root, &arguments)?,
        )),
        InteractiveCommand::History { .. } => {
            Err("draft history search requires an interactive composer".to_string())
        }
        InteractiveCommand::Providers => {
            let config = load_nib_config_full(project_root).map_err(|error| error.to_string())?;
            let sensitive_values = config.public_session_sensitive_values();
            let active = config.llm.get_active_provider();
            let mut output = String::from("Configured providers:");
            if config.llm.providers.is_empty() {
                output.push_str("\n  (none - using mock)");
            }
            for (name, entry) in &config.llm.providers {
                let marker = if name == &active { " (active)" } else { "" };
                let name =
                    bounded_public_text(name, &sensitive_values, MAX_STATUS_VALUE_BYTES, false);
                let model = bounded_public_text(
                    &entry.model,
                    &sensitive_values,
                    MAX_STATUS_VALUE_BYTES,
                    false,
                );
                output.push_str(&format!("\n  - {name}: {model}{marker}"));
            }
            Ok(InteractiveEffect::Output(output))
        }
        InteractiveCommand::Model { selection: None } => {
            let config = load_nib_config_full(project_root).map_err(|error| error.to_string())?;
            Ok(InteractiveEffect::SelectModel(
                super::model_selection::selection(&config),
            ))
        }
        InteractiveCommand::Model {
            selection: Some(model),
        } => Ok(InteractiveEffect::Output(set_active_model(
            project_root,
            &model,
        )?)),
        InteractiveCommand::Skills(SkillCommand::Manage { action, name }) => Ok(
            InteractiveEffect::Output(skill_cmd::manage_skill(project_root, &action, &name)?),
        ),
        InteractiveCommand::Skills(SkillCommand::List) => Ok(InteractiveEffect::Output(
            skill_cmd::format_installed_skills(project_root)?,
        )),
        InteractiveCommand::Skills(SkillCommand::Install { source }) => {
            let path = skill_cmd::install_skill(&source)?;
            Ok(InteractiveEffect::Output(format!(
                "Installed skill at {}",
                path.display()
            )))
        }
        InteractiveCommand::Skills(SkillCommand::Remove { name }) => {
            skill_cmd::remove_skill(&name)?;
            Ok(InteractiveEffect::Output(format!(
                "Removed skill '{name}'."
            )))
        }
        InteractiveCommand::Mcp(McpCommand::List) => Ok(InteractiveEffect::Output(
            mcp_cmd::format_mcp_servers(project_root)?,
        )),
        InteractiveCommand::Mcp(McpCommand::Add {
            name,
            command,
            args,
        }) => {
            mcp_cmd::add_mcp_server_quiet(project_root, &name, &command, &args)?;
            Ok(InteractiveEffect::Output(format!(
                "Successfully added MCP server '{name}'."
            )))
        }
        InteractiveCommand::Mcp(McpCommand::Remove { name }) => {
            mcp_cmd::remove_mcp_server_quiet(project_root, &name)?;
            Ok(InteractiveEffect::Output(format!(
                "Successfully removed MCP server '{name}'."
            )))
        }
        InteractiveCommand::Continue { plan_id } => {
            load_continue_plan_effect(store, session_id, &plan_id)
        }
    }
}

/// Explains that `plan_id` was cleared after an interrupted run (T081), if
/// the session recorded that.
fn cleared_plan_message(session: &crate::session::Session, plan_id: &str) -> Option<String> {
    session.events.iter().rev().find_map(|event| {
        let cleared = event.kind == "plan_invalidated"
            && event.details.get("reason").and_then(serde_json::Value::as_str) == Some("interrupted")
            && event.details.get("previous_plan_id").and_then(serde_json::Value::as_str) == Some(plan_id);
        cleared.then(|| {
            let outcome = event
                .details
                .get("outcome")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("interrupted");
            format!(
                "plan {plan_id} was cleared after its run was interrupted ({outcome}); describe the next request in the chat"
            )
        })
    })
}

pub(crate) fn load_continue_plan_effect(
    store: &SessionStore,
    session_id: &str,
    plan_id: &str,
) -> Result<InteractiveEffect, String> {
    let session = store
        .load_result(session_id)
        .map_err(|error| format!("failed to load session {session_id}: {error}"))?
        .ok_or_else(|| format!("session {session_id} was not found"))?;
    let cleared = cleared_plan_message(&session, plan_id);
    let Some(plan) = session.plan.as_ref() else {
        return Err(
            cleared.unwrap_or_else(|| "no active plan is available to continue".to_string())
        );
    };
    if plan.id == plan_id {
        if let Some(outcome) = crate::agent::r#loop::recorded_plan_interruption(plan) {
            return Err(format!(
                "plan {plan_id} was interrupted ({outcome}) and is cleared before the next run; describe the next request in the chat"
            ));
        }
    }
    if plan.id != plan_id {
        if let Some(cleared) = cleared {
            return Err(cleared);
        }
        return Err(format!(
            "plan {plan_id} is not the current session plan {}",
            plan.id
        ));
    }
    if plan.goal.trim().is_empty() || plan.id.trim().is_empty() {
        return Err("persisted plan is missing goal or identity and cannot continue".to_string());
    }
    if plan.is_complete() {
        return Err(format!("plan {plan_id} is already complete"));
    }
    if !plan.approved {
        return Err(format!("plan {plan_id} is not approved for execution"));
    }
    if !plan.is_structured() {
        return Err(format!("plan {plan_id} is malformed and cannot continue"));
    }
    if plan.outcome.as_deref() == Some("provider_continuation_interrupted") {
        return Err(format!(
            "plan {plan_id} has an uncertain interrupted provider continuation and cannot be replayed"
        ));
    }
    if session.has_unresolved_clarification(Some(&plan.id)) {
        return Err(
            "unresolved questions still block this plan; answer here or say resume to reopen the saved form"
                .to_string(),
        );
    }
    Ok(InteractiveEffect::ContinuePlan {
        plan_id: plan.id.clone(),
        goal: plan.goal.clone(),
    })
}

pub fn persist_recovered_question_answer(
    store: &SessionStore,
    session_id: &str,
    invocation_id: &str,
    answer: &str,
) -> Result<String, String> {
    persist_recovered_question_response(store, session_id, invocation_id, answer, false)
}

pub fn persist_recovered_proposed_answer(
    store: &SessionStore,
    session_id: &str,
    invocation_id: &str,
    answer: &str,
) -> Result<String, String> {
    persist_recovered_question_response(store, session_id, invocation_id, answer, true)
}

pub(crate) fn persist_recovered_question_response(
    store: &SessionStore,
    session_id: &str,
    invocation_id: &str,
    answer: &str,
    approved_proposal: bool,
) -> Result<String, String> {
    let session = store
        .load_result(session_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "the clarification session was not found".to_string())?;
    let records = session
        .clarifications
        .iter()
        .filter(|record| record.invocation_id.to_string() == invocation_id)
        .collect::<Vec<_>>();
    let record = records
        .first()
        .ok_or_else(|| "the question was not found".to_string())?;
    if record.status == crate::session::ClarificationStatus::Answered {
        return Err("question was already answered".to_string());
    }
    if records.len() != 1 {
        return Err("a question set requires every draft and explicit Submit".to_string());
    }
    let answer = if approved_proposal {
        answer
    } else {
        answer.trim()
    };
    crate::session::persist_recovered_form_answers(
        store,
        session_id,
        record.invocation_id,
        &[super::QuestionAnswer {
            answer: bounded_public_text(answer, store.public_sensitive_values(), 20_000, true),
            source: if approved_proposal {
                super::QuestionAnswerSource::ApprovedProposal
            } else {
                super::QuestionAnswerSource::Text
            },
        }],
    )
}

pub fn set_active_model(project_root: &Path, model: &str) -> Result<String, String> {
    save_selected_model(project_root, None, model)
}

pub fn set_provider_model(
    project_root: &Path,
    provider: &str,
    model: &str,
) -> Result<String, String> {
    save_selected_model(project_root, Some(provider), model)
}

fn save_selected_model(
    project_root: &Path,
    provider: Option<&str>,
    model: &str,
) -> Result<String, String> {
    let model = model.trim();
    if model.is_empty() {
        return Err("model ID must not be empty".to_string());
    }
    let config = load_nib_config_full(project_root).map_err(|error| error.to_string())?;
    let sensitive_values = config.public_session_sensitive_values();
    let implicit_mock = provider.is_none() || config.llm.get_active_provider() == "mock";
    let provider = provider
        .map(str::to_string)
        .unwrap_or_else(|| config.llm.get_active_provider());
    let selected_provider = provider.clone();
    let selected_model = model.to_string();
    let configured = config.llm.providers.contains_key(&selected_provider);
    update_nib_config(project_root, move |config| {
        if let Some(entry) = config.llm.providers.get_mut(&selected_provider) {
            entry.model = selected_model;
            config.llm.active_provider = Some(selected_provider);
            Ok(())
        } else if configured {
            // User-level providers need only a project model preference.
            config.llm.providers.insert(
                selected_provider.clone(),
                crate::config::ProviderEntry {
                    model: selected_model,
                    ..crate::config::ProviderEntry::default()
                },
            );
            config.llm.active_provider = Some(selected_provider);
            Ok(())
        } else if selected_provider == "mock" && implicit_mock {
            config
                .llm
                .add_or_update_provider(selected_provider, selected_model, None);
            Ok(())
        } else {
            Err(format!(
                "provider '{selected_provider}' is no longer configured"
            ))
        }
    })
    .map_err(|error| format!("failed saving model: {error}"))?;
    let model = bounded_public_text(model, &sensitive_values, MAX_STATUS_VALUE_BYTES, false);
    let provider = bounded_public_text(&provider, &sensitive_values, MAX_STATUS_VALUE_BYTES, false);
    Ok(format!(
        "Switched model to '{model}' for provider '{provider}'."
    ))
}
