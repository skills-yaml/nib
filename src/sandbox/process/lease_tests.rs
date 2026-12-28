//! T103: removal of the cleanup lease while others use the scope folder.

use super::*;
use std::cell::RefCell;

type ScanHook = Box<dyn FnMut(&Path)>;
type ReleaseHook = Box<dyn FnOnce()>;

thread_local! {
    /// Runs before the folder scan of this thread opens an entry.
    static BEFORE_SCAN_OPEN: RefCell<Option<ScanHook>> = const { RefCell::new(None) };
    /// Runs once, after the scope is complete and before its lease is removed.
    static BEFORE_FINISHED_RELEASE: RefCell<Option<ReleaseHook>> = const { RefCell::new(None) };
}

pub(in crate::sandbox::process) fn before_scan_open(path: &Path) {
    // The hook is taken out while it runs, so a scan it starts does not call it.
    if let Some(mut hook) = BEFORE_SCAN_OPEN.take() {
        hook(path);
        BEFORE_SCAN_OPEN.set(Some(hook));
    }
}

pub(in crate::sandbox::process) fn before_finished_release() {
    if let Some(hook) = BEFORE_FINISHED_RELEASE.take() {
        hook();
    }
}

/// A completed scope whose cleanup lease is still held.
fn completed_scope(
    store: &ProcessScopeStore,
    id: &str,
    launch_aborted: bool,
) -> (ProcessScopeRecord, CleanupLease) {
    let identity = ProcessIdentity::current().expect("identity");
    let scope = store
        .prepare(
            id,
            "subagent",
            42,
            identity.clone(),
            ProcessScopeBackend::LinuxPidNamespace,
        )
        .expect("prepared scope");
    let lease = store.acquire_cleanup_lease(&scope).expect("cleanup lease");
    let generation = scope.execution_generation;
    let lease_id = &scope.cleanup_lease_id;
    let complete = if launch_aborted {
        store
            .register_launch_supervisor(id, generation, lease_id, identity)
            .expect("registered supervisor");
        store.complete_launch_abort(id, generation, lease_id)
    } else {
        store
            .mark_running(id, generation, lease_id, identity.clone(), identity)
            .expect("running scope");
        store
            .begin_cleanup(id, generation, lease_id, "fixture")
            .expect("cleanup begins");
        store.complete_cleanup(id, generation, lease_id, "fixture", true)
    };
    (complete.expect("completed scope"), lease)
}

fn release(lease: CleanupLease, scope: &ProcessScopeRecord) -> Result<(), String> {
    match (&scope.cleanup_proof, &scope.launch_abort_proof) {
        (Some(proof), None) => lease.release_after_proof(proof),
        (None, Some(proof)) => lease.release_after_launch_abort(proof),
        proofs => panic!("one proof expected: {proofs:?}"),
    }
}

fn retire(store: &ProcessScopeStore, scope: &ProcessScopeRecord) -> Result<bool, String> {
    match (&scope.cleanup_proof, &scope.launch_abort_proof) {
        (Some(proof), None) => store.retire_complete(&scope.scope_id, 42, proof),
        (None, Some(proof)) => store.retire_launch_abort(&scope.scope_id, 42, proof),
        proofs => panic!("one proof expected: {proofs:?}"),
    }
}

/// The lease and the record of a scope.
fn scope_files(store: &ProcessScopeStore, id: &str) -> [PathBuf; 2] {
    [
        store.cleanup_lease_path(id).expect("lease path"),
        store.record_path(id).expect("record path"),
    ]
}

fn a_lease_stays_while_the_store_lock_is_held(launch_aborted: bool) {
    let root = git_project();
    let store = ProcessScopeStore::open(root.path()).expect("scope store");
    let (scope, mut lease) = completed_scope(&store, "sub-locked-removal", launch_aborted);
    lease.operation_timeout = Duration::from_secs(1);
    let [path, _] = scope_files(&store, &scope.scope_id);

    let (released, seen) = store
        .with_store_lock_until(Instant::now() + Duration::from_secs(10), |directory| {
            let file = directory.open_read_write(&path)?;
            let scope = scope.clone();
            // Joined, so the removal is over before the reader looks again.
            let released = thread::spawn(move || release(lease, &scope))
                .join()
                .expect("release thread");
            Ok((released, directory.verify_file_identity(&path, &file)))
        })
        .expect("locked read");

    assert_eq!(seen, Ok(()), "release: {released:?}");
    assert!(released.is_err());
    assert_eq!(
        store.cleanup_lease_state(&scope),
        Ok(CleanupLeaseState::Recoverable)
    );
    let lease = store.acquire_cleanup_lease(&scope).expect("lease again");
    release(lease, &scope).expect("release");
    assert_eq!(
        store.cleanup_lease_state(&scope),
        Ok(CleanupLeaseState::Missing)
    );
}

#[test]
fn a_cleanup_lease_cannot_disappear_while_the_store_lock_is_held() {
    a_lease_stays_while_the_store_lock_is_held(false);
}

#[test]
fn an_aborted_launch_lease_cannot_disappear_while_the_store_lock_is_held() {
    a_lease_stays_while_the_store_lock_is_held(true);
}

/// Runs a real supervised process whose output is `summary`.
#[cfg(target_os = "linux")]
fn supervise_summary(store: &ProcessScopeStore, root: &Path) -> Result<SupervisedOutput, String> {
    let scope = store
        .prepare(
            "sub-finishing",
            "subagent",
            42,
            ProcessIdentity::current().expect("identity"),
            ProcessScopeBackend::LinuxPidNamespace,
        )
        .expect("prepared scope");
    let (owner_read, _owner_write) =
        std::os::unix::net::UnixStream::pair().expect("owner lifetime pipe");
    supervise_foreground(
        store,
        &scope,
        owner_read,
        SupervisedCommand {
            program: PathBuf::from("/bin/sh"),
            args: vec!["-c".into(), "printf summary".into()],
            cwd: root.to_path_buf(),
            stdin: Vec::new(),
            environment: Vec::new(),
        },
    )
}

#[cfg(target_os = "linux")]
fn can_supervise() -> bool {
    let available = crate::sandbox::detect_capabilities().managed_process_available;
    assert!(
        available || std::env::var_os("NIB_REQUIRE_BWRAP_TESTS").is_none(),
        "CI requires a usable bwrap PID namespace"
    );
    available
}

/// Another subagent ends while the last change of this one scans the folder.
#[cfg(target_os = "linux")]
#[test]
fn another_subagent_keeps_its_result_while_a_lease_is_removed() {
    if !can_supervise() {
        return;
    }
    let root = git_project();
    let store = ProcessScopeStore::open(root.path()).expect("scope store");
    let (scope, mut lease) = completed_scope(&store, "sub-ending", false);
    lease.operation_timeout = Duration::from_millis(500);
    let [lease_path, _] = scope_files(&store, "sub-ending");
    let [_, finishing] = scope_files(&store, "sub-finishing");
    let mut ending = Some((scope, lease));
    BEFORE_SCAN_OPEN.set(Some(Box::new(move |entry| {
        let finishes = || {
            std::fs::read_to_string(&finishing).is_ok_and(|record| record.contains("child_exit"))
        };
        if entry == lease_path && finishes() {
            if let Some((scope, lease)) = ending.take() {
                let _ = thread::spawn(move || release(lease, &scope))
                    .join()
                    .expect("release thread");
            }
        }
    })));

    let output = supervise_summary(&store, root.path());

    BEFORE_SCAN_OPEN.set(None);
    assert_eq!(output.expect("finished result").stdout, b"summary");
}

/// The store lock is busy for longer than the limits once the output is ready.
#[cfg(target_os = "linux")]
#[test]
fn a_busy_store_lock_does_not_lose_a_finished_result() {
    if !can_supervise() {
        return;
    }
    let root = git_project();
    let mut store = ProcessScopeStore::open(root.path()).expect("scope store");
    store.operation_timeout = Duration::from_secs(2);
    let busy = store.try_clone().expect("store clone");
    let (free, freed) = std::sync::mpsc::channel::<()>();
    let (holder_tx, holder_rx) = std::sync::mpsc::channel();
    BEFORE_FINISHED_RELEASE.set(Some(Box::new(move || {
        let (locked_tx, locked) = std::sync::mpsc::channel();
        let holder = thread::spawn(move || {
            busy.with_store_lock_until(Instant::now() + Duration::from_secs(30), |_| {
                locked_tx.send(()).expect("lock is held");
                let _ = freed.recv_timeout(Duration::from_secs(20));
                Ok(())
            })
        });
        locked.recv().expect("lock is held");
        holder_tx.send(holder).expect("holder");
    })));

    let output = supervise_summary(&store, root.path());

    free.send(()).expect("free the lock");
    let holder = holder_rx.recv().expect("holder");
    holder.join().expect("holder thread").expect("held lock");
    let output = output.expect("finished result");
    assert_eq!(output.stdout, b"summary");
    assert!(
        output.cleanup_lease_error.is_some(),
        "the lease could not be removed"
    );
    let scope = store.load("sub-finishing").expect("finished scope");
    assert_eq!(
        store.cleanup_lease_state(&scope),
        Ok(CleanupLeaseState::Recoverable)
    );
    assert_eq!(retire(&store, &scope), Ok(true));
    for path in scope_files(&store, &scope.scope_id) {
        assert!(!path.exists(), "{}", path.display());
    }
}

#[test]
fn a_completion_saved_before_its_limit_is_used() {
    let root = git_project();
    let store = ProcessScopeStore::open(root.path()).expect("scope store");
    let late = || Err("limit expired".to_string());

    let (complete, lease) = completed_scope(&store, "sub-late-limit", false);
    assert_eq!(
        saved_completion(&store, &complete, late()),
        Ok(complete.clone())
    );
    drop(lease);
    let mut other_run = complete;
    other_run.execution_generation += 1;
    assert_eq!(saved_completion(&store, &other_run, late()), late());

    let identity = ProcessIdentity::current().expect("identity");
    let scope = store
        .prepare(
            "sub-not-complete",
            "subagent",
            42,
            identity.clone(),
            ProcessScopeBackend::LinuxPidNamespace,
        )
        .expect("prepared scope");
    let lease_id = &scope.cleanup_lease_id;
    store
        .mark_running(&scope.scope_id, 42, lease_id, identity.clone(), identity)
        .expect("running scope");
    store
        .begin_cleanup(&scope.scope_id, 42, lease_id, "fixture")
        .expect("cleanup begins");
    assert_eq!(saved_completion(&store, &scope, late()), late());
}

/// A supervisor that ended, or gave up, before it removed its lease.
#[test]
fn retiring_removes_a_lease_its_supervisor_left() {
    for launch_aborted in [false, true] {
        let root = git_project();
        let store = ProcessScopeStore::open(root.path()).expect("scope store");
        let (scope, lease) = completed_scope(&store, "sub-left-lease", launch_aborted);
        drop(lease);

        assert_eq!(retire(&store, &scope), Ok(true));

        for path in scope_files(&store, &scope.scope_id) {
            assert!(!path.exists(), "{}", path.display());
        }
        assert_eq!(retire(&store, &scope), Ok(false));
    }
}

#[test]
fn retiring_keeps_a_lease_that_is_held_or_foreign() {
    let root = git_project();
    let store = ProcessScopeStore::open(root.path()).expect("scope store");
    let (scope, lease) = completed_scope(&store, "sub-kept-lease", false);
    let files = scope_files(&store, &scope.scope_id);
    let contents = || files.clone().map(|path| std::fs::read(path).expect("kept"));

    // Held, as by a supervisor that still runs.
    let before = files
        .clone()
        .map(|path| std::fs::metadata(path).expect("kept").len());
    let error = retire(&store, &scope).expect_err("held lease");
    assert!(error.contains("cleanup lease exists"), "{error}");
    assert_eq!(
        files
            .clone()
            .map(|path| std::fs::metadata(path).expect("kept").len()),
        before
    );
    drop(lease);

    // The lease of another run, or of another subagent, under the same name.
    let own: CleanupLeaseRecord =
        serde_json::from_slice(&std::fs::read(&files[0]).expect("lease")).expect("lease record");
    let mut other_run = own.clone();
    other_run.execution_generation += 1;
    let mut other_lease = own.clone();
    other_lease.cleanup_lease_id = uuid::Uuid::new_v4().to_string();
    for foreign in [other_run, other_lease] {
        std::fs::write(&files[0], serde_json::to_vec(&foreign).expect("encode")).expect("lease");
        let before = contents();
        let error = retire(&store, &scope).expect_err("foreign lease");
        assert!(error.contains("cleanup lease"), "{error}");
        assert_eq!(contents(), before);
    }

    std::fs::write(&files[0], serde_json::to_vec(&own).expect("encode")).expect("lease");
    assert_eq!(retire(&store, &scope), Ok(true));
}
