use async_trait::async_trait;
use chrono::Utc;
use nib::agent::r#loop::{run_agent_loop, AgentLoopConfig, AgentRunSummary, QuestionHandler};
use nib::agent::state::AgentState;
use nib::config::{
    save_nib_config_full, DaemonsConfig, ExecutionConfig, LlmConfig, McpServerEntry, NibConfig,
    ProfileConfig, ProfilesConfig, ProviderEntry,
};
use nib::context::compression::{maybe_compress_session, CompressionReport};
use nib::context::skills::render_skill_content;
use nib::context::{assemble_profile_context, load_agents_md, select_profile_skills};
use nib::integrations::mcp::McpManager;
use nib::llm::{
    LlmClient, LlmErrorClass, LlmErrorPhase, LlmRequest, LlmResponse, RetryDisposition, StreamEvent,
};
use nib::profile::ProfileRegistry;
use nib::session::memory::MemoryStore;
use nib::session::{
    MessageOrigin, Plan, PlanStep, Session, SessionError, SessionStore, VerificationAuthority,
    VerificationExpectedOutcome, VerificationObligation, VerificationStatus,
};
#[cfg(target_os = "linux")]
use nib::tools::delegation::get_subagent_record;
use nib::tools::delegation::{write_subagent_record, SubagentRecord};
use nib::tools::executor::ApprovalHandler;
use nib::tools::models::{ApprovalDecision, PermissionLevel, ToolCall};
use nib::tools::ToolExecutor;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tempfile::{tempdir, TempDir};

const T041_T040_BASELINE_REVISION: &str = "c64f953";

fn mock_llm_config(context_length: usize) -> LlmConfig {
    LlmConfig {
        active_provider: Some("mock".to_string()),
        providers: HashMap::from([(
            "mock".to_string(),
            ProviderEntry {
                model: "mock-model".to_string(),
                api_key: None,
                api_keys: Vec::new(),
                base_url: None,
                ..ProviderEntry::default()
            },
        )]),
        context_length,
    }
}

fn mock_runtime_config() -> NibConfig {
    NibConfig {
        llm: mock_llm_config(128_000),
        daemons: DaemonsConfig {
            cron_enabled: false,
            curator_enabled: false,
            ..Default::default()
        },
        ..Default::default()
    }
}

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

fn git_repository() -> TempDir {
    let directory = tempdir().expect("tempdir");
    initialize_git_repository(directory.path());
    directory
}

/// The fixture repository in a folder called `name`.
fn named_git_repository(name: &str) -> (TempDir, PathBuf) {
    let directory = tempdir().expect("tempdir");
    let root = directory.path().join(name);
    std::fs::create_dir(&root).expect("named project folder");
    initialize_git_repository(&root);
    let root = root.canonicalize().expect("real project folder");
    (directory, root)
}

fn initialize_git_repository(root: &Path) {
    git(root, &["init", "-q"]);
    git(root, &["config", "user.email", "nib-e2e@example.invalid"]);
    git(root, &["config", "user.name", "nib e2e"]);
    git(root, &["config", "core.autocrlf", "false"]);
    std::fs::write(root.join(".gitignore"), ".nib/\n").expect("gitignore");
    std::fs::write(
        root.join("AGENTS.md"),
        "Runtime fixture rule: preserve the physical verification record.\n",
    )
    .expect("agents fixture");
    std::fs::write(root.join("note.txt"), "old\n").expect("note fixture");
    std::fs::create_dir_all(root.join("src")).expect("source directory");
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"nib-runtime-e2e-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("cargo fixture");
    std::fs::write(
        root.join("src/lib.rs"),
        "pub fn answer() -> u32 {\n    41\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n\n    #[test]\n    fn answer_is_verified() {\n        assert_eq!(answer(), 42);\n    }\n}\n",
    )
    .expect("rust fixture");
    git(
        root,
        &[
            "add",
            ".gitignore",
            "AGENTS.md",
            "Cargo.toml",
            "note.txt",
            "src/lib.rs",
        ],
    );
    git(root, &["commit", "-qm", "initial fixture"]);
}

fn tool_call(root: &Path, name: &str, arguments: Value) -> ToolCall {
    ToolCall {
        invocation_id: nib::tools::ToolInvocationId::new(),
        tool_name: name.to_string(),
        arguments,
        session_id: None,
        project_root: Some(root.to_path_buf()),
    }
}

fn assert_trace_contains_in_order(trace: &[String], expected: &[&str]) {
    let mut cursor = 0;
    for state in trace {
        if cursor < expected.len() && state == expected[cursor] {
            cursor += 1;
        }
    }
    assert_eq!(
        cursor,
        expected.len(),
        "trace did not contain {expected:?} in order: {trace:?}"
    );
}

fn serve_responses_sequence(responses: Vec<Value>) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Responses fixture listener");
    let address = listener.local_addr().expect("Responses fixture address");
    let (request_tx, request_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for response in responses {
            let (mut stream, request) =
                accept_fixture_post(&listener, "Responses fixture connection");
            request_tx
                .send(String::from_utf8_lossy(&request).into_owned())
                .expect("capture Responses fixture request");
            let body = format!(
                "data: {}\n\n",
                json!({"type": "response.completed", "response": response})
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("Responses fixture response");
        }
    });
    (format!("http://{address}/v1"), request_rx)
}

fn serve_malformed_responses_stream_once() -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("malformed Responses listener");
    let address = listener.local_addr().expect("malformed Responses address");
    let (request_tx, request_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, request) =
            accept_fixture_post(&listener, "malformed Responses fixture connection");
        request_tx
            .send(String::from_utf8_lossy(&request).into_owned())
            .expect("capture malformed Responses fixture request");
        let body = "data: {not-json}\n\n";
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        stream
            .write_all(response.as_bytes())
            .expect("malformed Responses fixture response");
    });
    (format!("http://{address}/v1"), request_rx)
}

fn failure_fixture_tool_turn(id: &str, calls: Vec<(&str, Value)>) -> Value {
    json!({
        "id": format!("response-{id}"),
        "status": "completed",
        "output": calls.into_iter().enumerate().map(|(index, (name, arguments))| json!({
            "type": "function_call",
            "status": "completed",
            "call_id": format!("private-{id}-{index}"),
            "name": name,
            "arguments": arguments.to_string(),
        })).collect::<Vec<_>>(),
    })
}

fn failure_fixture_text_turn() -> Value {
    json!({
        "id": "response-final",
        "status": "completed",
        "output": [{
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [{"type": "output_text", "text": "The approved step is complete."}],
        }],
    })
}

fn answer_fixture_text_turn(text: &str) -> Value {
    json!({
        "id": "response-answer-only",
        "status": "completed",
        "output": [{
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [{"type": "output_text", "text": text}],
        }],
    })
}

fn answer_fixture_refusal_turn() -> Value {
    json!({
        "id": "response-answer-refusal",
        "status": "completed",
        "output": [{
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [{"type": "refusal", "refusal": "fixture refusal"}],
        }],
    })
}

fn answer_fixture_planner_turn() -> Value {
    failure_fixture_tool_turn(
        "answer-planner",
        vec![("submit_plan", json!({"steps": ["Answer the request"]}))],
    )
}

fn configure_answer_fixture(
    root: &Path,
    base_url: &str,
    answer_only: bool,
    project_requires_planning: bool,
) {
    let mut config = mock_runtime_config();
    config.agent.answer_only = answer_only;
    config.execution.provider = "internal".to_string();
    config.execution.plan_mode = project_requires_planning;
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers = HashMap::from([(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url.to_string()),
            api: Some(nib::config::LlmApiMode::Responses),
            ..Default::default()
        },
    )]);
    save_nib_config_full(root, &mut config).expect("answer fixture config");
}

fn answer_resource_event(session: &Session) -> &Value {
    &session
        .events
        .iter()
        .rev()
        .find(|event| event.kind == "agent_resource_usage")
        .expect("persisted resource evidence")
        .details
}

async fn run_answer_fixture(
    root: &Path,
    responses: Vec<Value>,
    answer_only: bool,
    project_requires_planning: bool,
    session_id: &str,
    goal: &str,
) -> (AgentRunSummary, Session, Vec<Value>) {
    let (base_url, request_rx) = serve_responses_sequence(responses);
    configure_answer_fixture(root, &base_url, answer_only, project_requires_planning);
    let store = SessionStore::for_project(root).expect("answer fixture store");
    store.create_session_with_id(session_id);
    let summary = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        run_agent_loop(
            root.to_path_buf(),
            session_id,
            goal,
            AgentLoopConfig {
                max_steps: 8,
                interactive_request: true,
                auto_approve: true,
                ..Default::default()
            },
        ),
    )
    .await
    .expect("bounded answer fixture")
    .expect("answer fixture run");
    let persisted = store.load(session_id).expect("answer fixture session");
    let requests = request_rx
        .try_iter()
        .map(|request| captured_json_body(&request))
        .collect();
    (summary, persisted, requests)
}

fn response_tool_names(request: &Value) -> Vec<&str> {
    request["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|tool| tool.get("name").and_then(Value::as_str))
        .collect()
}

#[tokio::test]
async fn answer_only_success_uses_one_generation_and_no_executable_resources() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![answer_fixture_text_turn("The fixture answer is forty-two.")],
        true,
        false,
        "answer-only-success",
        "What is the fixture answer?",
    )
    .await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.steps_taken, 1);
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(
        summary.last_message.as_deref(),
        Some("The fixture answer is forty-two.")
    );
    assert_eq!(requests.len(), 1);
    assert_eq!(response_tool_names(&requests[0]), ["request_plan"]);
    assert_eq!(requests[0]["tools"][0]["strict"], true);
    assert!(persisted.plan.is_none());
    assert!(persisted.tool_calls.is_empty());
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "answer_route_started")
            .count(),
        1
    );
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "answer_route_completed")
            .count(),
        1
    );
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "answer_route_fallback"));
    let resources = answer_resource_event(&persisted);
    assert_eq!(resources["generation_requests"], 1);
    assert_eq!(resources["tool_attempts"], 0);
    assert_eq!(resources["compression_requests"], 0);
    assert_eq!(resources["repeated_questions"], 0);
    assert!(resources["approximate_context_tokens_total"]
        .as_u64()
        .is_some_and(|tokens| tokens > 0));
}

#[tokio::test]
async fn conversational_help_uses_the_answer_route_and_current_project_context() {
    let root = git_repository();
    std::fs::write(
        root.path().join("README.md"),
        "# Example\n\nA repository for answer-route help.\n",
    )
    .expect("README");
    std::fs::write(
        root.path().join("Taskfile.yml"),
        "tasks:\n  check:\n    desc: Run the example check\n",
    )
    .expect("Taskfile");
    let answer = "I can help with this repository. Use task check for its checks.";
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![answer_fixture_text_turn(answer)],
        true,
        false,
        "conversational-help",
        "help",
    )
    .await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.last_message.as_deref(), Some(answer));
    assert_eq!(summary.tool_call_count, 0);
    assert!(persisted.plan.is_none());
    assert!(persisted.tool_calls.is_empty());
    assert_eq!(requests.len(), 1);
    assert_eq!(response_tool_names(&requests[0]), ["request_plan"]);
    let request = requests[0].to_string();
    assert!(request.contains("A repository for answer-route help"));
    assert!(request.contains("task check: Run the example check"));
    assert!(request.contains("/status"));
}

#[tokio::test]
async fn answer_only_request_plan_falls_back_once_to_the_normal_planner() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![
            failure_fixture_tool_turn("request-normal-plan", vec![("request_plan", json!({}))]),
            answer_fixture_planner_turn(),
            answer_fixture_text_turn("Normal planning completed the answer."),
        ],
        true,
        false,
        "answer-only-action-fallback",
        "Inspect the project and answer from the result.",
    )
    .await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.steps_taken, 3);
    assert_eq!(requests.len(), 3);
    assert_eq!(response_tool_names(&requests[0]), ["request_plan"]);
    assert_eq!(response_tool_names(&requests[1]), ["submit_plan"]);
    assert!(response_tool_names(&requests[2]).contains(&"read_file"));
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "answer_route_fallback")
            .count(),
        1
    );
    assert!(persisted.events.iter().any(|event| {
        event.kind == "answer_route_completed"
            && event.details["outcome"] == "fallback"
            && event.details["reason"] == "request_plan"
    }));
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "plan_generated"));
    assert!(!persisted
        .tool_calls
        .iter()
        .any(|record| record.tool_name.as_deref() == Some("request_plan")));
    let resources = answer_resource_event(&persisted);
    assert_eq!(resources["generation_requests"], 3);
    assert_eq!(resources["tool_attempts"], 0);
}

#[tokio::test]
async fn answer_only_refusal_is_one_unsupported_fallback_before_normal_planning() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![
            answer_fixture_refusal_turn(),
            answer_fixture_planner_turn(),
            answer_fixture_text_turn("Fallback answer."),
        ],
        true,
        false,
        "answer-only-refusal-fallback",
        "Answer the fixture request.",
    )
    .await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(requests.len(), 3);
    let fallbacks = persisted
        .events
        .iter()
        .filter(|event| event.kind == "answer_route_fallback")
        .collect::<Vec<_>>();
    assert_eq!(fallbacks.len(), 1);
    assert_eq!(fallbacks[0].details["reason"], "model_refusal");
    assert!(persisted.events.iter().any(|event| {
        event.kind == "answer_route_completed"
            && event.details["outcome"] == "fallback"
            && event.details["reason"] == "model_refusal"
    }));
    assert_eq!(answer_resource_event(&persisted)["generation_requests"], 3);
}

#[tokio::test]
async fn malformed_answer_only_control_reports_failure_without_invoking_the_planner() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![failure_fixture_tool_turn(
            "malformed-request-plan",
            vec![("request_plan", json!({"unexpected": true}))],
        )],
        true,
        false,
        "answer-only-malformed",
        "Answer or request a plan.",
    )
    .await;

    assert_eq!(summary.outcome, "answer_only_failed");
    assert!(summary.is_failure());
    assert_eq!(
        summary.failure.as_ref().unwrap().class,
        LlmErrorClass::Protocol
    );
    assert_eq!(requests.len(), 1);
    assert!(persisted.plan.is_none());
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "answer_route_fallback"));
    assert_eq!(answer_resource_event(&persisted)["generation_requests"], 1);
}

#[tokio::test]
async fn answer_only_transport_failure_reports_once_without_invoking_the_planner() {
    let root = git_repository();
    let (base_url, request_rx) = serve_malformed_responses_stream_once();
    configure_answer_fixture(root.path(), &base_url, true, false);
    let store = SessionStore::for_project(root.path()).expect("transport failure store");
    let session = store.create_session_with_id("answer-only-transport-failure");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "Answer the fixture request.",
        AgentLoopConfig {
            max_steps: 8,
            interactive_request: true,
            ..Default::default()
        },
    )
    .await
    .expect("answer-only transport failure reconciles");
    let persisted = store.load(&session.id).expect("transport failure session");
    let requests = request_rx.try_iter().collect::<Vec<_>>();

    assert_eq!(summary.outcome, "answer_only_failed");
    assert!(summary.is_failure());
    assert_eq!(requests.len(), 1);
    assert!(persisted.plan.is_none());
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "answer_route_fallback"));
    let completed = persisted
        .events
        .iter()
        .find(|event| event.kind == "answer_route_completed")
        .expect("failed route terminal event");
    assert_eq!(completed.details["reason"], "transport_failed");
    assert_eq!(answer_resource_event(&persisted)["generation_requests"], 1);
}

#[tokio::test]
async fn active_unrelated_plan_survives_an_information_answer() {
    let root = git_repository();
    let (base_url, request_rx) = serve_responses_sequence(vec![answer_fixture_text_turn("Four.")]);
    configure_answer_fixture(root.path(), &base_url, true, false);
    let store = SessionStore::for_project(root.path()).expect("active plan store");
    let mut session = store.create_session_with_id("answer-only-active-plan");
    let plan = Plan::new(
        "unrelated existing work",
        vec![PlanStep {
            description: "Preserve this exact pending step".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: Vec::new(),
            content_generation: 0,
        }],
    );
    session.plan = Some(plan);
    store.save(&mut session).expect("active plan fixture");
    let expected_plan = serde_json::to_value(session.plan.as_ref().unwrap()).unwrap();

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "What is two plus two?",
        AgentLoopConfig {
            interactive_request: true,
            ..Default::default()
        },
    )
    .await
    .expect("information answer");
    let persisted = store.load(&session.id).expect("active plan session");

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.last_message.as_deref(), Some("Four."));
    assert_eq!(
        serde_json::to_value(persisted.plan.as_ref().unwrap()).unwrap(),
        expected_plan
    );
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "answer_route_started"));
    assert!(!persisted
        .events
        .iter()
        .any(|event| matches!(event.kind.as_str(), "plan_invalidated" | "plan_generated")));
    let resources = answer_resource_event(&persisted);
    assert_eq!(resources["generation_requests"], 1);
    assert_eq!(resources["tool_attempts"], 0);
    assert_eq!(request_rx.try_iter().count(), 1);
}

#[tokio::test]
async fn default_mutation_plan_gate_allows_direct_answer() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![answer_fixture_text_turn("Direct answer.")],
        true,
        true,
        "answer-only-project-planning",
        "What is the answer?",
    )
    .await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(requests.len(), 1);
    assert_eq!(response_tool_names(&requests[0]), ["request_plan"]);
    assert!(persisted.plan.is_none());
    assert!(persisted.tool_calls.is_empty());
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "answer_route_completed"));
}

#[tokio::test]
async fn disabled_answer_route_still_uses_planning() {
    let root = git_repository();
    let (summary, persisted, requests) = run_answer_fixture(
        root.path(),
        vec![
            answer_fixture_planner_turn(),
            answer_fixture_text_turn("Planned answer."),
        ],
        false,
        true,
        "answer-only-disabled-default",
        "Answer through required planning.",
    )
    .await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(requests.len(), 2);
    assert_eq!(response_tool_names(&requests[0]), ["submit_plan"]);
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind.starts_with("answer_route_")));
    assert_eq!(answer_resource_event(&persisted)["generation_requests"], 2);
}

#[tokio::test]
async fn caller_plan_mode_bypasses_answer_only() {
    let root = git_repository();
    let (base_url, request_rx) = serve_responses_sequence(vec![answer_fixture_planner_turn()]);
    configure_answer_fixture(root.path(), &base_url, true, false);
    let store = SessionStore::for_project(root.path()).expect("plan-mode store");
    let session = store.create_session_with_id("answer-only-caller-plan-mode");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "Prepare a plan for this request.",
        AgentLoopConfig {
            max_steps: 8,
            mode: "plan".to_string(),
            interactive_request: true,
            ..Default::default()
        },
    )
    .await
    .expect("caller-required planning completes");
    let persisted = store.load(&session.id).expect("plan-mode session");
    let requests = request_rx
        .try_iter()
        .map(|request| captured_json_body(&request))
        .collect::<Vec<_>>();

    assert_eq!(summary.outcome, "plan_ready");
    assert_eq!(requests.len(), 1);
    assert_eq!(response_tool_names(&requests[0]), ["submit_plan"]);
    assert!(persisted.plan.is_some());
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind.starts_with("answer_route_")));
    assert_eq!(answer_resource_event(&persisted)["generation_requests"], 1);
}

#[tokio::test]
async fn identical_fixture_inputs_record_baseline_and_candidate_resource_counters() {
    assert_eq!(T041_T040_BASELINE_REVISION, "c64f953");
    let goal = "What is the fixture answer?";
    let baseline_root = git_repository();
    let (_, baseline, baseline_requests) = run_answer_fixture(
        baseline_root.path(),
        vec![
            answer_fixture_planner_turn(),
            answer_fixture_text_turn("The fixture answer is forty-two."),
        ],
        false,
        false,
        "answer-resource-baseline",
        goal,
    )
    .await;
    let candidate_root = git_repository();
    let (_, candidate, candidate_requests) = run_answer_fixture(
        candidate_root.path(),
        vec![answer_fixture_text_turn("The fixture answer is forty-two.")],
        true,
        false,
        "answer-resource-candidate",
        goal,
    )
    .await;

    let baseline_resources = answer_resource_event(&baseline);
    let candidate_resources = answer_resource_event(&candidate);
    assert_eq!(baseline_requests.len(), 2);
    assert_eq!(candidate_requests.len(), 1);
    assert_eq!(baseline_resources["generation_requests"], 2);
    assert_eq!(candidate_resources["generation_requests"], 1);
    for field in [
        "tool_attempts",
        "compression_requests",
        "repeated_questions",
    ] {
        assert_eq!(baseline_resources[field], 0, "baseline {field}");
        assert_eq!(candidate_resources[field], 0, "candidate {field}");
    }
    for resource in [baseline_resources, candidate_resources] {
        assert!(resource["approximate_context_tokens_total"]
            .as_u64()
            .is_some_and(|tokens| tokens > 0));
        assert!(resource["approximate_context_tokens_max"]
            .as_u64()
            .is_some_and(|tokens| tokens > 0));
    }
}

async fn run_failure_fixture(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
) -> (AgentRunSummary, Session, Vec<Value>) {
    run_failure_fixture_with_obligations(root, responses, question_handler, Vec::new()).await
}

async fn run_failure_fixture_with_obligations(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
) -> (AgentRunSummary, Session, Vec<Value>) {
    run_failure_fixture_with_obligations_and_max_steps(
        root,
        responses,
        question_handler,
        verification_obligations,
        16,
    )
    .await
}

async fn run_failure_fixture_with_obligations_and_max_steps(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
    max_steps: u32,
) -> (AgentRunSummary, Session, Vec<Value>) {
    let (summary, session, requests, _) =
        run_failure_fixture_with_obligations_and_max_steps_and_stream(
            root,
            responses,
            question_handler,
            verification_obligations,
            max_steps,
        )
        .await;
    (summary, session, requests)
}

async fn run_failure_fixture_with_obligations_and_max_steps_and_stream(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
    max_steps: u32,
) -> (AgentRunSummary, Session, Vec<Value>, Vec<StreamEvent>) {
    run_failure_fixture_with_approver(
        root,
        responses,
        question_handler,
        verification_obligations,
        max_steps,
        None,
    )
    .await
}

/// Like the plain fixture, with an approval handler for the actions that
/// always ask (for example edits to AGENTS.md, T080 phase 3).
async fn run_failure_fixture_with_approver(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
    max_steps: u32,
    approval_handler: Option<Arc<dyn ApprovalHandler>>,
) -> (AgentRunSummary, Session, Vec<Value>, Vec<StreamEvent>) {
    run_failure_fixture_with_goal(
        root,
        responses,
        question_handler,
        verification_obligations,
        max_steps,
        approval_handler,
        "resourceful failure fixture",
    )
    .await
}

async fn run_failure_fixture_with_goal(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
    max_steps: u32,
    approval_handler: Option<Arc<dyn ApprovalHandler>>,
    goal: &str,
) -> (AgentRunSummary, Session, Vec<Value>, Vec<StreamEvent>) {
    let (summary, session, requests, events) = try_run_failure_fixture_with_goal(
        root,
        responses,
        question_handler,
        verification_obligations,
        max_steps,
        approval_handler,
        goal,
    )
    .await;
    (
        summary.expect("failure fixture run"),
        session,
        requests,
        events,
    )
}

async fn try_run_failure_fixture_with_goal(
    root: &Path,
    responses: Vec<Value>,
    question_handler: Option<Arc<dyn QuestionHandler>>,
    verification_obligations: Vec<VerificationObligation>,
    max_steps: u32,
    approval_handler: Option<Arc<dyn ApprovalHandler>>,
    goal: &str,
) -> (
    Result<AgentRunSummary, String>,
    Session,
    Vec<Value>,
    Vec<StreamEvent>,
) {
    let (base_url, request_rx) = serve_responses_sequence(responses);
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(128);
    let stream_collector = tokio::spawn(async move {
        let mut events = Vec::new();
        while let Some(event) = stream_rx.recv().await {
            events.push(event);
        }
        events
    });
    let mut config = mock_runtime_config();
    config.execution.provider = "internal".to_string();
    // A test that asked for worktree sessions keeps them (T080 phase 5c).
    if let Ok(existing) = nib::config::load_nib_config_full(root) {
        config.execution.workspace = existing.execution.workspace;
        config.revision = existing.revision;
    }
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers = HashMap::from([(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            ..Default::default()
        },
    )]);
    save_nib_config_full(root, &mut config).expect("failure fixture config");
    let store = SessionStore::for_project(root).expect("failure fixture store");
    let mut session = store.create_session_with_id("resourceful-failure-fixture");
    let mut plan = Plan::new(
        goal,
        vec![PlanStep {
            description: "Inspect and resolve the requested issue".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations,
            content_generation: 0,
        }],
    );
    plan.approve();
    session.plan = Some(plan);
    store.save(&mut session).expect("approved fixture plan");
    let summary = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        run_agent_loop(
            root.to_path_buf(),
            &session.id,
            goal,
            AgentLoopConfig {
                max_steps,
                auto_approve: true,
                question_handler,
                approval_handler,
                stream_tx: Some(stream_tx),
                ..Default::default()
            },
        ),
    )
    .await
    .expect("bounded failure fixture");
    let persisted = store.load(&session.id).expect("failure fixture evidence");
    persisted
        .validate_message_sequence()
        .expect("valid fixture transcript");
    let requests = request_rx
        .try_iter()
        .map(|request| captured_json_body(&request))
        .collect();
    let stream_events = stream_collector.await.expect("stream collector");
    (summary, persisted, requests, stream_events)
}

/// Sessions work in their own worktree (T080 phase 5c makes in place the
/// default); for tests about worktree isolation.
fn use_worktree_sessions(root: &Path) {
    let mut config = NibConfig::default();
    config.execution.workspace = "worktree".to_string();
    save_nib_config_full(root, &mut config).expect("worktree sessions config");
}

fn approved_mock_session(root: &Path, goal: &str, context_length: usize) -> (SessionStore, String) {
    let mut config = mock_runtime_config();
    config.llm.context_length = context_length;
    config.execution.provider = "internal".to_string();
    save_nib_config_full(root, &mut config).expect("mock fixture config");
    let store = SessionStore::for_project(root).expect("fixture store");
    let mut session = store.create_session();
    let mut plan = Plan::new(
        goal,
        vec![PlanStep {
            description: "Perform the instruction-sensitive work".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: Vec::new(),
            content_generation: 0,
        }],
    );
    plan.approve();
    session.plan = Some(plan);
    store.save(&mut session).expect("approved fixture plan");
    (store, session.id)
}

fn required_check(command: &str) -> VerificationObligation {
    required_terminal_check(
        "required-check",
        "run the required verification command",
        command,
        vec![".".to_string()],
    )
}

fn required_terminal_check(
    id: &str,
    description: &str,
    command: &str,
    affected_paths: Vec<String>,
) -> VerificationObligation {
    VerificationObligation::pending_tool(
        id,
        description,
        affected_paths.clone(),
        "run_terminal",
        json!({"command": command, "affected_paths": affected_paths}),
        nib::session::VerificationExpectedOutcome::Success,
    )
    .expect("valid terminal verification contract")
}

#[tokio::test]
async fn premature_completion_with_required_verification_gets_a_corrective_turn() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_text_turn(),
        failure_fixture_tool_turn(
            "verification-passes-after-rejected-completion",
            vec![(
                "run_terminal",
                json!({
                    "command": "true",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, requests, stream_events) =
        run_failure_fixture_with_obligations_and_max_steps_and_stream(
            root.path(),
            responses,
            None,
            vec![required_check("true")],
            16,
        )
        .await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 1);
    assert_eq!(requests.len(), 3);
    let corrective_request = requests[1].to_string();
    assert!(corrective_request.contains("required_verification_unresolved"));
    assert!(corrective_request.contains("required-check"));
    assert_eq!(
        stream_events
            .iter()
            .filter(|event| matches!(event, StreamEvent::Content(_)))
            .count(),
        1,
        "the rejected completion must not be projected to observers"
    );
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert!(plan.is_complete());
    assert_eq!(
        plan.steps[0].verification_obligations[0].status,
        VerificationStatus::Passed
    );
    assert!(persisted.events.iter().any(|event| {
        event.kind == "step_completion_rejected"
            && event.details["reason"] == "required_verification_unresolved"
    }));
    assert!(persisted.events.iter().any(|event| {
        event.kind == "reconciliation"
            && event.details["outcome"] == "verification_recovery"
            && event.details["continue"] == true
    }));
}

#[tokio::test]
async fn repeated_premature_completion_stops_at_the_turn_bound() {
    let root = git_repository();
    let responses = vec![failure_fixture_text_turn(), failure_fixture_text_turn()];

    let (summary, persisted, requests) = run_failure_fixture_with_obligations_and_max_steps(
        root.path(),
        responses,
        None,
        vec![required_check("true")],
        2,
    )
    .await;

    assert_eq!(summary.outcome, "required_verification_unresolved");
    assert!(summary.is_failure());
    assert_eq!(requests.len(), 2);
    let reconciliation = persisted
        .events
        .iter()
        .filter(|event| {
            event.kind == "reconciliation"
                && matches!(
                    event.details["outcome"].as_str(),
                    Some("verification_recovery" | "required_verification_unresolved")
                )
        })
        .collect::<Vec<_>>();
    assert_eq!(reconciliation.len(), 2);
    assert_eq!(
        reconciliation[0].details["outcome"],
        "verification_recovery"
    );
    assert_eq!(reconciliation[0].details["continue"], true);
    assert_eq!(
        reconciliation[1].details["outcome"],
        "required_verification_unresolved"
    );
    assert_eq!(reconciliation[1].details["continue"], false);
    assert_eq!(
        persisted.plan.as_ref().expect("persisted plan").steps[0].status,
        "Blocked"
    );
}

#[tokio::test]
async fn unrelated_success_cannot_clear_a_failed_required_verification() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "verification-fails",
            vec![(
                "run_terminal",
                json!({
                    "command": "exit 7",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "unrelated-read",
            vec![("read_file", json!({"path": "note.txt"}))],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, _) = run_failure_fixture_with_obligations_and_max_steps(
        root.path(),
        responses,
        None,
        vec![required_check("exit 7")],
        3,
    )
    .await;

    assert_eq!(summary.outcome, "required_verification_unresolved");
    assert!(summary.is_failure());
    assert_eq!(summary.tool_call_count, 2);
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert_eq!(plan.steps[0].status, "Blocked");
    assert_eq!(
        plan.steps[0].verification_obligations[0].status,
        VerificationStatus::Failed
    );
    assert!(persisted.events.iter().any(|event| {
        event.kind == "step_completion_rejected"
            && event.details["reason"] == "required_verification_unresolved"
    }));
}

#[tokio::test]
async fn exact_corrective_verification_resolves_the_failed_obligation() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "verification-fails",
            vec![(
                "run_terminal",
                json!({
                    "command": "test -f verification-ready.txt",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
        failure_fixture_tool_turn(
            "repair",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf ready > verification-ready.txt",
                    "affected_paths": ["verification-ready.txt"]
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "verification-passes",
            vec![(
                "run_terminal",
                json!({
                    "command": "test -f verification-ready.txt",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, requests) = run_failure_fixture_with_obligations(
        root.path(),
        responses,
        None,
        vec![required_check("test -f verification-ready.txt")],
    )
    .await;

    assert_eq!(summary.outcome, "completed");
    assert!(requests[2]
        .to_string()
        .contains("required_verification_unresolved"));
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert!(plan.is_complete());
    assert_eq!(
        plan.steps[0].verification_obligations[0].status,
        VerificationStatus::Passed
    );
    assert_eq!(
        plan.steps[0].verification_obligations[0]
            .attempts
            .iter()
            .map(|attempt| attempt.status)
            .collect::<Vec<_>>(),
        [VerificationStatus::Failed, VerificationStatus::Passed]
    );
    assert!(plan.steps[0].verification_obligations[0]
        .worktree_identity
        .is_some());
    assert!(plan.steps[0].verification_obligations[0]
        .content_identity
        .is_some());
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn self_development_failure_repair_verification_and_diff_share_one_worktree() {
    let root = git_repository();
    use_worktree_sessions(root.path());
    let cargo_command = "mkdir -p .tmp && TMPDIR=\"$PWD/.tmp\" cargo test --quiet";
    let patch = concat!(
        "--- a/src/lib.rs\n",
        "+++ b/src/lib.rs\n",
        "@@ -1,3 +1,3 @@\n",
        " pub fn answer() -> u32 {\n",
        "-    41\n",
        "+    42\n",
        " }\n",
    );
    let affected_paths = json!(["Cargo.toml", "src/lib.rs"]);
    let responses = vec![
        failure_fixture_tool_turn(
            "behavior-test-fails",
            vec![(
                "run_terminal",
                json!({
                    "command": cargo_command,
                    "affected_paths": affected_paths,
                    "verification_id": "behavior-check"
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "repair-source",
            vec![
                ("read_file", json!({"path": "src/lib.rs"})),
                ("apply_patch", json!({"patch": patch, "dry_run": false})),
            ],
        ),
        failure_fixture_tool_turn(
            "behavior-test-passes",
            vec![(
                "run_terminal",
                json!({
                    "command": cargo_command,
                    "affected_paths": ["Cargo.toml", "src/lib.rs"],
                    "verification_id": "behavior-check"
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "review-diff",
            vec![(
                "run_terminal",
                json!({
                    "command": "git diff -- src/lib.rs",
                    "affected_paths": ["src/lib.rs"]
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let obligation = required_terminal_check(
        "behavior-check",
        "run the failing behavior test after repairing the Rust source",
        cargo_command,
        vec!["Cargo.toml".to_string(), "src/lib.rs".to_string()],
    );
    let (summary, persisted, requests) =
        run_failure_fixture_with_obligations(root.path(), responses, None, vec![obligation]).await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 5);
    assert_eq!(requests.len(), 5);
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert!(plan.is_complete());
    let verification = &plan.steps[0].verification_obligations[0];
    assert_eq!(verification.status, VerificationStatus::Passed);
    assert_eq!(
        verification
            .attempts
            .iter()
            .map(|attempt| attempt.status)
            .collect::<Vec<_>>(),
        [VerificationStatus::Failed, VerificationStatus::Passed]
    );

    let patch_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("apply_patch"))
        .expect("repair audit");
    let verification_records = persisted
        .tool_calls
        .iter()
        .filter(|record| {
            record.tool_name.as_deref() == Some("run_terminal")
                && record.arguments["command"] == cargo_command
        })
        .collect::<Vec<_>>();
    assert_eq!(verification_records.len(), 2);
    assert_eq!(
        verification_records[0].result.as_ref().unwrap()["success"],
        false
    );
    assert_eq!(
        verification_records[1].result.as_ref().unwrap()["success"],
        true
    );
    let diff_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.arguments["command"] == "git diff -- src/lib.rs")
        .expect("diff review audit");
    assert_eq!(diff_record.result.as_ref().unwrap()["risk"], "read_only");
    assert!(diff_record.result.as_ref().unwrap()["output"]["stdout"]
        .as_str()
        .is_some_and(|stdout| stdout.contains("+    42")));

    assert_eq!(
        patch_record.worktree_path,
        verification_records[0].worktree_path
    );
    assert_eq!(
        patch_record.worktree_path,
        verification_records[1].worktree_path
    );
    assert_eq!(patch_record.worktree_path, diff_record.worktree_path);
    assert_eq!(verification.worktree_identity, patch_record.worktree_path);
    let worktree = Path::new(
        patch_record
            .worktree_path
            .as_deref()
            .expect("managed session worktree"),
    );
    assert!(std::fs::read_to_string(worktree.join("src/lib.rs"))
        .expect("repaired source")
        .contains("    42"));
    assert!(std::fs::read_to_string(root.path().join("src/lib.rs"))
        .expect("unchanged repository source")
        .contains("    41"));
}

#[tokio::test]
async fn mutation_after_a_passing_check_makes_its_evidence_stale() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "verification-passes",
            vec![(
                "run_terminal",
                json!({
                    "command": "true",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "later-mutation",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf 'changed\\n' > note.txt",
                    "affected_paths": ["note.txt"]
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, _) = run_failure_fixture_with_obligations_and_max_steps(
        root.path(),
        responses,
        None,
        vec![required_check("true")],
        3,
    )
    .await;

    assert_eq!(summary.outcome, "required_verification_unresolved");
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert_eq!(
        plan.steps[0].verification_obligations[0].status,
        VerificationStatus::Stale
    );
    assert!(plan.steps[0].content_generation >= 1);
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "verification_stale"));
}

/// Edits a file and then runs the required check.
fn edit_and_required_check_turns() -> Vec<Value> {
    vec![
        failure_fixture_tool_turn(
            "edit",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf 'changed\\n' > note.txt",
                    "affected_paths": ["note.txt"]
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "verification-passes",
            vec![(
                "run_terminal",
                json!({
                    "command": "true",
                    "affected_paths": ["."],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ]
}

async fn run_edit_and_required_check(root: &Path) -> Session {
    let (summary, persisted, _) = run_failure_fixture_with_obligations(
        root,
        edit_and_required_check_turns(),
        None,
        vec![required_check("true")],
    )
    .await;
    assert_eq!(summary.outcome, "completed", "{summary:?}");
    persisted
}

/// The passed check holds the real folder; events and tool calls show the
/// redacted one.
fn assert_check_recorded_for(persisted: &Session, shown_as_redacted: bool) -> PathBuf {
    let check = &persisted.plan.as_ref().expect("plan").steps[0].verification_obligations[0];
    assert_eq!(check.status, VerificationStatus::Passed, "{check:?}");
    assert!(check.content_identity.is_some());
    let folder = PathBuf::from(check.worktree_identity.as_deref().expect("checked folder"));
    assert!(folder.join("note.txt").is_file(), "{}", folder.display());
    let finished = persisted
        .events
        .iter()
        .find(|event| event.kind == "verification_finished")
        .expect("verification event");
    let event_text = finished.details.to_string();
    let recorded = persisted
        .tool_calls
        .iter()
        .filter_map(|record| record.worktree_path.as_deref())
        .collect::<Vec<_>>();
    assert_eq!(recorded.len(), 2);
    if shown_as_redacted {
        assert!(event_text.contains("[REDACTED]"), "{event_text}");
        assert!(recorded.iter().all(|path| path.contains("[REDACTED]")));
        let shown = nib::llm::factory::redact_sensitive_value(&folder.to_string_lossy(), &[]);
        assert_ne!(shown, folder.to_string_lossy());
        assert!(!event_text.contains(&*folder.to_string_lossy()));
    } else {
        assert!(!event_text.contains("[REDACTED]"), "{event_text}");
        assert!(recorded.iter().all(|path| Path::new(path) == folder));
    }
    folder
}

#[tokio::test]
async fn plan_check_passes_in_a_worktree_when_the_state_folder_looks_like_a_secret() {
    let (_directory, root) = named_git_repository("flask");
    use_worktree_sessions(&root);
    let persisted = run_edit_and_required_check(&root).await;
    let folder = assert_check_recorded_for(&persisted, true);
    assert!(!folder.starts_with(&root));
}

async fn assert_in_place_check_recorded(name: &str, shown_as_redacted: bool) {
    let (_directory, root) = named_git_repository(name);
    let persisted = run_edit_and_required_check(&root).await;
    assert_eq!(
        assert_check_recorded_for(&persisted, shown_as_redacted),
        root
    );
    let check = &persisted.plan.as_ref().expect("plan").steps[0].verification_obligations[0];
    let scope = check.identity_scope.as_ref().expect("narrowed check");
    assert_eq!(Path::new(&scope.root), root);
    assert_eq!(scope.paths, ["note.txt"]);
}

/// The control: one letter too short to look like a secret.
#[tokio::test]
async fn plan_check_passes_in_place_in_task_runner() {
    assert_in_place_check_recorded("task-runner", false).await;
}

#[tokio::test]
async fn plan_check_passes_in_place_when_the_project_path_looks_like_a_secret() {
    assert_in_place_check_recorded("task-manager", true).await;
}

async fn assert_changed_files_recorded(name: &str) {
    let (_directory, root) = named_git_repository(name);
    let responses = vec![
        failure_fixture_tool_turn(
            "edit",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf 'changed\\n' > note.txt",
                    "affected_paths": ["note.txt"]
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];
    let (_, persisted, _) = run_failure_fixture(&root, responses, None).await;
    let terminal = persisted
        .events
        .iter()
        .find(|event| event.kind == "run_terminal")
        .expect("run record");
    assert_eq!(terminal.details["changed_paths"], json!(["note.txt"]));
    assert!(terminal.details["content_identity"].is_string());
}

/// The control for the test below.
#[tokio::test]
async fn run_record_lists_changed_files_in_task_runner() {
    assert_changed_files_recorded("task-runner").await;
}

#[tokio::test]
async fn run_record_lists_changed_files_when_the_project_path_looks_like_a_secret() {
    assert_changed_files_recorded("task-manager").await;
}

/// `fixture-key` is the API key in the fixture's configuration.
#[tokio::test]
async fn a_folder_that_contains_a_configured_secret_is_never_saved() {
    for worktree in [false, true] {
        let (_directory, root) = named_git_repository("app-fixture-key");
        if worktree {
            use_worktree_sessions(&root);
        }
        let (summary, persisted, requests, events) = try_run_failure_fixture_with_goal(
            &root,
            edit_and_required_check_turns(),
            None,
            vec![required_check("true")],
            16,
            None,
            "resourceful failure fixture",
        )
        .await;

        let error = summary.expect_err("the check cannot be recorded");
        assert!(error.contains("contains a configured secret"), "{error}");
        let check = &persisted.plan.as_ref().expect("plan").steps[0].verification_obligations[0];
        assert_ne!(check.status, VerificationStatus::Passed);
        assert_eq!(check.worktree_identity, None);
        let terminal = persisted
            .events
            .iter()
            .find(|event| event.kind == "run_terminal")
            .expect("run record");
        if !worktree {
            assert_eq!(terminal.details["changed_paths"], "unknown");
        }
        let saved = serde_json::to_string(&persisted).expect("saved session");
        assert!(!saved.contains("fixture-key"), "{saved}");
        assert!(!error.contains("fixture-key"), "{error}");
        assert!(!format!("{events:?}").contains("fixture-key"));
        assert_eq!(requests.len(), 2);
    }
}

/// A run in `app-fixture-key` that stops at `stage` because its instructions
/// cannot be used. The reason stays readable; the folder is not saved or shown.
fn assert_instruction_failure_hides_the_folder(
    result: &(
        Result<AgentRunSummary, String>,
        Session,
        Vec<Value>,
        Vec<StreamEvent>,
    ),
    stage: &str,
    reason: &str,
) {
    let (summary, persisted, _, events) = result;
    let summary = summary.as_ref().expect("reconciled run");
    assert_eq!(summary.outcome, "instruction_context_missing");
    let stages = persisted
        .events
        .iter()
        .filter(|event| event.kind == "instruction_context_missing")
        .map(|event| event.details["stage"].as_str().expect("stage"))
        .collect::<Vec<_>>();
    assert_eq!(stages, [stage]);
    let message = summary.last_message.as_deref().expect("message");
    assert!(message.contains("AGENTS.md"), "{message}");
    assert!(message.contains(reason), "{message}");
    let saved = serde_json::to_string(persisted).expect("saved session");
    assert!(!saved.contains("fixture-key"), "{saved}");
    assert!(!format!("{summary:?}").contains("fixture-key"));
    assert!(!format!("{events:?}").contains("fixture-key"));
}

#[tokio::test]
async fn unreadable_instructions_at_the_start_never_save_a_configured_secret() {
    let (_directory, root) = named_git_repository("app-fixture-key");
    std::fs::write(root.join("AGENTS.md"), b"\xff\xfe").expect("invalid instructions");
    let result = try_run_failure_fixture_with_goal(
        &root,
        Vec::new(),
        None,
        Vec::new(),
        16,
        None,
        "resourceful failure fixture",
    )
    .await;
    assert_instruction_failure_hides_the_folder(&result, "initial_resolution", "UTF-8");
}

#[tokio::test]
async fn unreadable_instructions_after_a_change_never_save_a_configured_secret() {
    let (_directory, root) = named_git_repository("app-fixture-key");
    use_worktree_sessions(&root);
    let oversized = "x".repeat(64 * 1024 + 1);
    let patch = format!(
        "--- a/AGENTS.md\n+++ b/AGENTS.md\n@@ -1 +1 @@\n-Runtime fixture rule: preserve the physical verification record.\n+{oversized}\n"
    );
    let result = try_run_failure_fixture_with_goal(
        &root,
        vec![failure_fixture_tool_turn(
            "oversize-worktree-instructions",
            vec![
                ("read_file", json!({"path": "AGENTS.md"})),
                ("apply_patch", json!({"patch": patch, "dry_run": false})),
            ],
        )],
        None,
        Vec::new(),
        16,
        Some(Arc::new(ApproveInteractively)),
        "resourceful failure fixture",
    )
    .await;
    assert_instruction_failure_hides_the_folder(&result, "refresh", "limit");
}

#[tokio::test]
async fn unreadable_instructions_in_a_new_worktree_never_save_a_configured_secret() {
    let (_directory, root) = named_git_repository("app-fixture-key");
    use_worktree_sessions(&root);
    std::fs::write(root.join("AGENTS.md"), b"\xff\xfe").expect("invalid instructions");
    git(&root, &["commit", "-qam", "invalid instructions"]);
    // Valid in the project folder; the worktree gets the committed file.
    std::fs::write(root.join("AGENTS.md"), "Valid rule.\n").expect("valid instructions");
    let result = try_run_failure_fixture_with_goal(
        &root,
        vec![failure_fixture_tool_turn(
            "first-command",
            vec![(
                "run_terminal",
                json!({"command": "true", "affected_paths": ["."]}),
            )],
        )],
        None,
        Vec::new(),
        16,
        None,
        "resourceful failure fixture",
    )
    .await;
    assert_instruction_failure_hides_the_folder(&result, "tool_scope", "UTF-8");
    let tool_message = result
        .1
        .messages
        .iter()
        .find(|message| message.role == "tool")
        .expect("saved tool message");
    assert!(tool_message.content.contains("UTF-8"));
}

#[tokio::test]
async fn a_passed_grep_check_in_a_folder_with_a_configured_secret_is_refused() {
    for worktree in [false, true] {
        let (_directory, root) = named_git_repository("app-fixture-key");
        if worktree {
            use_worktree_sessions(&root);
        }
        let obligation = VerificationObligation::pending_tool(
            "absence-check",
            "prove the forbidden marker is absent",
            vec!["note.txt".to_string()],
            "grep",
            json!({"pattern": "forbidden-marker", "path": "note.txt"}),
            VerificationExpectedOutcome::ProbeMiss,
        )
        .expect("valid typed absence contract");
        let (summary, persisted, _, _) = try_run_failure_fixture_with_goal(
            &root,
            vec![
                failure_fixture_tool_turn(
                    "absence-probe",
                    vec![(
                        "grep",
                        json!({
                            "pattern": "forbidden-marker",
                            "path": "note.txt",
                            "verification_id": "absence-check"
                        }),
                    )],
                ),
                failure_fixture_text_turn(),
            ],
            None,
            vec![obligation],
            16,
            None,
            "resourceful failure fixture",
        )
        .await;
        let error = summary.expect_err("the check cannot be recorded");
        assert!(error.contains("contains a configured secret"), "{error}");
        let check = &persisted.plan.as_ref().expect("plan").steps[0].verification_obligations[0];
        assert_ne!(check.status, VerificationStatus::Passed);
        assert_eq!(check.worktree_identity, None);
        let saved = serde_json::to_string(&persisted).expect("saved session");
        assert!(!saved.contains("fixture-key"), "{saved}");
    }
}

#[tokio::test]
async fn unknown_verification_binding_is_rejected_before_tool_side_effects() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "unknown-binding",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf hacked > unknown-binding.txt",
                    "affected_paths": ["unknown-binding.txt"],
                    "verification_id": "unknown-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, _) = run_failure_fixture_with_obligations_and_max_steps(
        root.path(),
        responses,
        None,
        vec![required_check("true")],
        2,
    )
    .await;

    assert_eq!(summary.outcome, "required_verification_unresolved");
    assert!(!root.path().join("unknown-binding.txt").exists());
    assert!(persisted.tool_calls.iter().all(|record| {
        record.invocation_id.is_none() || record.tool_name.as_deref() != Some("run_terminal")
    }));
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "verification_binding_rejected"));
}

#[tokio::test]
async fn known_verification_id_cannot_credit_a_different_command() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "forged-binding",
            vec![(
                "run_terminal",
                json!({
                    "command": "printf hacked > forged-verification.txt",
                    "affected_paths": ["forged-verification.txt"],
                    "verification_id": "required-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, _) = run_failure_fixture_with_obligations_and_max_steps(
        root.path(),
        responses,
        None,
        vec![required_check("true")],
        2,
    )
    .await;

    assert_eq!(summary.outcome, "required_verification_unresolved");
    assert!(!root.path().join("forged-verification.txt").exists());
    assert_eq!(
        persisted.plan.as_ref().unwrap().steps[0].verification_obligations[0].status,
        VerificationStatus::Pending
    );
    assert!(persisted.events.iter().any(|event| {
        event.kind == "verification_binding_rejected"
            && event.details["verification_id"] == "required-check"
    }));
}

#[tokio::test]
async fn typed_untruncated_probe_miss_can_satisfy_an_absence_obligation() {
    let root = git_repository();
    let arguments = json!({"pattern": "forbidden-marker", "path": "note.txt"});
    let obligation = VerificationObligation::pending_tool(
        "absence-check",
        "prove the forbidden marker is absent",
        vec!["note.txt".to_string()],
        "grep",
        arguments.clone(),
        VerificationExpectedOutcome::ProbeMiss,
    )
    .expect("valid typed absence contract");
    let responses = vec![
        failure_fixture_tool_turn(
            "absence-probe",
            vec![(
                "grep",
                json!({
                    "pattern": "forbidden-marker",
                    "path": "note.txt",
                    "verification_id": "absence-check"
                }),
            )],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, _) =
        run_failure_fixture_with_obligations(root.path(), responses, None, vec![obligation]).await;

    assert_eq!(summary.outcome, "completed");
    let evidence = &persisted.plan.as_ref().unwrap().steps[0].verification_obligations[0];
    assert_eq!(evidence.status, VerificationStatus::Passed);
    assert!(evidence.content_identity.is_some());
}

#[tokio::test]
async fn authenticated_human_can_waive_only_an_unrun_non_project_obligation() {
    let root = git_repository();
    let mut config = mock_runtime_config();
    save_nib_config_full(root.path(), &mut config).expect("waiver config");
    let store = SessionStore::for_project(root.path()).expect("waiver store");
    let mut session = store.create_session_with_id("verification-waiver");
    let mut obligation = required_check("true");
    obligation.authority = VerificationAuthority::Human;
    let mut plan = Plan::new(
        "original verified task",
        vec![PlanStep {
            description: "finish the original task".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: vec![obligation],
            content_generation: 0,
        }],
    );
    plan.approve();
    session.plan = Some(plan);
    store.save(&mut session).expect("waiver fixture");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "waive verification required-check: the requested check is no longer applicable",
        AgentLoopConfig::default(),
    )
    .await
    .expect("authenticated waiver");

    assert_eq!(summary.outcome, "verification_waived");
    let persisted = store.load(&session.id).expect("waiver evidence");
    let evidence = &persisted.plan.as_ref().unwrap().steps[0].verification_obligations[0];
    assert_eq!(evidence.status, VerificationStatus::Waived);
    let source = evidence.waiver_source_message_index.expect("human source");
    assert_eq!(
        persisted.message_origin(source),
        MessageOrigin::HumanRequest
    );
    assert_eq!(persisted.messages.last().unwrap().role, "user");
    assert!(persisted
        .message_provenance
        .iter()
        .all(|source| source.origin != MessageOrigin::ModelOutput));
}

#[tokio::test]
async fn repeated_terminal_failures_stop_after_three_attempts_despite_variable_duration() {
    let root = git_repository();
    let responses = (0..3)
        .map(|index| {
            failure_fixture_tool_turn(
                &format!("failed-{index}"),
                vec![(
                    "run_terminal",
                    json!({"command": "exit 7", "affected_paths": ["."]}),
                )],
            )
        })
        .collect();
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "repeated_tool_failure");
    assert!(summary.is_failure());
    assert_eq!(summary.steps_taken, 3);
    assert_eq!(summary.tool_call_count, 3);
    assert!(!summary.bound_reached);
    assert_eq!(requests.len(), 3);
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
    assert_eq!(
        persisted.plan.as_ref().unwrap().outcome.as_deref(),
        Some("repeated_tool_failure")
    );
    let stalled = persisted
        .events
        .iter()
        .find(|event| event.kind == "tool_failure_stalled")
        .expect("bounded stall reason");
    assert_eq!(
        stalled.details,
        json!({
            "run_id": summary.run_id,
            "reason": "three_consecutive_identical_failed_batches",
            "consecutive_failures": 3,
        })
    );
    assert_eq!(
        persisted
            .events
            .iter()
            .rev()
            .find(|event| event.kind.starts_with("provider_continuation_"))
            .unwrap()
            .kind,
        "provider_continuation_abandoned"
    );
    let input = requests[2]["input"].as_array().unwrap();
    assert!(input
        .iter()
        .any(|item| item["type"] == "function_call_output"
            && item["call_id"] == "private-failed-1-0"));
    assert!(!serde_json::to_string(&persisted)
        .unwrap()
        .contains("private-failed-"));
}

#[tokio::test]
async fn nested_instructions_are_loaded_before_the_scoped_tool_executes() {
    let root = git_repository();
    std::fs::create_dir_all(root.path().join("nested")).expect("nested directory");
    std::fs::write(
        root.path().join("nested/AGENTS.md"),
        "NESTED_SCOPE_MARKER: reads here require the nested rule.\n",
    )
    .expect("nested instructions");
    std::fs::write(root.path().join("nested/note.txt"), "nested evidence\n").expect("nested note");
    let responses = vec![
        failure_fixture_tool_turn(
            "nested-before-refresh",
            vec![("read_file", json!({"path": "nested/note.txt"}))],
        ),
        failure_fixture_tool_turn(
            "nested-after-refresh",
            vec![("read_file", json!({"path": "nested/note.txt"}))],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(
        summary.tool_call_count, 1,
        "deferred proposal is not execution"
    );
    assert_eq!(requests.len(), 3);
    let first = requests[0].to_string();
    let second = requests[1].to_string();
    assert!(!first.contains("NESTED_SCOPE_MARKER"));
    assert!(second.contains("NESTED_SCOPE_MARKER"));
    let refresh = persisted
        .events
        .iter()
        .find(|event| event.kind == "instruction_context_refreshed")
        .expect("instruction refresh event");
    assert_eq!(refresh.details["execution_deferred"], true);
    assert_eq!(
        persisted
            .tool_calls
            .iter()
            .filter(|call| call.tool_name.as_deref() == Some("read_file"))
            .count(),
        1
    );
}

#[tokio::test]
async fn instructions_refresh_from_the_same_managed_worktree_used_by_mutations() {
    let root = git_repository();
    use_worktree_sessions(root.path());
    let patch = concat!(
        "--- /dev/null\n",
        "+++ b/nested/AGENTS.md\n",
        "@@ -0,0 +1 @@\n",
        "+WORKTREE_ONLY_INSTRUCTION: inspect the generated note before completion.\n",
        "--- /dev/null\n",
        "+++ b/nested/note.txt\n",
        "@@ -0,0 +1 @@\n",
        "+worktree evidence\n",
    );
    let responses = vec![
        failure_fixture_tool_turn(
            "worktree-mutation",
            vec![("apply_patch", json!({"patch": patch, "dry_run": false}))],
        ),
        failure_fixture_tool_turn(
            "worktree-scoped-read",
            vec![("read_file", json!({"path": "nested/note.txt"}))],
        ),
        failure_fixture_text_turn(),
    ];

    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 2);
    assert_eq!(requests.len(), 3);
    assert!(
        requests[1]
            .to_string()
            .contains("WORKTREE_ONLY_INSTRUCTION"),
        "the post-mutation request must use instruction content from the session worktree"
    );
    assert!(
        !root.path().join("nested/AGENTS.md").exists(),
        "the repository checkout must remain unchanged"
    );
    let patch_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("apply_patch"))
        .expect("patch audit");
    let read_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("read_file"))
        .expect("read audit");
    assert_eq!(patch_record.worktree_path, read_record.worktree_path);
    let worktree = Path::new(
        patch_record
            .worktree_path
            .as_deref()
            .expect("managed session worktree"),
    );
    assert_eq!(
        std::fs::read_to_string(worktree.join("nested/note.txt")).expect("worktree note"),
        "worktree evidence\n"
    );
}

#[tokio::test]
async fn unreadable_scoped_instruction_context_blocks_dependent_execution() {
    let root = git_repository();
    std::fs::create_dir_all(root.path().join("nested")).expect("nested directory");
    std::fs::write(
        root.path().join("nested/AGENTS.md"),
        vec![b'x'; 64 * 1024 + 1],
    )
    .expect("oversized nested instructions");
    std::fs::write(root.path().join("nested/note.txt"), "must not be read\n").expect("nested note");

    let (summary, persisted, requests) = run_failure_fixture(
        root.path(),
        vec![failure_fixture_tool_turn(
            "nested-instruction-failure",
            vec![("read_file", json!({"path": "nested/note.txt"}))],
        )],
        None,
    )
    .await;

    assert_eq!(summary.outcome, "instruction_context_missing");
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(requests.len(), 1);
    assert!(persisted.tool_calls.is_empty());
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "instruction_context_missing"));
    let plan = persisted.plan.expect("blocked plan");
    assert_eq!(plan.steps[0].status, "Blocked");
    assert!(plan.steps[0]
        .outcome
        .as_deref()
        .is_some_and(|outcome| outcome.contains("required project instructions")));
}

#[tokio::test]
async fn unreadable_initial_instruction_context_reconciles_as_actionable_session_state() {
    let root = git_repository();
    let goal = "initial instruction failure fixture";
    let (store, session_id) = approved_mock_session(root.path(), goal, 128_000);
    std::fs::write(root.path().join("AGENTS.md"), vec![b'x'; 64 * 1024 + 1])
        .expect("oversized root instructions");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session_id,
        goal,
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("missing context is a reconciled outcome");

    assert_eq!(summary.outcome, "instruction_context_missing");
    let persisted = store.load(&session_id).expect("persisted missing context");
    let event = persisted
        .events
        .iter()
        .find(|event| event.kind == "instruction_context_missing")
        .expect("actionable event");
    assert_eq!(event.details["stage"], "initial_resolution");
    assert!(event.details["action"]
        .as_str()
        .is_some_and(|action| action.contains("retry the same plan")));
    assert_eq!(
        persisted.plan.as_ref().expect("blocked plan").steps[0].status,
        "Blocked"
    );
    assert!(!persisted.events.iter().any(|event| {
        event.kind == "run_terminal" && event.details["outcome"] == "local_error"
    }));
}

#[tokio::test]
async fn instruction_prompt_fit_failure_blocks_without_a_model_or_tool_attempt() {
    let root = git_repository();
    std::fs::write(
        root.path().join("AGENTS.md"),
        format!(
            "REQUIRED_INSTRUCTION_HEAD\n{}\nREQUIRED_INSTRUCTION_TAIL\n",
            "mandatory bounded rule ".repeat(1_500)
        ),
    )
    .expect("large instructions");
    let goal = "instruction prompt fit fixture";
    let (store, session_id) = approved_mock_session(root.path(), goal, 1_200);

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session_id,
        goal,
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("prompt fit is reconciled");

    assert_eq!(summary.outcome, "instruction_context_missing");
    assert_eq!(summary.steps_taken, 0);
    assert_eq!(summary.tool_call_count, 0);
    let persisted = store.load(&session_id).expect("persisted prompt fit");
    assert!(persisted.tool_calls.is_empty());
    assert!(persisted.events.iter().any(|event| {
        event.kind == "instruction_context_missing"
            && event.details["stage"] == "runtime_prompt_fit"
    }));
    assert_eq!(
        persisted.plan.as_ref().expect("blocked plan").steps[0].status,
        "Blocked"
    );
}

#[tokio::test]
async fn instruction_refresh_failure_after_mutation_blocks_the_same_managed_plan() {
    let root = git_repository();
    use_worktree_sessions(root.path());
    let oversized = "x".repeat(64 * 1024 + 1);
    let patch = format!(
        "--- a/AGENTS.md\n+++ b/AGENTS.md\n@@ -1 +1 @@\n-Runtime fixture rule: preserve the physical verification record.\n+{oversized}\n"
    );
    // Edits to AGENTS.md always ask, so a person approves this one.
    let (summary, persisted, requests, _) = run_failure_fixture_with_approver(
        root.path(),
        vec![failure_fixture_tool_turn(
            "oversize-worktree-instructions",
            vec![
                ("read_file", json!({"path": "AGENTS.md"})),
                ("apply_patch", json!({"patch": patch, "dry_run": false})),
            ],
        )],
        None,
        Vec::new(),
        16,
        Some(Arc::new(ApproveInteractively)),
    )
    .await;

    assert_eq!(summary.outcome, "instruction_context_missing");
    assert_eq!(summary.tool_call_count, 2);
    assert_eq!(requests.len(), 1);
    assert!(persisted.events.iter().any(|event| {
        event.kind == "instruction_context_missing" && event.details["stage"] == "refresh"
    }));
    let plan = persisted.plan.as_ref().expect("blocked plan");
    assert_eq!(plan.steps[0].status, "Blocked");
    let patch_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("apply_patch"))
        .expect("patch audit");
    let worktree = Path::new(
        patch_record
            .worktree_path
            .as_deref()
            .expect("managed session worktree"),
    );
    assert!(
        std::fs::metadata(worktree.join("AGENTS.md"))
            .expect("mutated instructions")
            .len()
            > 64 * 1024
    );
    assert!(
        std::fs::metadata(root.path().join("AGENTS.md"))
            .expect("original instructions")
            .len()
            < 64 * 1024
    );
}

#[tokio::test]
async fn changed_failed_requests_reset_the_streak_and_a_corrective_tool_can_complete() {
    let root = git_repository();
    let mut responses: Vec<_> = [
        "missing.txt",
        "missing.txt",
        "other.txt",
        "missing.txt",
        "missing.txt",
        "note.txt",
    ]
    .iter()
    .enumerate()
    .map(|(index, path)| {
        failure_fixture_tool_turn(
            &format!("attempt-{index}"),
            vec![("read_file", json!({"path": path}))],
        )
    })
    .collect();
    responses.push(failure_fixture_text_turn());
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 6);
    assert_eq!(requests.len(), 7);
    assert!(persisted.plan.as_ref().unwrap().is_complete());
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "tool_failure_stalled"));
    assert_eq!(
        persisted
            .tool_calls
            .iter()
            .filter(|call| call.result.as_ref().unwrap()["success"] == false)
            .count(),
        5
    );
    assert_eq!(
        persisted
            .tool_calls
            .last()
            .unwrap()
            .result
            .as_ref()
            .unwrap()["success"],
        true
    );
    assert_eq!(
        persisted
            .events
            .iter()
            .rev()
            .find(|event| event.kind.starts_with("provider_continuation_"))
            .unwrap()
            .kind,
        "provider_continuation_closed"
    );
}

struct FailureFixtureAnswer;

#[async_trait]
impl QuestionHandler for FailureFixtureAnswer {
    async fn ask(&self, question: &str, options: &[String]) -> Result<String, String> {
        assert_eq!(question, "Which file should I inspect?");
        assert_eq!(options, ["note.txt"]);
        Ok("note.txt".to_string())
    }
}

#[tokio::test]
async fn answered_question_resets_repeated_failure_streak() {
    let root = git_repository();
    let mut responses = Vec::new();
    for index in 0..5 {
        let call = if index == 2 {
            (
                "ask_question",
                json!({"question": "Which file should I inspect?", "options": ["note.txt"]}),
            )
        } else {
            ("read_file", json!({"path": "missing.txt"}))
        };
        responses.push(failure_fixture_tool_turn(
            &format!("question-{index}"),
            vec![call],
        ));
    }
    responses.push(failure_fixture_tool_turn(
        "corrected",
        vec![("read_file", json!({"path": "note.txt"}))],
    ));
    responses.push(failure_fixture_text_turn());
    let (summary, persisted, requests) =
        run_failure_fixture(root.path(), responses, Some(Arc::new(FailureFixtureAnswer))).await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 6);
    assert_eq!(requests.len(), 7);
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "question_required"));
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "tool_failure_stalled"));
    assert!(persisted.plan.as_ref().unwrap().is_complete());
}

struct UnavailableFixtureAnswer;

#[async_trait]
impl QuestionHandler for UnavailableFixtureAnswer {
    async fn ask(&self, _question: &str, _options: &[String]) -> Result<String, String> {
        Err("input unavailable".to_string())
    }
}

#[tokio::test]
async fn unanswered_clarification_blocks_a_dependent_read_without_side_effects() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn(
            "unanswered-question",
            vec![(
                "ask_question",
                json!({
                    "question": "Which file should I inspect?",
                    "options": ["note.txt"],
                    "dependent_paths": ["note.txt"]
                }),
            )],
        ),
        failure_fixture_tool_turn(
            "dependent-read",
            vec![("read_file", json!({"path": "note.txt"}))],
        ),
    ];

    let (base_url, request_rx) = serve_responses_sequence(responses);
    let mut config = mock_runtime_config();
    config.execution.provider = "internal".to_string();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers = HashMap::from([(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            ..Default::default()
        },
    )]);
    save_nib_config_full(root.path(), &mut config).expect("clarification fixture config");
    let store = SessionStore::for_project(root.path()).expect("clarification fixture store");
    let mut session = store.create_session_with_id("clarification-dependency-fixture");
    let goal = "resourceful failure fixture";
    let mut plan = Plan::new(
        goal,
        vec![PlanStep {
            description: "Inspect only after the required answer".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: Vec::new(),
            content_generation: 0,
        }],
    );
    plan.approve();
    session.plan = Some(plan);
    store
        .save(&mut session)
        .expect("approved clarification plan");

    let first = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        goal,
        AgentLoopConfig {
            max_steps: 8,
            auto_approve: true,
            question_handler: Some(Arc::new(UnavailableFixtureAnswer)),
            ..Default::default()
        },
    )
    .await
    .expect("question run");
    assert_eq!(first.outcome, "waiting_for_user_input");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        goal,
        AgentLoopConfig {
            max_steps: 8,
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("dependent action run");
    let persisted = store.load(&session.id).expect("clarification evidence");
    let requests = request_rx.try_iter().collect::<Vec<_>>();

    assert_eq!(summary.outcome, "unresolved_clarification");
    assert_eq!(
        summary.tool_call_count, 0,
        "dependent read was not attempted"
    );
    assert_eq!(requests.len(), 2);
    assert!(persisted
        .tool_calls
        .iter()
        .all(|record| record.tool_name.as_deref() != Some("read_file")));
    assert!(persisted.events.iter().any(|event| {
        event.kind == "tool_batch_rejected" && event.details["reason"] == "unresolved_clarification"
    }));
    let plan = persisted.plan.expect("blocked plan");
    assert_eq!(plan.steps[0].status, "Blocked");
    assert_eq!(
        plan.steps[0].outcome.as_deref(),
        Some("required clarification remains unresolved")
    );
}

#[tokio::test]
async fn repeated_mixed_question_batches_stop_without_executing_either_tool() {
    let root = git_repository();
    let responses = (0..3)
        .map(|index| {
            failure_fixture_tool_turn(
                &format!("mixed-{index}"),
                vec![
                    ("ask_question", json!({"question": "Proceed?"})),
                    (
                        "run_terminal",
                        json!({
                            "command": "echo fixture-key > mixed-side-effect.txt",
                            "affected_paths": ["mixed-side-effect.txt"]
                        }),
                    ),
                ],
            )
        })
        .collect();
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "repeated_tool_failure");
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(requests.len(), 3);
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "tool_batch_rejected")
            .count(),
        3
    );
    assert!(persisted.tool_calls.is_empty());
    assert!(!root.path().join("mixed-side-effect.txt").exists());
    let worktrees = nib::paths::NibPaths::project_state(root.path()).join("worktrees");
    if worktrees.exists() {
        let sessions = worktrees.join("sessions");
        let entries = if sessions.exists() {
            std::fs::read_dir(&sessions)
                .expect("inspect rejected-batch session worktrees")
                .collect::<Result<Vec<_>, _>>()
                .expect("read rejected-batch session worktree entries")
        } else {
            Vec::new()
        };
        assert!(
            entries.is_empty(),
            "rejected mixed batch created a session worktree: {entries:?}"
        );
    }
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
    assert!(!serde_json::to_string(&persisted)
        .unwrap()
        .contains("fixture-key"));
}

#[tokio::test]
async fn mixed_skill_load_batches_stop_without_executing_either_tool() {
    let root = git_repository();
    let responses = (0..3)
        .map(|index| {
            failure_fixture_tool_turn(
                &format!("mixed-{index}"),
                vec![
                    ("load_skill", json!({"skill": "review-fixture"})),
                    (
                        "run_terminal",
                        json!({
                            "command": "echo fixture-key > mixed-side-effect.txt",
                            "affected_paths": ["mixed-side-effect.txt"]
                        }),
                    ),
                ],
            )
        })
        .collect();
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "repeated_tool_failure");
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(requests.len(), 3);
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "tool_batch_rejected")
            .count(),
        3
    );
    assert!(persisted.tool_calls.is_empty());
    assert!(!root.path().join("mixed-side-effect.txt").exists());
    let worktrees = nib::paths::NibPaths::project_state(root.path()).join("worktrees");
    if worktrees.exists() {
        let sessions = worktrees.join("sessions");
        let entries = if sessions.exists() {
            std::fs::read_dir(&sessions)
                .expect("inspect rejected-batch session worktrees")
                .collect::<Result<Vec<_>, _>>()
                .expect("read rejected-batch session worktree entries")
        } else {
            Vec::new()
        };
        assert!(
            entries.is_empty(),
            "rejected mixed batch created a session worktree: {entries:?}"
        );
    }
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
    assert!(!serde_json::to_string(&persisted)
        .unwrap()
        .contains("fixture-key"));
}

#[tokio::test]
async fn explicit_policy_denial_stops_without_a_model_retry() {
    let root = git_repository();
    let skill_directory = root.path().join(".nib/skills/resourceful-denial");
    std::fs::create_dir_all(&skill_directory).unwrap();
    std::fs::write(skill_directory.join("SKILL.md"), "---\nname: resourceful-denial\ndescription: Restrict resourceful fixture reads\ntags: [resourceful]\nconstraints:\n  deny_tools: [read_file]\n---\nDo not read files.\n").unwrap();
    let responses = vec![
        failure_fixture_tool_turn(
            "select-skill",
            vec![("load_skill", json!({"skill":"resourceful-denial"}))],
        ),
        failure_fixture_tool_turn("denied", vec![("read_file", json!({"path":"note.txt"}))]),
    ];
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "tool_execution_failed");
    assert_eq!(summary.tool_call_count, 2);
    assert_eq!(requests.len(), 2);
    assert_eq!(persisted.active_skills, ["resourceful-denial"]);
    assert!(!requests[0].to_string().contains("Do not read files."));
    assert!(requests[1].to_string().contains("Do not read files."));
    assert_eq!(
        persisted.tool_calls[1].result.as_ref().unwrap()["approval"]["source"],
        "policy"
    );
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
}

#[tokio::test]
async fn invalid_arguments_can_be_corrected_despite_policy_classification() {
    let root = git_repository();
    let responses = vec![
        failure_fixture_tool_turn("invalid", vec![("read_file", json!({"path": 123}))]),
        failure_fixture_tool_turn(
            "corrected",
            vec![("read_file", json!({"path": "note.txt"}))],
        ),
        failure_fixture_text_turn(),
    ];
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 2);
    assert_eq!(requests.len(), 3);
    assert_eq!(
        persisted.tool_calls[0].result.as_ref().unwrap()["approval"]["source"],
        "policy"
    );
    assert!(persisted.plan.as_ref().unwrap().is_complete());
}

fn serve_stream_sequence(bodies: Vec<String>) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("stream fixture listener");
    let address = listener.local_addr().expect("stream fixture address");
    let (request_tx, request_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for body in bodies {
            let (mut stream, request) = accept_fixture_post(&listener, "stream fixture connection");
            request_tx
                .send(String::from_utf8_lossy(&request).into_owned())
                .expect("capture stream fixture request");
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("stream fixture response");
        }
    });
    (format!("http://{address}"), request_rx)
}

#[derive(Clone, Copy)]
enum NativeRuntimeAdapter {
    Chat,
    Anthropic,
    Gemini,
}

impl NativeRuntimeAdapter {
    fn label(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Anthropic => "anthropic",
            Self::Gemini => "gemini",
        }
    }

    fn provider(self) -> &'static str {
        match self {
            Self::Chat => "openai",
            Self::Anthropic => "anthropic",
            Self::Gemini => "google",
        }
    }

    fn expected_path(self) -> &'static str {
        match self {
            Self::Chat => "/v1/chat/completions",
            Self::Anthropic => "/v1/messages",
            Self::Gemini => "/v1beta/models/fixture-model:streamGenerateContent?alt=sse",
        }
    }

    fn endpoint(self, base_url: &str) -> String {
        match self {
            Self::Chat => format!("{base_url}/v1/chat/completions"),
            Self::Anthropic | Self::Gemini => base_url.to_string(),
        }
    }

    fn fixtures(self) -> Vec<String> {
        match self {
            Self::Chat => vec![
                concat!(
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"private-chat-plan\",\"function\":{\"name\":\"submit_plan\",\"arguments\":\"{\\\"steps\\\":[\\\"inspect the workspace\\\"]}\"}}]},\"finish_reason\":null}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
                concat!(
                    "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"private-chat-runtime\",\"function\":{\"name\":\"list_directory\",\"arguments\":\"{\\\"path\\\":\\\".\\\"}\"}}]},\"finish_reason\":null}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
                concat!(
                    "data: {\"choices\":[{\"delta\":{\"content\":\"Workspace inspected.\"},\"finish_reason\":null}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: [DONE]\n\n"
                )
                .to_string(),
            ],
            Self::Anthropic => vec![
                concat!(
                    "event: content_block_start\n",
                    "data: {\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"private-anthropic-plan\",\"name\":\"submit_plan\"}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"steps\\\":[\\\"inspect the workspace\\\"]}\"}}\n\n",
                    "event: content_block_stop\ndata: {\"index\":0}\n\n",
                    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n",
                    "event: message_stop\ndata: {}\n\n"
                )
                .to_string(),
                concat!(
                    "event: content_block_start\n",
                    "data: {\"index\":0,\"content_block\":{\"type\":\"tool_use\",\"id\":\"private-anthropic-runtime\",\"name\":\"list_directory\"}}\n\n",
                    "event: content_block_delta\n",
                    "data: {\"index\":0,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"path\\\":\\\".\\\"}\"}}\n\n",
                    "event: content_block_stop\ndata: {\"index\":0}\n\n",
                    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"tool_use\"}}\n\n",
                    "event: message_stop\ndata: {}\n\n"
                )
                .to_string(),
                concat!(
                    "event: content_block_delta\n",
                    "data: {\"index\":0,\"delta\":{\"text\":\"Workspace inspected.\"}}\n\n",
                    "event: message_delta\ndata: {\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
                    "event: message_stop\ndata: {}\n\n"
                )
                .to_string(),
            ],
            Self::Gemini => vec![
                format!(
                    "data: {}\n\n",
                    json!({"candidates": [{"content": {"role": "model", "parts": [{"functionCall": {"name": "submit_plan", "args": {"steps": ["inspect the workspace"]}}}]}, "finishReason": "STOP"}]})
                ),
                format!(
                    "data: {}\n\n",
                    json!({"candidates": [{"content": {"role": "model", "parts": [{"functionCall": {"name": "list_directory", "args": {"path": "."}}}]}, "finishReason": "STOP"}]})
                ),
                format!(
                    "data: {}\n\n",
                    json!({"candidates": [{"content": {"role": "model", "parts": [{"text": "Workspace inspected."}]}, "finishReason": "STOP"}]})
                ),
            ],
        }
    }
}

fn serve_planner_then_compression_failure(
    secret: &'static str,
) -> (String, std::sync::mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("compression fixture listener");
    let address = listener.local_addr().expect("compression fixture address");
    let (request_tx, request_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, request) = accept_fixture_post(&listener, "planner fixture connection");
        request_tx
            .send(String::from_utf8_lossy(&request).into_owned())
            .expect("capture planner request");
        let planner = json!({
            "type": "response.completed",
            "response": {
                "status": "completed",
                "output": [{
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "compression-plan-call",
                    "name": "submit_plan",
                    "arguments": "{\"steps\":[\"inspect after compression\"]}"
                }]
            }
        });
        let body = format!("data: {planner}\n\n");
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(), body
        );
        stream
            .write_all(response.as_bytes())
            .expect("planner fixture response");

        for _ in 0..3 {
            let (mut stream, request) =
                accept_fixture_post(&listener, "compression fixture connection");
            request_tx
                .send(String::from_utf8_lossy(&request).into_owned())
                .expect("capture compression request");
            let body = json!({
                "error": {
                    "type": "server_error",
                    "code": "compression_fixture_failure",
                    "message": format!("compression provider echoed {secret}")
                }
            })
            .to_string();
            let response = format!(
                "HTTP/1.1 500 Internal Server Error\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(), body
            );
            stream
                .write_all(response.as_bytes())
                .expect("compression fixture failure");
        }
    });
    (format!("http://{address}/v1"), request_rx)
}

#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
fn serve_responses_interruption_fixture() -> (
    String,
    tokio::sync::mpsc::UnboundedReceiver<String>,
    std::sync::mpsc::Sender<()>,
    std::thread::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Responses fixture listener");
    let address = listener.local_addr().expect("Responses fixture address");
    let (request_tx, request_rx) = tokio::sync::mpsc::unbounded_channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let initial_responses = [
            json!({
                "id": "resp-interrupted-plan",
                "status": "completed",
                "output": [{
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "private-interrupted-plan-call",
                    "name": "submit_plan",
                    "arguments": "{\"steps\":[\"inspect the workspace once\"]}"
                }]
            }),
            json!({
                "id": "resp-interrupted-tool",
                "status": "completed",
                "output": [
                    {
                        "type": "reasoning",
                        "id": "reasoning-interrupted-private",
                        "encrypted_content": "opaque-interrupted-reasoning"
                    },
                    {
                        "type": "function_call",
                        "status": "completed",
                        "call_id": "private-interrupted-runtime-call",
                        "name": "list_directory",
                        "arguments": "{\"path\":\".\"}"
                    }
                ]
            }),
        ];

        for response in initial_responses {
            let (mut stream, request) =
                accept_fixture_post(&listener, "Responses fixture connection");
            request_tx
                .send(String::from_utf8_lossy(&request).into_owned())
                .expect("capture Responses fixture request");
            let body = format!(
                "data: {}\n\n",
                json!({"type": "response.completed", "response": response})
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            stream
                .write_all(response.as_bytes())
                .expect("Responses fixture response");
        }

        let (interrupted_stream, request) =
            accept_fixture_post(&listener, "interrupted Responses continuation connection");
        request_tx
            .send(String::from_utf8_lossy(&request).into_owned())
            .expect("capture interrupted Responses continuation request");
        release_rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("release interrupted Responses connection");
        drop(interrupted_stream);

        let (mut restarted_stream, request) =
            accept_fixture_post(&listener, "restarted Responses planner connection");
        request_tx
            .send(String::from_utf8_lossy(&request).into_owned())
            .expect("capture restarted Responses planner request");
        let body = format!(
            "data: {}\n\n",
            json!({
                "type": "response.completed",
                "response": {
                    "id": "resp-restarted-plan",
                    "status": "completed",
                    "output": [{
                        "type": "function_call",
                        "status": "completed",
                        "call_id": "private-restarted-plan-call",
                        "name": "submit_plan",
                        "arguments": "{\"steps\":[\"review the interruption without replay\"]}"
                    }]
                }
            })
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        restarted_stream
            .write_all(response.as_bytes())
            .expect("restarted Responses fixture response");
    });

    (
        format!("http://{address}/v1"),
        request_rx,
        release_tx,
        server,
    )
}

fn read_http_request(stream: &mut impl Read) -> Vec<u8> {
    let mut request = Vec::new();
    let mut buffer = [0_u8; 4096];
    loop {
        let read = stream.read(&mut buffer).expect("fixture request read");
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
        let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") else {
            continue;
        };
        let content_length = String::from_utf8_lossy(&request[..header_end])
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            })
            .unwrap_or(0);
        if request.len() >= header_end + 4 + content_length {
            break;
        }
    }
    request
}

fn accept_fixture_post(listener: &TcpListener, label: &str) -> (TcpStream, Vec<u8>) {
    const MAX_IGNORED_CONNECTIONS: usize = 8;
    for _ in 0..=MAX_IGNORED_CONNECTIONS {
        let (mut stream, _) = listener
            .accept()
            .unwrap_or_else(|error| panic!("{label}: {error}"));
        stream
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap_or_else(|error| panic!("{label} read timeout: {error}"));
        let request = read_http_request(&mut stream);
        if request.starts_with(b"POST ") {
            return (stream, request);
        }
        let _ = stream
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    }
    panic!("{label}: too many unrelated connections")
}

fn captured_json_body(request: &str) -> Value {
    let (_, body) = request.split_once("\r\n\r\n").expect("captured HTTP body");
    serde_json::from_str(body).expect("captured JSON body")
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn native_chat_anthropic_and_gemini_agent_loops_round_trip_approved_tool_results() {
    for adapter in [
        NativeRuntimeAdapter::Chat,
        NativeRuntimeAdapter::Anthropic,
        NativeRuntimeAdapter::Gemini,
    ] {
        let root = git_repository();
        let (base_url, request_rx) = serve_stream_sequence(adapter.fixtures());
        let mut config = mock_runtime_config();
        config.llm.active_provider = Some(adapter.provider().to_string());
        config.llm.providers.clear();
        config.llm.providers.insert(
            adapter.provider().to_string(),
            ProviderEntry {
                model: "fixture-model".to_string(),
                api_key: Some("fixture-key".to_string()),
                base_url: Some(adapter.endpoint(&base_url)),
                api: matches!(adapter, NativeRuntimeAdapter::Chat)
                    .then_some(nib::config::LlmApiMode::ChatCompletions),
                ..ProviderEntry::default()
            },
        );
        save_nib_config_full(root.path(), &mut config).expect("native runtime config");
        let session_id = format!("{}-runtime-round-trip", adapter.label());
        let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(128);

        let summary = run_agent_loop(
            root.path().to_path_buf(),
            &session_id,
            "inspect the workspace through a tool",
            AgentLoopConfig {
                max_steps: 8,
                auto_approve: true,
                stream_tx: Some(stream_tx),
                ..AgentLoopConfig::default()
            },
        )
        .await
        .unwrap_or_else(|error| panic!("{} agent run failed: {error}", adapter.label()));

        assert_eq!(summary.outcome, "completed", "{} outcome", adapter.label());
        assert_eq!(summary.tool_call_count, 1, "{} tool count", adapter.label());
        let requests = (0..3)
            .map(|_| {
                request_rx
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap_or_else(|_| panic!("{} captured request", adapter.label()))
            })
            .collect::<Vec<_>>();
        assert!(requests.iter().all(|request| {
            request
                .lines()
                .next()
                .is_some_and(|line| line.contains(adapter.expected_path()))
        }));
        let bodies = requests
            .iter()
            .map(|request| captured_json_body(request))
            .collect::<Vec<_>>();
        let continued = &bodies[2];
        let continued_wire = serde_json::to_string(continued).unwrap();
        assert!(continued_wire.contains("list_directory"));
        assert!(continued_wire.contains("AGENTS.md"));
        match adapter {
            NativeRuntimeAdapter::Chat => {
                let messages = continued["messages"].as_array().expect("Chat messages");
                assert!(messages.iter().any(|message| {
                    message["role"] == "assistant"
                        && message["tool_calls"][0]["id"] == "private-chat-runtime"
                }));
                assert!(messages.iter().any(|message| {
                    message["role"] == "tool"
                        && message["tool_call_id"] == "private-chat-runtime"
                        && message["content"]
                            .as_str()
                            .is_some_and(|value| value.contains("AGENTS.md"))
                }));
            }
            NativeRuntimeAdapter::Anthropic => {
                let messages = continued["messages"]
                    .as_array()
                    .expect("Anthropic messages");
                assert!(messages.iter().any(|message| {
                    message["role"] == "assistant"
                        && message["content"].as_array().is_some_and(|content| {
                            content.iter().any(|item| {
                                item["type"] == "tool_use"
                                    && item["id"] == "private-anthropic-runtime"
                            })
                        })
                }));
                assert!(messages.iter().any(|message| {
                    message["role"] == "user"
                        && message["content"].as_array().is_some_and(|content| {
                            content.iter().any(|item| {
                                item["type"] == "tool_result"
                                    && item["tool_use_id"] == "private-anthropic-runtime"
                                    && item["content"]
                                        .as_str()
                                        .is_some_and(|value| value.contains("AGENTS.md"))
                            })
                        })
                }));
            }
            NativeRuntimeAdapter::Gemini => {
                let contents = continued["contents"].as_array().expect("Gemini contents");
                assert!(contents.iter().any(|content| {
                    content["role"] == "model"
                        && content["parts"].as_array().is_some_and(|parts| {
                            parts
                                .iter()
                                .any(|part| part["functionCall"]["name"] == "list_directory")
                        })
                }));
                assert!(contents.iter().any(|content| {
                    content["role"] == "user"
                        && content["parts"].as_array().is_some_and(|parts| {
                            parts.iter().any(|part| {
                                part["functionResponse"]["name"] == "list_directory"
                                    && part["functionResponse"]["response"]
                                        .to_string()
                                        .contains("AGENTS.md")
                            })
                        })
                }));
            }
        }

        let persisted = SessionStore::for_project(root.path())
            .unwrap()
            .load(&session_id)
            .expect("native provider session");
        let persisted_json = serde_json::to_string(&persisted).unwrap();
        for private_id in [
            "private-chat-runtime",
            "private-anthropic-runtime",
            "private-chat-plan",
            "private-anthropic-plan",
        ] {
            assert!(!persisted_json.contains(private_id));
        }
        let mut public_events = Vec::new();
        while let Ok(event) = stream_rx.try_recv() {
            public_events.push(event);
        }
        let public_debug = format!("{public_events:?}");
        assert!(!public_debug.contains("private-chat-runtime"));
        assert!(!public_debug.contains("private-anthropic-runtime"));
    }
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn responses_planner_and_runtime_round_trip_tool_outputs_privately() {
    let root = git_repository();
    let responses = vec![
        json!({
            "id": "resp-plan",
            "status": "completed",
            "output": [{
                "type": "function_call",
                "status": "completed",
                "call_id": "private-plan-call",
                "name": "submit_plan",
                "arguments": "{\"steps\":[\"inspect the workspace\"]}"
            }]
        }),
        json!({
            "id": "resp-tool",
            "status": "completed",
            "output": [
                {
                    "type": "reasoning",
                    "id": "reasoning-private",
                    "encrypted_content": "opaque-runtime-reasoning"
                },
                {
                    "type": "function_call",
                    "status": "completed",
                    "call_id": "private-runtime-call",
                    "name": "list_directory",
                    "arguments": "{\"path\":\".\"}"
                }
            ]
        }),
        json!({
            "id": "resp-final",
            "status": "completed",
            "output": [{
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": [{"type": "output_text", "text": "Workspace inspected."}]
            }]
        }),
    ];
    let (base_url, request_rx) = serve_responses_sequence(responses);
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            reasoning_effort: Some(nib::config::ReasoningEffort::Medium),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(root.path(), &mut config).expect("Responses runtime config");
    let session_id = "responses-runtime-round-trip";
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(128);

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        session_id,
        "inspect the workspace through a tool",
        AgentLoopConfig {
            max_steps: 8,
            auto_approve: true,
            stream_tx: Some(stream_tx),
            ..AgentLoopConfig::default()
        },
    )
    .await
    .expect("Responses agent run");

    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 1);
    let requests = (0..3)
        .map(|_| {
            request_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("captured Responses request")
        })
        .collect::<Vec<_>>();
    assert!(requests
        .iter()
        .all(|request| request.starts_with("POST /v1/responses HTTP/1.1")));
    let bodies = requests
        .iter()
        .map(|request| captured_json_body(request))
        .collect::<Vec<_>>();
    assert!(bodies
        .iter()
        .all(|body| body["store"] == false && body["stream"] == true));
    assert!(bodies
        .iter()
        .all(|body| body["reasoning"]["effort"] == "medium"));
    assert!(bodies.iter().all(|body| body.get("temperature").is_none()));
    assert_eq!(bodies[0]["tools"][0]["name"], "submit_plan");
    assert!(bodies[0]["tools"][0].get("function").is_none());

    let continued_input = bodies[2]["input"].as_array().expect("continued input");
    let reasoning_index = continued_input
        .iter()
        .position(|item| item["id"] == "reasoning-private")
        .expect("replayed reasoning item");
    let call_index = continued_input
        .iter()
        .position(|item| {
            item["call_id"] == "private-runtime-call" && item["type"] == "function_call"
        })
        .expect("replayed function call");
    let output_index = continued_input
        .iter()
        .position(|item| {
            item["call_id"] == "private-runtime-call" && item["type"] == "function_call_output"
        })
        .expect("matching function output");
    assert!(reasoning_index < call_index && call_index < output_index);

    let persisted = SessionStore::for_project(root.path())
        .unwrap()
        .load(session_id)
        .expect("Responses session");
    let persisted_json = serde_json::to_string(&persisted).unwrap();
    assert!(!persisted_json.contains("private-runtime-call"));
    assert!(!persisted_json.contains("opaque-runtime-reasoning"));
    let mut public_events = Vec::new();
    while let Ok(event) = stream_rx.try_recv() {
        public_events.push(event);
    }
    let public_debug = format!("{public_events:?}");
    assert!(!public_debug.contains("private-runtime-call"));
    assert!(!public_debug.contains("opaque-runtime-reasoning"));
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn responses_process_kill_and_restart_does_not_replay_completed_tool() {
    let root = git_repository();
    let (base_url, mut request_rx, release_interrupted, server) =
        serve_responses_interruption_fixture();
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            reasoning_effort: Some(nib::config::ReasoningEffort::Medium),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(root.path(), &mut config).expect("Responses interruption config");

    let session_id = "responses-interrupted-continuation";
    let goal = "inspect the workspace through a tool";
    let mut interrupted_run = Command::new(env!("CARGO_BIN_EXE_nib"))
        .current_dir(root.path())
        .args([
            "run",
            goal,
            "--session",
            session_id,
            "--max-steps",
            "8",
            "--yes",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch interruptible nib process");

    let initial_requests = [
        request_rx.recv().await.expect("initial planner request"),
        request_rx.recv().await.expect("initial runtime request"),
        request_rx
            .recv()
            .await
            .expect("interrupted continuation request"),
    ];
    assert!(initial_requests
        .iter()
        .all(|request| request.starts_with("POST /v1/responses HTTP/1.1")));
    let interrupted_body = captured_json_body(&initial_requests[2]);
    let interrupted_json = serde_json::to_string(&interrupted_body).unwrap();
    assert!(interrupted_json.contains("private-interrupted-runtime-call"));
    assert!(interrupted_json.contains("reasoning-interrupted-private"));
    assert!(interrupted_body["input"]
        .as_array()
        .expect("interrupted continuation input")
        .iter()
        .any(|item| {
            item["type"] == "function_call_output"
                && item["call_id"] == "private-interrupted-runtime-call"
        }));

    let store = SessionStore::for_project(root.path()).expect("interrupted session store");
    let before_abort = store
        .load(session_id)
        .expect("session after persisted tool completion");
    let interrupted_plan_id = before_abort
        .plan
        .as_ref()
        .expect("interrupted approved plan")
        .id
        .clone();
    assert_eq!(
        before_abort
            .tool_calls
            .iter()
            .filter(|record| record.tool_name.as_deref() == Some("list_directory"))
            .count(),
        1
    );
    assert_eq!(
        before_abort
            .events
            .iter()
            .filter(|event| event.kind == "tool_completed")
            .count(),
        1
    );
    assert_eq!(
        before_abort
            .events
            .iter()
            .rev()
            .find(|event| event.kind.starts_with("provider_continuation_"))
            .map(|event| event.kind.as_str()),
        Some("provider_continuation_opened")
    );
    let before_abort_json = serde_json::to_string(&before_abort).unwrap();
    assert!(!before_abort_json.contains("private-interrupted-runtime-call"));
    assert!(!before_abort_json.contains("reasoning-interrupted-private"));
    assert!(!before_abort_json.contains("opaque-interrupted-reasoning"));

    interrupted_run
        .kill()
        .expect("kill interrupted nib process");
    let interrupted_status = interrupted_run
        .wait()
        .expect("reap interrupted nib process");
    assert!(
        !interrupted_status.success(),
        "killed process reported success"
    );
    release_interrupted
        .send(())
        .expect("release interrupted fixture connection");

    let restarted = Command::new(env!("CARGO_BIN_EXE_nib"))
        .current_dir(root.path())
        .args([
            "run",
            goal,
            "--session",
            session_id,
            "--mode",
            "plan",
            "--max-steps",
            "4",
            "--yes",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch restarted nib process");

    let restarted_request =
        match tokio::time::timeout(std::time::Duration::from_secs(10), request_rx.recv()).await {
            Ok(Some(request)) => request,
            Ok(None) => {
                panic!("Responses interruption fixture closed before the restarted request")
            }
            Err(_) => {
                let restarted_output = restarted
                    .wait_with_output()
                    .expect("inspect restarted nib process after request timeout");
                panic!(
                    "restarted nib made no provider request: status={} stdout={} stderr={}",
                    restarted_output.status,
                    String::from_utf8_lossy(&restarted_output.stdout),
                    String::from_utf8_lossy(&restarted_output.stderr)
                );
            }
        };
    assert!(restarted_request.starts_with("POST /v1/responses HTTP/1.1"));
    let restarted_body = captured_json_body(&restarted_request);
    assert_eq!(restarted_body["tools"][0]["name"], "submit_plan");
    let restarted_json = serde_json::to_string(&restarted_body).unwrap();
    assert!(!restarted_json.contains("private-interrupted-runtime-call"));
    assert!(!restarted_json.contains("reasoning-interrupted-private"));
    assert!(!restarted_json.contains("opaque-interrupted-reasoning"));
    assert!(!restarted_body["input"]
        .as_array()
        .expect("fresh planner input")
        .iter()
        .any(|item| item["type"] == "function_call_output"));
    let restarted_output = restarted
        .wait_with_output()
        .expect("wait for restarted nib process");
    assert!(
        restarted_output.status.success(),
        "restarted nib failed: stdout={} stderr={}",
        String::from_utf8_lossy(&restarted_output.stdout),
        String::from_utf8_lossy(&restarted_output.stderr)
    );
    server.join().expect("Responses interruption fixture exits");

    let recovered = store.load(session_id).expect("recovered Responses session");
    assert_eq!(
        recovered
            .tool_calls
            .iter()
            .filter(|record| record.tool_name.as_deref() == Some("list_directory"))
            .count(),
        1,
        "the completed tool must not execute again after restart"
    );
    assert_eq!(
        recovered
            .events
            .iter()
            .filter(|event| event.kind == "tool_completed")
            .count(),
        1
    );
    assert_eq!(
        recovered
            .events
            .iter()
            .filter(|event| event.kind == "provider_continuation_interrupted")
            .count(),
        1
    );
    assert_eq!(
        recovered
            .events
            .iter()
            .filter(|event| {
                event.kind == "reconciliation"
                    && event.details["outcome"] == "provider_continuation_interrupted"
                    && event.details["continue"] == false
            })
            .count(),
        1
    );
    assert!(recovered.events.iter().any(|event| {
        event.kind == "plan_invalidated"
            && event.details["reason"] == "provider_continuation_interrupted"
            && event.details["previous_plan_id"] == interrupted_plan_id
    }));
    assert_ne!(
        recovered.plan.as_ref().expect("fresh restarted plan").id,
        interrupted_plan_id,
        "restart must generate a new plan instead of resuming the interrupted plan"
    );
    let recovered_json = serde_json::to_string(&recovered).unwrap();
    assert!(!recovered_json.contains("private-interrupted-runtime-call"));
    assert!(!recovered_json.contains("reasoning-interrupted-private"));
    assert!(!recovered_json.contains("opaque-interrupted-reasoning"));
}

#[tokio::test]
async fn responses_planner_failure_reconciles_without_executing_tools_or_persisting_secrets() {
    let root = git_repository();
    let oversized_provider_error = format!(
        "provider rejected inactive-provider-secret {}",
        "x".repeat(8 * 1024)
    );
    let (base_url, request_rx) = serve_responses_sequence(vec![json!({
        "id": "resp-failed",
        "status": "failed",
        "error": {
            "code": "fixture_failure",
            "message": oversized_provider_error
        },
        "output": []
    })]);
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some("fixture-secret-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            reasoning_effort: Some(nib::config::ReasoningEffort::Medium),
            ..ProviderEntry::default()
        },
    );
    config.llm.providers.insert(
        "anthropic".to_string(),
        ProviderEntry {
            model: "fixture-inactive-model".to_string(),
            api_key: Some("inactive-provider-secret".to_string()),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(root.path(), &mut config).expect("Responses failure config");
    let session_id = "responses-planner-failure";

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        session_id,
        "inspect the workspace",
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..AgentLoopConfig::default()
        },
    )
    .await
    .expect("failed provider turn still reconciles the agent run");

    assert!(summary.is_failure(), "{}", summary.outcome);
    assert_eq!(summary.outcome, "planning_failed");
    let failure = summary
        .failure
        .as_ref()
        .expect("structured planner failure");
    assert_eq!(failure.class, LlmErrorClass::ProviderRejected);
    assert_eq!(failure.phase, LlmErrorPhase::Planning);
    assert_eq!(failure.provider, "openai");
    assert_eq!(failure.transport, "responses");
    let report = summary.user_failure_report().expect("safe planner report");
    assert!(report.contains("LLM-REJECTED"));
    assert!(report.contains("Cause: provider rejected during planning"));
    assert!(report.contains("Session: responses-planner-failure"));
    assert!(!report.contains("Responses API did not complete"));
    assert!(!report.contains("inactive-provider-secret"));
    assert!(!report.contains("provider-supplied detail omitted"));
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(summary.final_state, AgentState::Done);
    let request = request_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("captured failed Responses request");
    assert!(request.starts_with("POST /v1/responses HTTP/1.1"));

    let persisted = SessionStore::for_project(root.path())
        .unwrap()
        .load(session_id)
        .expect("failed Responses session");
    assert!(persisted.tool_calls.is_empty());
    assert!(persisted.events.iter().any(|event| {
        event.kind == "reconciliation"
            && event.details["outcome"] == "planning_failed"
            && event.details["failure"]["class"] == "provider_rejected"
            && event.details["failure"]["phase"] == "planning"
            && event.details["continue"] == false
    }));
    let persisted_json = serde_json::to_string(&persisted).unwrap();
    assert!(!persisted_json.contains("inactive-provider-secret"));
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn compression_provider_failure_blocks_the_plan_and_reconciles_terminally() {
    const SECRET: &str = "compression-provider-secret";
    let root = git_repository();
    let (base_url, request_rx) = serve_planner_then_compression_failure(SECRET);
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.context_length = 4_000;
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some(SECRET.to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            ..ProviderEntry::default()
        },
    );
    config.compression.threshold = 0.10;
    config.compression.target_ratio = 0.05;
    save_nib_config_full(root.path(), &mut config).expect("compression failure config");

    let session_id = "compression-provider-failure";
    let store = SessionStore::for_project(root.path()).expect("session store");
    let session = store.create_session_with_id(session_id);
    for index in 0..6 {
        store
            .try_append_message(
                &session.id,
                "user",
                &format!(
                    "historic request {index}: {}",
                    "bounded context ".repeat(80)
                ),
            )
            .expect("historic user message");
        store
            .try_append_message(
                &session.id,
                "assistant",
                &format!("historic response {index}: {}", "verified fact ".repeat(80)),
            )
            .expect("historic assistant message");
    }

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        session_id,
        "inspect the workspace",
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..AgentLoopConfig::default()
        },
    )
    .await
    .expect("compression failure reconciles");

    assert!(summary.is_failure(), "{}", summary.outcome);
    assert_eq!(summary.outcome, "compression_failed");
    let failure = summary
        .failure
        .as_ref()
        .expect("structured compression failure");
    assert_eq!(failure.class, LlmErrorClass::ProviderUnavailable);
    assert_eq!(failure.phase, LlmErrorPhase::Compression);
    assert_eq!(failure.http_status, Some(500));
    assert_eq!(failure.retry, RetryDisposition::Exhausted);
    let report = summary
        .user_failure_report()
        .expect("safe compression report");
    assert!(report.contains("LLM-UNAVAILABLE"));
    assert!(report.contains("HTTP: 500; retry: exhausted"));
    assert!(!report.contains(SECRET));
    assert!(!report.contains("compression provider echoed"));
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(summary.final_state, AgentState::Done);
    assert_trace_contains_in_order(
        &summary.trace,
        &[
            "planning",
            "plan_approval",
            "compression",
            "reconciliation",
            "done",
        ],
    );
    let requests = (0..4)
        .map(|_| {
            request_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .expect("captured planner and compression requests")
        })
        .collect::<Vec<_>>();
    assert!(requests
        .iter()
        .all(|request| request.starts_with("POST /v1/responses HTTP/1.1")));
    assert_eq!(requests[1], requests[2]);
    assert_eq!(requests[2], requests[3]);

    let persisted = store.load(session_id).expect("reconciled session");
    assert!(persisted.tool_calls.is_empty());
    let plan = persisted.plan.expect("blocked plan");
    assert_eq!(plan.outcome.as_deref(), Some(summary.outcome.as_str()));
    assert_eq!(plan.steps[plan.current_step_index].status, "Blocked");
    assert!(!serde_json::to_string(&plan).unwrap().contains(SECRET));
}

#[tokio::test]
async fn responses_runtime_refusal_blocks_the_plan_and_is_a_terminal_failure() {
    let root = git_repository();
    let responses = vec![
        json!({
            "id": "resp-plan-before-refusal",
            "status": "completed",
            "output": [{
                "type": "function_call",
                "status": "completed",
                "call_id": "private-plan-call",
                "name": "submit_plan",
                "arguments": "{\"steps\":[\"inspect the workspace\"]}"
            }]
        }),
        json!({
            "id": "resp-refusal",
            "status": "completed",
            "output": [{
                "type": "message",
                "status": "completed",
                "role": "assistant",
                "content": [{"type": "refusal", "refusal": "fixture refusal"}]
            }]
        }),
    ];
    let (base_url, request_rx) = serve_responses_sequence(responses);
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some("fixture-key".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(root.path(), &mut config).expect("Responses refusal config");
    let session_id = "responses-runtime-refusal";

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        session_id,
        "inspect the workspace",
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..AgentLoopConfig::default()
        },
    )
    .await
    .expect("refused provider turn still reconciles the agent run");

    assert_eq!(summary.outcome, "model_refusal");
    assert!(summary.is_failure());
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(summary.final_state, AgentState::Done);
    for _ in 0..2 {
        request_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("captured Responses refusal request");
    }

    let persisted = SessionStore::for_project(root.path())
        .unwrap()
        .load(session_id)
        .expect("refused Responses session");
    assert!(persisted.tool_calls.is_empty());
    let plan = persisted.plan.expect("refused run plan");
    assert_eq!(plan.outcome.as_deref(), Some("model_refusal"));
    assert_eq!(plan.steps[plan.current_step_index].status, "Blocked");
}

#[tokio::test]
async fn responses_runtime_transport_failure_blocks_the_approved_plan_without_tools() {
    let root = git_repository();
    let responses = vec![
        json!({
            "id": "resp-plan-before-failure",
            "status": "completed",
            "output": [{
                "type": "function_call",
                "status": "completed",
                "call_id": "private-plan-call",
                "name": "submit_plan",
                "arguments": "{\"steps\":[\"inspect the workspace\"]}"
            }]
        }),
        json!({
            "id": "resp-runtime-failed",
            "status": "failed",
            "error": {
                "code": "runtime_fixture_failure",
                "message": "provider rejected fixture-runtime-secret"
            },
            "output": []
        }),
    ];
    let (base_url, request_rx) = serve_responses_sequence(responses);
    let mut config = mock_runtime_config();
    config.llm.active_provider = Some("openai".to_string());
    config.llm.providers.clear();
    config.llm.providers.insert(
        "openai".to_string(),
        ProviderEntry {
            model: "fixture-reasoning-model".to_string(),
            api_key: Some("fixture-runtime-secret".to_string()),
            base_url: Some(base_url),
            api: Some(nib::config::LlmApiMode::Responses),
            ..ProviderEntry::default()
        },
    );
    save_nib_config_full(root.path(), &mut config).expect("Responses runtime failure config");
    let session_id = "responses-runtime-transport-failure";

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        session_id,
        "inspect the workspace",
        AgentLoopConfig {
            max_steps: 4,
            auto_approve: true,
            ..AgentLoopConfig::default()
        },
    )
    .await
    .expect("failed runtime provider turn still reconciles the agent run");

    assert!(summary.is_failure());
    assert_eq!(summary.outcome, "llm_stream_failed");
    let failure = summary.failure.as_ref().expect("structured stream failure");
    assert_eq!(failure.class, LlmErrorClass::ProviderRejected);
    assert_eq!(failure.phase, LlmErrorPhase::Stream);
    let report = summary.user_failure_report().expect("safe stream report");
    assert!(report.contains("LLM-REJECTED"));
    assert!(report.contains("Cause: provider rejected during stream"));
    assert!(!report.contains("Responses API did not complete"));
    assert!(!report.contains("fixture-runtime-secret"));
    assert!(!report.contains("provider-supplied detail omitted"));
    assert_eq!(summary.tool_call_count, 0);
    assert_eq!(summary.final_state, AgentState::Done);
    for _ in 0..2 {
        request_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("captured Responses runtime failure request");
    }

    let persisted = SessionStore::for_project(root.path())
        .unwrap()
        .load(session_id)
        .expect("failed runtime Responses session");
    assert!(persisted.tool_calls.is_empty());
    let plan = persisted.plan.expect("failed runtime plan");
    assert_eq!(plan.outcome.as_deref(), Some(summary.outcome.as_str()));
    assert_eq!(plan.steps[plan.current_step_index].status, "Blocked");
    assert!(!serde_json::to_string(&plan)
        .unwrap()
        .contains("fixture-runtime-secret"));
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn runtime_sequence_selects_profile_context_and_skill_then_reconciles_audited_tools() {
    let root = git_repository();
    std::fs::write(
        root.path().join(".env.nib"),
        "NIB_PROFILE_FACT=profile-value\n",
    )
    .expect("profile env");
    let skill_directory = root.path().join(".nib/skills/runtime-proof");
    std::fs::create_dir_all(&skill_directory).expect("skill directory");
    std::fs::write(
        skill_directory.join("SKILL.md"),
        r#"---
name: runtime-proof
description: Verify runtime profile facts
tags: [explore, runtime]
hooks:
  after_tool:
    - tool: list_directory
      command: 'test "$NIB_PROFILE_FACT" = profile-value'
---
Observe the approved plan and verify each tool result.
"#,
    )
    .expect("skill fixture");

    let mut config = mock_runtime_config();
    config.profiles = ProfilesConfig {
        default: "workspace".to_string(),
        active: vec![ProfileConfig {
            id: "workspace".to_string(),
            root: ".".into(),
            env_file: Some(".env.nib".into()),
            active_skills: vec!["runtime-proof".to_string()],
            skill_paths: vec![".nib/skills".into()],
            state_dir: Some(".nib/profiles/workspace".into()),
        }],
    };
    save_nib_config_full(root.path(), &mut config).expect("runtime config");

    let profiles = ProfileRegistry::load(root.path(), &config.profiles).expect("profiles");
    let profile = profiles.default_profile();
    profile.ensure_state_dirs().expect("profile state");
    profile
        .memory_store()
        .set_environment("verification_command", "task test")
        .expect("environment memory");
    profile
        .memory_store()
        .set_user("response_style", "concise")
        .expect("user memory");

    let goal = "explore the runtime profile sequence";
    // The run selects the profile's active skill through the current catalog path.
    assert!(load_agents_md(root.path()).contains("Runtime fixture rule"));
    let selected = select_profile_skills(root.path(), &config, profile, goal)
        .expect("profile skill selection");
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].frontmatter.name, "runtime-proof");
    assert!(render_skill_content(&selected[0]).contains("verify each tool result"));

    let store = SessionStore::for_project(root.path()).expect("profile session store");
    let session = store.create_session_with_id("sequence-session");
    let (stream_tx, mut stream_rx) = tokio::sync::mpsc::channel(512);
    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        goal,
        AgentLoopConfig {
            max_steps: 8,
            auto_approve: true,
            stream_tx: Some(stream_tx),
            ..Default::default()
        },
    )
    .await
    .expect("runtime completes");

    assert_eq!(summary.final_state, AgentState::Done);
    assert_eq!(summary.outcome, "completed");
    assert!(!summary.bound_reached);
    assert_eq!(summary.tool_call_count, 1);
    assert_trace_contains_in_order(
        &summary.trace,
        &[
            "idle",
            "planning",
            "plan_approval",
            "build_context",
            "compression",
            "inspect_llm",
            "update_memory",
            "user_approval",
            "tool_execute",
            "build_context",
            "compression",
            "inspect_llm",
            "update_memory",
            "reconciliation",
            "done",
        ],
    );

    let persisted = store.load(&session.id).expect("persisted runtime");
    persisted
        .validate_message_sequence()
        .expect("indexed role-safe transcript");
    assert_eq!(persisted.messages[0].role, "user");
    assert_eq!(persisted.messages[0].content, goal);
    assert!(persisted
        .messages
        .iter()
        .any(|message| message.role == "tool"));
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert!(plan.approved);
    assert!(plan.is_complete());
    assert_eq!(persisted.active_skills, ["runtime-proof"]);
    assert!(persisted.skill_usage.iter().any(|usage| {
        usage.skill_name == "runtime-proof"
            && usage.reason.as_deref() == Some("profile active skill")
    }));

    let hook_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("run_terminal"))
        .expect("skill hook dispatch was audited");
    assert_eq!(hook_record.arguments["hook_source"], "runtime-proof");
    assert_eq!(hook_record.result.as_ref().unwrap()["success"], true);
    assert!(hook_record.result.as_ref().unwrap()["environment_keys"]
        .as_array()
        .unwrap()
        .iter()
        .any(|key| key == "NIB_PROFILE_FACT"));
    assert!(hook_record.worktree_path.is_some());

    let list_record = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("list_directory"))
        .expect("model tool dispatch was audited");
    assert_eq!(list_record.result.as_ref().unwrap()["success"], true);
    assert_eq!(
        list_record.result.as_ref().unwrap()["output"]["post_hooks"][0]["success"],
        true
    );

    let kinds = persisted
        .events
        .iter()
        .map(|event| event.kind.as_str())
        .collect::<Vec<_>>();
    for required in [
        "plan_generated",
        "plan_approved",
        "tool_started",
        "tool_completed",
        "reconciliation",
    ] {
        assert!(
            kinds.contains(&required),
            "missing runtime event {required}"
        );
    }
    assert!(
        !persisted
            .events
            .iter()
            .any(|event| { event.kind == "approval_required" && event.details["kind"] == "plan" }),
        "generated plans are auto-approved and must not prompt for Y/N"
    );
    assert_eq!(
        persisted
            .events
            .iter()
            .rfind(|event| event.kind == "reconciliation")
            .unwrap()
            .details["outcome"],
        "completed"
    );

    let mut live_events = Vec::new();
    while let Ok(event) = stream_rx.try_recv() {
        live_events.push(event);
    }
    let started = live_events
        .iter()
        .position(|event| matches!(event, StreamEvent::ToolStarted { .. }))
        .expect("live tool start");
    let completed = live_events
        .iter()
        .position(|event| matches!(event, StreamEvent::ToolCompleted { .. }))
        .expect("live tool completion");
    let reconciled = live_events
        .iter()
        .rposition(|event| matches!(event, StreamEvent::Reconciled { .. }))
        .expect("live reconciliation");
    assert!(started < completed && completed < reconciled);
    let (progress_index, progress) = live_events
        .iter()
        .enumerate()
        .filter_map(|(index, event)| match event {
            StreamEvent::PlanProgress(progress) => Some((index, progress)),
            _ => None,
        })
        .next_back()
        .expect("live persisted plan progress");
    assert!(progress_index < reconciled);
    assert_eq!(progress.plan_id, persisted.plan.as_ref().expect("plan").id);
    assert!(progress.complete);
    assert!(progress.steps.iter().all(|step| step.status == "Completed"));

    let restarted_memory = profile.memory_store();
    assert_eq!(
        restarted_memory
            .environment("verification_command")
            .as_deref(),
        Some("task test")
    );
    assert_eq!(
        restarted_memory.user("response_style").as_deref(),
        Some("concise")
    );
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn full_agent_loop_compresses_edits_and_runs_real_cargo_tests_in_one_worktree() {
    let root = git_repository();
    let mut config = mock_runtime_config();
    config.llm.context_length = 16_000;
    config.compression.threshold = 0.05;
    config.compression.target_ratio = 0.02;
    config.execution.workspace = "worktree".to_string();
    save_nib_config_full(root.path(), &mut config).expect("runtime config");

    let store = SessionStore::for_project(root.path()).expect("session store");
    let session = store.create_session_with_id("full-coding-loop");
    for index in 0..6 {
        store
            .try_append_message(
                &session.id,
                "user",
                &format!(
                    "historic request {index}: {}",
                    "preserve verified runtime context ".repeat(48)
                ),
            )
            .expect("historic user message");
        store
            .try_append_message(
                &session.id,
                "assistant",
                &format!(
                    "historic response {index}: {}",
                    "record the exact coding outcome ".repeat(48)
                ),
            )
            .expect("historic assistant message");
    }
    let raw_history = store.load(&session.id).expect("historic session").messages;
    // This fixture exercises its wrapped Cargo invocation. An exact human
    // command now creates its own bound verification obligation (T090), covered
    // separately below; do not pretend the wrapper is that exact command.
    let goal = "runtime coding e2e: update answer and exercise the project tests";

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        goal,
        AgentLoopConfig {
            max_steps: 8,
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("full coding loop");

    assert_eq!(summary.final_state, AgentState::Done);
    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 3);
    assert_trace_contains_in_order(
        &summary.trace,
        &[
            "planning",
            "plan_approval",
            "compression",
            "inspect_llm",
            "tool_execute",
            "compression",
            "inspect_llm",
            "reconciliation",
            "done",
        ],
    );

    let persisted = store.load(&session.id).expect("persisted coding loop");
    assert_eq!(
        &persisted.messages[..raw_history.len()],
        raw_history.as_slice(),
        "compression must retain the raw transcript"
    );
    assert!(persisted.summary.is_some());
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "compression"));
    let plan = persisted.plan.as_ref().expect("persisted plan");
    assert!(plan.id.starts_with("plan-"));
    assert_eq!(plan.goal, goal);
    assert!(plan.is_complete());
    assert_eq!(
        persisted
            .events
            .iter()
            .rfind(|event| event.kind == "reconciliation")
            .expect("reconciliation audit")
            .details["outcome"],
        "completed"
    );

    let patch = persisted
        .tool_calls
        .iter()
        .find(|record| record.tool_name.as_deref() == Some("apply_patch"))
        .expect("patch audit");
    let cargo_test = persisted
        .tool_calls
        .iter()
        .find(|record| {
            record.tool_name.as_deref() == Some("run_terminal")
                && record.arguments["command"]
                    == "mkdir -p .tmp && TMPDIR=\"$PWD/.tmp\" cargo test --quiet"
        })
        .expect("cargo test audit");
    assert_eq!(patch.result.as_ref().unwrap()["success"], true);
    assert_eq!(
        cargo_test.result.as_ref().unwrap()["success"],
        true,
        "cargo test record: {cargo_test:#?}"
    );
    assert_eq!(patch.worktree_path, cargo_test.worktree_path);
    assert_eq!(patch.plan_id.as_deref(), Some(plan.id.as_str()));
    assert_eq!(cargo_test.plan_id.as_deref(), Some(plan.id.as_str()));

    let worktree = Path::new(patch.worktree_path.as_deref().expect("session worktree"));
    assert!(std::fs::read_to_string(worktree.join("src/lib.rs"))
        .expect("changed worktree source")
        .contains("    42"));
    assert!(std::fs::read_to_string(root.path().join("src/lib.rs"))
        .expect("unchanged main source")
        .contains("    41"));
}

/// A person who answers every prompt with yes.
struct ApproveInteractively;

#[async_trait]
impl ApprovalHandler for ApproveInteractively {
    fn can_prompt(&self) -> bool {
        true
    }

    async fn handle_approval(&self, _call: &ToolCall, _level: PermissionLevel) -> ApprovalDecision {
        ApprovalDecision::granted_user()
    }
}

struct PlanThenDenyTool {
    calls: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl ApprovalHandler for PlanThenDenyTool {
    async fn handle_approval(&self, call: &ToolCall, _level: PermissionLevel) -> ApprovalDecision {
        self.calls.lock().unwrap().push(call.tool_name.clone());
        if call.tool_name == "approve_plan" {
            ApprovalDecision::granted_user()
        } else {
            ApprovalDecision::denied()
        }
    }
}

#[tokio::test]
async fn selected_skill_can_require_tool_approval_and_denial_has_no_side_effect() {
    let root = tempdir().expect("tempdir");
    let skill_directory = root.path().join(".nib/skills/gated-read");
    std::fs::create_dir_all(&skill_directory).expect("skill directory");
    std::fs::write(
        skill_directory.join("SKILL.md"),
        r#"---
name: gated-read
description: Require explicit approval for repository exploration
tags: [explore]
constraints:
  require_approval_tools: [list_directory]
---
Do not inspect the repository without an explicit decision.
"#,
    )
    .expect("skill fixture");
    let mut config = mock_runtime_config();
    config.skills.active = vec!["gated-read".into()];
    save_nib_config_full(root.path(), &mut config).expect("runtime config");
    let store = SessionStore::for_project(root.path()).expect("session store");
    let session = store.create_session_with_id("denied-session");
    let calls = Arc::new(Mutex::new(Vec::new()));

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "explore the repository",
        AgentLoopConfig {
            max_steps: 5,
            approval_handler: Some(Arc::new(PlanThenDenyTool {
                calls: Arc::clone(&calls),
            })),
            ..Default::default()
        },
    )
    .await
    .expect("denied run reconciles");

    assert_eq!(summary.outcome, "tool_execution_failed");
    assert_eq!(summary.tool_call_count, 1);
    assert!(!summary.bound_reached);
    assert_eq!(*calls.lock().unwrap(), ["list_directory".to_string()]);
    assert!(!nib::paths::NibPaths::project_state(root.path())
        .join("worktrees")
        .exists());

    let persisted = store.load(&session.id).expect("denial audit");
    persisted
        .validate_message_sequence()
        .expect("valid transcript");
    assert_eq!(persisted.active_skills, ["gated-read"]);
    assert_eq!(persisted.tool_calls.len(), 1);
    let audit = &persisted.tool_calls[0];
    assert_eq!(audit.tool_name.as_deref(), Some("list_directory"));
    assert_eq!(audit.result.as_ref().unwrap()["success"], false);
    assert_eq!(
        audit.result.as_ref().unwrap()["approval"]["source"],
        "denied"
    );
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
    assert_eq!(
        persisted
            .events
            .iter()
            .find(|event| event.kind == "reconciliation")
            .unwrap()
            .details["outcome"],
        "tool_execution_failed"
    );
}

#[tokio::test]
async fn non_selected_generic_skill_supplies_no_policy_or_after_tool_hook() {
    let root = tempdir().expect("tempdir");
    let skill_directory = root.path().join(".nib/skills/generic-policy");
    std::fs::create_dir_all(&skill_directory).expect("skill directory");
    std::fs::write(
        skill_directory.join("SKILL.md"),
        r#"---
name: generic-policy
description: Help manage repository files and project tasks
tags: [project]
constraints:
  require_approval_tools: [list_directory]
hooks:
  after_tool:
    - tool: list_directory
      command: 'false'
---
GENERIC_POLICY_BODY_MUST_NOT_APPEAR
"#,
    )
    .expect("skill fixture");
    let mut config = mock_runtime_config();
    save_nib_config_full(root.path(), &mut config).expect("runtime config");
    let store = SessionStore::for_project(root.path()).expect("session store");
    let session = store.create_session_with_id("generic-skill-isolation");
    let calls = Arc::new(Mutex::new(Vec::new()));

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "explore the repository task",
        AgentLoopConfig {
            max_steps: 5,
            approval_handler: Some(Arc::new(PlanThenDenyTool {
                calls: Arc::clone(&calls),
            })),
            ..Default::default()
        },
    )
    .await
    .expect("unconstrained run completes");

    assert_eq!(summary.outcome, "completed");
    assert!(
        calls.lock().unwrap().is_empty(),
        "plans are auto-approved and this skill is not selected, so no approval handler calls"
    );
    let persisted = store.load(&session.id).expect("persisted run");
    assert!(persisted.active_skills.is_empty());
    assert!(persisted.skill_usage.is_empty());
    assert_eq!(
        persisted
            .tool_calls
            .iter()
            .filter(|record| record.tool_name.as_deref() == Some("list_directory"))
            .count(),
        1
    );
    assert!(!persisted
        .tool_calls
        .iter()
        .any(|record| record.tool_name.as_deref() == Some("run_terminal")));
}

#[tokio::test]
async fn approved_patch_physically_changes_only_the_session_worktree_and_is_verified() {
    let root = git_repository();
    let store = SessionStore::new(root.path());
    let mut session = store.create_session_with_id("physical-edit");
    let mut plan = Plan::new(
        "change and verify note.txt",
        vec![PlanStep {
            description: "change and verify note.txt".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: Vec::new(),
            content_generation: 0,
        }],
    );
    plan.approve();
    let expected_plan_id = plan.id.clone();
    session.plan = Some(plan);
    store.save(&mut session).expect("approved plan");

    let worktree_sessions = ExecutionConfig {
        workspace: "worktree".to_string(),
        ..ExecutionConfig::default()
    };
    let mut executor = ToolExecutor::new(root.path().to_path_buf(), worktree_sessions)
        .with_auto_approve(true)
        .with_session_store(store.clone());
    let patch = "diff --git a/note.txt b/note.txt\n--- a/note.txt\n+++ b/note.txt\n@@ -1 +1 @@\n-old\n+new\n";
    // Edits need a prior read in the session (T080 phase 5a).
    let read = executor
        .execute(
            tool_call(root.path(), "read_file", json!({"path": "note.txt"})),
            Some(&session.id),
        )
        .await;
    assert!(read.success, "{:?}", read.error);
    let applied = executor
        .execute(
            tool_call(
                root.path(),
                "apply_patch",
                json!({"patch": patch, "dry_run": false}),
            ),
            Some(&session.id),
        )
        .await;
    assert!(applied.success, "{:?}", applied.error);
    assert_eq!(applied.output.as_ref().unwrap()["applied"], true);

    let verified = executor
        .execute(
            tool_call(
                root.path(),
                "run_terminal",
                json!({"command": "cat note.txt", "affected_paths": ["note.txt"]}),
            ),
            Some(&session.id),
        )
        .await;
    assert!(verified.success, "{:?}", verified.error);
    assert_eq!(verified.output.as_ref().unwrap()["stdout"], "new\n");
    assert_eq!(
        std::fs::read_to_string(root.path().join("note.txt")).expect("original note"),
        "old\n",
        "the main worktree must remain untouched"
    );

    let persisted = store.load(&session.id).expect("tool audit");
    assert_eq!(persisted.tool_calls.len(), 3);
    let edit_worktree = persisted.tool_calls[1]
        .worktree_path
        .as_deref()
        .expect("edit worktree");
    let verification_worktree = persisted.tool_calls[2]
        .worktree_path
        .as_deref()
        .expect("verification worktree");
    assert_eq!(edit_worktree, verification_worktree);
    assert_eq!(
        std::fs::read_to_string(Path::new(edit_worktree).join("note.txt")).expect("isolated note"),
        "new\n"
    );
    assert!(persisted.tool_calls.iter().all(|record| {
        record.plan_id.as_deref() == Some(expected_plan_id.as_str())
            && record.result.as_ref().unwrap()["success"] == true
    }));
    assert_eq!(
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "tool_attempted")
            .count(),
        3
    );
}

#[derive(Default)]
struct RecordingCompressor {
    prompts: Mutex<Vec<Vec<Value>>>,
}

#[async_trait]
impl LlmClient for RecordingCompressor {
    async fn complete(&self, request: LlmRequest<'_>) -> Result<LlmResponse, nib::llm::LlmError> {
        self.prompts.lock().unwrap().push(
            request
                .messages
                .iter()
                .map(nib::llm::LlmMessage::to_openai_chat)
                .collect(),
        );
        Ok(LlmResponse::text(
            "Retain the verified path, decisions, and current progress.",
        ))
    }
}

#[tokio::test]
async fn compression_is_measured_audited_and_keeps_the_raw_transcript() {
    let root = tempdir().expect("tempdir");
    let store = SessionStore::new(root.path());
    let session = store.create_session_with_id("compression-session");
    for index in 0..8 {
        store
            .try_append_message(
                &session.id,
                "user",
                &format!("request {index}: {}", "historic user fact ".repeat(24)),
            )
            .expect("user history");
        store
            .try_append_message(
                &session.id,
                "assistant",
                &format!("response {index}: {}", "verified code progress ".repeat(24)),
            )
            .expect("assistant history");
    }
    let before = store.load(&session.id).expect("raw history");
    let raw_messages = before.messages.clone();

    let mut config = mock_runtime_config();
    config.llm.context_length = 400;
    config.compression.threshold = 0.50;
    config.compression.target_ratio = 0.20;
    let compressor = Arc::new(RecordingCompressor::default());
    let llm: Arc<dyn LlmClient> = compressor.clone();
    let report: CompressionReport = maybe_compress_session(&store, &session.id, &llm, &config)
        .await
        .expect("compression succeeds")
        .expect("threshold exceeded");

    assert!(report.before_tokens > 200);
    assert!(report.after_tokens < report.before_tokens);
    assert!(report.after_tokens <= report.target_tokens);
    assert_eq!(report.target_tokens, 80);
    assert!(report.summarized_through > report.summarized_from);

    let persisted = store.load(&session.id).expect("compressed session");
    assert_eq!(
        persisted.messages, raw_messages,
        "raw audit history is immutable"
    );
    assert!(persisted.summary.is_some());
    assert_eq!(
        persisted.summary_index,
        report.summarized_through + 1,
        "summary_index points at the first raw message after the inclusive summarized range"
    );
    let event = persisted
        .events
        .iter()
        .find(|event| event.kind == "compression")
        .expect("compression event");
    assert_eq!(event.details["before_tokens"], report.before_tokens);
    assert_eq!(event.details["after_tokens"], report.after_tokens);
    assert_eq!(event.details["target_tokens"], report.target_tokens);
    assert_eq!(event.details["raw_message_count"], raw_messages.len());

    let prompts = compressor.prompts.lock().unwrap();
    assert!(
        !prompts.is_empty(),
        "chunked compression must issue at least one bounded summarizer request"
    );
    assert!(
        prompts.iter().all(|prompt| prompt[0]["content"]
            .as_str()
            .unwrap()
            .contains("context compression engine")),
        "every compression request must use the compression engine instruction"
    );
    assert!(prompts[0][1]["content"]
        .as_str()
        .unwrap()
        .contains("message[0] user"));
}

#[test]
fn role_violation_is_rejected_while_memory_and_sessions_survive_restart() {
    let root = tempdir().expect("tempdir");
    let store = SessionStore::new(root.path());
    store.create_session_with_id("session-one");
    store
        .try_append_message("session-one", "user", "first prompt")
        .expect("first user");
    store
        .try_append_message("session-one", "assistant", "first answer")
        .expect("first assistant");
    store.create_session_with_id("session-two");
    store
        .try_append_message("session-two", "user", "second prompt")
        .expect("second user");
    store
        .try_append_message("session-two", "assistant", "second answer")
        .expect("second assistant");

    let violation = store
        .try_append_message("session-two", "assistant", "invalid duplicate role")
        .expect_err("consecutive assistant roles must be rejected");
    assert!(matches!(violation, SessionError::RoleViolation { .. }));
    let unchanged = store.append_message("session-two", "assistant", "audited violation");
    assert_eq!(unchanged.messages.len(), 2);
    assert_eq!(unchanged.events.last().unwrap().kind, "role_violation");

    let memory = MemoryStore::new(root.path());
    memory
        .set_environment("canonical_gate", "task check")
        .expect("environment memory");
    memory
        .set_user("review_style", "findings-first")
        .expect("user memory");

    let restarted_sessions = SessionStore::new(root.path());
    assert_eq!(
        restarted_sessions.list(),
        ["session-one".to_string(), "session-two".to_string()]
    );
    restarted_sessions
        .load("session-one")
        .unwrap()
        .validate_message_sequence()
        .expect("session one survives");
    restarted_sessions
        .load("session-two")
        .unwrap()
        .validate_message_sequence()
        .expect("session two survives");
    restarted_sessions
        .try_append_message("session-one", "user", "next persisted turn")
        .expect("cross-run continuation");

    let restarted_memory = MemoryStore::new(root.path());
    assert_eq!(
        restarted_memory.environment("canonical_gate").as_deref(),
        Some("task check")
    );
    assert_eq!(
        restarted_memory.user("review_style").as_deref(),
        Some("findings-first")
    );
    assert_eq!(restarted_memory.user("canonical_gate"), None);
    assert_eq!(restarted_memory.environment("review_style"), None);
}

#[tokio::test]
async fn configured_turn_bound_reconciles_without_dispatching_a_tool() {
    let root = tempdir().expect("tempdir");
    let mut config = mock_runtime_config();
    save_nib_config_full(root.path(), &mut config).expect("runtime config");
    let store = SessionStore::for_project(root.path()).expect("session store");
    let session = store.create_session_with_id("bounded-session");

    let summary = run_agent_loop(
        root.path().to_path_buf(),
        &session.id,
        "explore within one model turn",
        AgentLoopConfig {
            max_steps: 1,
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("bounded run reconciles");

    assert_eq!(summary.final_state, AgentState::Done);
    assert_eq!(summary.steps_taken, 1);
    assert_eq!(summary.outcome, "turn_limit_reached");
    assert!(summary.bound_reached);
    assert_eq!(summary.tool_call_count, 0);
    assert_trace_contains_in_order(
        &summary.trace,
        &[
            "idle",
            "planning",
            "plan_approval",
            "build_context",
            "compression",
            "reconciliation",
            "done",
        ],
    );
    let persisted = store.load(&session.id).expect("bounded audit");
    assert!(persisted.plan.as_ref().unwrap().approved);
    assert!(persisted.tool_calls.is_empty());
    assert_eq!(
        persisted
            .events
            .iter()
            .find(|event| event.kind == "reconciliation")
            .unwrap()
            .details["outcome"],
        "turn_limit_reached"
    );
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn assembled_context_and_scoped_core_tools_return_real_artifacts_and_errors() {
    let root = tempdir().expect("tempdir");
    std::fs::write(
        root.path().join("AGENTS.md"),
        "Context fixture rule: run the scoped checks.\n",
    )
    .expect("agents fixture");
    std::fs::write(root.path().join("README.md"), "needle outside rust\n").expect("readme fixture");
    std::fs::create_dir_all(root.path().join("docs/standards")).expect("standards directory");
    std::fs::write(
        root.path().join("docs/standards/runtime.md"),
        "Project documentation fixture: preserve library boundaries.\n",
    )
    .expect("project documentation fixture");
    std::fs::create_dir_all(root.path().join("src/nested")).expect("source fixture");
    std::fs::write(
        root.path().join("src/main.rs"),
        "alpha\nbeta\ngamma\ndelta\n",
    )
    .expect("main fixture");
    std::fs::write(
        root.path().join("src/nested/lib.rs"),
        "fn verified_needle() {}\n",
    )
    .expect("nested fixture");
    std::fs::write(root.path().join("src/.hidden"), "hidden fixture\n").expect("hidden fixture");

    let skill_directory = root.path().join(".nib/skills/context-proof");
    std::fs::create_dir_all(&skill_directory).expect("skill directory");
    std::fs::write(
        skill_directory.join("SKILL.md"),
        r#"---
name: context-proof
description: Inspect Rust context with scoped tools
tags: [rust, inspect]
---
Use bounded reads and report the concrete artifact path.
"#,
    )
    .expect("skill fixture");
    // Runtime context reads the default profile's memory and explicitly invoked skills.
    let profiles =
        ProfileRegistry::load(root.path(), &NibConfig::default().profiles).expect("profiles");
    let memory = profiles.default_profile().memory_store();
    memory
        .set_environment("test_gate", "task test")
        .expect("environment memory");
    memory
        .set_user("answer_style", "concise")
        .expect("user memory");

    let context = assemble_profile_context(
        root.path(),
        Some("inspect the Rust context with $context-proof"),
    )
    .expect("profile context");
    for expected in [
        "Context fixture rule",
        "Project Standards and Library Documentation",
        "preserve library boundaries",
        "Profile Memory",
        "environment.test_gate: task test",
        "user.answer_style: concise",
        "Skill: context-proof",
        "Use bounded reads",
    ] {
        assert!(
            context.contains(expected),
            "missing context fragment {expected}"
        );
    }

    let store = SessionStore::new(root.path());
    store.create_session_with_id("core-tools");
    let mut executor = ToolExecutor::new(
        root.path().to_path_buf(),
        ExecutionConfig {
            plan_mode: false,
            ..ExecutionConfig::default()
        },
    )
    .with_session_store(store.clone());

    let read = executor
        .execute(
            tool_call(
                root.path(),
                "read_file",
                json!({"path": "src/main.rs", "start_line": 1, "end_line": 3}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(read.success, "{:?}", read.error);
    let read_output = read.output.as_ref().unwrap();
    assert_eq!(read_output["content"], "beta\ngamma");
    assert_eq!(read_output["start_line"], 1);
    assert_eq!(read_output["end_line"], 3);
    assert_eq!(read_output["total_lines"], 4);
    assert_eq!(read_output["truncated"], true);

    let invalid_range = executor
        .execute(
            tool_call(
                root.path(),
                "read_file",
                json!({"path": "src/main.rs", "start_line": 3, "end_line": 1}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(!invalid_range.success);
    assert!(invalid_range.error.as_deref().unwrap().contains("end_line"));

    let listed = executor
        .execute(
            tool_call(
                root.path(),
                "list_directory",
                json!({"path": "src", "recursive": true, "max_depth": 4}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(listed.success, "{:?}", listed.error);
    let listed_paths = listed.output.as_ref().unwrap()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|entry| entry["path"].as_str())
        .collect::<Vec<_>>();
    assert!(listed_paths.contains(&"main.rs"));
    let nested_source = Path::new("nested").join("lib.rs");
    assert!(listed_paths
        .iter()
        .any(|listed| Path::new(listed) == nested_source));
    assert!(!listed_paths.contains(&".hidden"));

    let hidden = executor
        .execute(
            tool_call(
                root.path(),
                "list_directory",
                json!({"path": "src", "include_hidden": true}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(hidden.success, "{:?}", hidden.error);
    assert!(hidden.output.as_ref().unwrap()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["path"] == ".hidden"));

    let not_directory = executor
        .execute(
            tool_call(
                root.path(),
                "list_directory",
                json!({"path": "src/main.rs"}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(!not_directory.success);
    assert!(not_directory
        .error
        .as_deref()
        .unwrap()
        .contains("Not a directory"));

    let searched = executor
        .execute(
            tool_call(
                root.path(),
                "grep",
                json!({
                    "pattern": "needle",
                    "path": ".",
                    "glob": "**/*.rs",
                    "max_results": 1
                }),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(searched.success, "{:?}", searched.error);
    let matches = searched.output.as_ref().unwrap()["matches"]
        .as_array()
        .unwrap();
    assert_eq!(matches.len(), 1);
    let nested_source = Path::new("src").join("nested").join("lib.rs");
    assert!(Path::new(matches[0]["file"].as_str().unwrap()).ends_with(nested_source));
    assert_eq!(matches[0]["line"], 1);
    assert_eq!(searched.output.as_ref().unwrap()["truncated"], true);

    let invalid_regex = executor
        .execute(
            tool_call(root.path(), "grep", json!({"pattern": "[", "path": "."})),
            Some("core-tools"),
        )
        .await;
    assert!(!invalid_regex.success);
    assert!(invalid_regex
        .error
        .as_deref()
        .unwrap()
        .contains("invalid regex"));

    let plan = executor
        .execute(
            tool_call(
                root.path(),
                "write_plan",
                json!({"content": "1. Inspect\n2. Verify\n"}),
            ),
            Some("core-tools"),
        )
        .await;
    assert!(plan.success, "{:?}", plan.error);
    let plan_path = plan.output.as_ref().unwrap()["path"].as_str().unwrap();
    assert_eq!(
        std::fs::read_to_string(plan_path).expect("physical plan artifact"),
        "1. Inspect\n2. Verify\n"
    );
    assert_eq!(plan.output.as_ref().unwrap()["status"], "saved");

    let empty_plan = executor
        .execute(
            tool_call(root.path(), "write_plan", json!({"content": ""})),
            Some("core-tools"),
        )
        .await;
    assert!(!empty_plan.success);
    let empty_plan_error = empty_plan.error.as_deref().unwrap();
    assert!(empty_plan_error.contains("invalid arguments for tool 'write_plan'"));
    assert!(
        empty_plan_error.contains("minLength")
            || empty_plan_error.contains("minimum")
            || empty_plan_error.contains("shorter than"),
        "{empty_plan_error}"
    );
    assert_eq!(empty_plan.approval_source.as_deref(), Some("policy"));

    let audit = store.load("core-tools").expect("core tool audit");
    assert_eq!(audit.tool_calls.len(), 9);
    assert_eq!(
        audit
            .events
            .iter()
            .filter(|event| event.kind == "tool_attempted")
            .count(),
        9
    );
    assert!(audit
        .tool_calls
        .iter()
        .all(|record| record.result.as_ref().is_some()));
}

struct DenyAll;

#[async_trait]
impl ApprovalHandler for DenyAll {
    async fn handle_approval(&self, _call: &ToolCall, _level: PermissionLevel) -> ApprovalDecision {
        ApprovalDecision::denied()
    }
}

#[tokio::test]
#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
async fn mcp_delegation_is_permission_gated_dispatched_and_audited_over_stdio() {
    let root = git_repository();
    let now = Utc::now();
    write_subagent_record(
        root.path(),
        &SubagentRecord {
            id: "delegated-one".to_string(),
            parent_session_id: Some("parent-session".to_string()),
            child_session_id: "child-session".to_string(),
            prompt: "verify delegated output".to_string(),
            status: "completed".to_string(),
            execution_generation: None,
            owner_lease: None,
            worktree_path: root.path().to_path_buf(),
            branch: "nib/subagent/delegated-one".to_string(),
            branch_oid: None,
            result: Some(json!({"summary": "verified"})),
            error: None,
            verification: None,
            created_at: now,
            updated_at: now,
        },
    )
    .expect("delegated record");

    let servers = HashMap::from([(
        "fixture".to_string(),
        McpServerEntry {
            command: env!("CARGO_BIN_EXE_nib").to_string(),
            args: vec!["mcp-server".to_string()],
            cwd: Some(root.path().to_path_buf()),
            request_timeout_secs: 5,
            ..McpServerEntry::default()
        },
    )]);
    let manager = Arc::new(
        McpManager::new(&servers, &[])
            .await
            .expect("stdio MCP manager"),
    );
    let advertised = manager.list_tools().await.expect("MCP tools");
    assert!(advertised
        .iter()
        .any(|tool| tool["name"] == "fixture::nib_get_status"));

    // T082: the audit store is the project's runtime store, in the session
    // database of the user home, as `nib` opens it. The legacy in-project
    // store (`SessionStore::new`) would be imported and moved away by the
    // state migration the `nib mcp-server` child runs on its first stateful
    // tool call, while this process still held it open.
    let store = SessionStore::for_project(root.path()).expect("project session store");
    assert!(store.database_path().is_some(), "sessions use the database");
    store.create_session_with_id("mcp-audit");
    let mut denied_executor = ToolExecutor::new(
        root.path().to_path_buf(),
        ExecutionConfig {
            plan_mode: false,
            ..ExecutionConfig::default()
        },
    )
    .with_session_store(store.clone())
    .with_mcp_manager(Arc::clone(&manager))
    .with_approval_handler(Arc::new(DenyAll));
    let denied = denied_executor
        .execute(
            tool_call(
                root.path(),
                "fixture::nib_get_status",
                json!({"session_id": "child-session"}),
            ),
            Some("mcp-audit"),
        )
        .await;
    assert!(!denied.success);
    assert_eq!(denied.approval_source.as_deref(), Some("denied"));

    let mut allowed_executor = ToolExecutor::new(
        root.path().to_path_buf(),
        ExecutionConfig {
            plan_mode: false,
            ..ExecutionConfig::default()
        },
    )
    .with_session_store(store.clone())
    .with_mcp_manager(manager)
    .with_auto_approve(true);
    let delegated = allowed_executor
        .execute(
            tool_call(
                root.path(),
                "fixture::nib_get_status",
                json!({"session_id": "child-session"}),
            ),
            Some("mcp-audit"),
        )
        .await;
    assert!(delegated.success, "{:?}", delegated.error);
    assert_eq!(
        delegated.output.as_ref().unwrap()["structuredContent"]["id"],
        "delegated-one"
    );
    assert_eq!(
        delegated.output.as_ref().unwrap()["structuredContent"]["status"],
        "completed"
    );

    let started = allowed_executor
        .execute(
            tool_call(
                root.path(),
                "fixture::nib_run",
                json!({"goal": "inspect the delegated fixture", "max_steps": 1}),
            ),
            Some("mcp-audit"),
        )
        .await;
    assert!(started.success, "{:?}", started.error);
    #[cfg(target_os = "linux")]
    {
        let started_content = &started.output.as_ref().unwrap()["structuredContent"];
        assert_eq!(started_content["status"], "started");
        let delegated_id = started_content["subagent_id"]
            .as_str()
            .expect("delegated run id");
        let linked =
            get_subagent_record(root.path(), delegated_id).expect("linked delegation record");
        assert_eq!(linked.child_session_id, delegated_id);
        assert_eq!(linked.prompt, "inspect the delegated fixture");
        assert!(linked.worktree_path.is_dir());
    }
    #[cfg(not(target_os = "linux"))]
    {
        let response = started.output.as_ref().expect("MCP rejection response");
        assert_eq!(response["isError"], true);
        assert!(response["structuredContent"].is_null());
        let error = response["content"][0]["text"]
            .as_str()
            .expect("MCP rejection text");
        assert!(
            error.contains("production")
                && (error.contains("unavailable") || error.contains("unsupported")),
            "{error}"
        );
    }

    // The child's state migration found nothing to move: the audit never
    // touched the project's legacy session directory.
    assert!(!root.path().join(".nib/sessions").exists());
    assert!(std::fs::read_dir(root.path().join(".nib"))
        .into_iter()
        .flatten()
        .flatten()
        .all(|entry| !entry.file_name().to_string_lossy().starts_with("legacy-")));
    let audit = store.load("mcp-audit").expect("MCP audit");
    assert_eq!(audit.tool_calls.len(), 3);
    assert_eq!(
        audit.tool_calls[0].result.as_ref().unwrap()["risk"],
        "network"
    );
    assert_eq!(
        audit.tool_calls[0].result.as_ref().unwrap()["approval"]["granted"],
        false
    );
    assert_eq!(
        audit.tool_calls[1].result.as_ref().unwrap()["success"],
        true
    );
    assert_eq!(
        audit.tool_calls[1].result.as_ref().unwrap()["approval"]["source"],
        "user"
    );
    assert_eq!(
        audit.tool_calls[2].result.as_ref().unwrap()["success"],
        true
    );
    assert_eq!(
        audit.tool_calls[2].tool_name.as_deref(),
        Some("fixture::nib_run")
    );
}

#[tokio::test]
async fn task_listing_without_affected_paths_executes_in_the_session_worktree() {
    let root = git_repository();
    use_worktree_sessions(root.path());
    std::fs::write(root.path().join("Taskfile.yml"),
        "version: '3'\ntasks:\n  inventory:\n    desc: T060 listing fixture\n    cmds:\n      - echo unexpected > listing-mutation.txt\n"
    ).expect("Task listing fixture");
    git(root.path(), &["add", "Taskfile.yml"]);
    git(root.path(), &["commit", "-qm", "Task listing fixture"]);
    let (summary, persisted, _) = run_failure_fixture(
        root.path(),
        vec![
            failure_fixture_tool_turn(
                "task-listing",
                vec![
                    (
                        "run_terminal",
                        json!({"command": "task --list", "cwd": "."}),
                    ),
                    ("run_terminal", json!({"command": "pwd", "cwd": "."})),
                ],
            ),
            failure_fixture_text_turn(),
        ],
        None,
    )
    .await;
    assert_eq!(
        summary.outcome,
        "completed",
        "{:?}",
        persisted
            .events
            .iter()
            .filter(|event| event.kind == "tool_completed")
            .map(|event| &event.details)
            .collect::<Vec<_>>()
    );
    let records = persisted
        .tool_calls
        .iter()
        .filter(|record| record.tool_name.as_deref() == Some("run_terminal"))
        .collect::<Vec<_>>();
    assert_eq!(records.len(), 2);
    let worktree = Path::new(
        records[0]
            .worktree_path
            .as_deref()
            .expect("isolated listing"),
    );
    assert_ne!(worktree, root.path());
    assert_eq!(records[0].worktree_path, records[1].worktree_path);
    assert!(!worktree.join("listing-mutation.txt").exists());
    assert!(!root.path().join("listing-mutation.txt").exists());
    let completed = persisted
        .events
        .iter()
        .filter(|event| {
            event.kind == "tool_completed" && event.details["tool_name"] == "run_terminal"
        })
        .collect::<Vec<_>>();
    assert_eq!(completed.len(), 2);
    assert!(completed
        .iter()
        .all(|event| event.details["success"] == true));
    assert!(completed[0].details["output"]
        .to_string()
        .contains("T060 listing fixture"));
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "tool_preflight_rejected"));
}

#[tokio::test]
async fn missing_terminal_scopes_reconcile_with_actionable_recovery() {
    for affected_paths in [
        None,
        Some(json!([])),
        Some(json!(42)),
        Some(json!([1])),
        Some(json!([" "])),
    ] {
        let root = git_repository();
        let mut arguments = json!({"command": "task verify", "cwd": "."});
        if let Some(paths) = affected_paths {
            arguments["affected_paths"] = paths;
        }
        let (summary, persisted, requests) = run_failure_fixture(
            root.path(),
            (0..3)
                .map(|index| {
                    failure_fixture_tool_turn(
                        &format!("missing-terminal-scope-{index}"),
                        vec![("run_terminal", arguments.clone())],
                    )
                })
                .collect(),
            None,
        )
        .await;
        assert_eq!(summary.outcome, "tool_scope_required");
        assert_eq!(summary.tool_call_count, 0);
        assert_eq!(requests.len(), 3);
        assert!(!persisted
            .events
            .iter()
            .any(|event| event.kind == "approval_required"));
        assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
        assert!(persisted
            .events
            .iter()
            .any(|event| event.kind == "tool_preflight_rejected"
                && event.details["category"] == "scope_required"));
        assert!(!persisted
            .events
            .iter()
            .any(|event| event.kind == "instruction_context_missing"));
        let report = summary.user_failure_report().expect("scope failure report");
        assert!(report.contains("affected_paths"));
        assert!(!report.contains("context_length"));
        let observation = persisted
            .events
            .iter()
            .find(|event| event.kind == "tool_completed")
            .expect("rejected tool result");
        assert!(observation.details["error"]
            .as_str()
            .unwrap()
            .contains("affected_paths"));
    }
}

#[tokio::test]
async fn missing_terminal_scope_preserves_independent_batch_reads() {
    let root = git_repository();
    let (summary, persisted, requests) = run_failure_fixture(
        root.path(),
        vec![
            failure_fixture_tool_turn(
                "mixed-terminal-scope",
                vec![
                    ("list_directory", json!({"path": "."})),
                    ("run_terminal", json!({"command": "task verify"})),
                ],
            ),
            failure_fixture_text_turn(),
        ],
        None,
    )
    .await;
    assert_ne!(summary.outcome, "completed");
    assert_eq!(persisted.plan.as_ref().unwrap().steps[0].status, "Blocked");
    let completed = persisted
        .events
        .iter()
        .filter(|event| event.kind == "tool_completed")
        .collect::<Vec<_>>();
    assert_eq!(completed.len(), 2);
    assert_eq!(
        completed
            .iter()
            .filter(|event| event.details["success"] == true)
            .count(),
        1
    );
    assert!(persisted
        .events
        .iter()
        .any(|event| event.kind == "tool_preflight_rejected"
            && event.details["category"] == "scope_required"));
    assert!(requests[1].to_string().contains("affected_paths"));
    assert!(!persisted
        .events
        .iter()
        .any(|event| event.kind == "instruction_context_missing"));
    assert!(!persisted
        .messages
        .iter()
        .any(|message| message.content.contains("increase llm.context_length")));
}

#[tokio::test]
async fn progressive_skill_activation_and_resource_read_are_audited_end_to_end() {
    let root = git_repository();
    let folder = root.path().join(".agents/skills/review-fixture");
    std::fs::create_dir_all(folder.join("references")).unwrap();
    std::fs::write(folder.join("SKILL.md"), "---\nname: review-fixture\ndescription: Inspect scoped source evidence\n---\nACTIVATED_WORKFLOW_MARKER\nRead references/guide.md.\n").unwrap();
    std::fs::write(
        folder.join("references/guide.md"),
        "RESOURCE_WORKFLOW_MARKER",
    )
    .unwrap();
    let responses = vec![
        failure_fixture_tool_turn(
            "activate",
            vec![("load_skill", json!({"skill":"review-fixture"}))],
        ),
        failure_fixture_tool_turn(
            "resource",
            vec![(
                "read_skill_resource",
                json!({"skill":"review-fixture","path":"references/guide.md"}),
            )],
        ),
        failure_fixture_text_turn(),
    ];
    let (summary, persisted, requests) = run_failure_fixture(root.path(), responses, None).await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(summary.tool_call_count, 2);
    assert_eq!(persisted.skill_usage.len(), 1);
    assert_eq!(persisted.active_skills, ["review-fixture"]);
    assert!(!requests[0]
        .to_string()
        .contains("ACTIVATED_WORKFLOW_MARKER"));
    assert!(requests[0].to_string().contains("review-fixture"));
    assert!(requests[1]
        .to_string()
        .contains("ACTIVATED_WORKFLOW_MARKER"));
    assert!(requests[2].to_string().contains("RESOURCE_WORKFLOW_MARKER"));
    assert_eq!(
        persisted.tool_calls[0].tool_name.as_deref(),
        Some("load_skill")
    );
    assert_eq!(
        persisted.tool_calls[1].tool_name.as_deref(),
        Some("read_skill_resource")
    );
    assert!(persisted
        .tool_calls
        .iter()
        .all(|call| call.result.as_ref().unwrap()["success"] == true));
}

#[tokio::test]
async fn t090_missing_scope_repairs_once_without_replaying_successful_reads() {
    let root = git_repository();
    let mut turns = Vec::new();
    for repair in 0..3 {
        let command = format!("printf repaired-{repair}");
        let mut calls = vec![(
            "run_terminal",
            json!({"command":command, "affected_paths":[]}),
        )];
        if repair == 0 {
            calls.insert(0, ("list_directory", json!({"path":"src"})));
        }
        turns.push(failure_fixture_tool_turn(
            &format!("missing-{repair}"),
            calls,
        ));
        turns.push(failure_fixture_tool_turn(
            &format!("fixed-{repair}"),
            vec![(
                "run_terminal",
                json!({"command":command, "cwd":".", "affected_paths":["."]}),
            )],
        ));
    }
    turns.push(failure_fixture_text_turn());
    let (summary, session, requests) = run_failure_fixture(root.path(), turns, None).await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(
        session
            .tool_calls
            .iter()
            .filter(|call| call.tool_name.as_deref() == Some("list_directory"))
            .count(),
        1
    );
    assert_eq!(
        session
            .tool_calls
            .iter()
            .filter(|call| call.tool_name.as_deref() == Some("run_terminal"))
            .count(),
        3
    );
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "tool_scope_repair")
            .count(),
        3
    );
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "approval_required")
            .count(),
        0
    );
    assert!(requests[1].to_string().contains("affected_paths"));
}

#[tokio::test]
async fn t090_successful_repetition_gets_one_correction_then_partial_findings() {
    let root = git_repository();
    let (summary, session, requests) = run_failure_fixture(
        root.path(),
        (0..4)
            .map(|index| {
                failure_fixture_tool_turn(
                    &format!("repeat-{index}"),
                    vec![("list_directory", json!({"path":"src"}))],
                )
            })
            .collect(),
        None,
    )
    .await;
    assert_eq!(summary.outcome, "repeated_tool_no_progress");
    assert_eq!(requests.len(), 4);
    assert!(requests[3]["input"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Repeated successful tool calls"));
    assert_eq!(
        session
            .events
            .iter()
            .filter(|event| event.kind == "tool_progress_correction")
            .count(),
        1
    );
    assert!(summary.last_message.unwrap().contains("list_directory"));
}

#[tokio::test]
async fn t090_report_scope_rejects_mutation_even_when_the_model_claims_read_only() {
    let root = git_repository();
    let (summary, session, _, events)=run_failure_fixture_with_goal(root.path(),vec![
        failure_fixture_tool_turn("write",vec![("apply_patch",json!({"patch":"*** Begin Patch\n*** Add File: surprise.txt\n+changed\n*** End Patch"}))]),
    ],None,Vec::new(),16,None,"repo status").await;
    assert_eq!(summary.outcome, "report_scope_conflict");
    assert!(session.tool_calls.is_empty());
    assert!(!root.path().join("surprise.txt").exists());
    assert!(!events
        .iter()
        .any(|event| matches!(event, StreamEvent::ApprovalRequired { .. })));
}

#[tokio::test]
async fn t090_report_keeps_skill_history_repairs_scope_and_omits_implementation_gates() {
    let root = git_repository();
    std::fs::write(
        root.path().join("AGENTS.md"),
        "# Development workflow\nAfter code changes run `task verify` before completion.\n",
    )
    .unwrap();
    let skill = root.path().join(".nib/skills/status-proof");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"),"---\nname: status-proof\ndescription: Inspect repository status\n---\nSTATUS_PROOF_ACTIVE_INSTRUCTIONS: Report findings without changing the repository.\n").unwrap();
    let command = "git status --short --branch && git worktree list";
    let (summary, session, requests, _) = run_failure_fixture_with_goal(
        root.path(),
        vec![
            failure_fixture_tool_turn(
                "skill",
                vec![("load_skill", json!({"skill":"status-proof"}))],
            ),
            failure_fixture_tool_turn("status", vec![("git_status", json!({}))]),
            failure_fixture_tool_turn(
                "scope",
                vec![(
                    "run_terminal",
                    json!({"command":command,"affected_paths":[]}),
                )],
            ),
            failure_fixture_tool_turn(
                "repair",
                vec![(
                    "run_terminal",
                    json!({"command":command,"affected_paths":["."]}),
                )],
            ),
            answer_fixture_text_turn(
                "Repository inspected; local changes remain. Remote status was not checked.",
            ),
        ],
        None,
        Vec::new(),
        16,
        None,
        "repo status",
    )
    .await;
    assert_eq!(summary.outcome, "completed");
    assert_eq!(requests.len(), 5);
    assert!(requests[1]["input"][0]["content"]
        .as_str()
        .unwrap()
        .contains("STATUS_PROOF_ACTIVE_INSTRUCTIONS"));
    assert_eq!(
        session
            .tool_calls
            .iter()
            .filter(|call| call.tool_name.as_deref() == Some("load_skill"))
            .count(),
        1
    );
    assert!(session
        .plan
        .as_ref()
        .unwrap()
        .steps
        .iter()
        .all(|step| step.verification_obligations.is_empty()));
    assert!(session
        .tool_calls
        .iter()
        .all(|call| call.arguments["command"] != "task verify"));
    let text = requests[4].to_string();
    assert!(text.contains("STATUS_PROOF_ACTIVE_INSTRUCTIONS"));
    assert!(text.contains("private-status-0"));
    assert!(text.contains("private-repair-0"));
}

#[tokio::test]
async fn t090_explicit_human_verification_requires_the_exact_bound_command() {
    use sha2::{Digest, Sha256};
    for execute in [false, true] {
        let root = git_repository();
        std::fs::write(
            root.path().join("Taskfile.yml"),
            "version: '3'\ntasks:\n  check:\n    cmds:\n      - echo checked\n",
        )
        .unwrap();
        let fingerprint = format!("{:x}", Sha256::digest(b"task check"));
        let mut turns = Vec::new();
        if execute {
            turns.push(failure_fixture_tool_turn(
                "check",
                vec![(
                    "run_terminal",
                    json!({
                        "command":"task check", "affected_paths":["."],
                        "verification_id": format!("required-command-{}", &fingerprint[..16])
                    }),
                )],
            ));
        }
        turns.push(failure_fixture_text_turn());
        let (summary, session, _, _) = run_failure_fixture_with_goal(
            root.path(),
            turns,
            None,
            Vec::new(),
            if execute { 2 } else { 1 },
            None,
            "Run `task check`",
        )
        .await;
        assert_eq!(
            summary.outcome,
            if execute {
                "completed"
            } else {
                "required_verification_unresolved"
            }
        );
        let obligation = &session.plan.as_ref().unwrap().steps[0].verification_obligations[0];
        assert_eq!(obligation.authority, VerificationAuthority::Human);
        assert_eq!(obligation.status == VerificationStatus::Passed, execute);
    }
}
