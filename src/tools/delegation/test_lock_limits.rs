//! T112: the limits of a delegation lock, and what its timeout errors say.

use super::*;

const DEADLINE: &str = "delegation state lock deadline elapsed: ";
const HELD: &str = "another process or thread held the lock";
const SLOW_WORK: &str = "the work did not finish in time";
const WAITED_FIRST: &str = "after waiting for another holder";
const RUN_AGAIN: &str =
    "run `nib doctor --fix --confirm-no-legacy-processes` again to continue the migration";

/// Tests wait for all of this limit. Before that, only a few files are
/// touched; Windows gets more time for them.
fn short_limit() -> Duration {
    Duration::from_secs(if cfg!(windows) { 5 } else { 1 })
}

fn sleep_past(deadline: Instant) {
    std::thread::sleep(
        deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(50),
    );
}

/// Creates `count` unused legacy lock pairs and returns their paths.
fn legacy_pairs(project_root: &Path, count: usize) -> Vec<(PathBuf, PathBuf)> {
    let locks = records_dir(project_root).join(".locks");
    std::fs::create_dir_all(&locks).expect("legacy lock directory");
    (0..count)
        .map(|index| {
            let visible = locks.join(format!("legacy-{index}.lock"));
            let anchor =
                crate::daemons::state::daemon_lock_anchor_path(&visible).expect("legacy anchor");
            std::fs::write(&visible, b"legacy").expect("legacy lock");
            std::fs::hard_link(&visible, &anchor).expect("legacy anchor");
            (visible, anchor)
        })
        .collect()
}

fn remaining(pairs: &[(PathBuf, PathBuf)]) -> usize {
    pairs
        .iter()
        .filter(|(visible, anchor)| visible.exists() || anchor.exists())
        .count()
}

/// Holds the lock of the offline migration like another nib.
fn hold_migration_lock(project_root: &Path) -> File {
    let state = crate::paths::NibPaths::project_state(project_root);
    std::fs::create_dir_all(&state).expect("state directory");
    let lock = state.join(".subagent-legacy-lock-migration.lock");
    let anchor = crate::daemons::state::daemon_lock_anchor_path(&lock).expect("lock anchor");
    crate::fs_security::ensure_directory_without_symlinks(anchor.parent().expect("anchor parent"))
        .expect("anchor directory");
    let held = open_repository_merge_lock_anchor(&lock, &anchor).expect("migration lock pair");
    held.try_lock().expect("hold migration lock");
    held
}

#[cfg(any(unix, windows))]
#[test]
fn slow_work_without_another_holder_is_not_blamed_on_the_lock() {
    let root = tempfile::tempdir().expect("root");
    let records = ensure_records_directory(root.path()).expect("records");
    let lock = record_lock_path(root.path(), "sub-slow-work").expect("record lock");
    let limit = short_limit();
    let slow = |_: &crate::daemons::state::StableDirectory, deadline: Instant| {
        sleep_past(deadline);
        Err::<(), _>("the step before the end failed".to_string())
    };

    let until =
        with_bounded_delegation_lock_in_until(&lock, &records, Instant::now() + limit, slow)
            .expect_err("slow work passes its deadline");
    let within = with_bounded_delegation_lock_in(&lock, &records, limit, slow)
        .expect_err("slow work passes its limit");

    assert!(until.starts_with(DEADLINE), "{until}");
    assert!(
        within.starts_with("timed out acquiring delegation state lock "),
        "{within}"
    );
    for error in [until, within] {
        assert!(error.contains("the lock was acquired after "), "{error}");
        assert!(error.contains(SLOW_WORK), "{error}");
        assert!(error.contains("the step before the end failed"), "{error}");
        assert!(!error.contains(HELD), "{error}");
        assert!(!error.contains(WAITED_FIRST), "{error}");
    }
}

#[cfg(any(unix, windows))]
#[test]
fn another_holder_of_the_migration_lock_is_named_within_the_lock_limit() {
    let root = tempfile::tempdir().expect("root");
    let pairs = legacy_pairs(root.path(), 2);
    let held = hold_migration_lock(root.path());

    let started = Instant::now();
    let error = confirm_no_legacy_subagent_processes(root.path())
        .expect_err("a held lock stops the migration");
    let elapsed = started.elapsed();

    assert!(error.starts_with(DEADLINE), "{error}");
    assert!(error.contains(HELD), "{error}");
    assert!(!error.contains(SLOW_WORK), "{error}");
    // The lock limit is 5 seconds; the rest allows for a slow machine.
    assert!(elapsed < Duration::from_secs(15), "{elapsed:?}");
    assert_eq!(remaining(&pairs), pairs.len());

    drop(held);
    confirm_no_legacy_subagent_processes(root.path()).expect("the released lock is taken");
    assert_eq!(remaining(&pairs), 0);
}

#[cfg(any(unix, windows))]
#[test]
fn the_migration_may_work_longer_than_the_lock_limit() {
    let root = tempfile::tempdir().expect("root");
    let pairs = legacy_pairs(root.path(), 2);

    let artifacts = confirm_no_legacy_subagent_processes_with_scan_hook(root.path(), |pass| {
        if pass == 0 {
            std::thread::sleep(SUBAGENT_RECORD_LOCK_TIMEOUT + Duration::from_millis(100));
        }
        Ok(())
    })
    .expect("the work has its own limit");

    assert_eq!(artifacts, 4);
    assert_eq!(remaining(&pairs), 0);
}

#[cfg(any(unix, windows))]
#[test]
fn a_migration_that_runs_out_of_time_continues_on_the_next_run() {
    let root = tempfile::tempdir().expect("root");
    let pairs = legacy_pairs(root.path(), 6);
    let work_limit = short_limit() * 2;

    let error = confirm_no_legacy_subagent_processes_with_hooks(
        root.path(),
        work_limit,
        |_| Ok(()),
        |step| {
            if step == LegacyLockMigrationStep::PairsRemoved(2) {
                std::thread::sleep(work_limit);
            }
        },
    )
    .expect_err("the work passes its limit");

    assert!(error.starts_with(DEADLINE), "{error}");
    assert!(error.contains(SLOW_WORK), "{error}");
    assert!(error.contains(RUN_AGAIN), "{error}");
    assert!(!error.contains(HELD), "{error}");
    // Running out of time is not a rejection of the migration.
    assert!(!error.contains("rejected"), "{error}");
    assert_eq!(remaining(&pairs), 4);
    let records = crate::daemons::state::StableDirectory::open(&records_dir(root.path()))
        .expect("records directory");
    let receipt = load_legacy_record_lock_migration_receipt(&records)
        .expect("readable receipt")
        .expect("saved receipt");
    assert_eq!(receipt.phase, LegacyRecordLockMigrationPhase::Pending);
    ensure_records_directory(root.path())
        .expect_err("an unfinished migration authorizes no ordinary operation");

    confirm_no_legacy_subagent_processes(root.path()).expect("the next run continues");
    assert_eq!(remaining(&pairs), 0);
    let finished = load_legacy_record_lock_migration_receipt(&records)
        .expect("readable receipt")
        .expect("saved receipt");
    assert_eq!(finished.phase, LegacyRecordLockMigrationPhase::Completed);
    assert_eq!(finished.epoch_id, receipt.epoch_id, "the same migration");
    ensure_records_directory(root.path()).expect("a finished migration allows ordinary use");
}

#[cfg(any(unix, windows))]
#[test]
fn others_that_wait_for_a_running_migration_keep_their_own_limit() {
    let root = tempfile::tempdir().expect("root");
    let pairs = legacy_pairs(root.path(), 2);
    let limit = short_limit();
    let mut waited = None;

    confirm_no_legacy_subagent_processes_with_scan_hook(root.path(), |pass| {
        if pass == 0 {
            let started = Instant::now();
            let error = ensure_records_directory_until(root.path(), Some(started + limit))
                .expect_err("the migration holds the lock");
            waited = Some((started.elapsed(), error));
        }
        Ok(())
    })
    .expect("the migration is not disturbed");

    let (elapsed, error) = waited.expect("another operation waited");
    assert!(error.contains(HELD), "{error}");
    assert!(elapsed < limit + Duration::from_secs(10), "{elapsed:?}");
    assert_eq!(remaining(&pairs), 0);
}

#[cfg(any(unix, windows))]
#[test]
fn a_held_record_lock_stops_the_migration_within_the_lock_limit() {
    let root = tempfile::tempdir().expect("root");
    let held = hold_subagent_record_lock_for_test(root.path(), "legacy-0").expect("record lock");
    let pairs = legacy_pairs(root.path(), 1);

    let started = Instant::now();
    let error = confirm_no_legacy_subagent_processes(root.path())
        .expect_err("a held record lock stops the migration");
    let elapsed = started.elapsed();

    assert!(error.contains("fresh operator confirmation"), "{error}");
    assert!(error.contains(HELD), "{error}");
    assert!(!error.contains(SLOW_WORK), "{error}");
    assert!(elapsed < Duration::from_secs(20), "{elapsed:?}");
    assert_eq!(remaining(&pairs), 1);

    drop(held);
    confirm_no_legacy_subagent_processes(root.path()).expect("the released lock is taken");
    assert_eq!(remaining(&pairs), 0);
}

#[cfg(any(unix, windows))]
#[test]
fn slow_work_after_waiting_for_another_holder_names_both() {
    let root = tempfile::tempdir().expect("root");
    let id = "sub-waited-first";
    let held = hold_subagent_record_lock_for_test(root.path(), id).expect("record lock");
    let lock = record_lock_path(root.path(), id).expect("record lock path");
    let limit = short_limit() * 2;
    let release = std::thread::spawn(move || {
        std::thread::sleep(limit / 2);
        drop(held);
    });

    let error = with_bounded_delegation_lock_in_until(
        &lock,
        &records_dir(root.path()),
        Instant::now() + limit,
        |_, deadline| {
            sleep_past(deadline);
            Ok(())
        },
    )
    .expect_err("slow work passes its deadline");
    release.join().expect("release the lock");

    assert!(error.starts_with(DEADLINE), "{error}");
    assert!(error.contains("the lock was acquired after "), "{error}");
    assert!(error.contains(WAITED_FIRST), "{error}");
    assert!(error.contains(SLOW_WORK), "{error}");
}

#[cfg(any(unix, windows))]
#[test]
fn a_migration_completed_too_late_is_not_to_be_continued() {
    let root = tempfile::tempdir().expect("root");
    let pairs = legacy_pairs(root.path(), 2);
    let work_limit = short_limit() * 2;

    let error = confirm_no_legacy_subagent_processes_with_hooks(
        root.path(),
        work_limit,
        |_| Ok(()),
        |step| {
            if step == LegacyLockMigrationStep::Completed {
                std::thread::sleep(work_limit);
            }
        },
    )
    .expect_err("the final check of the lock is too late");

    assert!(error.contains(SLOW_WORK), "{error}");
    assert!(!error.contains(RUN_AGAIN), "{error}");
    assert!(
        error.ends_with("the migration was already recorded as completed"),
        "{error}"
    );
    assert_eq!(remaining(&pairs), 0);
    ensure_records_directory(root.path()).expect("a completed migration allows ordinary use");
}
