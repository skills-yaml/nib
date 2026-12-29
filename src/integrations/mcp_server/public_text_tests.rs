//! Errors that contain the project folder never show a configured secret that
//! is part of its name, and still say what happened.

use super::*;

const SECRET: &str = "fixture-folder-credential";
const SECRET_BASE64: &str = "Zml4dHVyZS1mb2xkZXItY3JlZGVudGlhbA";
/// How the folder name `app-<secret>` is shown.
const SHOWN_FOLDER: &str = "app-[REDACTED]";

/// Where nib knows the secret from.
#[derive(Clone, Copy, Debug)]
enum Source {
    Provider,
    ProfileEnvironment,
}

struct Project {
    _directory: tempfile::TempDir,
    root: PathBuf,
    config: NibConfig,
}

impl Project {
    fn new(source: Source) -> Self {
        let directory = tempdir().expect("projects folder");
        let root = directory.path().join(format!("app-{SECRET}"));
        std::fs::create_dir(&root).expect("project folder");
        let mut config = save_profile_config(&root);
        match source {
            Source::Provider => {
                config.llm.providers.insert(
                    "openai".to_string(),
                    ProviderEntry {
                        model: "fixture-model".to_string(),
                        api_key: Some(SECRET.to_string()),
                        ..ProviderEntry::default()
                    },
                );
            }
            Source::ProfileEnvironment => std::fs::write(
                root.join(".profile.env"),
                format!("NIB_PROFILE_TOKEN={SECRET}\n"),
            )
            .expect("profile env"),
        }
        Self {
            _directory: directory,
            root,
            config,
        }
    }

    fn audit(
        &self,
        store: &SessionStore,
        session_id: &str,
    ) -> (McpCancellationAuditGuard, Arc<McpCancellationAuditState>) {
        let runtime = resolve_mcp_runtime(&self.root, &self.config).expect("MCP runtime");
        test_cancellation_audit_with(
            store,
            session_id,
            "nib_run",
            McpRedactor::new(&self.config, &runtime.environment),
        )
    }

    /// Saves a running subagent whose owner is gone.
    fn lost_subagent(&self, id: &str, parent: &str) {
        let lease = crate::tools::delegation::create_test_subagent_owner_lease(&self.root)
            .expect("subagent owner lease");
        crate::tools::delegation::write_subagent_record(
            &self.root,
            &crate::tools::delegation::SubagentRecord {
                id: id.to_string(),
                parent_session_id: Some(parent.to_string()),
                child_session_id: id.to_string(),
                prompt: "public text fixture".to_string(),
                status: "running".to_string(),
                execution_generation: Some(lease.execution_generation()),
                owner_lease: Some(lease.lease_id().to_string()),
                worktree_path: self.root.join("worktree"),
                branch: format!("nib/subagent/{id}"),
                branch_oid: None,
                result: None,
                error: None,
                verification: None,
                created_at: chrono::Utc::now(),
                updated_at: chrono::Utc::now(),
            },
        )
        .expect("running subagent record");
    }

    async fn call(&self) -> Value {
        handle_request(
            &self.root,
            &self.config,
            tool_request("list_directory", json!({"path": "."})),
        )
        .await
        .expect("MCP response")
    }
}

fn started_response(id: &str) -> Value {
    rpc_result(
        json!("cancel"),
        json!({"isError": false, "structuredContent": {"subagent_id": id}}),
    )
}

#[track_caller]
fn assert_public(text: &str, kept: &[&str]) {
    assert!(!text.contains(SECRET), "{text}");
    assert!(!text.contains(SECRET_BASE64), "{text}");
    for part in kept {
        assert!(text.contains(part), "{part}: {text}");
    }
}

fn cancel_lost_subagent(source: Source) {
    let _timeout = crate::tools::delegation::SubagentCancellationTimeoutGuard::set(
        std::time::Duration::from_secs(2),
    );
    let project = Project::new(source);
    let id = format!("sub-{}", uuid::Uuid::new_v4());
    let store = SessionStore::for_project(&project.root).expect("profile session store");
    let session = store.try_create_session().expect("audit session");
    project.lost_subagent(&id, &session.id);
    let (audit, _state) = project.audit(&store, &session.id);
    let lifecycle = Arc::new(StdMutex::new(RequestLifecycle::CancelRequested));

    finish_request_lifecycle(
        &lifecycle,
        7,
        &project.root,
        &subagent_start_class("nib_run"),
        HandledRequest {
            response: Some(started_response(&id)),
            cancellation_audit: Some(audit),
        },
    );

    let response = completed_response(&lifecycle, &json!("cancel")).expect("error response");
    assert_eq!(response["error"]["code"], -32603, "{response}");
    let kept = [id.as_str(), "needs recovery", SHOWN_FOLDER];
    assert_public(&response.to_string(), &kept);
    let CancellationOutcome::Failed(error) = cancellation_outcome(&lifecycle) else {
        panic!("a lost subagent is not reported as cancelled");
    };
    assert_public(&error, &kept);
    let session = store.load(&session.id).expect("audit session");
    let events = session
        .events
        .iter()
        .filter(|event| event.kind == "mcp_request_cancelled")
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(events[0].details["outcome"], "unresolved");
    assert_eq!(events[0].details["subagent_id"], id);
    assert_public(&events[0].details.to_string(), &kept);
}

#[test]
fn cancelling_a_lost_subagent_hides_a_configured_secret() {
    cancel_lost_subagent(Source::Provider);
}

#[test]
fn cancelling_a_lost_subagent_hides_a_secret_of_the_profile_environment() {
    cancel_lost_subagent(Source::ProfileEnvironment);
}

#[tokio::test]
async fn a_cancellation_lock_timeout_hides_a_configured_secret() {
    let project = Project::new(Source::Provider);
    let id = format!("sub-{}", uuid::Uuid::new_v4());
    let store = SessionStore::for_project(&project.root).expect("profile session store");
    let session = store.try_create_session().expect("audit session");
    project.lost_subagent(&id, &session.id);
    let _held = crate::tools::delegation::hold_subagent_record_lock_for_test(&project.root, &id)
        .expect("held subagent record lock");
    let (audit, state) = project.audit(&store, &session.id);
    let audit_slot = Arc::new(CancellationAuditSlot::default());
    audit_slot.set(state);
    let lifecycle = Arc::new(StdMutex::new(RequestLifecycle::Running));
    let cancellation = crate::agent::CancellationSignal::new();
    let task = tokio::spawn({
        let cancellation = cancellation.clone();
        let lifecycle = Arc::clone(&lifecycle);
        let root = project.root.clone();
        let response = started_response(&id);
        async move {
            cancellation.cancelled().await;
            finish_request_lifecycle_async(
                &lifecycle,
                1,
                &root,
                &subagent_start_class("nib_run"),
                HandledRequest {
                    response: Some(response),
                    cancellation_audit: Some(audit),
                },
            )
            .await;
        }
    });

    let outcome = cancel_active_request(ActiveRequest {
        generation: 1,
        id: json!("cancel"),
        task_kind: ActiveTaskKind::Execution,
        lifecycle: Arc::clone(&lifecycle),
        cancellation_class: subagent_start_class("nib_run"),
        cancellation_audit: audit_slot,
        cancellation,
        task,
    })
    .await;

    let CancellationOutcome::Failed(error) = outcome else {
        panic!("a held lock is not reported as cancelled");
    };
    let kept = [
        "delegation state lock deadline elapsed",
        "another process or thread held the lock",
        SHOWN_FOLDER,
    ];
    assert_public(&error, &kept);
    let response = completed_response(&lifecycle, &json!("cancel")).expect("error response");
    assert_public(&response.to_string(), &kept);
}

#[tokio::test]
async fn a_profile_that_cannot_be_loaded_gives_only_a_fixed_text() {
    let project = Project::new(Source::ProfileEnvironment);
    let env_file = project.root.join(".profile.env");
    std::fs::remove_file(&env_file).expect("remove profile env");
    std::fs::create_dir(&env_file).expect("unreadable profile env");

    let response = project.call().await;

    assert_eq!(response["result"]["isError"], true, "{response}");
    assert_eq!(
        response["result"]["content"][0]["text"],
        "the nib profile of this project could not be loaded; run \"nib doctor\" in the project folder"
    );
    assert_public(&response.to_string(), &[]);
}

#[tokio::test]
async fn a_failing_audit_session_hides_a_configured_secret() {
    for source in [Source::Provider, Source::ProfileEnvironment] {
        // Its lock files are folders.
        let project = Project::new(source);
        let sessions = SessionStore::for_project(&project.root)
            .expect("profile session store")
            .sessions_dir()
            .to_path_buf();
        for stripe in 0..crate::session::SESSION_LOCK_STRIPES {
            std::fs::create_dir(sessions.join(format!(".session-lock-{stripe:02}.lock")))
                .expect("lock folder");
        }
        let response = project.call().await;
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_public(
            &response.to_string(),
            &["failed to create MCP audit session", SHOWN_FOLDER],
        );
    }
}

#[tokio::test]
async fn a_changed_profile_hides_a_configured_secret() {
    for source in [Source::Provider, Source::ProfileEnvironment] {
        // The saved configuration names another profile than the server uses.
        let mut project = Project::new(source);
        project.config.profiles.default = "renamed".to_string();
        project.config.profiles.active[0].id = "renamed".to_string();
        let response = project.call().await;
        assert_eq!(response["result"]["isError"], true, "{response}");
        assert_public(
            &response.to_string(),
            &["selected profile changed", SHOWN_FOLDER],
        );
    }
}
