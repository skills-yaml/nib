//! A preparation file that outlives its subagent must not cost the subagent's
//! work: its process scope is gone after a normal end too.

use super::*;

/// How a subagent ended, as its record shows it.
enum End {
    Cleanup,
    NoProof,
    LaunchAbort,
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .output()
        .expect("git starts");
    assert!(output.status.success(), "git {args:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn save(path: &Path, bytes: &[u8]) {
    crate::daemons::state::StableDirectory::open(path.parent().expect("parent"))
        .expect("state folder")
        .save_bytes_atomically(path, bytes, ".nib-test-")
        .expect("saved state file");
}

/// A subagent that ended and whose preparation file is still there, as after a
/// start that could not remove it.
async fn ended_subagent_with_preparation(root: &Path, end: End) -> (SubagentRecord, PathBuf) {
    initialize_spawn_test_repository(root);
    let preparations = spawn_preparation_directory_path(root);
    let saved = Arc::new(std::sync::Mutex::new(None::<(PathBuf, Vec<u8>)>));
    let hook = SpawnHandoffPhaseHookGuard::install({
        let (preparations, saved) = (preparations.clone(), Arc::clone(&saved));
        move |phase| {
            if phase == "before_intent_retirement" {
                let path = std::fs::read_dir(&preparations)
                    .expect("preparations")
                    .map(|entry| entry.expect("entry").path())
                    .find(|path| path.extension().is_some_and(|value| value == "json"))
                    .expect("preparation file");
                let bytes = std::fs::read(&path).expect("preparation bytes");
                *saved.lock().expect("saved") = Some((path, bytes));
            }
        }
    });
    let started = spawn_subagent(&json!({"prompt": "explore the project"}), root).expect("spawn");
    drop(hook);
    let id = started["subagent_id"].as_str().expect("id").to_string();
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut record = loop {
        let record = get_subagent_record_internal(root, &id).expect("record");
        if record.status != "running" {
            break record;
        }
        assert!(Instant::now() < deadline, "the subagent did not end");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };

    let generation = record.execution_generation.expect("generation");
    let proof = match end {
        End::Cleanup => json!({
            "cleanup_verified": true,
            "cleanup_proof": install_completed_process_scope(root, &id, generation),
        }),
        End::LaunchAbort => json!({
            "cleanup_verified": false,
            "launch_abort_verified": true,
            "workload_never_launched": true,
            "launch_abort_proof": install_completed_launch_abort_scope(root, &id, generation),
        }),
        End::NoProof => json!({}),
    };
    let result = record.result.as_mut().and_then(Value::as_object_mut);
    result
        .expect("result")
        .extend(proof.as_object().expect("proof").clone());
    save(
        &record_path(root, &id).expect("record path"),
        &serde_json::to_vec_pretty(&record).expect("encoded record"),
    );
    if !matches!(end, End::NoProof) {
        assert!(retire_terminal_process_scope(root, &record).expect("retired scope"));
    }

    let (path, bytes) = saved.lock().expect("saved").take().expect("saved file");
    // Reading the record removed the empty folder.
    let records =
        crate::daemons::state::StableDirectory::open(&records_dir(root)).expect("records folder");
    open_or_create_spawn_preparation_directory(&records, Instant::now() + Duration::from_secs(5))
        .expect("preparation folder");
    save(&path, &bytes);
    (record, path)
}

#[tokio::test]
async fn a_leftover_preparation_keeps_the_work_of_a_subagent_that_ran() {
    for (end, committed) in [
        (End::Cleanup, false),
        (End::Cleanup, true),
        (End::NoProof, false),
    ] {
        let root = tempfile::tempdir().expect("project");
        let (record, preparation) = ended_subagent_with_preparation(root.path(), end).await;
        let work = record.worktree_path.join("work.txt");
        std::fs::write(&work, "finished work").expect("work");
        if committed {
            git(&record.worktree_path, &["add", "work.txt"]);
            git(&record.worktree_path, &["commit", "-qm", "finished work"]);
        }
        let commit = git(&record.worktree_path, &["rev-parse", "HEAD"]);

        for _ in 0..2 {
            let listed = list_subagents(root.path()).expect("list");
            assert_eq!(listed.len(), 1, "committed={committed}: {listed:?}");
            assert_eq!(listed[0]["id"], record.id.as_str());
            assert_eq!(listed[0]["status"], record.status.as_str());
        }
        let kept = get_subagent_record_internal(root.path(), &record.id).expect("record");
        assert_eq!(kept.result, record.result);
        assert_eq!(
            std::fs::read_to_string(&work).expect("work is kept"),
            "finished work"
        );
        assert_eq!(git(root.path(), &["rev-parse", &record.branch]), commit);
        assert!(!preparation.exists(), "the preparation is finished");
    }
}

#[tokio::test]
async fn a_leftover_preparation_of_a_subagent_that_never_started_is_removed() {
    let root = tempfile::tempdir().expect("project");
    let (record, preparation) =
        ended_subagent_with_preparation(root.path(), End::LaunchAbort).await;

    assert_eq!(list_subagents(root.path()), Ok(Vec::new()));
    assert!(!record.worktree_path.exists());
    assert_eq!(git(root.path(), &["branch", "--list", &record.branch]), "");
    assert!(!preparation.exists());
}
