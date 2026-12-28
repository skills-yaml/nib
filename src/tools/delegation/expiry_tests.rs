//! A time limit that expires during one operation must not block the next one
//! in the same project.

use super::*;

const EXPIRED: &str = "the time limit expired";

#[test]
fn an_expired_scope_write_does_not_block_the_subagent_list() {
    let mut blocked = Vec::new();
    for allowed_calls in 0..200 {
        let root = tempfile::tempdir().expect("root");
        let id = "sub-scope-expiry";
        let lost = unowned_subagent_fixture(root.path(), id, false, false);
        let path = lost.store.record_path(id).expect("scope path");
        let encoded = serde_json::to_vec_pretty(&lost.scope).expect("encoded scope");
        let mut calls = 0;
        let saved = lost
            .store
            .with_store_lock_until(Instant::now() + Duration::from_secs(5), |directory| {
                let previous = directory.open_read(&path)?;
                Ok(directory
                    .save_bytes_atomically_expected_with_receipt_and_guard(
                        &path,
                        &encoded,
                        crate::sandbox::process::SCOPE_WRITE_PREFIX,
                        crate::daemons::state::FileExpectation::Present(&previous),
                        || {
                            calls += 1;
                            if calls > allowed_calls {
                                Err(EXPIRED.to_string())
                            } else {
                                Ok(())
                            }
                        },
                    )
                    .is_ok())
            })
            .expect("store lock");
        match list_subagents(root.path()) {
            Ok(listed) if json!(listed).to_string().contains(id) => {}
            other => blocked.push(format!("call {}: {other:?}", allowed_calls + 1)),
        }
        if saved {
            assert!(blocked.is_empty(), "{}", blocked.join("\n"));
            return;
        }
    }
    panic!("no save succeeded");
}

#[test]
fn an_expired_first_use_does_not_block_the_subagent_list() {
    let root = tempfile::tempdir().expect("root");
    std::fs::create_dir_all(crate::paths::NibPaths::project_state(root.path()))
        .expect("project state");
    let limit = Duration::from_millis(500);
    AFTER_NATIVE_RECORDS_STAGING_HOOK.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || {
            std::thread::sleep(limit + Duration::from_millis(50));
        }));
    });
    open_or_create_records_directory(root.path(), Some(Instant::now() + limit))
        .expect_err("the limit expired");
    assert!(
        AFTER_NATIVE_RECORDS_STAGING_HOOK.with(|hook| hook.borrow_mut().take().is_none()),
        "the folder was being created when the limit expired"
    );

    assert_eq!(list_subagents(root.path()), Ok(Vec::new()));
}
