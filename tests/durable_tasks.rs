use nib::config::{
    load_nib_config_full, save_nib_config_full, NibConfig, ProfileConfig, ProviderEntry,
};
use nib::session::SessionStore;
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tempfile::{tempdir, TempDir};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .expect("git starts");
    assert!(
        output.status.success(),
        "git {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn fixture() -> TempDir {
    let root = tempdir().expect("tempdir");
    git(root.path(), &["init", "-q"]);
    git(
        root.path(),
        &["config", "user.email", "durable@example.invalid"],
    );
    git(root.path(), &["config", "user.name", "durable test"]);
    std::fs::write(root.path().join(".gitignore"), ".nib/\n").expect("gitignore");
    std::fs::write(root.path().join("README.md"), "durable fixture\n").expect("readme");
    git(root.path(), &["add", ".gitignore", "README.md"]);
    git(root.path(), &["commit", "-qm", "fixture"]);

    let mut config = NibConfig::default();
    config.llm.active_provider = Some("mock".to_string());
    config.llm.providers = HashMap::from([(
        "mock".to_string(),
        ProviderEntry {
            model: "mock-model".to_string(),
            api_key: None,
            api_keys: Vec::new(),
            base_url: None,
            ..ProviderEntry::default()
        },
    )]);
    config.daemons.cron_enabled = false;
    config.daemons.curator_enabled = false;
    save_nib_config_full(root.path(), &mut config).expect("runtime config");
    root
}

fn nib(root: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nib"));
    command.current_dir(root).args(args);
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::process::CommandExt;

        const WINDOWS_MAIN_STACK_BYTES: libc::rlim_t = 1024 * 1024;
        // SAFETY: the closure only applies a process-local resource limit before exec.
        unsafe {
            command.pre_exec(|| {
                let limit = libc::rlimit {
                    rlim_cur: WINDOWS_MAIN_STACK_BYTES,
                    rlim_max: WINDOWS_MAIN_STACK_BYTES,
                };
                if libc::setrlimit(libc::RLIMIT_STACK, &limit) == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            });
        }
    }
    command.output().expect("nib starts")
}

fn successful_nib(root: &Path, args: &[&str]) -> Output {
    let output = nib(root, args);
    assert!(
        output.status.success(),
        "nib {} failed\nstdout:\n{}\nstderr:\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn task_json(root: &Path, args: &[&str]) -> Value {
    let output = successful_nib(root, args);
    serde_json::from_slice(&output.stdout).expect("task command returns JSON")
}

fn only_task(root: &Path) -> Value {
    let listed = task_json(root, &["task", "list"]);
    assert_eq!(listed["tasks"].as_array().unwrap().len(), 1);
    listed["tasks"][0].clone()
}

#[cfg(unix)]
fn process_group_id(pid: u32) -> u32 {
    let output = Command::new("ps")
        .args(["-o", "pgid=", "-p", &pid.to_string()])
        .output()
        .expect("inspect worker process group");
    assert!(
        output.status.success(),
        "failed to inspect worker {pid}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .expect("numeric worker process group")
}

fn wait_for_terminal_status(root: &Path, task_id: &str, expected: &str) -> Value {
    let started = Instant::now();
    loop {
        let task = task_json(root, &["task", "get", task_id])["task"].clone();
        if task["status"] == expected {
            return task;
        }
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "task {task_id} did not reach {expected}: {task}"
        );
        sleep(Duration::from_millis(100));
    }
}

#[test]
fn detached_terminal_survives_parent_and_is_visible_to_later_processes() {
    let root = fixture();
    let parent = successful_nib(
        root.path(),
        &[
            "run",
            "durable background terminal",
            "--yes",
            "--max-steps",
            "8",
        ],
    );
    assert!(String::from_utf8_lossy(&parent.stdout).contains("Agent run completed"));

    let task = only_task(root.path());
    let task_id = task["id"].as_str().unwrap();
    assert_eq!(task["kind"], "terminal");
    assert!(matches!(
        task["status"].as_str(),
        Some("running" | "completed")
    ));

    let completed = wait_for_terminal_status(root.path(), task_id, "completed");
    assert_eq!(completed["result"]["stdout"], "durable worker complete\n");
    assert_eq!(completed["result"]["exit_code"], 0);

    let store = SessionStore::for_project(root.path()).expect("profile sessions");
    let session = store
        .load(&store.get_latest_id().expect("session id"))
        .expect("session");
    assert!(session
        .events
        .iter()
        .any(|event| event.kind == "background_task_completed"));
    assert!(session.tool_calls.iter().any(|record| {
        record
            .result
            .as_ref()
            .and_then(|result| result.get("output"))
            .and_then(|output| output.get("task_id"))
            .and_then(Value::as_str)
            == Some(task_id)
            && record.error.is_none()
    }));
}

/// The output of a command; its request also contains the printed text.
fn stdout_marker(output: &str) -> String {
    format!(r#""stdout":"{output}"#)
}

fn stored_tool_results(session: &nib::session::Session, marker: &str) -> usize {
    session
        .messages
        .iter()
        .filter(|message| message.role == "tool" && message.content.contains(marker))
        .count()
}

/// T115: a real worker delivers its result while another run of the session
/// executes a command. Files order the two commands, not fixed times.
#[test]
fn a_worker_result_during_a_later_run_keeps_every_result() {
    let root = fixture();
    let steps = ["--yes", "--max-steps", "8"];
    let mut first = vec!["run", "late background terminal"];
    first.extend(steps);
    successful_nib(root.path(), &first);
    let store = SessionStore::for_project(root.path()).expect("profile sessions");
    let session_id = store.get_latest_id().expect("session id");
    let late_task = only_task(root.path())["id"]
        .as_str()
        .expect("task id")
        .to_string();

    let output = std::thread::scope(|scope| {
        let mut second = vec![
            "run",
            "signalled foreground and prepared background",
            "-s",
            &session_id,
        ];
        second.extend(steps);
        let project = root.path();
        let active = scope.spawn(move || nib(project, &second));
        let started = Instant::now();
        while stored_tool_results(
            &store.load(&session_id).expect("session"),
            "background_task_result",
        ) == 0
            && !active.is_finished()
            && started.elapsed() < Duration::from_secs(30)
        {
            sleep(Duration::from_millis(50));
        }
        std::fs::write(project.join("release"), "").expect("release");
        active.join().expect("second run")
    });
    let session = store.load(&session_id).expect("session");
    let tasks = task_json(root.path(), &["task", "list"])["tasks"].clone();
    let prepared = tasks
        .as_array()
        .expect("tasks")
        .iter()
        .find(|task| task["id"] != late_task.as_str())
        .map(|task| task["id"].as_str().expect("task id").to_string());
    assert!(
        output.status.success(),
        "stderr:\n{}\nroles: {:?}\ntasks: {tasks}",
        String::from_utf8_lossy(&output.stderr),
        session
            .messages
            .iter()
            .map(|message| message.role.as_str())
            .collect::<Vec<_>>()
    );
    let prepared = prepared.expect("background command of the second run");
    let completed = wait_for_terminal_status(root.path(), &prepared, "completed");
    assert_eq!(completed["result"]["stdout"], "prepared result\n");
    let started = Instant::now();
    while stored_tool_results(
        &store.load(&session_id).expect("session"),
        &stdout_marker("prepared result"),
    ) == 0
    {
        assert!(started.elapsed() < Duration::from_secs(15));
        sleep(Duration::from_millis(50));
    }

    let session = store.load(&session_id).expect("session");
    session
        .validate_message_sequence()
        .expect("valid transcript");
    for marker in ["late result", "active result", "prepared result"] {
        assert_eq!(
            stored_tool_results(&session, &stdout_marker(marker)),
            1,
            "{marker}"
        );
    }
    let position = |marker: &str| {
        session.messages.iter().position(|message| {
            message.role == "tool" && message.content.contains(&stdout_marker(marker))
        })
    };
    assert!(position("late result") < position("active result"));
}

#[test]
fn a_later_process_can_cancel_and_reconcile_a_detached_terminal() {
    let root = fixture();
    successful_nib(
        root.path(),
        &[
            "run",
            "durable cancellable background terminal",
            "--yes",
            "--max-steps",
            "8",
        ],
    );
    let task = only_task(root.path());
    let task_id = task["id"].as_str().unwrap();

    #[cfg(unix)]
    {
        let worker_pid = task["worker_pid"].as_u64().expect("running worker pid") as u32;
        assert_eq!(process_group_id(worker_pid), worker_pid);
    }

    let cancelled = task_json(root.path(), &["task", "cancel", task_id]);
    assert!(matches!(
        cancelled["task"]["status"].as_str(),
        Some("cancelled" | "cancelling")
    ));
    let cancelled = wait_for_terminal_status(root.path(), task_id, "cancelled");
    assert!(cancelled["error"]
        .as_str()
        .unwrap()
        .contains("cancelled by user"));

    let reconciled = task_json(root.path(), &["task", "reconcile"]);
    assert!(reconciled["tasks"].as_array().unwrap().is_empty());
}

#[test]
fn persisted_schedule_wakes_the_real_agent_loop_after_parent_exit() {
    let root = fixture();
    successful_nib(
        root.path(),
        &["run", "durable scheduled wake", "--yes", "--max-steps", "8"],
    );
    let task = only_task(root.path());
    let task_id = task["id"].as_str().unwrap();
    assert_eq!(task["kind"], "schedule");

    let completed = wait_for_terminal_status(root.path(), task_id, "completed");
    assert_eq!(completed["completed_occurrences"], 1);
    assert_eq!(completed["result"]["execution_mode"], "plan");
    assert_eq!(completed["result"]["runs"][0]["outcome"], "plan_ready");

    let store = SessionStore::for_project(root.path()).expect("profile sessions");
    let session = store
        .load(&store.get_latest_id().expect("session id"))
        .expect("session");
    assert!(session
        .events
        .iter()
        .any(|event| event.kind == "timer_fired"));
    assert!(session
        .events
        .iter()
        .any(|event| event.kind == "scheduled_agent_run_completed"));
    assert!(session
        .messages
        .iter()
        .any(|message| message.role == "user" && message.content == "scheduled wake plan"));
}

#[test]
fn detached_terminal_redacts_profile_and_config_secrets_before_persistence() {
    let root = fixture();
    let env_path = root.path().join(".nib/durable.env");
    let secret = "durable-secret-value-42";
    let config_secret = "provider-config-secret-value-84";
    std::fs::write(&env_path, format!("NIB_DURABLE_TOKEN={secret}\n")).expect("profile env");
    let mut config = load_nib_config_full(root.path()).expect("load config");
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-inactive-model".to_string(),
            api_key: Some(config_secret.to_string()),
            ..ProviderEntry::default()
        },
    );
    config.profiles.active = vec![ProfileConfig {
        id: "default".to_string(),
        root: PathBuf::from("."),
        env_file: Some(PathBuf::from(".nib/durable.env")),
        ..ProfileConfig::default()
    }];
    save_nib_config_full(root.path(), &mut config).expect("save profile config");

    successful_nib(
        root.path(),
        &[
            "run",
            "durable background secret terminal",
            "--yes",
            "--max-steps",
            "8",
        ],
    );
    let task = only_task(root.path());
    let task_id = task["id"].as_str().unwrap();
    let completed = wait_for_terminal_status(root.path(), task_id, "completed");
    let stdout = completed["result"]["stdout"].as_str().expect("stdout");
    assert!(stdout.starts_with("[REDACTED]\n"));
    assert!(stdout.contains("[REDACTED]"));
    assert!(!stdout.contains(secret));
    assert!(!stdout.contains(config_secret));
    // T080: strict bwrap hides nib state, so the configuration is not even
    // readable; unsandboxed platforms still prove redaction above.
    if cfg!(target_os = "linux") && std::env::var_os("NIB_REQUIRE_BWRAP_TESTS").is_some() {
        assert!(stdout.contains("config hidden"), "{stdout}");
    }

    let store = SessionStore::for_project(root.path()).expect("profile sessions");
    let session = store
        .load(&store.get_latest_id().expect("session id"))
        .expect("session");
    let raw_session = serde_json::to_string(&session).expect("session JSON");
    assert!(!raw_session.contains(secret));
    assert!(!raw_session.contains(config_secret));
    // Nothing reached the session database's files either (T082).
    let database = store.database_path().expect("session database");
    for suffix in ["", "-wal"] {
        let mut path = database.as_os_str().to_owned();
        path.push(suffix);
        let bytes = std::fs::read(&path).unwrap_or_default();
        let text = String::from_utf8_lossy(&bytes);
        assert!(!text.contains(secret), "{}", database.display());
        assert!(!text.contains(config_secret), "{}", database.display());
    }
    let raw_task = std::fs::read_to_string(
        nib::paths::NibPaths::profile_state(root.path(), "default")
            .join(format!("daemons/tasks/{task_id}.json")),
    )
    .expect("task JSON");
    assert!(!raw_task.contains(secret));
    assert!(!raw_task.contains(config_secret));
    assert!(raw_task.contains("[removed after task completion]"));
}
