//! A time limit that expires during one operation must not block the next one.

use super::*;

const EXPIRED: &str = "the time limit expired";
const SCOPE: &str = "sub-expiry";

fn open(root: &Path) -> ProcessScopeStore {
    ProcessScopeStore::open(root).expect("scope store")
}

fn prepare(store: &ProcessScopeStore, id: &str) -> Result<ProcessScopeRecord, String> {
    let identity = ProcessIdentity::current().expect("process identity");
    let backend = ProcessScopeBackend::current().expect("process backend");
    store.prepare(id, "subagent", 91, identity, backend)
}

#[derive(Clone, Copy, PartialEq)]
enum Write {
    ReplaceScope,
    CreateScope,
    CreateLease,
}

/// Expires the check at one call after the other during `write` and returns
/// one line for each position after which other operations fail.
fn blocked_after_expiry(write: Write) -> Vec<String> {
    let mut blocked = Vec::new();
    for allowed_calls in 0..200 {
        let root = git_project();
        let store = open(root.path());
        let mut record = prepare(&store, SCOPE).expect("first scope");
        let (path, prefix) = match write {
            Write::ReplaceScope => (store.record_path(SCOPE), SCOPE_WRITE_PREFIX),
            Write::CreateScope => {
                record.scope_id = "sub-expiry-created".to_string();
                (store.record_path(&record.scope_id), SCOPE_WRITE_PREFIX)
            }
            Write::CreateLease => (store.cleanup_lease_path(SCOPE), CLEANUP_LEASE_WRITE_PREFIX),
        };
        let path = path.expect("state path");
        let encoded = if write == Write::CreateLease {
            serde_json::to_vec_pretty(&CleanupLeaseRecord {
                version: PROCESS_SCOPE_VERSION,
                scope_id: record.scope_id.clone(),
                execution_generation: record.execution_generation,
                cleanup_lease_id: record.cleanup_lease_id.clone(),
            })
        } else {
            serde_json::to_vec_pretty(&record)
        }
        .expect("encoded state");
        let mut calls = 0;
        let saved =
            store.with_store_lock_until(Instant::now() + Duration::from_secs(5), |directory| {
                let previous = (write == Write::ReplaceScope)
                    .then(|| directory.open_read(&path))
                    .transpose()?;
                Ok(directory
                    .save_bytes_atomically_expected_with_receipt_and_guard(
                        &path,
                        &encoded,
                        prefix,
                        previous.as_ref().map_or(
                            crate::daemons::state::FileExpectation::Missing,
                            crate::daemons::state::FileExpectation::Present,
                        ),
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
            });
        let saved = saved.expect("store lock");
        drop(store);

        let store = open(root.path());
        let mut found = Vec::new();
        if let Err(error) = store.load(SCOPE) {
            found.push(format!("load: {error}"));
        }
        if let Err(error) = prepare(&store, "sub-another") {
            found.push(format!("prepare another scope: {error}"));
        }
        if !found.is_empty() {
            blocked.push(format!("call {}: {}", allowed_calls + 1, found.join("; ")));
        }
        if saved {
            assert!(allowed_calls > 0, "the save never asked its guard");
            return blocked;
        }
    }
    panic!("no save succeeded");
}

#[test]
fn an_expired_scope_replacement_does_not_block_other_scopes() {
    let blocked = blocked_after_expiry(Write::ReplaceScope);
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

#[test]
fn an_expired_scope_creation_does_not_block_other_scopes() {
    let blocked = blocked_after_expiry(Write::CreateScope);
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

#[test]
fn an_expired_lease_creation_does_not_block_other_scopes() {
    let blocked = blocked_after_expiry(Write::CreateLease);
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

fn temporary_path(store: &ProcessScopeStore, id: &str) -> PathBuf {
    let target = store.record_path(id).expect("record path");
    crate::daemons::state::StableDirectory::open(target.parent().expect("scope folder"))
        .expect("scope directory")
        .deterministic_artifact_path(&target, SCOPE_WRITE_PREFIX, ".tmp")
        .expect("temporary path")
}

/// The temporary file belongs to the scope that is read, or to another one,
/// which only the scan before a new scope finds.
const OWNERS: [&str; 2] = [SCOPE, "sub-never-saved"];

fn load_and_prepare(store: &ProcessScopeStore) -> Result<ProcessScopeRecord, String> {
    let record = store.load(SCOPE)?;
    prepare(store, &format!("sub-{}", uuid::Uuid::new_v4()))?;
    Ok(record)
}

#[test]
fn an_incomplete_temporary_file_is_removed() {
    for owner in OWNERS {
        let root = git_project();
        let store = open(root.path());
        let record = prepare(&store, SCOPE).expect("scope");
        let complete = serde_json::to_vec_pretty(&record).expect("encoded scope");
        let temporary = temporary_path(&store, owner);
        for content in [
            Vec::new(),
            complete[..1].to_vec(),
            complete[..complete.len() / 2].to_vec(),
            complete[..complete.len() - 1].to_vec(),
            vec![0; complete.len()],
        ] {
            std::fs::write(&temporary, &content).expect("incomplete temporary file");
            let length = content.len();
            assert_eq!(
                load_and_prepare(&store).as_ref(),
                Ok(&record),
                "{owner}, {length} bytes"
            );
            assert!(!temporary.exists(), "{owner}, {length} bytes");
        }
    }
}

#[test]
fn a_complete_unknown_or_oversized_temporary_file_is_kept_and_refused() {
    for owner in OWNERS {
        let root = git_project();
        let store = open(root.path());
        let record = prepare(&store, SCOPE).expect("scope");
        let mut newer = serde_json::to_value(&record).expect("scope value");
        newer["version"] = 99.into();
        let owner_field = newer.as_object_mut().expect("scope").remove("owner");
        newer["owned_by"] = owner_field.expect("owner of the scope");
        let temporary = temporary_path(&store, owner);
        for content in [
            b"{}".to_vec(),
            serde_json::to_vec_pretty(&newer).expect("newer record"),
            vec![b' '; MAX_SCOPE_RECORD_BYTES as usize + 1],
        ] {
            std::fs::write(&temporary, &content).expect("temporary file");
            load_and_prepare(&store).expect_err("an unknown temporary file is refused");
            assert_eq!(
                std::fs::read(&temporary).expect("kept temporary file"),
                content
            );
        }
    }
}

#[test]
fn a_locked_incomplete_temporary_file_is_kept() {
    for owner in OWNERS {
        let root = git_project();
        let store = open(root.path());
        prepare(&store, SCOPE).expect("scope");
        let temporary = temporary_path(&store, owner);
        let writer = std::fs::File::create(&temporary).expect("temporary file");
        writer.lock().expect("live writer");
        // The scope being written is refused, other scopes are not affected.
        assert_eq!(load_and_prepare(&store).is_ok(), owner != SCOPE, "{owner}");
        assert!(temporary.exists(), "{owner}");
        drop(writer);
        load_and_prepare(&store).expect("the writer has ended");
        assert!(!temporary.exists(), "{owner}");
    }
}

#[test]
fn an_incomplete_temporary_file_does_not_keep_the_old_record_away() {
    let root = git_project();
    let store = open(root.path());
    let record = prepare(&store, SCOPE).expect("scope");
    let path = store.record_path(SCOPE).expect("record path");
    let previous = crate::daemons::state::StableDirectory::open(path.parent().expect("folder"))
        .expect("scope directory")
        .deterministic_previous_artifact_path(&path, SCOPE_WRITE_PREFIX)
        .expect("previous path");
    std::fs::rename(&path, &previous).expect("moved old record");
    let temporary = temporary_path(&store, SCOPE);
    std::fs::write(&temporary, b"").expect("empty temporary file");

    assert_eq!(store.load(SCOPE), Ok(record));
    assert!(path.exists() && !previous.exists() && !temporary.exists());
}
