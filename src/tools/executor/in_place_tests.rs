//! T080 phase 5b: in place, each audited edit records the project files it
//! changed; in a managed worktree nothing is recorded. Phase 5c: in place is
//! the default.

use super::stale_write_tests::{call, executor, git, patch, read, shared_folder};
use super::*;
use crate::session::ChangedPaths;
use crate::tools::permission_rules::TestNibHome;

fn changed_paths(store: &SessionStore, session_id: &str) -> Vec<Option<ChangedPaths>> {
    store
        .load_result(session_id)
        .unwrap()
        .unwrap()
        .tool_calls
        .into_iter()
        .map(|record| record.changed_paths)
        .collect()
}

const ONE_TO_TWO: &str = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-one\n+two\n";

#[tokio::test]
async fn in_place_patches_and_commands_record_what_they_changed() {
    let _home = TestNibHome::isolated();
    let (_repository, root) = shared_folder();
    let top = root.canonicalize().unwrap().to_string_lossy().to_string();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("in-place-session");
    let mut executor = executor(&root, &store);

    // Refused before it ran (not read yet): it changed nothing.
    let refused = patch(&mut executor, &root, &session.id, ONE_TO_TWO, false).await;
    assert!(!refused.success);
    read(&mut executor, &root, &session.id, "a.txt").await;
    let dry_run = patch(&mut executor, &root, &session.id, ONE_TO_TWO, true).await;
    assert!(dry_run.success, "{dry_run:?}");
    let applied = patch(&mut executor, &root, &session.id, ONE_TO_TWO, false).await;
    assert!(applied.success, "{applied:?}");
    // A patch that does not apply changes nothing.
    let mismatch = "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-zzz\n+two\n";
    let failed = patch(&mut executor, &root, &session.id, mismatch, false).await;
    assert!(!failed.success, "{failed:?}");
    let command = executor
        .execute(
            call(
                &root,
                &session.id,
                "run_terminal",
                json!({"command": "printf x > b.txt && rm a.txt"}),
            ),
            Some(&session.id),
        )
        .await;
    assert!(command.success, "{command:?}");

    let recorded = |paths: &[&str]| {
        Some(ChangedPaths {
            root: top.clone(),
            paths: paths.iter().map(|path| (*path).to_string()).collect(),
            complete: true,
        })
    };
    assert_eq!(
        changed_paths(&store, &session.id),
        vec![
            recorded(&[]), // refused patch
            None,          // read_file never edits
            recorded(&[]), // dry run
            recorded(&["a.txt"]),
            recorded(&[]), // patch that did not apply
            recorded(&["a.txt", "b.txt"]),
        ]
    );
    let session = store.load_result(&session.id).unwrap().unwrap();
    assert_eq!(
        session.in_place_changes(&top, None),
        Some(vec!["a.txt".to_string(), "b.txt".to_string()])
    );
}

#[tokio::test]
async fn a_managed_worktree_records_no_changed_paths() {
    let _home = TestNibHome::isolated();
    let (_repository, root) = main_checkout();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("isolated-session");
    let mut executor =
        executor(&root, &store).with_workspace(crate::session::SessionWorkspace::worktree("test"));

    read(&mut executor, &root, &session.id, "a.txt").await;
    let applied = patch(&mut executor, &root, &session.id, ONE_TO_TWO, false).await;
    assert!(applied.success, "{applied:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\n",
        "the edit landed in the session worktree"
    );
    assert!(changed_paths(&store, &session.id)
        .iter()
        .all(Option::is_none));
}

fn main_checkout() -> (tempfile::TempDir, std::path::PathBuf) {
    let repository = tempfile::tempdir().unwrap();
    let root = repository.path().join("main");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    git(&root, &["init", "--quiet"]);
    git(
        &root,
        &["config", "user.email", "nib-tests@example.invalid"],
    );
    git(&root, &["config", "user.name", "nib tests"]);
    // Git for Windows converts line endings by default.
    git(&root, &["config", "core.autocrlf", "false"]);
    git(&root, &["add", "a.txt"]);
    git(&root, &["commit", "--quiet", "-m", "initial"]);
    (repository, root)
}

/// T080 phase 5c: by default a session edits the main checkout directly and
/// no session worktree is created.
#[tokio::test]
async fn a_default_session_edits_the_main_checkout_in_place() {
    let _home = TestNibHome::isolated();
    let (_repository, root) = main_checkout();
    let top = root.canonicalize().unwrap().to_string_lossy().to_string();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("default-session");
    let mut executor = executor(&root, &store);

    read(&mut executor, &root, &session.id, "a.txt").await;
    let applied = patch(&mut executor, &root, &session.id, ONE_TO_TWO, false).await;
    assert!(applied.success, "{applied:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "two\n"
    );
    let command = executor
        .execute(
            call(
                &root,
                &session.id,
                "run_terminal",
                json!({"command": "printf x > made.txt"}),
            ),
            Some(&session.id),
        )
        .await;
    assert!(command.success, "{command:?}");
    assert_eq!(std::fs::read_to_string(root.join("made.txt")).unwrap(), "x");
    assert!(!crate::paths::NibPaths::project_state(&root)
        .join("worktrees/sessions")
        .exists());
    let records = changed_paths(&store, &session.id);
    assert_eq!(
        records[records.len() - 2].clone(),
        Some(ChangedPaths {
            root: top.clone(),
            paths: vec!["a.txt".to_string()],
            complete: true,
        })
    );
    assert_eq!(
        records.last().cloned().flatten(),
        Some(ChangedPaths {
            root: top,
            paths: vec!["made.txt".to_string()],
            complete: true,
        })
    );
}

/// Scheduled runs and MCP-server calls always use a worktree, whatever the
/// session records.
#[tokio::test]
async fn a_required_worktree_overrides_an_in_place_session() {
    let _home = TestNibHome::isolated();
    let (_repository, root) = main_checkout();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("scheduled-session");
    let mut executor = executor(&root, &store)
        .with_workspace(crate::session::SessionWorkspace::in_place("default"))
        .with_required_worktree(crate::tools::workspace::SCHEDULED_REASON);

    read(&mut executor, &root, &session.id, "a.txt").await;
    let applied = patch(&mut executor, &root, &session.id, ONE_TO_TWO, false).await;
    assert!(applied.success, "{applied:?}");
    assert_eq!(
        std::fs::read_to_string(root.join("a.txt")).unwrap(),
        "one\n"
    );
    assert!(crate::paths::NibPaths::project_state(&root)
        .join("worktrees/sessions")
        .is_dir());
}

/// The result shows a redacted folder; checks get the real one, and only from
/// the latest call.
#[tokio::test]
async fn the_real_terminal_folder_is_kept_apart_from_the_redacted_result() {
    let _home = TestNibHome::isolated();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("flask-5e9edea238285d71");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    let root = root.canonicalize().unwrap();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("terminal-folder-session");
    let mut executor = executor(&root, &store);
    let terminal = |command: &str| {
        call(
            &root,
            &session.id,
            "run_terminal",
            json!({"command": command}),
        )
    };

    // A command that fails has run in a folder too.
    for (command, success) in [("true", true), ("exit 3", false)] {
        let result = executor.execute(terminal(command), Some(&session.id)).await;
        assert_eq!(result.success, success, "{result:?}");
        let shown = result.output.as_ref().expect("terminal output")["cwd"]
            .as_str()
            .expect("shown folder")
            .to_string();
        assert!(shown.contains("[REDACTED]"), "{shown}");
        let real = executor.last_terminal_cwd.clone().expect("real folder");
        assert_eq!(real.canonicalize().unwrap(), root);
    }

    // Another tool, and a call refused before it ran, leave no folder behind.
    read(&mut executor, &root, &session.id, "a.txt").await;
    assert_eq!(executor.last_terminal_cwd, None);
    let result = executor.execute(terminal("true"), Some(&session.id)).await;
    assert!(result.success, "{result:?}");
    assert!(executor.last_terminal_cwd.is_some());
    let refused = executor.execute(terminal("true"), Some("../other")).await;
    assert!(!refused.success);
    assert_eq!(executor.last_terminal_cwd, None);
}

/// The record names a redacted worktree; plan checks get the real one, only
/// from the latest call, also when after-tool hooks ran commands.
#[tokio::test]
async fn the_real_worktree_is_kept_apart_from_the_redacted_record() {
    let _home = TestNibHome::isolated();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("task-manager");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    let root = root.canonicalize().unwrap();
    let store = SessionStore::new(&root);
    let session = store.create_session_with_id("worktree-folder-session");
    let mut executor =
        executor(&root, &store).with_after_tool_hooks(vec![crate::tools::models::AfterToolHook {
            source: "test".to_string(),
            tool_name: "run_terminal".to_string(),
            command: "true".to_string(),
        }]);
    let terminal = || {
        call(
            &root,
            &session.id,
            "run_terminal",
            json!({"command": "true"}),
        )
    };

    let result = executor.execute(terminal(), Some(&session.id)).await;
    assert!(result.success, "{result:?}");
    assert_eq!(executor.last_worktree.as_deref(), Some(root.as_path()));
    let records = store.load_result(&session.id).unwrap().unwrap().tool_calls;
    assert_eq!(records.len(), 2);
    for record in &records {
        let shown = record.worktree_path.as_deref().unwrap();
        assert!(shown.contains("[REDACTED]"), "{shown}");
        // The change record is compared with real folders later.
        let changed = record.changed_paths.as_ref().unwrap();
        assert_eq!(std::path::Path::new(&changed.root), root);
    }

    let refused = executor.execute(terminal(), Some("../other")).await;
    assert!(!refused.success);
    assert_eq!(executor.last_worktree, None);
}

#[test]
fn only_configured_secrets_keep_a_path_from_being_saved() {
    let holds = |text: &str| {
        crate::tools::executor::contains_encoded_sensitive_value(
            text,
            ["hunter/two".to_string(), "sk-configured".to_string()],
        )
    };
    assert!(!holds("/work/task-manager"));
    assert!(!holds("/work/flask-5e9edea238285d71"));
    assert!(holds("/work/hunter/two/app"));
    assert!(holds("/work/hunter%2Ftwo"));
    // A configured secret that also matches the generic pattern.
    assert!(holds("/work/sk-configured"));
    assert!(holds(&"x".repeat(65 * 1024)));
}

/// Errors that end a call before the tool runs are redacted like all others.
#[tokio::test]
async fn an_attempt_that_cannot_be_recorded_hides_a_configured_secret() {
    let _home = TestNibHome::isolated();
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("app-fixture-folder-credential");
    std::fs::create_dir(&root).unwrap();
    let store = SessionStore::new(&root);
    std::fs::File::create(store.path("oversized"))
        .and_then(|file| file.set_len(crate::session::MAX_SESSION_JSON_BYTES + 1))
        .unwrap();
    let mut executor =
        executor(&root, &store).with_sensitive_values(["fixture-folder-credential".to_string()]);

    let result = executor
        .execute(
            call(&root, "oversized", "list_directory", json!({"path": "."})),
            Some("oversized"),
        )
        .await;

    assert!(!result.success, "{result:?}");
    let error = result.error.unwrap();
    assert!(!error.contains("fixture-folder-credential"), "{error}");
    for part in [
        "failed to audit tool attempt",
        "app-[REDACTED]",
        "maximum is",
    ] {
        assert!(error.contains(part), "{part}: {error}");
    }
}
