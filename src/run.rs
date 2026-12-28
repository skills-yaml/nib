use clap::Args;
use nib::sandbox::SandboxLevel;
use nib::tools::executor::{permission_mode_from_name, permission_mode_label, ToolExecutor};
use nib::tools::models::ApprovalMode;
use std::sync::Arc;

use crate::console::{ConsoleApprovalHandler, ConsoleInput, ConsoleQuestionHandler};
use crate::PermissionArgs;

#[cfg(windows)]
mod one_shot_interrupt {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use windows_sys::Win32::System::Console::{SetConsoleCtrlHandler, CTRL_C_EVENT};

    static CTRL_C_RECEIVED: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" fn control_handler(control_type: u32) -> i32 {
        if control_type == CTRL_C_EVENT {
            CTRL_C_RECEIVED.store(true, Ordering::Release);
            1
        } else {
            0
        }
    }

    pub(super) struct Guard;

    impl Guard {
        pub(super) fn install() -> Result<Self, String> {
            CTRL_C_RECEIVED.store(false, Ordering::Release);
            // SAFETY: the handler is a process-lifetime static function and performs
            // only an async-signal-safe atomic store. This one-shot process owns the
            // registration until the returned guard is dropped.
            if unsafe { SetConsoleCtrlHandler(Some(control_handler), 1) } == 0 {
                return Err(format!(
                    "failed to register the Windows Ctrl+C handler: {}",
                    std::io::Error::last_os_error()
                ));
            }
            Ok(Self)
        }

        pub(super) async fn received(&self) {
            while !CTRL_C_RECEIVED.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
    }

    impl Drop for Guard {
        fn drop(&mut self) {
            // SAFETY: this removes the exact static handler installed by `install`.
            unsafe {
                SetConsoleCtrlHandler(Some(control_handler), 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod one_shot_interrupt {
    pub(super) struct Guard;

    impl Guard {
        pub(super) fn install() -> Result<Self, String> {
            Ok(Self)
        }

        pub(super) async fn received(&self) {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

const MAX_RUN_GOAL_BYTES: usize = 20_000;
const MAX_RUN_ANSWER_BYTES: usize = 64 * 1024;

fn one_shot_stream_line(display: nib::interactive::StreamDisplay) -> Option<String> {
    match display {
        // The reconciled summary below owns the one complete final answer. Streaming
        // this projection as well would print that answer twice.
        nib::interactive::StreamDisplay::Content(_) => None,
        nib::interactive::StreamDisplay::Status(status) if status.starts_with("[plan]") => {
            Some(status)
        }
        nib::interactive::StreamDisplay::Status(_) => None,
    }
}

fn one_shot_final_output(message: &str, sensitive_values: &[String], session_id: &str) -> String {
    if message.len() > MAX_RUN_ANSWER_BYTES {
        return format!(
            "Final answer omitted from terminal output because the retained session value exceeds the {MAX_RUN_ANSWER_BYTES}-byte display limit. Inspect session {session_id}."
        );
    }
    let message =
        nib::interactive::bounded_public_text(message, sensitive_values, usize::MAX, true);
    if message.len() > MAX_RUN_ANSWER_BYTES {
        return format!(
            "Final answer omitted from terminal output because the retained session value exceeds the {MAX_RUN_ANSWER_BYTES}-byte display limit. Inspect session {session_id}."
        );
    }
    if message.trim().is_empty() {
        format!(
            "Final answer omitted by safety/storage limits. Inspect session {session_id} for the retained record."
        )
    } else {
        message
    }
}

#[derive(Args, Debug)]
pub struct RunArgs {
    pub goal: String,

    #[arg(short, long)]
    pub session: Option<String>,

    /// Override the configured agent.max_turns value (0 uses the configured value)
    #[arg(long, default_value_t = 0)]
    pub max_steps: u32,

    /// Select the agent execution mode
    #[arg(long, value_name = "execute|plan", default_value = "execute")]
    pub mode: String,

    #[arg(short, long)]
    pub provider: Option<String>,

    #[arg(short, long)]
    pub model: Option<String>,

    #[arg(short, long)]
    pub yes: bool,

    /// Work in the session's own Git worktree instead of this folder
    #[arg(long)]
    pub worktree: bool,

    #[command(flatten)]
    pub(crate) permissions: PermissionArgs,
}

/// Prints the run's session, agent mode, permission mode, sandbox level and
/// where it works, creating the worktree for `--worktree`.
fn print_run_start(
    args: &RunArgs,
    config: &nib::config::NibConfig,
    project: &std::path::Path,
    profile_scope: &nib::interactive::InteractiveProfileScope,
    sid: &str,
    sensitive_values: &[String],
) -> Result<(), String> {
    let session_store = profile_scope.session_store();
    let mode = nib::interactive::bounded_public_text(&args.mode, sensitive_values, 32, false);
    println!("session={} mode={} max_steps={}", sid, mode, args.max_steps);
    println!(
        "{}",
        run_posture(
            args,
            config,
            project,
            profile_scope.root_path(),
            session_store,
            sid
        )?
    );
    // T080 phase 5c: say where the run works and why.
    let workspace = if args.worktree {
        nib::interactive::start_in_worktree(project, session_store, sid)?
    } else {
        nib::interactive::workspace_summary(project, session_store, sid)
    };
    println!("{workspace}");
    Ok(())
}

/// The start line's permission mode (flag, then the session's, then
/// `approvals.mode`) and the sandbox level after project instructions, with a
/// warning for `auto` and `full-access`.
fn run_posture(
    args: &RunArgs,
    config: &nib::config::NibConfig,
    project: &std::path::Path,
    profile_root: &std::path::Path,
    session_store: &nib::session::SessionStore,
    session_id: &str,
) -> Result<String, String> {
    let session = session_store.load_result(session_id).ok().flatten();
    let mode = args
        .permissions
        .mode_override()
        .or_else(|| {
            session
                .as_ref()
                .and_then(|session| session.permission_mode.as_deref())
                .and_then(permission_mode_from_name)
        })
        .or_else(|| permission_mode_from_name(&config.approvals.mode))
        .unwrap_or_default();
    let mut execution = config.execution.clone();
    let requested = args.permissions.sandbox;
    let saved = session
        .as_ref()
        .and_then(|session| session.sandbox.as_deref())
        .and_then(SandboxLevel::parse);
    if let Some(sandbox) = requested.or(saved) {
        execution.sandbox = sandbox.as_str().to_string();
        execution.sandbox_explicit = requested.is_some();
    }
    let launch_posture = (requested.is_some() && project != profile_root).then(|| {
        ToolExecutor::effective_execution_posture(project, execution.clone(), &config.approvals)
    });
    let posture =
        ToolExecutor::effective_execution_posture(profile_root, execution, &config.approvals);
    let sandbox = posture.sandbox;
    if let Some(requested) = requested {
        if let Some(refusal) = launch_posture
            .iter()
            .chain([&posture])
            .find(|p| p.sandbox != requested)
        {
            let note = refusal
                .sandbox_note
                .unwrap_or("the effective boundary keeps the sandbox in force");
            return Err(format!(
                "--sandbox {} cannot apply here: {note}",
                requested.as_str()
            ));
        }
    }
    let mut line = format!(
        "permission={} sandbox={}",
        permission_mode_label(mode),
        sandbox.as_str()
    );
    if mode == ApprovalMode::Off {
        line.push_str(
            "\nwarning: approval prompts skipped for actions allowed by the sandbox and rules",
        );
    }
    if sandbox == SandboxLevel::FullAccess {
        line.push_str("\nwarning: full-access runs commands on this machine without a sandbox");
    } else if let Some(note) = posture.sandbox_note {
        line.push_str(&format!("\nnote: full-access is not applied: {note}"));
    }
    Ok(line)
}

pub fn run_agent(args: &RunArgs) -> Result<(), String> {
    run_agent_with_input(args, ConsoleInput::stdin())
}

fn run_agent_with_input(args: &RunArgs, input: ConsoleInput) -> Result<(), String> {
    let project = std::env::current_dir()
        .map_err(|error| format!("failed to resolve the current project directory: {error}"))?;
    let config = nib::config::load_nib_config_full(&project).map_err(|error| error.to_string())?;
    if args.goal.len() > MAX_RUN_GOAL_BYTES {
        return Err(format!(
            "agent goal exceeds the {MAX_RUN_GOAL_BYTES}-byte limit"
        ));
    }
    if let Some(session_id) = args.session.as_deref() {
        config.validate_public_session_id(session_id)?;
    }
    let sensitive_values = config.public_session_sensitive_values();
    println!("nib run: starting");

    let profile_scope = nib::interactive::resolve_interactive_profile_scope(&project)?;
    let session_store = profile_scope.session_store();
    let sid = if let Some(s) = &args.session {
        s.clone()
    } else {
        session_store
            .try_create_session()
            .map_err(|error| format!("failed to create session: {error}"))?
            .id
    };

    // Interactive sessions in this folder show the run as another session.
    let _presence = nib::session::presence::PresenceHeartbeat::start(
        session_store.sessions_dir(),
        &project,
        &sid,
    );
    print_run_start(
        args,
        &config,
        &project,
        &profile_scope,
        &sid,
        &sensitive_values,
    )?;

    // We use the Rust agent loop directly
    let rt = nib::agent::build_agent_runtime("failed to initialize the async runtime")?;

    let cancellation = nib::agent::CancellationSignal::new();
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(64);
    let loop_cfg = nib::agent::AgentLoopConfig {
        max_steps: args.max_steps,
        mode: args.mode.clone(),
        provider: args.provider.clone(),
        model: args.model.clone(),
        auto_approve: args.yes,
        permission_mode: args.permissions.mode_override(),
        sandbox: args.permissions.sandbox,
        approval_handler: Some(Arc::new(ConsoleApprovalHandler::new(input.clone()))),
        question_handler: Some(Arc::new(ConsoleQuestionHandler::with_sensitive_values(
            input,
            sensitive_values.clone(),
        ))),
        stream_tx: Some(stream_tx),
        cancellation: Some(cancellation.clone()),
        ..Default::default()
    };

    let worker_project = project.clone();
    let worker_session_id = sid.clone();
    let worker_goal = args.goal.clone();
    // Install before the runtime can publish a prompt. On Windows, delaying
    // registration until an async signal task is first scheduled leaves a native
    // Ctrl+C race in which the OS default handler terminates the process abruptly.
    let interrupt = one_shot_interrupt::Guard::install()?;
    let result = nib::agent::block_on_agent_runtime_worker(
        &rt,
        async move {
            let cancel = cancellation.clone();
            let printer = tokio::spawn(async move {
                while let Some(event) = stream_rx.recv().await {
                    if let Some(display) =
                        nib::interactive::display_stream_event_with_sensitive_values(event, &[])
                    {
                        if let Some(line) = one_shot_stream_line(display) {
                            println!("{line}");
                        }
                    }
                }
            });
            let mut running = Box::pin(nib::agent::run_agent_loop(
                worker_project,
                &worker_session_id,
                &worker_goal,
                loop_cfg,
            ));
            let result = tokio::select! {
                biased;
                _ = interrupt.received() => {
                    cancel.cancel();
                    running.await
                }
                result = &mut running => result,
            };
            let _ = printer.await;
            result
        },
        "agent runtime worker",
    )?;

    match result {
        Ok(summary) => report_run_summary(args, session_store, &sid, &sensitive_values, summary),
        Err(error) => Err(format!("failed to launch agent: {error}")),
    }
}

fn report_run_summary(
    args: &RunArgs,
    session_store: &nib::session::SessionStore,
    sid: &str,
    sensitive_values: &[String],
    summary: nib::agent::AgentRunSummary,
) -> Result<(), String> {
    if summary.outcome == "cancelled_by_user" {
        eprintln!("Run cancelled.");
        nib::session::presence::leave_all();
        std::process::exit(interrupt_exit_status());
    }
    if summary.outcome == "waiting_for_user_input" {
        return Err(format!(
            "Waiting for your answer. Resume with `nib --session {sid}` then answer the pending question or ask to resume."
        ));
    }
    if summary.is_failure() {
        return Err(summary
            .user_failure_report()
            .unwrap_or_else(|| nib::interactive::user_visible_stop_report(&summary.outcome, sid)));
    }
    println!("Agent run completed for session {sid}");
    if args.mode == "plan" {
        if let Ok(Some(session)) = session_store.load_result(sid) {
            if let Some(plan) = session.plan.as_ref() {
                println!("Plan {}:", plan.id);
                for (index, step) in plan.steps.iter().enumerate() {
                    println!("  {}. {}", index + 1, step.description);
                }
            }
        }
    }
    if let Some(msg) = summary.last_message {
        println!("{}", one_shot_final_output(&msg, sensitive_values, sid));
    }
    Ok(())
}

fn interrupt_exit_status() -> i32 {
    #[cfg(unix)]
    {
        130
    }
    #[cfg(not(unix))]
    {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nib::config::{save_nib_config_full, NibConfig};
    use nib::session::SessionStore;
    use serial_test::serial;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use tempfile::tempdir;

    struct CurrentDirGuard(PathBuf);

    impl CurrentDirGuard {
        fn enter(path: &Path) -> Self {
            let original = std::env::current_dir().expect("current directory");
            std::env::set_current_dir(path).expect("enter project");
            Self(original)
        }
    }

    impl Drop for CurrentDirGuard {
        fn drop(&mut self) {
            std::env::set_current_dir(&self.0).expect("restore current directory");
        }
    }

    #[test]
    #[serial]
    fn run_agent_completes_with_mock_and_surfaces_provider_errors() {
        let project = tempdir().expect("project");
        let mut config = NibConfig::default();
        config
            .llm
            .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
        config.skills.enabled = false;
        config.daemons.cron_enabled = false;
        config.daemons.curator_enabled = false;
        save_nib_config_full(project.path(), &mut config).expect("mock config");
        let _cwd = CurrentDirGuard::enter(project.path());

        run_agent(&RunArgs {
            goal: "list project files".to_string(),
            session: None,
            max_steps: 4,
            mode: "execute".to_string(),
            provider: Some("mock".to_string()),
            model: Some("mock-model".to_string()),
            yes: true,
            worktree: false,
            permissions: PermissionArgs::default(),
        })
        .expect("mock agent run");

        let store = SessionStore::for_project(project.path()).expect("session store");
        let session_ids = store.list();
        assert_eq!(session_ids.len(), 1);
        let session = store
            .load_result(&session_ids[0])
            .expect("load session")
            .expect("created session");
        assert!(session
            .messages
            .iter()
            .any(|message| message.role == "assistant"));
        let message_count = session.messages.len();
        let session_id = session.id.clone();

        let error = run_agent(&RunArgs {
            goal: "fail provider selection".to_string(),
            session: Some(session_id.clone()),
            max_steps: 1,
            mode: "execute".to_string(),
            provider: Some("not-a-provider".to_string()),
            model: None,
            yes: true,
            worktree: false,
            permissions: PermissionArgs::default(),
        })
        .expect_err("unsupported provider");
        assert!(error.contains("LLM request failed [LLM-CONFIG]"), "{error}");
        assert!(error.contains("Provider: not-a-provider"), "{error}");
        assert!(error.contains("Retry: not attempted"), "{error}");
        assert!(
            error.contains("Action: Run `nib config validate`"),
            "{error}"
        );
        assert!(error.contains(&format!("Session: {session_id}")), "{error}");
        assert!(!error.contains("unsupported LLM provider"), "{error}");
        assert_eq!(
            store
                .load(&session_id)
                .expect("configuration failure session")
                .messages
                .len(),
            message_count,
            "configuration failures must not become assistant content"
        );
    }

    #[test]
    fn one_shot_stream_defers_content_to_the_single_reconciled_summary() {
        assert_eq!(
            one_shot_stream_line(nib::interactive::StreamDisplay::Content(
                "complete final answer".to_string()
            )),
            None
        );
        assert_eq!(
            one_shot_stream_line(nib::interactive::StreamDisplay::Status(
                "[plan] inspect\n[plan] verify".to_string()
            )),
            Some("[plan] inspect\n[plan] verify".to_string())
        );
        assert_eq!(
            one_shot_stream_line(nib::interactive::StreamDisplay::Status(
                "tool running".to_string()
            )),
            None
        );
    }

    #[test]
    fn one_shot_final_output_preserves_structure_and_labels_legacy_omission() {
        let structured = format!(
            "# Result\n\n{}\n\n```rust\nfn verified() {{}}\n```",
            "complete paragraph. ".repeat(80)
        );
        let rendered = one_shot_final_output(&structured, &[], "session-structured");
        assert_eq!(rendered, structured);
        assert!(rendered.len() > 512);
        assert!(rendered.contains("\n\n```rust\n"));

        let oversized = "x".repeat(MAX_RUN_ANSWER_BYTES + 1);
        let rendered = one_shot_final_output(&oversized, &[], "session-legacy");
        assert!(rendered.contains("omitted from terminal output"));
        assert!(rendered.contains("session-legacy"));
        assert!(!rendered.ends_with("..."));

        let expanding_controls = "\u{1b}".repeat(MAX_RUN_ANSWER_BYTES / 2);
        let rendered = one_shot_final_output(&expanding_controls, &[], "session-controls");
        assert!(rendered.contains("omitted from terminal output"));
        assert!(!rendered.ends_with("..."));
    }

    #[test]
    #[serial]
    fn run_agent_routes_console_question_answers_back_into_the_same_session() {
        let project = tempdir().expect("project");
        let mut config = NibConfig::default();
        config
            .llm
            .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
        config.skills.enabled = false;
        config.daemons.cron_enabled = false;
        config.daemons.curator_enabled = false;
        save_nib_config_full(project.path(), &mut config).expect("mock config");
        let _cwd = CurrentDirGuard::enter(project.path());

        run_agent_with_input(
            &RunArgs {
                goal: "ask a question before continuing".to_string(),
                session: None,
                max_steps: 5,
                mode: "execute".to_string(),
                provider: Some("mock".to_string()),
                model: Some("mock-model".to_string()),
                yes: true,
                worktree: false,
                permissions: PermissionArgs::default(),
            },
            ConsoleInput::new(Cursor::new(b"2\n".to_vec())),
        )
        .expect("question run");

        let store = SessionStore::for_project(project.path()).expect("session store");
        let session_ids = store.list_result().expect("sessions");
        assert_eq!(session_ids.len(), 1);
        let session = store
            .load_result(&session_ids[0])
            .expect("load session")
            .expect("question session");
        assert!(session.messages.iter().any(|message| {
            message.role == "tool" && message.content.contains("\"answer\":\"full\"")
        }));
    }

    #[test]
    #[serial]
    fn run_agent_reports_closed_question_input_after_reconciliation() {
        let project = tempdir().expect("project");
        let mut config = NibConfig::default();
        config
            .llm
            .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
        config.skills.enabled = false;
        config.daemons.cron_enabled = false;
        config.daemons.curator_enabled = false;
        save_nib_config_full(project.path(), &mut config).expect("mock config");
        let _cwd = CurrentDirGuard::enter(project.path());

        let error = run_agent_with_input(
            &RunArgs {
                goal: "ask a question before continuing".to_string(),
                session: None,
                max_steps: 5,
                mode: "execute".to_string(),
                provider: Some("mock".to_string()),
                model: Some("mock-model".to_string()),
                yes: true,
                worktree: false,
                permissions: PermissionArgs::default(),
            },
            ConsoleInput::new(Cursor::new(Vec::<u8>::new())),
        )
        .expect_err("closed question input must be visible to the caller");
        assert!(
            error.contains("Waiting for your answer")
                && error.contains("answer the pending question or ask to resume")
                && !error.contains("/questions")
                && !error.contains("/continue"),
            "{error}"
        );

        let store = SessionStore::for_project(project.path()).expect("session store");
        let session_id = store
            .list_result()
            .expect("sessions")
            .into_iter()
            .next()
            .expect("question session");
        let session = store
            .load_result(&session_id)
            .expect("load session")
            .expect("question session");
        assert!(session.events.iter().any(|event| {
            event.kind == "reconciliation" && event.details["outcome"] == "waiting_for_user_input"
        }));
        assert_eq!(session.tool_calls.len(), 1, "{:#?}", session.tool_calls);
        let question = &session.tool_calls[0];
        assert_eq!(question.tool_name.as_deref(), Some("ask_question"));
        assert_eq!(question.result.as_ref().unwrap()["success"], false);
        assert!(
            question.error.as_deref().is_some_and(|error| {
                error.contains("console input closed")
                    || error.contains("input closed")
                    || error.contains("input_closed")
            }),
            "{:?}",
            question.error
        );
        assert!(session.tool_calls.iter().all(|record| {
            !matches!(
                record.tool_name.as_deref(),
                Some("apply_patch" | "run_terminal")
            )
        }));
    }

    #[test]
    #[serial]
    fn run_rejects_a_credential_derived_session_before_persistence() {
        let project = tempdir().expect("project");
        let mut config = NibConfig::default();
        config
            .llm
            .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
        config.llm.providers.insert(
            "inactive-openai".to_string(),
            nib::config::ProviderEntry {
                model: "fixture".to_string(),
                api_key: Some("private-session-key".to_string()),
                ..Default::default()
            },
        );
        config.skills.enabled = false;
        config.daemons.cron_enabled = false;
        config.daemons.curator_enabled = false;
        save_nib_config_full(project.path(), &mut config).expect("mock config");
        let _cwd = CurrentDirGuard::enter(project.path());

        let error = run_agent(&RunArgs {
            goal: "list project files".to_string(),
            session: Some("private-session-key".to_string()),
            max_steps: 1,
            mode: "execute".to_string(),
            provider: Some("mock".to_string()),
            model: Some("mock-model".to_string()),
            yes: true,
            worktree: false,
            permissions: PermissionArgs::default(),
        })
        .expect_err("credential-derived session id");

        assert_eq!(
            error,
            "session identifier conflicts with configured sensitive data"
        );
        assert!(!error.contains("private-session-key"));
        assert!(SessionStore::for_project(project.path())
            .expect("session store")
            .list_result()
            .expect("session list")
            .is_empty());
    }

    #[test]
    #[serial]
    fn run_refuses_full_access_where_the_sandbox_is_required() {
        let project = tempdir().expect("project");
        let _cwd = CurrentDirGuard::enter(project.path());
        let mut config = NibConfig::default();
        let args = RunArgs {
            goal: "list project files".to_string(),
            session: None,
            max_steps: 1,
            mode: "execute".to_string(),
            provider: Some("mock".to_string()),
            model: Some("mock-model".to_string()),
            yes: false,
            worktree: false,
            permissions: PermissionArgs {
                dangerously_skip_permissions: true,
                sandbox: Some(SandboxLevel::FullAccess),
                ..PermissionArgs::default()
            },
        };
        config
            .execution
            .boundary_profiles
            .insert("locked".to_string(), config.execution.boundaries.clone());
        for (provider, directive, reason) in [
            ("bwrap", "", "keeps the sandbox"),
            (
                "hybrid",
                "nib-sandbox: require-bwrap",
                "the effective boundary",
            ),
            (
                "hybrid",
                "nib-boundary: disable-network",
                "the effective boundary",
            ),
            (
                "hybrid",
                "nib-boundary: profile locked",
                "project instructions tighten the sandbox",
            ),
        ] {
            config.execution.provider = provider.to_string();
            save_nib_config_full(project.path(), &mut config).expect("execution config");
            std::fs::write(project.path().join("AGENTS.md"), directive).expect("project directive");
            let error = run_agent(&args).expect_err("pinned full-access must be refused");
            assert!(
                error.starts_with("--sandbox full-access cannot apply here")
                    && error.contains(reason),
                "{provider} {directive}: {error}"
            );
        }

        let nested = project.path().join("nested");
        std::fs::create_dir(&nested).expect("nested profile root");
        std::fs::rename(project.path().join("AGENTS.md"), nested.join("AGENTS.md"))
            .expect("move the pin into the selected profile");
        config.profiles.active.push(nib::config::ProfileConfig {
            id: "default".into(),
            root: "nested".into(),
            ..Default::default()
        });
        save_nib_config_full(project.path(), &mut config).expect("nested profile config");
        let error = run_agent(&args).expect_err("the selected profile pins the sandbox");
        assert!(
            error.starts_with("--sandbox full-access cannot apply here"),
            "{error}"
        );
    }

    #[test]
    #[serial]
    fn run_rejects_an_oversized_goal_before_output_or_persistence() {
        let project = tempdir().expect("project");
        let mut config = NibConfig::default();
        config
            .llm
            .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
        save_nib_config_full(project.path(), &mut config).expect("mock config");
        let _cwd = CurrentDirGuard::enter(project.path());

        let error = run_agent(&RunArgs {
            goal: "x".repeat(MAX_RUN_GOAL_BYTES + 1),
            session: None,
            max_steps: 1,
            mode: "execute".to_string(),
            provider: Some("mock".to_string()),
            model: Some("mock-model".to_string()),
            yes: true,
            worktree: false,
            permissions: PermissionArgs::default(),
        })
        .expect_err("oversized goal");

        assert_eq!(
            error,
            format!("agent goal exceeds the {MAX_RUN_GOAL_BYTES}-byte limit")
        );
        assert!(SessionStore::for_project(project.path())
            .expect("session store")
            .list_result()
            .expect("session list")
            .is_empty());
    }
}
