//! A time limit that expires while a launch prepares its session, or removes
//! that preparation, must not block the next attempt.

use super::*;

const SESSION: &str = "expiry-session";

struct Project {
    root: tempfile::TempDir,
    sessions_dir: PathBuf,
}

fn limit() -> Instant {
    Instant::now() + Duration::from_secs(5)
}

impl Project {
    /// `file_sessions` selects a profile whose sessions are JSON files.
    fn new(file_sessions: bool) -> Self {
        let root = tempfile::tempdir().expect("project root");
        let mut config = crate::config::NibConfig::default();
        if file_sessions {
            config.profiles.active = vec![crate::config::ProfileConfig {
                id: "default".to_string(),
                root: PathBuf::from("."),
                state_dir: Some(PathBuf::from(".nib/profiles/default")),
                ..crate::config::ProfileConfig::default()
            }];
        }
        crate::config::save_nib_config_full(root.path(), &mut config).expect("config");
        crate::profile::ProfileRegistry::load(root.path(), &config.profiles).expect("profiles");
        let mut project = Self {
            root,
            sessions_dir: PathBuf::new(),
        };
        project.sessions_dir = project.plan().1.sessions_dir;
        project
    }

    fn plan(&self) -> (SessionDirectoryPreflight, SessionNamespacePreparationPlan) {
        let preflight =
            SessionStore::preflight_project_sessions_dir_until(self.root.path(), limit())
                .expect("session preflight");
        let plan = preflight
            .durable_preparation_plan_after_owned_worktree(SESSION, limit(), None)
            .expect("durable namespace plan");
        (preflight, plan)
    }

    fn open(&self) -> (SessionStorePreparation, SessionNamespacePreparationPlan) {
        let (preflight, plan) = self.plan();
        let preparation = preflight
            .open_until_with_owned_worktree(limit(), None, Some(&plan), &mut || Ok(()))
            .expect("prepared namespace");
        (preparation, plan)
    }

    /// Everything the next launch needs, and whether something is left over.
    fn next_launch(&self) -> Result<(), String> {
        for folder in [
            Some(self.sessions_dir.as_path()),
            self.sessions_dir.parent(),
        ] {
            for entry in folder
                .and_then(|path| fs::read_dir(path).ok())
                .into_iter()
                .flatten()
            {
                let name = entry.expect("entry").file_name();
                let name = name.to_string_lossy();
                if name.ends_with(".quarantine") || name.ends_with(".tmp") {
                    return Err(format!("{name} remains"));
                }
            }
        }
        let preflight =
            SessionStore::preflight_project_sessions_dir_until(self.root.path(), limit())?;
        let plan =
            preflight.durable_preparation_plan_after_owned_worktree("next", limit(), None)?;
        let mut preparation =
            preflight.open_until_with_owned_worktree(limit(), None, Some(&plan), &mut || Ok(()))?;
        preparation.create_unpublished_session("next")?;
        preparation.cleanup(limit())
    }
}

/// Runs `attempt` with a check that expires at one call after the other and
/// returns one line for each position after which `attempt` found a problem.
/// `attempt` also returns whether its guarded operation succeeded.
fn blocked_after_expiry(
    attempt: impl Fn(&dyn Fn() -> Result<(), String>) -> (bool, Result<(), String>),
) -> Vec<String> {
    let mut blocked = Vec::new();
    for allowed_calls in 0..500 {
        let calls = std::cell::Cell::new(0);
        let (finished, next) = attempt(&|| {
            calls.set(calls.get() + 1);
            if calls.get() > allowed_calls {
                Err("the time limit expired".to_string())
            } else {
                Ok(())
            }
        });
        if let Err(error) = next {
            blocked.push(format!("call {}: {error}", allowed_calls + 1));
        }
        if finished {
            assert!(allowed_calls > 0, "the operation never asked its guard");
            return blocked;
        }
    }
    panic!("the operation never succeeded");
}

#[test]
fn an_expired_session_preparation_can_be_cleaned_up() {
    let blocked = blocked_after_expiry(|guard| {
        let project = Project::new(false);
        let (preflight, plan) = project.plan();
        let mut check = guard;
        let opened =
            preflight.open_until_with_owned_worktree(limit(), None, Some(&plan), &mut check);
        let finished = opened.is_ok();
        if let Ok(preparation) = opened {
            drop(preparation.disarm());
        }
        let next = SessionStorePreparation::cleanup_planned_namespace(&plan, limit())
            .and_then(|()| project.next_launch());
        (finished, next)
    });
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

#[test]
fn an_expired_cleanup_of_a_planned_session_folder_can_be_repeated() {
    let blocked = blocked_after_expiry(|guard| {
        let project = Project::new(false);
        let (preparation, plan) = project.open();
        drop(preparation.disarm());
        let finished =
            SessionStorePreparation::cleanup_planned_namespace_with_guard(&plan, limit(), guard)
                .is_ok();
        let next = SessionStorePreparation::cleanup_planned_namespace(&plan, limit())
            .and_then(|()| project.next_launch());
        (finished, next)
    });
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

#[test]
fn an_expired_cleanup_of_a_prepared_session_can_be_repeated() {
    for file_sessions in [false, true] {
        let blocked = blocked_after_expiry(|guard| {
            let project = Project::new(file_sessions);
            let (mut preparation, _) = project.open();
            preparation
                .create_unpublished_session(SESSION)
                .expect("prepared session");
            let receipt = preparation.durable_receipt(SESSION).expect("receipt");
            drop(preparation.disarm());
            let finished =
                SessionStorePreparation::cleanup_durable_with_guard(&receipt, limit(), guard)
                    .is_ok();
            let next = SessionStorePreparation::cleanup_durable(&receipt, limit())
                .and_then(|()| project.next_launch());
            (finished, next)
        });
        assert!(
            blocked.is_empty(),
            "file sessions: {file_sessions}\n{}",
            blocked.join("\n")
        );
    }
}

/// The launch itself removes its preparation, and the next start repeats it.
#[test]
fn an_expired_cleanup_by_the_launch_can_be_repeated() {
    let blocked = blocked_after_expiry(|guard| {
        let project = Project::new(false);
        let (mut preparation, _) = project.open();
        preparation
            .create_unpublished_session(SESSION)
            .expect("prepared session");
        let receipt = preparation.durable_receipt(SESSION).expect("receipt");
        let finished = preparation
            .cleanup_with_guard_preserving_failure(limit(), guard)
            .is_ok();
        let next = SessionStorePreparation::cleanup_durable(&receipt, limit())
            .and_then(|()| project.next_launch());
        (finished, next)
    });
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

#[test]
fn an_expired_creation_of_a_session_file_can_be_cleaned_up() {
    let blocked = blocked_after_expiry(|guard| {
        let project = Project::new(true);
        let (mut preparation, _) = project.open();
        preparation
            .plan_unpublished_session(SESSION)
            .expect("planned session");
        let receipt = preparation.durable_receipt(SESSION).expect("receipt");
        let finished = preparation
            .create_unpublished_session_with_guard(SESSION, guard)
            .is_ok();
        drop(preparation.disarm());
        let next = SessionStorePreparation::cleanup_durable(&receipt, limit())
            .and_then(|()| project.next_launch());
        (finished, next)
    });
    assert!(blocked.is_empty(), "{}", blocked.join("\n"));
}

/// Only the beginning of the planned content is known to be unpublished.
#[test]
fn a_session_temporary_file_with_other_content_is_kept() {
    let project = Project::new(true);
    let (mut preparation, _) = project.open();
    preparation
        .plan_unpublished_session(SESSION)
        .expect("planned session");
    let receipt = preparation.durable_receipt(SESSION).expect("receipt");
    drop(preparation.disarm());
    let planned = serde_json::to_vec_pretty(&receipt.planned_session).expect("planned bytes");
    let target = project.sessions_dir.join(format!("{SESSION}.json"));
    let temporary = crate::daemons::state::StableDirectory::open(&project.sessions_dir)
        .expect("sessions folder")
        .deterministic_artifact_path(&target, ".nib-session-", ".tmp")
        .expect("temporary path");
    let mut changed = planned[..planned.len() / 2].to_vec();
    *changed.last_mut().expect("changed byte") ^= 1;
    let mut longer = planned.clone();
    longer.push(b'\n');
    for content in [changed, longer] {
        fs::write(&temporary, &content).expect("temporary file");
        SessionStorePreparation::cleanup_durable(&receipt, limit())
            .expect_err("other content is not removed");
        assert_eq!(fs::read(&temporary).expect("kept file"), content);
    }
    fs::write(&temporary, &planned[..planned.len() / 2]).expect("incomplete file");
    fs::write(&target, &planned).expect("published session");
    SessionStorePreparation::cleanup_durable(&receipt, limit())
        .expect_err("an incomplete file next to a session is ambiguous");
    assert!(temporary.exists() && target.exists());
}
