//! T114: a session whose last message is a tool result accepts the next prompt.

use super::question_form_tests::{
    accept_scripted_form_post, form_store, legacy_question, scripted_final, scripted_form_server,
    scripted_tool,
};
use super::*;
use crate::daemons::task::{
    deliver_background_task_observation, BackgroundTaskSession, DaemonAuditLog,
};
use crate::interactive::project_session_conversation;
use std::time::{Duration, Instant};

const RUN_LIMIT: Duration = Duration::from_secs(30);

fn is_boundary(message: &SessionMessage) -> bool {
    message.role == "assistant"
        && serde_json::from_str::<Value>(&message.content)
            .is_ok_and(|value| value == json!({"type": "turn_boundary"}))
}

fn roles(session: &Session) -> Vec<&str> {
    session
        .messages
        .iter()
        .map(|message| message.role.as_str())
        .collect()
}

/// Saves what a started background command leaves in the session, then
/// delivers its result the way the task worker does.
fn deliver_background_result(
    store: &SessionStore,
    session_id: &str,
    root: &Path,
    task: &str,
    outcome: (bool, Option<Value>, Option<&str>),
) -> Result<(), String> {
    let (success, result, error) = outcome;
    store
        .update_session(session_id, |session| {
            session.tool_calls.push(
                serde_json::from_value(json!({
                    "tool_name": "run_terminal",
                    "arguments": {"command": "sleep 1", "background": true},
                    "result": {
                        "success": true,
                        "output": {"task_id": task, "execution_id": format!("execution-{task}")},
                    },
                }))
                .expect("background call record"),
            );
            Ok(())
        })
        .expect("save background call");
    deliver_background_task_observation(
        &BackgroundTaskSession {
            session_store: store.clone(),
            session_id: session_id.to_string(),
            audit_log: DaemonAuditLog::new(root),
        },
        task,
        &format!("execution-{task}"),
        success,
        result.as_ref(),
        error,
    )
}

fn use_scripted_provider(root: &Path, base_url: String) {
    let mut config = NibConfig::default();
    config.execution.provider = "internal".to_string();
    config.daemons.cron_enabled = false;
    config.daemons.curator_enabled = false;
    config.llm = LlmConfig {
        active_provider: Some("openai".to_string()),
        providers: HashMap::from([(
            "openai".to_string(),
            ProviderEntry {
                model: "fixture-model".to_string(),
                api_key: Some("fixture-key".to_string()),
                base_url: Some(base_url),
                api: Some(crate::config::LlmApiMode::Responses),
                ..Default::default()
            },
        )]),
        context_length: 128_000,
    };
    if let Ok(existing) = crate::config::load_nib_config_full(root) {
        config.revision = existing.revision;
    }
    save_nib_config_full(root, &mut config).expect("scripted provider config");
}

async fn run(root: &Path, session_id: &str, goal: &str) -> Result<AgentRunSummary, String> {
    run_with(root, session_id, goal, AgentLoopConfig::default()).await
}

async fn run_with(
    root: &Path,
    session_id: &str,
    goal: &str,
    config: AgentLoopConfig,
) -> Result<AgentRunSummary, String> {
    tokio::time::timeout(
        RUN_LIMIT,
        run_agent_loop(
            root.to_path_buf(),
            session_id,
            goal,
            AgentLoopConfig {
                max_steps: 6,
                auto_approve: true,
                ..config
            },
        ),
    )
    .await
    .expect("bounded run")
}

/// The next prompt follows the stored tool result with one boundary between
/// them, and nothing stored before it changed.
fn assert_resumed(before: &[SessionMessage], after: &Session, prompt: &str) {
    after.validate_message_sequence().expect("valid transcript");
    assert_eq!(before.last().expect("stored result").role, "tool");
    assert_eq!(&after.messages[..before.len()], before);
    assert!(is_boundary(&after.messages[before.len()]));
    assert_eq!(
        after.message_origin(before.len()),
        crate::session::MessageOrigin::Unknown
    );
    let prompt_index = before.len() + 1;
    assert_eq!(after.messages[prompt_index].role, "user");
    assert_eq!(after.messages[prompt_index].content, prompt);
    assert_eq!(
        after.message_origin(prompt_index),
        crate::session::MessageOrigin::HumanRequest
    );
    assert_eq!(
        after
            .human_intent
            .last()
            .expect("request")
            .source_message_index,
        Some(prompt_index)
    );
    assert_eq!(
        after
            .messages
            .iter()
            .filter(|message| is_boundary(message))
            .count(),
        1
    );
}

#[tokio::test]
async fn a_prompt_after_a_late_background_result_runs() {
    for outcome in [
        (true, Some(json!({"stdout": "late output"})), None),
        (false, None, Some("late output: exit status 7")),
        (false, None, Some("late output: cancelled by user")),
    ] {
        let root = tempdir().expect("project");
        save_config(root.path(), &mock_config()).expect("mock config");
        let store = SessionStore::for_project(root.path()).expect("store");
        let session = store.create_session();
        run(root.path(), &session.id, "explore the project")
            .await
            .expect("first run");
        deliver_background_result(&store, &session.id, root.path(), "task-1", outcome)
            .expect("late result");
        let before = store.load(&session.id).expect("before").messages;

        let (url, requests) = scripted_form_server(vec![
            scripted_tool("plan", "submit_plan", json!({"steps": ["answer"]})),
            scripted_final(),
        ]);
        use_scripted_provider(root.path(), url);
        let summary = run(root.path(), &session.id, "what did the command print")
            .await
            .expect("the next prompt runs");
        assert_eq!(summary.outcome, "completed");

        let after = store.load(&session.id).expect("after");
        assert_resumed(&before, &after, "what did the command print");
        // The planner and the worker both see the result before the prompt.
        let requests = requests.try_iter().collect::<Vec<_>>();
        assert_eq!(requests.len(), 2);
        for request in &requests {
            let input = request["input"].to_string();
            let result = input.find("late output").expect("background result");
            let prompt = input
                .rfind("what did the command print")
                .expect("next prompt");
            assert!(result < prompt, "{input}");
        }
        assert!(project_session_conversation(&after, &[])
            .iter()
            .all(|entry| !entry.render_line().contains("turn_boundary")));
    }
}

/// Starts a run whose first model turn reads a file. The second request is
/// answered by `second`.
fn tool_then(
    second: impl FnOnce(std::net::TcpStream) + Send + 'static,
) -> (String, std::sync::mpsc::Receiver<()>) {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
    listener.set_nonblocking(true).expect("nonblocking");
    let address = listener.local_addr().expect("address");
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let deadline = Instant::now() + RUN_LIMIT;
        let Some((mut stream, _)) = accept_scripted_form_post(&listener, deadline) else {
            return;
        };
        let response = scripted_tool("read", "read_file", json!({"path": "README.md"}));
        let body = format!(
            "data: {}\n\n",
            json!({"type": "response.completed", "response": response})
        );
        stream
            .write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .expect("tool turn");
        drop(stream);
        let Some((stream, _)) = accept_scripted_form_post(&listener, deadline) else {
            return;
        };
        let _ = sender.send(());
        second(stream);
    });
    (format!("http://{address}/v1"), receiver)
}

fn approved_session(root: &Path) -> (SessionStore, String) {
    std::fs::write(root.join("README.md"), "reference").expect("fixture file");
    let store = SessionStore::for_project(root).expect("store");
    let mut session = store.create_session();
    let mut plan = pending_plan("finish work", "finish the approved step");
    plan.approve();
    session.plan = Some(plan);
    store.save(&mut session).expect("approved plan");
    (store, session.id)
}

#[tokio::test]
async fn a_prompt_after_a_run_cancelled_behind_a_tool_result_runs() {
    let root = tempdir().expect("project");
    let (store, session_id) = approved_session(root.path());
    let (release, released) = std::sync::mpsc::channel::<()>();
    let (url, second_request) = tool_then(move |stream| {
        let _ = released.recv_timeout(RUN_LIMIT);
        drop(stream);
    });
    use_scripted_provider(root.path(), url);
    let cancellation = CancellationSignal::new();
    let cancel = cancellation.clone();
    let waiting = std::thread::spawn(move || {
        second_request
            .recv_timeout(RUN_LIMIT)
            .expect("the model was asked after the tool result");
        assert!(cancel.cancel());
    });
    let summary = run_with(
        root.path(),
        &session_id,
        "finish work",
        AgentLoopConfig {
            cancellation: Some(cancellation),
            ..Default::default()
        },
    )
    .await
    .expect("cancelled run");
    waiting.join().expect("cancel thread");
    let _ = release.send(());
    assert_eq!(summary.outcome, "cancelled_by_user");
    let before = store.load(&session_id).expect("cancelled session").messages;

    save_mock_provider(root.path());
    run(root.path(), &session_id, "explore the project")
        .await
        .expect("the next prompt runs");
    assert_resumed(
        &before,
        &store.load(&session_id).expect("after"),
        "explore the project",
    );
}

#[tokio::test]
async fn a_prompt_after_a_provider_error_behind_a_tool_result_runs() {
    use std::io::Write;
    let root = tempdir().expect("project");
    let (store, session_id) = approved_session(root.path());
    let (url, _second_request) = tool_then(|mut stream| {
        let _ = stream.write_all(
            b"HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        );
    });
    use_scripted_provider(root.path(), url);
    let summary = run(root.path(), &session_id, "finish work")
        .await
        .expect("failed run");
    assert!(summary.failure.is_some(), "{summary:?}");
    let before = store.load(&session_id).expect("failed session").messages;

    save_mock_provider(root.path());
    run(root.path(), &session_id, "explore the project")
        .await
        .expect("the next prompt runs");
    assert_resumed(
        &before,
        &store.load(&session_id).expect("after"),
        "explore the project",
    );
}

fn save_mock_provider(root: &Path) {
    let mut config = crate::config::load_nib_config_full(root).expect("config");
    config.llm = mock_config();
    save_nib_config_full(root, &mut config).expect("mock config");
}

fn append_tool_result(store: &SessionStore, session_id: &str) {
    for (role, content) in [
        ("user", "earlier request"),
        ("assistant", "earlier intent"),
        ("tool", "earlier result"),
    ] {
        store
            .try_append_message(session_id, role, content)
            .expect("earlier message");
    }
}

#[test]
fn continuing_a_plan_after_a_tool_result_is_accepted() {
    let (_dir, store, id, plan) = form_store();
    append_tool_result(&store, &id);
    prepare_continue_turn(&store, &id, &plan, "finish work", "run-b").expect("continue");
    let continued = store.load(&id).expect("continued");
    assert_eq!(
        roles(&continued),
        ["user", "assistant", "tool", "assistant", "user"]
    );
    assert!(is_boundary(&continued.messages[3]));
    assert_eq!(
        continued.message_origin(4),
        crate::session::MessageOrigin::RuntimeContinuation
    );
}

#[test]
fn continuing_a_discussion_after_a_tool_result_is_accepted() {
    let (_dir, store, id, plan) = form_store();
    let invocation = legacy_question(&store, &id, &plan);
    crate::session::persist_recovered_form_outcome(
        &store,
        &id,
        invocation,
        &crate::interactive::QuestionFormOutcome::Discussed("explain".to_string()),
    )
    .expect("discussion");
    store
        .record_event(&id, "run_started", json!({"run_id": "run-b"}))
        .expect("admitted run");
    append_tool_result(&store, &id);
    let before = store.load(&id).expect("before").messages.len();
    prepare_discussion_turn(&store, &id, &plan, "finish work", "run-b", invocation)
        .expect("discuss");
    let discussed = store.load(&id).expect("discussed");
    assert_eq!(discussed.messages.len(), before + 2);
    assert!(is_boundary(&discussed.messages[before]));
    assert_eq!(
        discussed.message_origin(before + 1),
        crate::session::MessageOrigin::RuntimeContinuation
    );
}

#[tokio::test]
async fn a_scheduled_run_after_a_late_background_result_runs() {
    let root = tempdir().expect("project");
    initialize_git_repository(root.path());
    save_config(root.path(), &mock_config()).expect("mock config");
    let store = SessionStore::for_project(root.path()).expect("store");
    let session = store.create_session();
    append_tool_result(&store, &session.id);
    let before = store.load(&session.id).expect("before").messages;
    run_with(
        root.path(),
        &session.id,
        "explore the project",
        AgentLoopConfig {
            required_worktree: Some(crate::tools::workspace::SCHEDULED_REASON.to_string()),
            ..Default::default()
        },
    )
    .await
    .expect("the scheduled run starts");
    assert_resumed(
        &before,
        &store.load(&session.id).expect("after"),
        "explore the project",
    );
}

#[test]
fn a_prompt_after_a_user_or_assistant_message_adds_no_boundary() {
    let root = tempdir().expect("project");
    let store = SessionStore::new(root.path());
    let session = store.create_session();
    for prompt in ["first", "second"] {
        prepare_user_turn(&store, &session.id, prompt, root.path()).expect("prompt");
    }
    store
        .try_append_message(&session.id, "assistant", "answer")
        .expect("answer");
    prepare_user_turn(&store, &session.id, "third", root.path()).expect("prompt");
    let stored = store.load(&session.id).expect("stored");
    assert_eq!(roles(&stored), ["user", "user", "assistant", "user"]);
    assert_eq!(stored.messages[2].content, "answer");
}

#[test]
fn an_interrupted_continuation_keeps_its_single_boundary() {
    let root = tempdir().expect("project");
    let store = SessionStore::new(root.path());
    let session = store.create_session();
    append_tool_result(&store, &session.id);
    record_provider_continuation_lifecycle(
        &store,
        &session.id,
        "provider_continuation_opened",
        "prior-run",
    )
    .expect("open continuation");
    assert!(
        reconcile_interrupted_provider_continuation(&store, &session.id).expect("reconciliation")
    );
    prepare_user_turn(&store, &session.id, "next", root.path()).expect("prompt");
    let stored = store.load(&session.id).expect("stored");
    assert_eq!(
        roles(&stored),
        ["user", "assistant", "tool", "assistant", "user"]
    );
    assert!(!stored.messages.iter().any(is_boundary));
}

#[test]
fn a_tool_result_directly_before_a_prompt_is_still_refused() {
    let root = tempdir().expect("project");
    let store = SessionStore::new(root.path());
    let session = store.create_session();
    append_tool_result(&store, &session.id);
    let error = store
        .try_append_message(&session.id, "user", "next")
        .expect_err("the role rule is unchanged");
    assert!(error
        .to_string()
        .contains("invalid session role transition: Some(\"tool\") -> user"));
}

#[test]
fn copy_and_the_session_preview_skip_the_boundary() {
    let root = tempdir().expect("project");
    let store = SessionStore::new(root.path());
    let session = store.create_session();
    append_tool_result(&store, &session.id);
    prepare_user_turn(&store, &session.id, "next", root.path()).expect("prompt");
    let stored = store.load(&session.id).expect("stored");
    assert!(is_boundary(&stored.messages[3]));
    assert_eq!(
        crate::interactive::latest_assistant_output(Some(&stored)).expect("answer to copy"),
        "earlier intent"
    );
    let preview = crate::interactive::InteractiveSessionCandidate::from_session(&stored, "", &[])
        .expect("preview")
        .preview;
    assert!(preview.contains("[tool] earlier result"), "{preview}");
    assert!(!preview.contains("turn_boundary"), "{preview}");
}

// T115: a message that another process saves between a run's tool request and
// the run's own result does not stop the run.

type LateOutcome = (bool, Option<Value>, Option<&'static str>);

fn late_success() -> LateOutcome {
    (true, Some(json!({"stdout": "late output"})), None)
}

fn is_result_of(message: &SessionMessage, marker: &str) -> bool {
    message.role == "tool" && message.content.contains(marker)
}

/// Request, what arrived in between, one boundary for each result that needs
/// it, and the run's own result; each result is saved once.
fn assert_both_results(session: &Session, late: &[&str], own: &str) {
    session
        .validate_message_sequence()
        .expect("valid transcript");
    for marker in late.iter().chain([&own]) {
        assert_eq!(
            session
                .messages
                .iter()
                .filter(|message| is_result_of(message, marker))
                .count(),
            1,
            "{marker}: {:?}",
            session.messages
        );
    }
    let own = session
        .messages
        .iter()
        .position(|message| is_result_of(message, own))
        .expect("own result");
    assert!(is_boundary(&session.messages[own - 1]));
    assert!(is_result_of(
        &session.messages[own - 2],
        late.last().expect("late result")
    ));
    assert_eq!(
        session.message_origin(own),
        crate::session::MessageOrigin::ToolOutput
    );
    assert_eq!(
        session.message_origin(own - 1),
        crate::session::MessageOrigin::Unknown
    );
}

async fn wait_for_file(path: std::path::PathBuf) {
    tokio::time::timeout(RUN_LIMIT, async {
        while !path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("signal file");
}

/// The command runs until the late results are saved.
async fn assert_results_during_a_command_are_kept(outcomes: Vec<LateOutcome>) {
    let root = tempdir().expect("project");
    let (store, session_id) = approved_session(root.path());
    let (url, requests) = scripted_form_server(vec![
        scripted_tool(
            "command",
            "run_terminal",
            json!({
                "command": "touch started; until [ -e release ]; do sleep 0.1; done; printf 'active %s' output",
                "affected_paths": ["."],
            }),
        ),
        scripted_final(),
    ]);
    use_scripted_provider(root.path(), url);
    let late = async {
        wait_for_file(root.path().join("started")).await;
        for (index, outcome) in outcomes.iter().enumerate() {
            deliver_background_result(
                &store,
                &session_id,
                root.path(),
                &format!("task-{index}"),
                outcome.clone(),
            )
            .expect("late result");
        }
        std::fs::write(root.path().join("release"), "").expect("release");
    };
    let (summary, ()) = tokio::join!(run(root.path(), &session_id, "finish work"), late);
    let summary = summary.expect("the run continues");
    assert_eq!(summary.outcome, "completed");
    let stored = store.load(&session_id).expect("stored");
    let markers = (0..outcomes.len())
        .map(|index| format!("execution-task-{index}"))
        .collect::<Vec<_>>();
    let markers = markers.iter().map(String::as_str).collect::<Vec<_>>();
    assert_both_results(&stored, &markers, "active output");

    // The run's own result goes back in the same turn.
    let requests = requests.try_iter().collect::<Vec<_>>();
    assert_eq!(requests.len(), 2);
    assert!(requests[1]["input"].to_string().contains("active output"));

    // A rebuilt context holds the results in their stored order.
    let (url, requests) = scripted_form_server(vec![
        scripted_tool("plan", "submit_plan", json!({"steps": ["answer"]})),
        scripted_final(),
    ]);
    use_scripted_provider(root.path(), url);
    run(root.path(), &session_id, "next prompt")
        .await
        .expect("next prompt");
    let requests = requests.try_iter().collect::<Vec<_>>();
    assert_eq!(requests.len(), 2);
    for request in requests {
        let input = request["input"].to_string();
        let late = input.find("late output").expect("late result");
        let own = input.find("active output").expect("own result");
        assert!(late < own, "{input}");
    }
}

#[tokio::test]
async fn a_background_result_during_a_command_keeps_both_results() {
    assert_results_during_a_command_are_kept(vec![late_success()]).await;
}

#[tokio::test]
async fn a_failed_background_command_during_a_command_keeps_both_results() {
    assert_results_during_a_command_are_kept(vec![(
        false,
        None,
        Some("late output: exit status 7"),
    )])
    .await;
}

#[tokio::test]
async fn a_cancelled_background_command_during_a_command_keeps_both_results() {
    assert_results_during_a_command_are_kept(vec![(
        false,
        None,
        Some("late output: cancelled by user"),
    )])
    .await;
}

#[tokio::test]
async fn two_background_results_during_a_command_are_kept() {
    assert_results_during_a_command_are_kept(vec![late_success(), late_success()]).await;
}

/// Delivers a background result while the user is asked, then agrees.
struct LateResultWhileAsking {
    store: SessionStore,
    session_id: String,
    root: std::path::PathBuf,
    asked: AtomicUsize,
}

impl LateResultWhileAsking {
    fn new(store: &SessionStore, session_id: &str, root: &Path) -> Arc<Self> {
        Arc::new(Self {
            store: store.clone(),
            session_id: session_id.to_string(),
            root: root.to_path_buf(),
            asked: AtomicUsize::new(0),
        })
    }

    fn deliver(&self) {
        assert_eq!(self.asked.fetch_add(1, Ordering::SeqCst), 0, "asked once");
        deliver_background_result(
            &self.store,
            &self.session_id,
            &self.root,
            "task-1",
            late_success(),
        )
        .expect("late result");
    }
}

#[async_trait::async_trait]
impl ApprovalHandler for LateResultWhileAsking {
    async fn handle_approval(&self, _call: &ToolCall, _level: PermissionLevel) -> ApprovalDecision {
        self.deliver();
        ApprovalDecision::granted_user()
    }
}

#[async_trait::async_trait]
impl QuestionHandler for LateResultWhileAsking {
    async fn ask(&self, _question: &str, options: &[String]) -> Result<String, String> {
        self.deliver();
        Ok(options[0].clone())
    }
}

#[tokio::test]
async fn a_background_result_during_an_approval_keeps_both_results() {
    let root = tempdir().expect("project");
    let (store, session_id) = approved_session(root.path());
    let (url, _requests) = scripted_form_server(vec![
        scripted_tool(
            "command",
            "run_terminal",
            json!({
                "command": "printf x >> executions; printf 'active output'",
                "affected_paths": ["."],
            }),
        ),
        scripted_final(),
    ]);
    use_scripted_provider(root.path(), url);
    let approval = LateResultWhileAsking::new(&store, &session_id, root.path());
    let summary = tokio::time::timeout(
        RUN_LIMIT,
        run_agent_loop(
            root.path().to_path_buf(),
            &session_id,
            "finish work",
            AgentLoopConfig {
                max_steps: 6,
                approval_handler: Some(approval.clone()),
                ..Default::default()
            },
        ),
    )
    .await
    .expect("bounded run");
    assert_eq!(approval.asked.load(Ordering::SeqCst), 1);
    assert_eq!(
        std::fs::read_to_string(root.path().join("executions")).expect("command ran"),
        "x"
    );
    assert_eq!(summary.expect("the run continues").outcome, "completed");
    assert_both_results(
        &store.load(&session_id).expect("stored"),
        &["late output"],
        "active output",
    );
}

#[tokio::test]
async fn a_background_result_during_a_question_keeps_the_answer() {
    let root = tempdir().expect("project");
    let (store, session_id) = approved_session(root.path());
    let (url, _requests) = scripted_form_server(vec![
        scripted_tool(
            "question",
            "ask_question",
            json!({"question": "Which mode?", "options": ["fast", "full"]}),
        ),
        scripted_final(),
    ]);
    use_scripted_provider(root.path(), url);
    let handler = LateResultWhileAsking::new(&store, &session_id, root.path());
    let summary = run_with(
        root.path(),
        &session_id,
        "finish work",
        AgentLoopConfig {
            question_handler: Some(handler.clone()),
            ..Default::default()
        },
    )
    .await;
    assert_eq!(handler.asked.load(Ordering::SeqCst), 1);
    let stored = store.load(&session_id).expect("stored");
    assert_eq!(
        stored.clarifications[0].status,
        ClarificationStatus::Answered,
        "{summary:?}"
    );
    assert_eq!(summary.expect("the run continues").outcome, "completed");
    assert_both_results(&stored, &["late output"], "Which mode?");
}

#[test]
fn a_tool_result_directly_after_a_tool_result_is_still_refused() {
    let root = tempdir().expect("project");
    let store = SessionStore::new(root.path());
    let session = store.create_session();
    append_tool_result(&store, &session.id);
    let error = store
        .try_append_message(&session.id, "tool", "second")
        .expect_err("the role rule is unchanged");
    assert!(error
        .to_string()
        .contains("invalid session role transition: Some(\"tool\") -> tool"));
}
