use nib::config::{save_nib_config_full, NibConfig};
use nib::session::SessionStore;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};
use tempfile::{tempdir, TempDir};

fn configured_project() -> TempDir {
    let project = tempdir().expect("project fixture");
    let mut config = NibConfig::default();
    config
        .llm
        .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
    config.skills.enabled = false;
    config.daemons.cron_enabled = false;
    config.daemons.curator_enabled = false;
    save_nib_config_full(project.path(), &mut config).expect("mock config");
    project
}

fn run_with_input(project: &Path, args: &[&str], input: &[u8]) -> Output {
    run_piped(nib_command(project).args(args), input)
}

fn nib_command(project: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nib"));
    command.env("NIB_NO_UPDATE_CHECK", "1").current_dir(project);
    command
}

fn run_piped(command: &mut Command, input: &[u8]) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn nib");
    child
        .stdin
        .take()
        .expect("nib stdin")
        .write_all(input)
        .expect("write nib input");
    child.wait_with_output().expect("wait for nib")
}

/// Sessions of the project's default profile, which live in nib's session
/// database (T082); nothing is created when the profile has none yet.
fn session_count(project: &Path) -> usize {
    let root = project.canonicalize().expect("canonical project");
    let sessions = nib::paths::NibPaths::profile_sessions(&root, "default");
    if !sessions.exists() {
        return 0;
    }
    nib::session::SessionStore::at_dir(sessions)
        .list_result()
        .expect("list sessions")
        .len()
}

#[test]
fn root_and_chat_use_the_plain_renderer_when_stdout_is_not_a_terminal() {
    for args in [&[][..], &["chat"][..], &["chat", "--plain"][..]] {
        let project = configured_project();
        let output = run_with_input(project.path(), args, b"/quit\n");
        assert!(
            output.status.success(),
            "args={args:?}, stderr={}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
        assert!(stdout.contains("mode: plain"), "args={args:?}: {stdout}");
        assert!(stdout.contains("approval behavior: ask"), "{stdout}");
        assert!(
            stdout.contains("sandbox level: workspace-write"),
            "{stdout}"
        );
        assert!(!stdout.contains("Approval prompts skipped"), "{stdout}");
        assert_eq!(session_count(project.path()), 1, "args={args:?}");
    }
}

#[test]
fn redirected_plain_applies_and_preserves_startup_posture() {
    let home = tempdir().expect("isolated NIB_HOME");
    let project = configured_project();
    let store = configure_fixture_session_store(project.path());
    let run = |args: &[&str], input: &[u8]| {
        run_piped(
            nib_command(project.path())
                .env("NIB_HOME", home.path())
                .args(args),
            input,
        )
    };
    let output = run(
        &[
            "chat",
            "--permission-mode",
            "accept-edits",
            "--sandbox",
            "read-only",
        ],
        b"/permissions trust\n/quit\n",
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("approval behavior: accept-edits"),
        "{stdout}"
    );
    assert!(stdout.contains("sandbox level: read-only"), "{stdout}");

    let id = store
        .list_result()
        .expect("sessions")
        .pop()
        .expect("session id");
    let output = run(&["--session", &id], b"/quit\n");
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("approval behavior: accept-edits"),
        "{stdout}"
    );
    assert!(stdout.contains("sandbox level: read-only"), "{stdout}");

    let output = run(
        &[
            "--session",
            &id,
            "--dangerously-skip-permissions",
            "--sandbox",
            "full-access",
        ],
        b"/quit\n",
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("approval behavior: auto"), "{stdout}");
    assert!(
        stdout.contains("WARNING: Approval prompts skipped"),
        "{stdout}"
    );
    assert!(stdout.contains("FULL ACCESS (no sandbox)"), "{stdout}");
    let session = store.load(&id).expect("updated session");
    assert_eq!(session.permission_mode.as_deref(), Some("auto"));
    assert_eq!(session.sandbox.as_deref(), Some("full-access"));
}

#[test]
fn redirected_plain_shows_posture_after_every_session_change() {
    let home = tempdir().expect("isolated NIB_HOME");
    let project = configured_project();
    let store = configure_fixture_session_store(project.path());
    let run = |args: &[&str], input: &str| {
        let output = run_piped(
            nib_command(project.path())
                .env("NIB_HOME", home.path())
                .args(args),
            input.as_bytes(),
        );
        assert!(output.status.success(), "{output:?}");
        String::from_utf8(output.stdout).expect("UTF-8 stdout")
    };
    // What plain mode prints once the session has changed, so the posture
    // shown at startup cannot satisfy an assertion.
    let after = |stdout: &str, marker: &str| {
        stdout
            .split_once(marker)
            .unwrap_or_else(|| panic!("missing {marker:?} in {stdout}"))
            .1
            .to_string()
    };

    run(&["chat"], "/permissions trust\n/quit\n");
    let earlier = store.list_result().expect("sessions");
    run(
        &[
            "chat",
            "--dangerously-skip-permissions",
            "--sandbox",
            "full-access",
        ],
        "/quit\n",
    );
    let id = store
        .list_result()
        .expect("sessions")
        .into_iter()
        .find(|id| !earlier.contains(id))
        .expect("full-access session");

    for command in ["/session", "/resume"] {
        let stdout = run(&["chat"], &format!("{command}\n{id}\ny\n/quit\n"));
        let tail = after(
            &stdout,
            &format!("Resumed session {id} from persisted state."),
        );
        for expected in [
            "approval behavior: auto",
            "WARNING: Approval prompts skipped",
            "FULL ACCESS (no sandbox)",
            "WARNING: Commands run on this machine without a sandbox",
        ] {
            assert!(
                tail.contains(expected),
                "{command}: missing {expected:?} in {tail}"
            );
        }
    }

    // A fresh session uses the configured mode and level, not the flags.
    run(&["chat"], "/permissions auto\n/quit\n");
    let restricted = [
        "chat",
        "--permission-mode",
        "plan",
        "--sandbox",
        "read-only",
    ];
    for command in ["/new", "/clear"] {
        let stdout = run(&restricted, &format!("{command}\n/quit\n"));
        let tail = after(&stdout, "Started fresh session");
        for expected in [
            "approval behavior: auto",
            "WARNING: Approval prompts skipped",
            "sandbox level: workspace-write",
        ] {
            assert!(
                tail.contains(expected),
                "{command}: missing {expected:?} in {tail}"
            );
        }
        assert!(!tail.contains("without a sandbox"), "{command}: {tail}");
    }

    let stdout = run(&restricted, "/fork\n/quit\n");
    let tail = after(&stdout, "Forked session");
    for expected in ["approval behavior: plan", "sandbox level: read-only"] {
        assert!(
            tail.contains(expected),
            "/fork: missing {expected:?} in {tail}"
        );
    }
    assert!(!tail.contains("Approval prompts skipped"), "{tail}");
}

#[test]
fn redirected_plain_refuses_untrusted_full_access_before_session_creation() {
    let project = configured_project();
    let output = run_with_input(
        project.path(),
        &[
            "--dangerously-skip-permissions",
            "--sandbox",
            "full-access",
            "--run",
            "inspect",
        ],
        b"",
    );
    assert!(!output.status.success(), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("full-access requires a trusted project"),
        "{stderr}"
    );
    assert_eq!(session_count(project.path()), 0);
}

#[test]
fn forced_tui_rejects_redirected_streams_before_session_mutation() {
    for args in [&["--tui"][..], &["chat", "--tui"][..], &["tui"][..]] {
        let project = configured_project();
        let output = run_with_input(project.path(), args, b"");
        assert!(!output.status.success(), "args={args:?}");
        let stderr = String::from_utf8(output.stderr).expect("UTF-8 stderr");
        assert!(
            stderr.contains("requires terminal input and output"),
            "args={args:?}: {stderr}"
        );
        assert!(stderr.contains("use --plain instead"), "{stderr}");
        if args == ["tui"] {
            assert!(stderr.contains("compatibility alias"), "{stderr}");
        }
        assert_eq!(session_count(project.path()), 0, "args={args:?}");
    }
}

#[test]
fn plain_help_lists_ft019_commands_and_incomplete_slash_is_not_a_goal() {
    let project = configured_project();
    let output = run_with_input(project.path(), &["--plain"], b"/help\n/quit\n");
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    assert!(stdout.contains("mode: plain"), "{stdout}");
    for command in [
        "/status",
        "/model",
        "/permissions",
        "/review",
        "/diff",
        "/compact",
        "/session",
        "/clear",
        "/new",
        "/resume",
        "/fork",
        "/rename",
        "/copy",
        "/history",
        "/ps",
        "/stop",
        "/providers",
        "/skills",
        "/mcp",
        "/help",
        "/quit",
    ] {
        assert!(stdout.contains(command), "missing {command} in {stdout}");
    }
    assert!(stdout.contains("/stop [task-id]"), "{stdout}");
    assert!(!stdout.contains("/plan"), "{stdout}");
    assert!(!stdout.contains("/questions"), "{stdout}");
    assert!(
        !stdout.contains("explicit compact waits on T003"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("process listing waits on FT-017"),
        "{stdout}"
    );
    assert_eq!(session_count(project.path()), 1);

    let incomplete = configured_project();
    let incomplete_out = run_with_input(incomplete.path(), &["--plain"], b"/statu\n\n/quit\n");
    assert!(incomplete_out.status.success());
    let incomplete_stdout = String::from_utf8(incomplete_out.stdout).expect("UTF-8");
    assert!(
        incomplete_stdout.contains("unknown command")
            || incomplete_stdout.contains("Command completions"),
        "{incomplete_stdout}"
    );
    assert!(!incomplete_stdout.contains("Thinking..."));
}

#[test]
fn plain_status_reports_session_identity_and_queue() {
    let project = configured_project();
    let output = run_with_input(project.path(), &["--plain"], b"/status\n/quit\n");
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    assert!(
        stdout.contains("/status") || stdout.contains("sess "),
        "{stdout}"
    );
    assert!(stdout.contains("queue"), "{stdout}");
}

#[test]
fn plain_compact_and_background_commands_use_session_scoped_runtime_effects() {
    let project = configured_project();
    let output = run_with_input(
        project.path(),
        &["--plain"],
        b"/ps\n/stop\n/compact\n/quit\n",
    );
    assert!(
        output.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    assert!(stdout.contains("Session-owned background work"), "{stdout}");
    assert!(
        stdout.contains("Session-owned running background work"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Context unchanged. No compression was needed or available."),
        "{stdout}"
    );
    assert!(
        !stdout.contains("[stream ended] context_unchanged"),
        "{stdout}"
    );
    assert!(!stdout.contains("waits on T003"), "{stdout}");
    assert!(!stdout.contains("waits on FT-017"), "{stdout}");

    let store = SessionStore::for_project(project.path()).expect("session store");
    let ids = store.list_result().expect("session IDs");
    assert_eq!(ids.len(), 1);
    let session = store.load_result(&ids[0]).unwrap().unwrap();
    assert!(
        session.messages.is_empty(),
        "compact must not synthesize chat"
    );
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "compression_requested")
            .count(),
        1
    );
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "run_started")
            .count(),
        1
    );
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "run_terminal")
            .count(),
        1
    );
}

#[test]
fn help_and_one_shot_run_keep_their_non_interactive_contracts() {
    let help_project = configured_project();
    let help = run_with_input(help_project.path(), &["--help"], b"");
    assert!(help.status.success());
    assert_eq!(session_count(help_project.path()), 0);
    let help_stdout = String::from_utf8(help.stdout).expect("UTF-8 help");
    assert!(help_stdout.contains("--plain"));
    assert!(help_stdout.contains("--tui"));

    let run_project = configured_project();
    let run = run_with_input(
        run_project.path(),
        &[
            "run",
            "finish the release smoke",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "--max-steps",
            "4",
            "--yes",
        ],
        b"",
    );
    assert!(
        run.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&run.stderr)
    );
    let run_stdout = String::from_utf8(run.stdout).expect("UTF-8 run output");
    assert!(run_stdout.contains("nib run: starting"));
    assert!(!run_stdout.contains("finish the release smoke"));
    assert!(run_stdout.contains("Agent run completed for session"));
    assert_eq!(
        run_stdout.matches("Final answer: task complete").count(),
        1,
        "one-shot final output must not be duplicated: {run_stdout}"
    );
    assert!(!run_stdout.contains("mode: plain"));
    assert_eq!(session_count(run_project.path()), 1);
}

#[test]
fn one_shot_run_preserves_long_structured_final_output() {
    let project = configured_project();
    let run = run_with_input(
        project.path(),
        &[
            "run",
            "one-shot long structured final",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "--max-steps",
            "6",
            "--yes",
        ],
        b"",
    );
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("UTF-8 output");
    assert!(stdout.contains("# Verified result\n\n"), "{stdout}");
    assert!(
        stdout.contains("```text\nLONG_FINAL_SENTINEL\n```"),
        "{stdout}"
    );
    assert!(stdout.len() > 512, "{stdout}");
    assert_eq!(stdout.matches("LONG_FINAL_SENTINEL").count(), 1, "{stdout}");
}

#[test]
fn one_shot_plan_mode_prints_ordered_plan_without_execution() {
    let project = configured_project();
    let run = run_with_input(
        project.path(),
        &[
            "run",
            "plan the release fixture",
            "--mode",
            "plan",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "--max-steps",
            "4",
        ],
        b"",
    );
    assert!(run.status.success(), "{run:?}");
    let stdout = String::from_utf8(run.stdout).expect("UTF-8 plan output");
    assert!(stdout.contains("Plan plan-"), "{stdout}");
    assert!(stdout.contains("  1. explore"), "{stdout}");
    assert!(stdout.contains("  2. finish"), "{stdout}");

    let store = SessionStore::for_project(project.path()).expect("session store");
    let session_id = store
        .list_result()
        .expect("sessions")
        .into_iter()
        .next()
        .expect("plan session");
    let session = store.load(&session_id).expect("persisted plan session");
    assert!(session.tool_calls.iter().all(|call| {
        call.tool_name.as_deref() != Some("list_directory")
            && call.tool_name.as_deref() != Some("run_terminal")
    }));
}

#[test]
fn redirected_copy_reports_unavailable_without_clipboard_escapes() {
    let project = configured_project();
    let run = run_with_input(
        project.path(),
        &[
            "run",
            "finish the copy fixture",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "--max-steps",
            "4",
            "--yes",
        ],
        b"",
    );
    assert!(run.status.success(), "{run:?}");
    let store = SessionStore::for_project(project.path()).expect("session store");
    let session_id = store
        .list_result()
        .expect("sessions")
        .into_iter()
        .next()
        .expect("one-shot session");
    let output = run_with_input(
        project.path(),
        &["--plain", "--session", &session_id],
        b"/copy\n/quit\n",
    );
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 stdout");
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 stderr");
    assert!(
        stdout.contains("Copy unavailable: output is not a terminal"),
        "{stdout}"
    );
    assert!(!stdout.contains('\u{1b}'), "{stdout:?}");
    assert!(!stderr.contains('\u{1b}'), "{stderr:?}");
}

fn initialize_interrupt_repository(project: &Path) {
    let git_status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(project)
        .status()
        .expect("initialize interrupt fixture repository");
    assert!(
        git_status.success(),
        "initialize interrupt fixture repository"
    );
    let commit_status = Command::new("git")
        .args([
            "-c",
            "user.name=nib test",
            "-c",
            "user.email=nib-test@example.invalid",
            "commit",
            "--allow-empty",
            "-qm",
            "fixture",
        ])
        .current_dir(project)
        .status()
        .expect("commit interrupt fixture repository");
    assert!(
        commit_status.success(),
        "commit interrupt fixture repository"
    );
}

#[cfg(unix)]
fn wait_for_interrupt_state(
    child: &mut std::process::Child,
    open_stdin: &mut Option<std::process::ChildStdin>,
    store: &SessionStore,
    ready_event: &str,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(id) = store
            .list_result()
            .expect("list interrupt session")
            .into_iter()
            .find(|id| {
                store.load(id).is_some_and(|session| {
                    session.events.iter().any(|event| event.kind == ready_event)
                })
            })
        {
            return id;
        }
        if Instant::now() >= deadline {
            drop(open_stdin.take());
            child.kill().expect("stop timed-out interrupt fixture");
            child.wait().expect("collect timed-out interrupt fixture");
            let sessions = store
                .list_result()
                .expect("list timed-out interrupt sessions")
                .into_iter()
                .filter_map(|id| store.load(&id))
                .map(|session| {
                    (
                        session.id,
                        session
                            .events
                            .into_iter()
                            .map(|event| event.kind)
                            .collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            panic!("one-shot {ready_event} state did not become ready; sessions={sessions:?}",);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
fn assert_one_shot_sigint_case(
    goal: &str,
    ready_event: &str,
    auto_yes: bool,
    forbidden_file: Option<&str>,
) {
    let project = configured_project();
    initialize_interrupt_repository(project.path());
    let mut command = Command::new(env!("CARGO_BIN_EXE_nib"));
    command.args([
        "run",
        goal,
        "--provider",
        "mock",
        "--model",
        "mock-model",
        "--max-steps",
        "5",
    ]);
    if auto_yes {
        command.arg("--yes");
    }
    let mut child = command
        .env("NIB_NO_UPDATE_CHECK", "1")
        .current_dir(project.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn interruptible one-shot run");
    let mut open_stdin = Some(child.stdin.take().expect("keep prompt input open"));
    let store = SessionStore::for_project(project.path()).expect("session store");
    let session_id = wait_for_interrupt_state(&mut child, &mut open_stdin, &store, ready_event);

    // SAFETY: `child.id()` is the live process created above and `SIGINT` has no
    // pointer or lifetime requirements.
    let result = unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) };
    assert_eq!(result, 0, "deliver SIGINT");
    let deadline = Instant::now() + Duration::from_secs(10);
    while child.try_wait().expect("poll interrupted child").is_none() {
        assert!(
            Instant::now() < deadline,
            "one-shot SIGINT reconciliation exceeded its bound"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child
        .wait_with_output()
        .expect("collect interrupted output");
    assert_eq!(output.status.code(), Some(130), "{output:?}");
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 stderr");
    assert!(stderr.contains("Run cancelled."), "{stderr}");
    let session = store.load(&session_id).expect("interrupted session");
    assert!(session.events.iter().any(|event| {
        event.kind == "run_terminal" && event.details["outcome"] == "cancelled_by_user"
    }));
    if let Some(path) = forbidden_file {
        assert!(!project.path().join(path).exists(), "{path} was created");
    }
}

#[test]
#[cfg(unix)]
fn one_shot_sigint_reconciles_and_exits_130() {
    for (goal, ready_event, auto_yes, forbidden_file) in [
        (
            "ask a question before continuing",
            "question_required",
            false,
            None,
        ),
        (
            "one-shot interrupt approval",
            "approval_required",
            false,
            Some("one-shot-approval-ran.txt"),
        ),
        (
            "one-shot interrupt terminal",
            "tool_started",
            true,
            Some("one-shot-interrupt-completed.txt"),
        ),
    ] {
        assert_one_shot_sigint_case(goal, ready_event, auto_yes, forbidden_file);
    }
}

#[test]
fn one_shot_question_card_interrupts_with_conversational_recovery_guidance() {
    let project = configured_project();
    let output = run_with_input(
        project.path(),
        &[
            "run",
            "ask a question before continuing",
            "--max-steps",
            "5",
        ],
        b"esc\n",
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 question card");
    let stderr = String::from_utf8(output.stderr).expect("UTF-8 recovery guidance");
    assert!(stdout.contains("3. Type something."), "{stdout}");
    assert!(stdout.contains("4. Chat about this"), "{stdout}");
    assert!(
        stderr.contains("answer the pending question or ask to resume"),
        "{stderr}"
    );
    assert!(
        !stderr.contains("/questions") && !stderr.contains("/continue"),
        "{stderr}"
    );
    let store = SessionStore::for_project(project.path()).expect("session store");
    let session_id = store
        .list_result()
        .expect("sessions")
        .pop()
        .expect("question session");
    let session = store.load(&session_id).expect("persisted interruption");
    assert_question_waiting(&session);
    assert!(session
        .clarifications
        .iter()
        .all(|record| record.answer.is_none()));
    assert!(session
        .events
        .iter()
        .any(|event| event.kind == "reconciliation"
            && event.details["outcome"] == "waiting_for_user_input"));
}

#[test]
fn one_shot_question_discussion_is_successful_without_answering() {
    let project = configured_project();
    let output = run_with_input(
        project.path(),
        &[
            "run",
            "ask a question before continuing",
            "--max-steps",
            "5",
        ],
        b"chat\nWhy do you need that mode?\n",
    );
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 discussion card");
    assert!(stdout.contains("Chat about this"), "{stdout}");
    let store = SessionStore::for_project(project.path()).expect("session store");
    let session_id = store
        .list_result()
        .expect("sessions")
        .pop()
        .expect("discussion session");
    let session = store.load(&session_id).expect("persisted discussion");
    let audit = session
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("ask_question"))
        .expect("question observation");
    let question = assert_question_identity(&session, audit);
    assert_eq!(
        question.status,
        nib::session::ClarificationStatus::Discussed
    );
    assert!(audit.error.is_none(), "{audit:?}");
    let result = audit.result.as_ref().expect("successful discussion result");
    assert_eq!(result["success"], true, "{result}");
    assert!(session.messages.iter().any(|message| message.role == "tool"
        && message.content.contains("discussed")
        && message.content.contains("Why do you need that mode?")));
    assert!(session
        .clarifications
        .iter()
        .all(|record| record.answer.is_none()));
}

#[test]
fn plain_esc_reconciles_with_live_input_without_a_modal_delimiter() {
    for interruption in [b"esc\n".as_slice(), b"1\nesc\n".as_slice()] {
        assert_plain_live_interruption(interruption);
    }
}

fn assert_plain_live_interruption(interruption: &[u8]) {
    let project = configured_project();
    // Exercise the admitted planner/question path rather than answer-only control.
    let mut config = nib::config::load_nib_config_full(project.path()).expect("mock config");
    config.agent.answer_only = false;
    save_nib_config_full(project.path(), &mut config).expect("modal mock config");
    // Exercise the Windows-sized main stack on Unix as well; runtime workers
    // retain their separately configured stack allocation.
    #[cfg(unix)]
    let mut command = {
        let mut command = Command::new("sh");
        command.args([
            "-c",
            "ulimit -s 1024 && exec \"$@\"",
            "nib-small-main-stack",
        ]);
        command.arg(env!("CARGO_BIN_EXE_nib"));
        command
    };
    #[cfg(not(unix))]
    let mut command = Command::new(env!("CARGO_BIN_EXE_nib"));
    let mut child = command
        .arg("--plain")
        .env("NIB_NO_UPDATE_CHECK", "1")
        .current_dir(project.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn live plain chat");
    let output_reader = LivePlainOutput::start(child.stdout.take().expect("plain output"));
    let mut input = child.stdin.take().expect("live prompt input");
    input
        .write_all(b"ask a question before continuing\n")
        .expect("start question");
    let store = SessionStore::for_project(project.path()).expect("session store");
    wait_for_plain_question_event(&mut child, &store, "question_required", &output_reader);
    if output_reader
        .ready
        .recv_timeout(Duration::from_secs(15))
        .is_err()
    {
        let diagnostic = failed_plain_child_diagnostic(&mut child);
        panic!(
            "plain question prompt was not rendered: {diagnostic}; {}",
            output_reader.text()
        );
    }
    input
        .write_all(interruption)
        .expect("interrupt without delimiter");
    let session = wait_for_plain_question_event(&mut child, &store, "run_terminal", &output_reader);
    assert_question_waiting(&session);
    assert!(
        child.try_wait().expect("chat status").is_none(),
        "interactive stdin remains open"
    );
    assert!(session
        .events
        .iter()
        .any(|event| event.kind == "run_terminal"
            && event.details["outcome"] == "waiting_for_user_input"));
    assert!(session
        .clarifications
        .iter()
        .all(|record| record.answer.is_none()));
    assert!(
        !session
            .tool_calls
            .iter()
            .any(|record| record.tool_name.as_deref() == Some("run_terminal")),
        "dependent terminal work did not run"
    );
    input.write_all(b"/quit\n").expect("quit reconciled chat");
    drop(input);
    let output = child.wait_with_output().expect("collect plain chat");
    output_reader.reader.join().expect("plain output reader");
    assert!(output.status.success(), "{output:?}");
}

struct LivePlainOutput {
    captured: std::sync::Arc<std::sync::Mutex<Vec<u8>>>,
    ready: std::sync::mpsc::Receiver<()>,
    reader: std::thread::JoinHandle<()>,
}

impl LivePlainOutput {
    fn start(mut stdout: std::process::ChildStdout) -> Self {
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let recording = captured.clone();
        let (notify, ready) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || {
            let mut buffer = [0; 512];
            let mut notified = false;
            loop {
                let count = stdout.read(&mut buffer).expect("read plain stdout");
                if count == 0 {
                    break;
                }
                let mut output = recording.lock().expect("plain output recording");
                let retained = count.min((64 * 1024_usize).saturating_sub(output.len()));
                output.extend_from_slice(&buffer[..retained]);
                if !notified && String::from_utf8_lossy(&output).contains("Answer (number") {
                    notified = true;
                    let _ = notify.send(());
                }
            }
        });
        Self {
            captured,
            ready,
            reader,
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.captured.lock().expect("plain output recording")).into_owned()
    }
}

fn wait_for_plain_question_event(
    child: &mut std::process::Child,
    store: &SessionStore,
    kind: &str,
    output: &LivePlainOutput,
) -> nib::session::Session {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if let Some(session) = store
            .list_result()
            .expect("sessions")
            .into_iter()
            .filter_map(|id| store.load(&id))
            .find(|session| session.events.iter().any(|event| event.kind == kind))
        {
            return session;
        }
        if Instant::now() >= deadline {
            let diagnostic = failed_plain_child_diagnostic(child);
            let sessions = store
                .list_result()
                .expect("timeout sessions")
                .into_iter()
                .filter_map(|id| store.load(&id))
                .map(|session| session.events)
                .collect::<Vec<_>>();
            panic!(
                "plain {kind} did not reconcile: {diagnostic}; stdout={}; events={sessions:?}",
                output.text()
            );
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn assert_question_identity<'a>(
    session: &'a nib::session::Session,
    audit: &nib::session::ToolCallRecord,
) -> &'a nib::session::ClarificationRecord {
    assert!(
        !session.clarifications.is_empty(),
        "the question must remain persisted"
    );
    let invocation = audit.invocation_id.expect("audited question invocation");
    let question = session
        .clarifications
        .iter()
        .find(|record| record.invocation_id == invocation && record.question_index == 0)
        .expect("the audited question has an exact persisted clarification");
    assert_eq!(question.question, "Which verification mode?");
    let plan = session.plan.as_ref().expect("current question plan");
    assert_eq!(question.plan_id.as_deref(), Some(plan.id.as_str()));
    let run = question.run_id.as_deref().expect("question operation run");
    let required = session
        .events
        .iter()
        .find(|event| {
            event.kind == "question_required"
                && event.details["invocation_id"] == serde_json::json!(invocation)
                && event.details["question_index"] == 0
        })
        .expect("exact question-required event");
    assert_eq!(required.details["run_id"].as_str(), Some(run));
    assert!(
        session
            .events
            .iter()
            .any(|event| event.kind == "run_started"
                && event.details["run_id"].as_str() == Some(run)),
        "the question is tied to a real operation"
    );
    question
}

fn assert_question_waiting(session: &nib::session::Session) {
    let audit = session
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("ask_question"))
        .expect("interrupted question audit");
    let question = assert_question_identity(session, audit);
    assert_eq!(
        question.status,
        nib::session::ClarificationStatus::Unresolved
    );
    assert!(question.answer.is_none());
    assert!(
        session
            .events
            .iter()
            .any(|event| event.kind == "run_terminal"
                && event.details["run_id"].as_str() == question.run_id.as_deref()
                && event.details["outcome"] == "waiting_for_user_input"),
        "the exact interrupted worker reconciled to waiting"
    );
}

fn failed_plain_child_diagnostic(child: &mut std::process::Child) -> String {
    child.kill().expect("stop timed-out plain fixture");
    let status = child.wait().expect("collect timeout status");
    let mut stdout = Vec::new();
    if let Some(output) = child.stdout.take() {
        output
            .take(64 * 1024)
            .read_to_end(&mut stdout)
            .expect("bounded timeout stdout");
    }
    let mut stderr = Vec::new();
    if let Some(output) = child.stderr.take() {
        output
            .take(64 * 1024)
            .read_to_end(&mut stderr)
            .expect("bounded timeout stderr");
    }
    format!(
        "status={status}; stdout={}; stderr={}",
        String::from_utf8_lossy(&stdout),
        String::from_utf8_lossy(&stderr)
    )
}

fn run_closed_approval_fixture(project: &Path, home: Option<&Path>, flags: &[&str]) -> Output {
    let mut command = nib_command(project);
    if let Some(home) = home {
        command.env("NIB_HOME", home);
    }
    let mut child = command
        .args([
            "run",
            "one-shot interrupt approval",
            "--provider",
            "mock",
            "--model",
            "mock-model",
            "--max-steps",
            "3",
        ])
        .args(flags)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn headless one-shot run");
    let deadline = Instant::now() + Duration::from_secs(60);
    while child.try_wait().expect("poll headless run").is_none() {
        if Instant::now() >= deadline {
            let _ = child.kill();
            panic!("a headless run waited on a prompt");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    child.wait_with_output().expect("headless output")
}

fn configure_fixture_session_store(project: &Path) -> SessionStore {
    let mut config = nib::config::load_nib_config_full(project).expect("fixture config");
    config.profiles.active.push(nib::config::ProfileConfig {
        id: "default".into(),
        root: ".".into(),
        state_dir: Some(".nib/fixture-state".into()),
        ..Default::default()
    });
    save_nib_config_full(project, &mut config).expect("fixture state directory");
    SessionStore::at_dir(project.join(".nib/fixture-state/sessions"))
}

fn approval_fixture_result(store: &SessionStore) -> serde_json::Value {
    let session_id = store
        .list_result()
        .expect("sessions")
        .pop()
        .expect("run session");
    store
        .load(&session_id)
        .expect("run session")
        .tool_calls
        .into_iter()
        .find(|call| call.tool_name.as_deref() == Some("run_terminal"))
        .expect("recorded terminal attempt")
        .result
        .expect("terminal result")
}

#[test]
#[cfg(unix)]
fn one_shot_without_input_denies_prompts_instead_of_waiting() {
    for (mode, reason) in [
        ("ask", "no input to ask on"),
        ("policy", "no matching allow policy"),
    ] {
        let project = configured_project();
        initialize_interrupt_repository(project.path());
        let output =
            run_closed_approval_fixture(project.path(), None, &["--permission-mode", mode]);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("permission={mode} sandbox=workspace-write")),
            "{output:?}"
        );
        assert!(!project.path().join("one-shot-approval-ran.txt").exists());
        let store = SessionStore::for_project(project.path()).expect("session store");
        let result = approval_fixture_result(&store);
        assert_eq!(result["approval"]["granted"], false, "{result}");
        assert!(
            result["approval"]["note"]
                .as_str()
                .is_some_and(|error| error.contains(reason)),
            "{result}"
        );
        if mode == "policy" {
            assert_eq!(result["approval"]["source"], "policy", "{result}");
        }
    }
}

#[test]
fn one_shot_skip_permissions_honors_each_deny_layer() {
    use serde_json::json;

    for (source, reason) in [
        ("config.toml", "user deny rule"),
        ("permissions.json", "project deny rule"),
        ("AGENTS.md", "AGENTS.md:1"),
    ] {
        let home = tempdir().expect("isolated NIB_HOME");
        let project = configured_project();
        let root = project.path().canonicalize().expect("canonical project");
        initialize_interrupt_repository(&root);
        let store = configure_fixture_session_store(&root);

        let rule = "run_terminal(touch one-shot-approval-ran.txt)";
        match source {
            "config.toml" => std::fs::write(
                home.path().join(source),
                format!("[permissions]\ndeny = [\"{rule}\"]\n"),
            ),
            "permissions.json" => std::fs::write(
                home.path().join(source),
                json!({"version": 1, "projects": {(root.display().to_string()): {"deny": [rule]}}})
                    .to_string(),
            ),
            _ => std::fs::write(
                root.join(source),
                "nib-policy: deny run_terminal touch one-shot-approval-ran.txt\n",
            ),
        }
        .expect("deny fixture");

        let output = run_closed_approval_fixture(
            &root,
            Some(home.path()),
            &["--dangerously-skip-permissions"],
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains("permission=auto sandbox=workspace-write"),
            "{output:?}"
        );
        assert!(
            stdout.contains("warning: approval prompts skipped"),
            "{stdout}"
        );
        let result = approval_fixture_result(&store);
        assert_eq!(result["success"], false, "{result}");
        assert_eq!(result["approval"]["granted"], false, "{result}");
        assert_eq!(result["approval"]["source"], "policy", "{result}");
        let note = result["approval"]["note"]
            .as_str()
            .expect("policy denial reason");
        assert!(note.contains(reason), "{source}: {result}");
        assert!(!root.join("one-shot-approval-ran.txt").exists(), "{source}");
    }
}
