use nib::config::{
    config_paths, load_nib_config_full, save_nib_config_full, LlmApiMode, McpServerEntry,
    NibConfig, ProviderEntry, ReasoningEffort,
};
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

fn initialize_git(path: &Path) {
    let status = Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(path)
        .status()
        .expect("git init");
    assert!(status.success());
}

#[test]
fn doctor_cli_returns_zero_for_a_healthy_runtime() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    save_nib_config_full(project.path(), &mut config).expect("save config");

    let output = Command::new(env!("CARGO_BIN_EXE_nib"))
        .arg("doctor")
        .current_dir(project.path())
        .env("HOME", home.path())
        .output()
        .expect("run doctor");

    assert!(
        output.status.success(),
        "doctor failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Doctor summary: Everything looks good!")
    );
}

#[test]
fn doctor_cli_returns_nonzero_for_invalid_config() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let paths = config_paths(project.path());
    std::fs::create_dir_all(&paths.nib_dir).expect("config dir");
    std::fs::write(&paths.toml, "[agent]\nmax_turns = 0\n").expect("invalid config");

    let output = Command::new(env!("CARGO_BIN_EXE_nib"))
        .arg("doctor")
        .current_dir(project.path())
        .env("HOME", home.path())
        .output()
        .expect("run doctor");

    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("Doctor summary: Some checks FAILED."));
}

#[test]
fn doctor_cli_requires_explicit_offline_attestation_to_migrate_legacy_subagent_locks() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    save_nib_config_full(project.path(), &mut config).expect("save config");
    let records = nib::paths::NibPaths::project_state(project.path()).join("subagents");
    let locks = records.join(".locks");
    std::fs::create_dir_all(&locks).expect("legacy lock directory");
    let visible = locks.join("doctor-offline.lock");
    std::fs::write(&visible, b"legacy").expect("legacy lock");
    let anchor = nib::paths::NibPaths::project_state(project.path())
        .join("subagents/.nib-lock-6-.locks-doctor-offline.lock.anchor");
    std::fs::hard_link(&visible, &anchor).expect("legacy anchor");

    let output = Command::new(env!("CARGO_BIN_EXE_nib"))
        .args(["doctor", "--fix", "--confirm-no-legacy-processes"])
        .current_dir(project.path())
        .env("HOME", home.path())
        .output()
        .expect("run attested doctor migration");

    assert!(
        output.status.success(),
        "doctor migration failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("2 legacy artifacts reconciled"), "{stdout}");
    assert!(!visible.exists());
    assert!(!anchor.exists());
    assert!(records.join(".legacy-lock-migration-v1.json").exists());
}

#[test]
fn doctor_cli_initializes_configured_mcp_server() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    config.mcp.servers = HashMap::from([(
        "self".to_string(),
        McpServerEntry {
            command: env!("CARGO_BIN_EXE_nib").to_string(),
            args: vec!["mcp-server".to_string()],
            cwd: Some(project.path().to_path_buf()),
            request_timeout_secs: 5,
            ..McpServerEntry::default()
        },
    )]);
    save_nib_config_full(project.path(), &mut config).expect("save config");

    let output = Command::new(env!("CARGO_BIN_EXE_nib"))
        .arg("doctor")
        .current_dir(project.path())
        .env("HOME", home.path())
        .output()
        .expect("run doctor");

    assert!(
        output.status.success(),
        "doctor failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Protocol initialize/list OK"));
}

#[test]
fn doctor_cli_diagnoses_and_fixes_canonical_openai_chat_transport() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "gpt-5.6-luna".to_string(),
            models: Some(vec!["gpt-5.6-luna".to_string()]),
            api_key: Some("doctor-cli-secret".to_string()),
            api_keys: Vec::new(),
            base_url: None,
            api: None,
            reasoning_effort: None,
            prompt_cache: None,
        },
    );
    save_nib_config_full(project.path(), &mut config).expect("save config");

    let diagnosis = Command::new(env!("CARGO_BIN_EXE_nib"))
        .arg("doctor")
        .current_dir(project.path())
        .env("HOME", home.path())
        .env_remove("OPENAI_API_KEY")
        .output()
        .expect("run doctor diagnosis");
    let diagnosis_stdout = String::from_utf8_lossy(&diagnosis.stdout);
    assert!(!diagnosis.status.success());
    assert!(diagnosis_stdout.contains("OpenAI agent transport is not ready"));
    assert!(diagnosis_stdout.contains("nib doctor --fix"));
    assert!(!diagnosis_stdout.contains("doctor-cli-secret"));

    let repair = Command::new(env!("CARGO_BIN_EXE_nib"))
        .args(["doctor", "--fix"])
        .current_dir(project.path())
        .env("HOME", home.path())
        .env_remove("OPENAI_API_KEY")
        .output()
        .expect("run doctor repair");
    let repair_stdout = String::from_utf8_lossy(&repair.stdout);
    assert!(
        repair.status.success(),
        "doctor repair failed:\n{}\n{}",
        repair_stdout,
        String::from_utf8_lossy(&repair.stderr)
    );
    assert!(repair_stdout.contains("FIXED (OpenAI now uses Responses)"));
    assert!(repair_stdout.contains("Implementation: openai"));
    assert!(repair_stdout.contains("Transport: responses"));
    assert!(repair_stdout.contains(
        "Adapter capabilities: complete=true, stream=true, tools=true, tool_continuation=true, parallel_tools=true, reasoning=configurable_effort, endpoint_shape=api_root_or_transport_endpoint, terminal_form=responses_status, refusal_form=responses_output_item, in_band_error_form=responses_error_event, retry_statuses=408/425/429/500/502/503/504, retry_after_statuses=429/503, credential_rotation_statuses=429"
    ));
    assert!(repair_stdout.contains("API mode: responses"));
    assert!(repair_stdout.contains("Endpoint path: /v1/responses"));
    assert!(!repair_stdout.contains("doctor-cli-secret"));

    let repaired = load_nib_config_full(project.path()).expect("load repaired config");
    let entry = &repaired.llm.providers["openai"];
    assert_eq!(entry.api, Some(LlmApiMode::Responses));
    assert_eq!(entry.model, "gpt-5.6-luna");
    assert_eq!(entry.api_key.as_deref(), Some("doctor-cli-secret"));
    assert_eq!(entry.reasoning_effort, None);
}

#[test]
fn doctor_fix_preserves_explicit_chat_without_reasoning() {
    let project = tempfile::tempdir().expect("project");
    let home = tempfile::tempdir().expect("home");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "chat-compatible-model".to_string(),
            api_key: Some("doctor-none-secret".to_string()),
            api: Some(LlmApiMode::ChatCompletions),
            reasoning_effort: Some(ReasoningEffort::None),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(project.path(), &mut config).expect("save config");
    let revision = config.revision;

    let output = Command::new(env!("CARGO_BIN_EXE_nib"))
        .args(["doctor", "--fix"])
        .current_dir(project.path())
        .env("HOME", home.path())
        .env_remove("OPENAI_API_KEY")
        .output()
        .expect("run doctor no-op repair");
    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("OK (no eligible fixes needed)"));
    assert!(!stdout.contains("doctor-none-secret"));

    let unchanged = load_nib_config_full(project.path()).expect("load unchanged config");
    assert_eq!(unchanged.revision, revision);
    assert_eq!(
        unchanged.llm.providers["openai"].api,
        Some(LlmApiMode::ChatCompletions)
    );
}

/// T082 AC-5: a moved project starts with fresh state; doctor reports where
/// its earlier state is, and `--fix --relink <old folder>` brings it along.
#[test]
fn doctor_cli_reports_a_moved_project_and_relinks_its_sessions() {
    let nib_home = tempfile::tempdir().expect("nib home");
    let home = tempfile::tempdir().expect("home");
    let first = tempfile::tempdir().expect("first parent");
    let second = tempfile::tempdir().expect("second parent");
    let original = first.path().canonicalize().unwrap().join("moved-project");
    std::fs::create_dir(&original).expect("project");
    initialize_git(&original);
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    save_nib_config_full(&original, &mut config).expect("save config");
    let doctor = |project: &Path, args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_nib"))
            .arg("doctor")
            .args(args)
            .current_dir(project)
            .env("HOME", home.path())
            .env("NIB_HOME", nib_home.path())
            .env("NIB_NO_UPDATE_CHECK", "1")
            .output()
            .expect("run doctor");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "doctor {args:?} failed:\n{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    };
    // Doctor records its own audit session in the original folder.
    let before = doctor(&original, &[]);
    assert!(before.contains("Checking nib layout... OK"), "{before}");

    let moved = second.path().canonicalize().unwrap().join("moved-project");
    std::fs::rename(&original, &moved).expect("move project");
    let report = doctor(&moved, &[]);
    assert!(report.contains("Moved?"), "{report}");
    assert!(report.contains(", 1 sessions)"), "{report}");
    assert!(
        report.contains(&format!("nib doctor --fix --relink {}", original.display())),
        "{report}"
    );

    let fixed = doctor(
        &moved,
        &["--fix", "--relink", &original.display().to_string()],
    );
    assert!(fixed.contains("FIXED (1 sessions moved"), "{fixed}");
    assert!(fixed.contains("own earlier state was kept"), "{fixed}");

    let after = doctor(&moved, &[]);
    assert!(!after.contains("Moved?"), "{after}");
    assert!(after.contains("Checking nib layout... OK"), "{after}");
}

#[test]
fn doctor_and_help_work_while_an_unfinished_state_move_stops_nib() {
    let nib_home = tempfile::tempdir().expect("nib home");
    let home = tempfile::tempdir().expect("home");
    let project = tempfile::tempdir().expect("project");
    let root = project.path().canonicalize().unwrap();
    initialize_git(&root);
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    save_nib_config_full(&root, &mut config).expect("save config");
    let nib = |argument: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_nib"))
            .arg(argument)
            .current_dir(&root)
            .env("HOME", home.path())
            .env("NIB_HOME", nib_home.path())
            .env("NIB_NO_UPDATE_CHECK", "1")
            .output()
            .expect("run nib");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    };
    let (healthy, report) = nib("doctor");
    assert!(healthy, "{report}");

    // Another nib still runs subagents in the project's old state folder.
    let record = std::fs::read_dir(nib_home.path().canonicalize().unwrap().join("projects"))
        .expect("projects")
        .map(|entry| entry.expect("entry").path().join("state.toml"))
        .find(|path| path.is_file())
        .expect("state record");
    let finished = std::fs::read_to_string(&record).unwrap();
    let unfinished = finished.replace("status = \"done\"", "status = \"moving\"");
    assert_ne!(unfinished, finished);
    std::fs::write(&record, unfinished).unwrap();
    let old = root.join(".nib");
    std::fs::create_dir_all(old.join("subagent-owner-leases")).unwrap();
    std::fs::write(old.join("command-prefixes.json"), "{\"rules\":[]}").unwrap();
    let lease = old
        .join("subagent-owner-leases")
        .join("6f0c9a52-5f0e-4a57-9d51-3a1f6f3c1d11.lease");
    let owner = std::fs::File::create(&lease).unwrap();
    owner.lock().unwrap();

    let (passed, report) = nib("doctor");
    assert!(!passed, "{report}");
    assert!(report.contains("nib cannot finish it now"), "{report}");
    assert!(report.contains(&lease.display().to_string()), "{report}");
    assert!(
        report.contains("Checking nib layout... WARNING"),
        "{report}"
    );
    assert!(report.contains("Doctor summary: Some checks FAILED."));
    let (passed, help) = nib("--help");
    assert!(passed, "{help}");

    drop(owner);
    let (passed, report) = nib("doctor");
    assert!(passed, "{report}");
    assert!(!old.join("command-prefixes.json").exists());
    assert!(record
        .parent()
        .unwrap()
        .join("command-prefixes.json")
        .is_file());

    // Two copies with content: the report names both and how to choose.
    let state = record.parent().unwrap();
    let daemons = |folder: &Path| folder.join("profiles").join("default").join("daemons");
    let (old, new) = (daemons(&old), daemons(state));
    std::fs::create_dir_all(old.join("tasks")).unwrap();
    std::fs::write(old.join("tasks/task-1.json"), "{}").unwrap();
    std::fs::create_dir_all(new.join("tasks")).unwrap();
    std::fs::write(new.join("pins.json"), "{\"pins\":[]}").unwrap();
    let kept = state.join("replaced-20261227T000000.000000Z");
    std::fs::create_dir_all(daemons(&kept)).unwrap();
    std::fs::write(daemons(&kept).join("cron.json"), "{\"late\":1}").unwrap();
    let (passed, report) = nib("doctor");
    assert!(passed, "{report}");
    assert!(
        report.contains("Checking nib layout... WARNING"),
        "{report}"
    );
    let (old, new) = (old.display(), new.display());
    assert!(
        report.contains(&format!(
            "Not used: {old} was not moved because {new} also holds data. nib uses {new}. To use the old copy instead: stop nib, move {new} to a folder outside {}, then start nib again.",
            state.display()
        )),
        "{report}"
    );
    assert!(
        report.contains(&format!("Kept aside: {} holds data", kept.display())),
        "{report}"
    );
}

#[test]
fn doctor_cli_names_older_project_memory_that_no_profile_uses() {
    let nib_home = tempfile::tempdir().expect("nib home");
    let home = tempfile::tempdir().expect("home");
    let project = tempfile::tempdir().expect("project");
    initialize_git(project.path());
    let mut config = NibConfig::default();
    config.skills.enabled = false;
    save_nib_config_full(project.path(), &mut config).expect("save config");
    let doctor = || {
        let output = Command::new(env!("CARGO_BIN_EXE_nib"))
            .arg("doctor")
            .current_dir(project.path())
            .env("HOME", home.path())
            .env("NIB_HOME", nib_home.path())
            .env("NIB_NO_UPDATE_CHECK", "1")
            .output()
            .expect("run doctor");
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(output.status.success(), "{stdout}");
        stdout
    };
    let report = doctor();
    assert!(report.contains("Checking nib layout... OK"), "{report}");
    let state = std::fs::read_dir(nib_home.path().canonicalize().unwrap().join("projects"))
        .expect("projects")
        .map(|entry| entry.expect("entry").path())
        .find(|path| path.join("state.toml").is_file())
        .expect("state");
    // Loading a healthy project left a marker that names no copied memory.
    let older = state.join("memory.json");
    std::fs::write(&older, "{\"user\":{\"older\":\"memory\"}}").unwrap();
    let new = state.join("profiles").join("default").join("memory.json");
    let old = older.display();
    let folder = state.display();

    let report = doctor();
    assert!(
        report.contains("Checking nib layout... WARNING"),
        "{report}"
    );
    let expected = format!(
        "Not used: {old} holds project memory from before profiles that no profile uses. To use it: stop nib, move {old} to {}, then start nib again. If you do not need it, move {old} to a folder outside {folder}.",
        new.display()
    );
    assert!(report.contains(&expected), "{report}");

    // With current memory the steps swap it, and the text says so.
    std::fs::write(&new, "{\"user\":{\"own\":\"memory\"}}").unwrap();
    let report = doctor();
    let new = new.display();
    let expected = format!(
        "Not used: {old} holds project memory from before profiles that no profile uses. nib uses the current memory in {new} and does not combine the two. To use the older memory instead of the current one: stop nib, move {new} to a folder outside {folder}, move {old} to {new}, then start nib again; nib then no longer uses the current memory. To keep the current memory, move only {old} to a folder outside {folder}."
    );
    assert!(report.contains(&expected), "{report}");
}
