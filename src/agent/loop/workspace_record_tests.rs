//! T080 phase 5b: in place, verification covers the session's own changed
//! files, and each run records its workspace.

use super::*;
use crate::session::{ChangedPaths, IdentityScope, ToolCallRecord, VerificationAuthority};

const GOAL: &str = "verify the shared folder";

fn changed(root: &str, paths: &[&str], complete: bool) -> ToolCallRecord {
    ToolCallRecord {
        tool_name: Some("run_terminal".to_string()),
        timestamp: Some(Utc::now()),
        changed_paths: Some(ChangedPaths {
            root: root.to_string(),
            paths: paths.iter().map(|path| (*path).to_string()).collect(),
            complete,
        }),
        ..Default::default()
    }
}

struct Verified {
    _directory: tempfile::TempDir,
    root: PathBuf,
    store: SessionStore,
    session_id: String,
    plan_id: String,
    obligation_id: String,
}

impl Verified {
    fn obligation(&self) -> VerificationObligation {
        let session = self.store.load_result(&self.session_id).unwrap().unwrap();
        let plan = session.plan.unwrap();
        plan.steps[plan.current_step_index].verification_obligations[0].clone()
    }

    fn revalidate(&self) -> Vec<String> {
        revalidate_plan_verification_content(&self.store, &self.session_id, Some(&self.plan_id))
            .unwrap()
    }
}

/// A required whole-folder command (`task verify`) passes in a shared
/// folder after the session recorded `records`.
fn verified_in_place(records: impl FnOnce(&str) -> Vec<ToolCallRecord>) -> Verified {
    verified_in_folder("shared", records)
}

fn verified_in_folder(name: &str, records: impl FnOnce(&str) -> Vec<ToolCallRecord>) -> Verified {
    let directory = tempfile::tempdir().unwrap();
    let root = named_folder(directory.path(), name);
    std::fs::write(root.join("a.txt"), "mine\n").unwrap();
    std::fs::write(root.join("b.txt"), "theirs\n").unwrap();
    let root_text = root.to_string_lossy().to_string();
    let store = SessionStore::new(&directory.path().join("state"));
    let mut session = store.create_session_with_id("in-place");
    let obligation =
        command_verification_obligation("task verify", VerificationAuthority::ApprovedPlan, None)
            .unwrap();
    let obligation_id = obligation.id.clone();
    let mut plan = crate::session::Plan::new(
        GOAL,
        vec![crate::session::PlanStep {
            description: "verify".to_string(),
            status: "Pending".to_string(),
            outcome: None,
            attempts: 0,
            updated_at: None,
            verification_obligations: vec![obligation],
            content_generation: 0,
        }],
    );
    plan.approve();
    let plan_id = plan.id.clone();
    let invocation_id = crate::tools::ToolInvocationId::new();
    plan.begin_verification(
        &obligation_id,
        invocation_id,
        "run_terminal",
        &json!({"command": "task verify", "affected_paths": ["."]}),
        Some(root_text.clone()),
    )
    .unwrap();
    session.plan = Some(plan);
    session.tool_calls = records(&root_text);
    let mut verification = changed(&root_text, &[], true);
    verification.invocation_id = Some(invocation_id);
    session.tool_calls.push(verification);
    store.save(&mut session).unwrap();

    let result = crate::tools::ToolResult {
        invocation_id,
        tool_name: "run_terminal".to_string(),
        success: true,
        output: None,
        error: None,
        duration_seconds: 0.0,
        approval_granted: true,
        approval_source: None,
    };
    let executor = ToolExecutor::new(root.clone(), crate::config::ExecutionConfig::default());
    finish_plan_verification(
        &store,
        &session.id,
        Some(&plan_id),
        &crate::session::normalize_plan_goal(GOAL),
        &obligation_id,
        &CheckedFolder::new(&executor, &root),
        &result,
    )
    .unwrap();
    Verified {
        _directory: directory,
        root,
        store,
        session_id: session.id,
        plan_id,
        obligation_id,
    }
}

fn shared_folder(directory: &Path) -> PathBuf {
    named_folder(directory, "shared")
}

fn named_folder(directory: &Path, name: &str) -> PathBuf {
    let root = directory.join(name);
    std::fs::create_dir_all(&root).unwrap();
    root.canonicalize().unwrap()
}

#[test]
fn another_sessions_edit_elsewhere_keeps_the_check_and_an_edit_to_its_files_stales_it() {
    let verified = verified_in_place(|root| vec![changed(root, &["a.txt"], true)]);
    assert_eq!(
        verified.obligation().identity_scope,
        Some(IdentityScope {
            root: verified.root.to_string_lossy().to_string(),
            paths: vec!["a.txt".to_string()],
        })
    );

    // Another session (or the user) edits a file this session never touched.
    std::fs::write(verified.root.join("b.txt"), "theirs, edited\n").unwrap();
    std::fs::write(verified.root.join("c.txt"), "new\n").unwrap();
    assert!(verified.revalidate().is_empty());

    // Anyone changing a file this session changed makes the check stale.
    std::fs::write(verified.root.join("a.txt"), "overwritten\n").unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
}

#[test]
fn a_session_that_changed_nothing_is_not_staled_by_other_edits() {
    let verified = verified_in_place(|_| Vec::new());
    assert_eq!(
        verified
            .obligation()
            .identity_scope
            .map(|scope| scope.paths),
        Some(Vec::new())
    );
    std::fs::write(verified.root.join("a.txt"), "edited elsewhere\n").unwrap();
    assert!(verified.revalidate().is_empty());
}

#[test]
fn unknown_changes_keep_the_whole_folder() {
    let verified = verified_in_place(|root| {
        vec![
            changed(root, &["a.txt"], true),
            // A background command or an MCP tool: nib cannot see its edits.
            changed(root, &[], false),
        ]
    });
    assert_eq!(verified.obligation().identity_scope, None);
    std::fs::write(verified.root.join("b.txt"), "theirs, edited\n").unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
}

#[test]
fn changes_under_another_top_keep_the_whole_folder() {
    let verified = verified_in_place(|_| vec![changed("/elsewhere", &["a.txt"], true)]);
    assert_eq!(verified.obligation().identity_scope, None);
}

#[test]
fn session_changes_are_capped() {
    let mut session = crate::session::Session::new("capped".to_string());
    let paths: Vec<String> = (0..=crate::session::MAX_IN_PLACE_CHANGES)
        .map(|index| format!("f{index}"))
        .collect();
    let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
    session.tool_calls.push(changed("/top", &paths, true));
    assert_eq!(session.in_place_changes("/top", None), None);
}

#[test]
fn runs_record_their_workspace_other_sessions_and_changed_paths() {
    let directory = tempfile::tempdir().unwrap();
    let root = shared_folder(directory.path());
    // A `.git` file: a linked worktree, which nib edits in place.
    std::fs::write(root.join(".git"), "gitdir: elsewhere\n").unwrap();
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    let store = SessionStore::new(&directory.path().join("state"));
    let session = store.create_session_with_id("recorded");
    let mut other = crate::session::presence::Presence::new(store.sessions_dir(), &root);
    other.tick("other-session", std::time::Instant::now());

    let in_place = crate::session::SessionWorkspace::in_place("default");
    let started = run_started_workspace(
        &root,
        store.sessions_dir(),
        &session.id,
        &in_place,
        Vec::new(),
    );
    assert_eq!(started["workspace"], "in_place");
    assert_eq!(started["workspace_reason"], "default");
    assert_eq!(started["workspace_root"], json!(root.to_string_lossy()));
    assert_eq!(started["checkpoint_before"], Value::Null);
    assert_eq!(started["other_sessions"], json!(["other-session"]));

    let root_text = root.to_string_lossy().to_string();
    store
        .update_session(&session.id, |session| {
            // Changes before this run are not this run's.
            let mut earlier = changed(&root_text, &["old.txt"], true);
            earlier.timestamp = Some(Utc::now() - chrono::Duration::seconds(5));
            session.tool_calls.push(earlier);
            let mut details = started.clone();
            details["run_id"] = json!("run-1");
            append_session_event(session, "run_started", details);
            session
                .tool_calls
                .push(changed(&root_text, &["a.txt"], true));
            Ok(())
        })
        .unwrap();
    runtime_terminal_event(&store, &session.id, "run-1", "completed").unwrap();
    let session = store.load_result(&session.id).unwrap().unwrap();
    let terminal = session
        .events
        .iter()
        .find(|event| event.kind == "run_terminal")
        .unwrap();
    assert_eq!(terminal.details["changed_paths"], json!(["a.txt"]));
    assert!(terminal.details["content_identity"]
        .as_str()
        .is_some_and(|identity| identity.starts_with("sha256:")));
    assert_eq!(terminal.details["outcome"], "completed");
}

#[test]
fn worktree_runs_record_no_in_place_details() {
    let directory = tempfile::tempdir().unwrap();
    let store = SessionStore::new(&directory.path().join("state"));
    let session = store.create_session_with_id("isolated");
    let worktree = crate::session::SessionWorkspace::worktree("you ran /worktree");
    let started = run_started_workspace(
        directory.path(),
        store.sessions_dir(),
        &session.id,
        &worktree,
        Vec::new(),
    );
    assert_eq!(started["workspace"], "worktree");
    assert_eq!(started["workspace_reason"], "you ran /worktree");
    assert_eq!(started["workspace_root"], Value::Null);
}

#[test]
fn an_own_change_outside_the_scope_stales_the_check_even_when_its_call_failed() {
    let verified = verified_in_place(|root| vec![changed(root, &["a.txt"], true)]);
    let root = verified.root.to_string_lossy().to_string();
    verified
        .store
        .update_session(&verified.session_id, |session| {
            // `sed -i ... b.txt && cargo test` failed after editing b.txt, so
            // nothing invalidated the check when it ran.
            session.tool_calls.push(changed(&root, &["b.txt"], true));
            Ok(())
        })
        .unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
}

#[test]
fn an_attempt_without_a_record_stales_a_narrowed_check() {
    let verified = verified_in_place(|root| vec![changed(root, &["a.txt"], true)]);
    verified
        .store
        .update_session(&verified.session_id, |session| {
            // Cancelled mid-command: the attempt was logged, the record never.
            append_session_event(
                session,
                "tool_attempted",
                json!({
                    "invocation_id": crate::tools::ToolInvocationId::new(),
                    "tool_name": "run_terminal",
                }),
            );
            Ok(())
        })
        .unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
}

#[test]
fn records_without_change_details_keep_the_whole_folder() {
    let verified = verified_in_place(|root| {
        vec![
            changed(root, &["a.txt"], true),
            // Written before phase 5b: an edit with no change record.
            ToolCallRecord {
                tool_name: Some("apply_patch".to_string()),
                timestamp: Some(Utc::now()),
                ..Default::default()
            },
            // Tools that never edit files need no change record.
            ToolCallRecord {
                tool_name: Some("read_file".to_string()),
                timestamp: Some(Utc::now()),
                ..Default::default()
            },
        ]
    });
    assert_eq!(verified.obligation().identity_scope, None);
}

/// Its path is redacted, like that of a real key.
const SECRET_LIKE: &str = "task-manager";

fn redacted(text: &str) -> String {
    let shown = crate::tools::executor::redact_text(text);
    assert_ne!(shown, text);
    shown
}

#[test]
fn a_check_in_a_secret_like_folder_goes_stale_when_its_file_changes() {
    let verified = verified_in_folder(SECRET_LIKE, |root| vec![changed(root, &["a.txt"], true)]);
    assert_eq!(
        verified.obligation().identity_scope.map(|scope| scope.root),
        Some(verified.root.to_string_lossy().to_string())
    );
    std::fs::write(verified.root.join("b.txt"), "theirs, edited\n").unwrap();
    assert!(verified.revalidate().is_empty());

    // Also from a store opened later, as after a resume.
    let resumed = SessionStore::at_dir(verified.store.sessions_dir().to_path_buf());
    std::fs::write(verified.root.join("a.txt"), "overwritten\n").unwrap();
    let stale = revalidate_plan_verification_content(
        &resumed,
        &verified.session_id,
        Some(&verified.plan_id),
    )
    .unwrap();
    assert_eq!(stale, vec![verified.obligation_id.clone()]);
    assert_eq!(
        verified.obligation().status,
        crate::session::VerificationStatus::Stale
    );
}

/// Older versions saved the redacted folder.
#[test]
fn a_check_saved_with_a_redacted_folder_is_never_verified() {
    for narrowed in [true, false] {
        let verified =
            verified_in_folder(SECRET_LIKE, |root| vec![changed(root, &["a.txt"], true)]);
        let shown = redacted(&verified.root.to_string_lossy());
        verified
            .store
            .update_session(&verified.session_id, |session| {
                for record in &mut session.tool_calls {
                    record
                        .changed_paths
                        .as_mut()
                        .unwrap()
                        .root
                        .clone_from(&shown);
                }
                let plan = session.plan.as_mut().unwrap();
                let check = &mut plan.steps[0].verification_obligations[0];
                check.worktree_identity = Some(shown.clone());
                if narrowed {
                    check
                        .identity_scope
                        .as_mut()
                        .unwrap()
                        .root
                        .clone_from(&shown);
                } else {
                    check.identity_scope = None;
                }
                Ok(())
            })
            .unwrap();
        assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
        assert_eq!(
            verified.obligation().status,
            crate::session::VerificationStatus::Stale
        );
    }
}

#[test]
fn changes_saved_with_a_redacted_folder_keep_the_whole_folder() {
    let verified = verified_in_folder(SECRET_LIKE, |root| {
        vec![changed(&redacted(root), &["a.txt"], true)]
    });
    assert_eq!(verified.obligation().identity_scope, None);
    std::fs::write(verified.root.join("b.txt"), "theirs, edited\n").unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
}

#[test]
fn status_and_plan_text_never_show_the_checked_folder() {
    let verified = verified_in_folder(SECRET_LIKE, |root| vec![changed(root, &["a.txt"], true)]);
    let shows_no_folder = || {
        let session = verified.store.load_result(&verified.session_id).unwrap();
        let session = session.as_ref();
        for text in [
            crate::interactive::format_verification_status(session, &[]),
            crate::interactive::format_current_plan(session, &[]),
            format!(
                "{:?}",
                crate::interactive::plan_progress_from_plan(
                    session.unwrap().plan.as_ref().unwrap(),
                    &[]
                )
            ),
        ] {
            assert!(!text.contains(SECRET_LIKE), "{text}");
        }
        for event in &session.unwrap().events {
            let text = event.details.to_string();
            assert!(!text.contains(SECRET_LIKE), "{}: {text}", event.kind);
        }
    };
    shows_no_folder();
    // Also with the reason of a stale check.
    std::fs::remove_dir_all(&verified.root).unwrap();
    assert_eq!(verified.revalidate(), vec![verified.obligation_id.clone()]);
    shows_no_folder();
}

#[test]
fn a_checked_folder_must_match_the_recorded_call() {
    let directory = tempfile::tempdir().unwrap();
    let root = named_folder(directory.path(), SECRET_LIKE);
    let shown = redacted(&root.to_string_lossy());
    let mut executor = ToolExecutor::new(root.clone(), crate::config::ExecutionConfig::default());

    // A recorded folder, but no call that ran in one.
    assert!(CheckedFolder::of_last_call(&executor, Some(&shown), &root).is_err());
    executor.last_worktree = Some(named_folder(directory.path(), "other"));
    assert!(CheckedFolder::of_last_call(&executor, Some(&shown), &root).is_err());
    executor.last_worktree = Some(root.clone());
    assert!(CheckedFolder::of_last_call(&executor, Some(&shown), &root).is_ok());
}

#[test]
fn maintenance_errors_never_save_a_configured_secret() {
    let directory = tempfile::tempdir().unwrap();
    let store = SessionStore::new(directory.path());
    let session = store.create_session_with_id("maintenance");
    let executor = ToolExecutor::new(
        directory.path().to_path_buf(),
        crate::config::ExecutionConfig::default(),
    )
    .with_sensitive_values(["fixture-key".to_string()]);
    let error = "failed to load /state/app-fixture-key/sessions/a.json: invalid".to_string();
    let report = crate::daemons::curator::CuratorReport {
        errors: vec![error.clone()],
        ..Default::default()
    };
    let mut config = crate::config::NibConfig::default();
    config.execution.boundaries.allow_write = vec!["/work/app-fixture-key/out".to_string()];
    for (report, error) in [(None, Some(error.as_str())), (Some(&report), None)] {
        record_curator_tool_call(
            &executor,
            &store,
            &session.id,
            "default",
            &config,
            report,
            error,
            0.0,
        )
        .unwrap();
    }
    let session = store.load_result(&session.id).unwrap().unwrap();
    assert_eq!(session.tool_calls.len(), 2);
    for record in &session.tool_calls {
        let saved = serde_json::to_string(record).unwrap();
        assert!(!saved.contains("fixture-key"), "{saved}");
        assert!(saved.contains("a.json: invalid"), "{saved}");
        assert!(saved.contains("[REDACTED]/out"), "{saved}");
    }
}
