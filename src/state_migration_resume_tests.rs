//! T099: how an unfinished move behaves around running and crashed nib
//! processes, and which copy gives way where both places hold one.

use super::*;

const DAEMONS: &str = "profiles/default/daemons";
const PROFILE_MARKER: &str = "profiles/default/.legacy-state-migration-v1.json";

type Files = Vec<(PathBuf, Vec<u8>)>;

fn record_status(project: &LegacyProject) -> String {
    read_record(&project.state().join(STATE_RECORD_FILE))
        .unwrap()
        .unwrap()
        .status
}

/// Everything in both folders, except the lock files a start creates.
fn both_folders(project: &LegacyProject) -> (Files, Files) {
    let mut state = files_below(&project.state());
    state.retain(|(path, _)| {
        path != Path::new(MIGRATION_LOCK_FILE)
            && path != Path::new(PROJECT_IDENTITY_FILE)
            && !path.to_string_lossy().starts_with(".nib-lock-")
    });
    (files_below(&project.legacy()), state)
}

/// Loading the profiles fails, names `path` and changes neither folder.
fn assert_refused(project: &LegacyProject, path: &Path) -> String {
    let before = both_folders(project);
    let error = match load_profiles(&project.root) {
        Ok(_) => panic!("the unfinished move did not stop the start"),
        Err(error) => error,
    };
    assert!(error.contains(&path.display().to_string()), "{error}");
    assert!(error.contains("nib cannot finish it now"), "{error}");
    assert_eq!(both_folders(project), before);
    assert_eq!(record_status(project), "moving");
    error
}

fn assert_finishes(project: &LegacyProject) {
    load_profiles(&project.root).expect("profiles");
    assert_eq!(record_status(project), "done");
    assert!(
        !NibPaths::has_legacy_state(&project.root),
        "{:?}",
        files_below(&project.legacy())
    );
    assert!(new_daemons(project).join("cron.json").is_file());
}

fn write_heartbeat(state: &Path, updated_at: u64) -> PathBuf {
    let heartbeat = state.join("profiles/default/presence/s-9.json");
    fs::create_dir_all(heartbeat.parent().unwrap()).unwrap();
    fs::write(
        &heartbeat,
        format!("{{\"session_id\":\"s-9\",\"folder\":\"/w\",\"updated_at\":{updated_at}}}"),
    )
    .unwrap();
    heartbeat
}

/// A subagent owner lease as a nib that runs in `.nib` leaves it when it is
/// killed: nobody holds its lock. Call it before the move is recorded.
fn dead_owner_lease(project: &LegacyProject) -> (u64, String) {
    assert_eq!(NibPaths::project_state(&project.root), project.legacy());
    let lease = crate::tools::delegation::create_test_subagent_owner_lease(&project.root)
        .expect("owner lease");
    (lease.execution_generation(), lease.lease_id().to_string())
}

#[test]
fn an_unfinished_move_in_another_root_leaves_the_base_migration_unchanged() {
    for interrupted in [false, true] {
        let _home = TestNibHome::isolated();
        let base = tempfile::tempdir().unwrap();
        let memory = "{\"user\":{\"base\":\"memory\"}}";
        fs::create_dir_all(base.path().join(".nib")).unwrap();
        fs::write(base.path().join(".nib/memory.json"), memory).unwrap();
        let other = LegacyProject::new();
        if interrupted {
            record_unfinished_move(&other);
        }
        let profile = |id: &str, root: PathBuf| crate::config::ProfileConfig {
            id: id.to_string(),
            root,
            ..Default::default()
        };
        let config = crate::config::ProfilesConfig {
            default: "default".to_string(),
            active: vec![
                profile("default", PathBuf::from(".")),
                profile("other", other.root.clone()),
            ],
        };

        let registry =
            crate::profile::ProfileRegistry::load(base.path(), &config).expect("profiles");

        assert_eq!(
            fs::read_to_string(registry.default_profile().memory_path())
                .ok()
                .as_deref(),
            Some(memory),
            "interrupted: {interrupted}"
        );
        assert_eq!(record_status(&other), "done");
        assert!(!NibPaths::has_legacy_state(&other.root));
    }
}

#[test]
fn a_running_subagent_owner_stops_an_unfinished_move_until_it_exits() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    record_unfinished_move(&project);
    let lease = project
        .legacy()
        .join("subagent-owner-leases")
        .join(format!("{}.lease", uuid::Uuid::new_v4()));
    fs::write(&lease, "").expect("lease");
    let owner = fs::File::open(&lease).expect("owner");
    owner.lock().expect("owner lock");

    assert_refused(&project, &lease);
    assert!(!project.state().join("profiles").exists());

    drop(owner);
    assert_finishes(&project);
}

#[test]
fn a_dead_owner_lease_moves_with_its_anchor_and_can_still_be_reconciled() {
    // The stops cover the anchor, the entries after it and the lease folder.
    for stop in [None, Some(1), Some(2), Some(7), Some(8)] {
        let _home = TestNibHome::isolated();
        let project = LegacyProject::new();
        let (generation, lease) = dead_owner_lease(&project);
        record_unfinished_move(&project);
        if stop.is_some() {
            STOP_AFTER_RENAMES.set(stop);
            load_profiles(&project.root).expect_err("interrupted");
        }

        assert_finishes(&project);

        let probe =
            crate::tools::delegation::SubagentOwnerLease::probe(&project.root, generation, &lease)
                .expect("lease and anchor still belong together");
        assert!(matches!(
            probe,
            crate::tools::delegation::OwnerLeaseProbe::Acquired(_)
        ));
        assert!(!project
            .legacy()
            .join(format!(".subagent-owner-{lease}.anchor"))
            .exists());
    }
}

/// Writes a scope record of the owner `identity` to `.nib` and returns its
/// path. Call it before the move is recorded.
#[cfg(target_os = "linux")]
fn scope_of(
    project: &LegacyProject,
    identity: crate::sandbox::process::ProcessIdentity,
) -> PathBuf {
    assert_eq!(NibPaths::project_state(&project.root), project.legacy());
    crate::sandbox::process::ProcessScopeStore::open(&project.root)
        .expect("scopes")
        .prepare(
            "scope-1",
            "foreground",
            1,
            identity,
            crate::sandbox::process::ProcessScopeBackend::LinuxPidNamespace,
        )
        .expect("scope");
    project.legacy().join("process-scopes/scope-1.json")
}

#[cfg(target_os = "linux")]
fn dead_identity() -> crate::sandbox::process::ProcessIdentity {
    let mut identity = crate::sandbox::process::ProcessIdentity::current().expect("identity");
    // This process number at another start: the owner is gone.
    identity.start_marker = format!("{}0", identity.start_marker);
    identity
}

#[cfg(target_os = "linux")]
#[test]
fn a_process_record_stops_an_unfinished_move_only_while_its_process_lives() {
    let _home = TestNibHome::isolated();
    let live = LegacyProject::new();
    let current = crate::sandbox::process::ProcessIdentity::current().expect("identity");
    let scope = scope_of(&live, current);
    record_unfinished_move(&live);
    let error = assert_refused(&live, &scope);
    assert!(
        error.contains(&format!("nib process {}", std::process::id())),
        "{error}"
    );

    let dead = LegacyProject::new();
    scope_of(&dead, dead_identity());
    record_unfinished_move(&dead);
    assert_finishes(&dead);
    assert!(dead.state().join("process-scopes/scope-1.json").is_file());
}

#[test]
fn an_unreadable_process_record_names_a_manual_step_that_works() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    project.write("process-scopes/scope-1.json", "{broken");
    record_unfinished_move(&project);
    let scope = project.legacy().join("process-scopes/scope-1.json");

    let error = assert_refused(&project, &scope);
    assert!(
        error.contains("move that file to a folder outside .nib"),
        "{error}"
    );

    let outside = tempfile::tempdir().unwrap();
    fs::rename(&scope, outside.path().join("scope-1.json")).expect("manual step");
    assert_finishes(&project);
}

/// Removes the first file of `directory`, as a nib that just ended would.
fn remove_first_file(directory: &Path) {
    let files = fs::read_dir(directory).into_iter().flatten();
    let first = files.filter_map(|entry| Some(entry.ok()?.path())).min();
    if let Some(first) = first {
        fs::remove_file(first).expect("remove a listed file");
    }
}

#[test]
fn a_file_that_disappears_during_the_check_is_not_named_as_a_file_to_move() {
    let leases = ["a", "b", "c"].map(|name| format!("subagent-owner-leases/{name}.lease"));
    let scopes = ["a", "b", "c"].map(|name| format!("process-scopes/{name}.cleanup.lease"));
    for files in [leases, scopes] {
        let _home = TestNibHome::isolated();
        let project = LegacyProject::new();
        for file in &files {
            project.write(file, "");
        }
        record_unfinished_move(&project);
        let folder = project.legacy().join(&files[0]);
        let folder = folder.parent().expect("folder");

        // A file disappears in the check and in its repeat.
        liveness::AFTER_LISTING.set(Some(remove_first_file));
        let error = load_profiles(&project.root).err();
        liveness::AFTER_LISTING.set(None);
        let error = error.expect("the unfinished move did not stop the start");
        let expected = format!(
            "files in {} changed while nib checked them, so another nib is probably running",
            folder.display()
        );
        assert!(error.contains(&expected), "{error}");
        assert!(!error.contains("move that file"), "{error}");
        assert_eq!(record_status(&project), "moving");

        // It disappears in the first check only.
        liveness::AFTER_LISTING.set(Some(|directory: &Path| {
            if fs::read_dir(directory).is_ok_and(|mut files| files.next().is_some()) {
                liveness::AFTER_LISTING.set(None);
                remove_first_file(directory);
            }
        }));
        assert_finishes(&project);
        assert!(
            liveness::AFTER_LISTING.take().is_none(),
            "no file was removed"
        );
    }
}

/// What a killed nib can leave behind, all at once, must not lock its project.
#[test]
fn leftovers_of_crashed_processes_do_not_stop_an_unfinished_move() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    dead_owner_lease(&project);
    #[cfg(target_os = "linux")]
    scope_of(&project, dead_identity());
    let hex = uuid::Uuid::new_v4().simple().to_string();
    for leftover in [
        // A lease deletion and scope writes that stopped halfway.
        format!("subagent-owner-leases/.nib-subagent-owner-visible-delete-{hex}.quarantine"),
        format!("subagent-owner-leases/.nib-subagent-owner-create-visible-delete-{hex}.quarantine"),
        format!("process-scopes/.nib-process-scope-delete-{hex}.quarantine"),
        format!("process-scopes/.nib-process-cleanup-lease-delete-{hex}.quarantine"),
        "process-scopes/.nib-daemon-leftover.tmp".to_string(),
        "process-scopes/.nib-process-cleanup-lease-write-leftover.tmp".to_string(),
        "process-scopes/.scope-9.lock".to_string(),
        "process-scopes/scope-9.cleanup.lease".to_string(),
    ] {
        project.write(&leftover, "");
    }
    write_heartbeat(&project.legacy(), unix_now() - 121);
    record_unfinished_move(&project);

    assert_finishes(&project);
}

#[test]
fn a_session_running_on_the_new_state_stops_an_unfinished_move() {
    let _home = TestNibHome::isolated();
    let project = project_with_unused_new_folders();
    let heartbeat = write_heartbeat(&project.state(), unix_now());

    let error = assert_refused(&project, heartbeat.parent().unwrap());
    assert!(error.contains("session is running"), "{error}");

    write_heartbeat(&project.state(), 1);
    // The heartbeat itself is new state, so the old folder stays beside it.
    load_profiles(&project.root).expect("profiles");
    assert_eq!(record_status(&project), "done");
    assert!(new_daemons(&project).join("cron.json").is_file());
}

#[test]
fn an_unfinished_move_that_cannot_rename_says_so() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    record_unfinished_move(&project);
    FAIL_PROBE.set(true);

    let error = assert_refused(&project, &project.legacy());

    assert!(error.contains("a file cannot be renamed"), "{error}");
    assert!(error.contains("probe failed (test)"), "{error}");
    assert_finishes(&project);
}

/// The files with content that nib itself wrote below `daemons`, sorted.
fn written_daemon_files(daemons: &Path) -> Vec<String> {
    files_below(daemons)
        .into_iter()
        .filter(|(_, bytes)| !bytes.is_empty())
        .map(|(path, _)| slashed(&path))
        .collect()
}

/// A project whose state already lives in the user home and in which the
/// agent ran one ordinary turn.
async fn project_after_one_turn() -> LegacyProject {
    let directory = tempfile::tempdir().expect("project");
    let root = directory.path().canonicalize().expect("canonical project");
    let project = LegacyProject {
        _directory: directory,
        root,
    };
    let git = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&project.root)
        .status()
        .expect("git");
    assert!(git.success());
    let mut config = crate::config::NibConfig::default();
    config
        .llm
        .add_or_update_provider("mock".to_string(), "mock-model".to_string(), None);
    assert!(config.daemons.cron_enabled && config.daemons.curator_enabled);
    crate::config::save_nib_config_full(&project.root, &mut config).expect("config");
    crate::agent::run_agent_loop(
        project.root.clone(),
        "ordinary-turn",
        "list project files",
        crate::agent::AgentLoopConfig {
            max_steps: 4,
            provider: Some("mock".to_string()),
            model: Some("mock-model".to_string()),
            auto_approve: true,
            ..Default::default()
        },
    )
    .await
    .expect("agent turn");
    project
}

/// The rule for `daemons` accepts exactly what a turn writes there. If this
/// list grows, the rule needs a new decision, not a wider list.
#[tokio::test]
#[serial_test::serial]
async fn an_ordinary_turn_writes_only_its_schedule_and_audit_to_daemons() {
    let _home = TestNibHome::isolated();
    let project = project_after_one_turn().await;

    assert_eq!(
        written_daemon_files(&new_daemons(&project)),
        ["audit.jsonl", "cron.json"]
    );
}

#[tokio::test]
#[serial_test::serial]
async fn new_daemons_with_only_the_records_of_a_turn_give_way() {
    let _home = TestNibHome::isolated();
    let project = project_after_one_turn().await;
    let written = files_below(&new_daemons(&project));
    project.write(
        &format!("{DAEMONS}/tasks/task-1.json"),
        "{\"id\":\"task-1\"}",
    );
    project.write(&format!("{DAEMONS}/cron.json"), "{\"jobs\":[]}");
    let old = files_below(&project.legacy().join(DAEMONS));

    load_profiles(&project.root).expect("profiles");

    assert_eq!(files_below(&new_daemons(&project)), old);
    let replaced = replaced_folders(&project.state());
    assert_eq!(replaced.len(), 1, "{replaced:?}");
    assert_eq!(files_below(&replaced[0].join(DAEMONS)), written);
    let report = relink::layout_report(&project.root).expect("layout");
    assert_eq!(report.unmoved, []);
    assert_eq!(report.replaced, Vec::<PathBuf>::new());
}

/// Runs the maintenance of a turn that is due, so it also runs the curator.
fn run_due_maintenance(project: &LegacyProject) {
    let registry = load_profiles(&project.root).expect("profiles");
    let now = chrono::Utc::now();
    for now in [now, now + chrono::Duration::days(2)] {
        crate::daemons::cron::Cron::run_profile_maintenance_due(
            registry.default_profile(),
            86_400,
            30,
            crate::daemons::curator::CuratorPolicy::default(),
            now,
        )
        .expect("maintenance");
    }
}

/// A finished move after which nib ran its maintenance, and old daemons that
/// were left behind.
fn project_with_maintained_daemons() -> LegacyProject {
    let project = LegacyProject::new();
    load_profiles(&project.root).expect("profiles");
    let moved = new_daemons(&project);
    fs::remove_dir_all(&moved).expect("fixture daemons");
    run_due_maintenance(&project);
    assert_eq!(
        written_daemon_files(&moved),
        ["audit.jsonl", "cron.json"],
        "the curator ran"
    );
    project.write(
        &format!("{DAEMONS}/tasks/task-1.json"),
        "{\"id\":\"task-1\"}",
    );
    project
}

#[test]
fn new_daemons_after_a_curator_run_give_way() {
    let _home = TestNibHome::isolated();
    let project = project_with_maintained_daemons();
    let written = files_below(&new_daemons(&project));

    load_profiles(&project.root).expect("profiles");

    assert!(new_daemons(&project).join("tasks/task-1.json").is_file());
    let replaced = replaced_folders(&project.state());
    assert_eq!(replaced.len(), 1, "{replaced:?}");
    assert_eq!(files_below(&replaced[0].join(DAEMONS)), written);
}

#[test]
fn new_daemons_with_anything_else_stay() {
    type Change = fn(&Path);
    fn append(path: &Path, text: &str) {
        let mut content = fs::read_to_string(path).unwrap();
        content.push_str(text);
        fs::write(path, content).unwrap();
    }
    fn edit_schedule(daemons: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
        let path = daemons.join("cron.json");
        let mut schedule = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        edit(&mut schedule);
        fs::write(path, serde_json::to_vec(&schedule).unwrap()).unwrap();
    }
    let changes: [(&str, Change); 7] = [
        ("a task", |daemons| {
            fs::create_dir_all(daemons.join("tasks")).unwrap();
            fs::write(daemons.join("tasks/new.json"), "{}").unwrap();
        }),
        ("pins", |daemons| {
            fs::write(daemons.join("pins.json"), "{\"pins\":[]}").unwrap();
        }),
        ("a task audit line", |daemons| {
            append(
                &daemons.join("audit.jsonl"),
                "{\"timestamp\":\"2026-12-27T00:00:00Z\",\"daemon\":\"task\",\"action\":\"run\",\"outcome\":\"ok\",\"authorized\":true}\n",
            );
        }),
        ("an unknown audit field", |daemons| {
            append(
                &daemons.join("audit.jsonl"),
                "{\"timestamp\":\"2026-12-27T00:00:00Z\",\"daemon\":\"cron\",\"action\":\"run\",\"outcome\":\"ok\",\"authorized\":true,\"new\":1}\n",
            );
        }),
        ("a second job", |daemons| {
            edit_schedule(daemons, |schedule| {
                let mut job = schedule["jobs"]["curator"].clone();
                job["id"] = "mine".into();
                schedule["jobs"]["mine"] = job;
            });
        }),
        ("an unknown schedule field", |daemons| {
            edit_schedule(daemons, |schedule| schedule["new"] = 1.into());
        }),
        ("an unreadable schedule", |daemons| {
            fs::write(daemons.join("cron.json"), "{").unwrap();
        }),
    ];
    for (what, change) in changes {
        let _home = TestNibHome::isolated();
        let project = project_with_maintained_daemons();
        change(&new_daemons(&project));
        let new = files_below(&new_daemons(&project));
        let old = files_below(&project.legacy().join(DAEMONS));

        load_profiles(&project.root).expect("profiles");

        assert_eq!(files_below(&new_daemons(&project)), new, "{what}");
        assert_eq!(files_below(&project.legacy().join(DAEMONS)), old, "{what}");
        assert!(replaced_folders(&project.state()).is_empty(), "{what}");
    }
}

#[test]
fn old_daemons_with_only_maintenance_records_do_not_replace_new_ones() {
    let _home = TestNibHome::isolated();
    let project = project_with_maintained_daemons();
    fs::remove_dir_all(project.legacy().join(DAEMONS)).unwrap();
    for (path, bytes) in files_below(&new_daemons(&project)) {
        let copy = project.legacy().join(DAEMONS).join(path);
        fs::create_dir_all(copy.parent().unwrap()).unwrap();
        fs::write(copy, bytes).unwrap();
    }
    fs::write(new_daemons(&project).join("pins.json"), "{\"pins\":[]}").unwrap();
    let new = files_below(&new_daemons(&project));

    load_profiles(&project.root).expect("profiles");

    assert_eq!(files_below(&new_daemons(&project)), new);
    assert!(!NibPaths::has_legacy_state(&project.root));
}

/// The choice `nib doctor` describes for a conflict brings the old copy back.
#[test]
fn a_conflict_is_reported_with_steps_that_work() {
    let _home = TestNibHome::isolated();
    let project = project_with_maintained_daemons();
    fs::write(new_daemons(&project).join("pins.json"), "{\"pins\":[]}").unwrap();
    let old = files_below(&project.legacy().join(DAEMONS));
    load_profiles(&project.root).expect("profiles");

    let report = relink::layout_report(&project.root).expect("layout");

    assert_eq!(
        report.unmoved,
        [relink::UnmovedEntry {
            old: project.legacy().join(DAEMONS),
            new: new_daemons(&project),
            both_hold_content: true,
        }]
    );
    let outside = tempfile::tempdir().unwrap();
    fs::rename(new_daemons(&project), outside.path().join("daemons")).expect("the step");
    load_profiles(&project.root).expect("profiles");
    assert_eq!(files_below(&new_daemons(&project)), old);
    assert_eq!(
        relink::layout_report(&project.root)
            .expect("layout")
            .unmoved,
        []
    );
}

#[test]
fn an_unchanged_copy_of_the_older_memory_gives_way() {
    let own = "{\"user\":{\"style\":\"terse\"}}";
    let older = "{\"user\":{\"legacy\":\"memory\"}}";
    let changed = "{\"user\":{\"legacy\":\"memorY\"}}";
    // The older memory is beside the new copy, or still in the project.
    for older_moved in [true, false] {
        for new in [older, changed] {
            let _home = TestNibHome::isolated();
            let project = LegacyProject::new();
            record_unfinished_move(&project);
            if older_moved {
                fs::rename(
                    project.legacy().join("memory.json"),
                    project.state().join("memory.json"),
                )
                .unwrap();
            }
            let memory = project.state().join("profiles/default/memory.json");
            fs::create_dir_all(memory.parent().unwrap()).unwrap();
            fs::write(&memory, new).unwrap();

            load_profiles(&project.root).expect("profiles");

            let context = format!("older moved: {older_moved}, new: {new}");
            let left = project.legacy().join("profiles/default/memory.json");
            assert_eq!(
                fs::read_to_string(project.state().join("memory.json")).unwrap(),
                older,
                "{context}"
            );
            if new == older {
                assert_eq!(fs::read_to_string(&memory).unwrap(), own, "{context}");
                assert!(!left.exists(), "{context}");
                let replaced = replaced_folders(&project.state());
                assert_eq!(
                    fs::read_to_string(replaced[0].join("profiles/default/memory.json")).unwrap(),
                    older,
                    "{context}"
                );
                let report = relink::layout_report(&project.root).expect("layout");
                assert_eq!(report.replaced, Vec::<PathBuf>::new(), "{context}");
            } else {
                assert_eq!(fs::read_to_string(&memory).unwrap(), changed, "{context}");
                assert_eq!(fs::read_to_string(&left).unwrap(), own, "{context}");
                assert!(replaced_folders(&project.state()).is_empty(), "{context}");
            }
        }
    }
}

#[test]
fn a_second_profile_marker_ends_as_a_state_moved_marker() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    record_unfinished_move(&project);
    let marker = project.state().join(PROFILE_MARKER);
    fs::create_dir_all(marker.parent().unwrap()).unwrap();
    let new =
        "{\"version\":1,\"profile_id\":\"default\",\"session_count\":0,\"memory_copied\":false}";
    fs::write(&marker, new).unwrap();
    let old = fs::read(project.legacy().join(PROFILE_MARKER)).unwrap();

    load_profiles(&project.root).expect("profiles");

    assert_eq!(fs::read_to_string(&marker).unwrap(), new);
    assert!(is_moved_marker(&project.legacy().join(PROFILE_MARKER)));
    assert!(legacy_copies(&project.legacy())
        .iter()
        .any(
            |copy| fs::read(copy.join("state").join(PROFILE_MARKER)).is_ok_and(|kept| kept == old)
        ));
}

#[test]
fn older_versions_are_kept_out_before_the_other_entries_move() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    // One rename, then a stop at the next one.
    STOP_BEFORE_NEXT_RENAME.set(true);
    STOP_AFTER_RENAMES.set(Some(1));

    let stopped = load_profiles(&project.root);
    STOP_BEFORE_NEXT_RENAME.set(false);

    assert!(stopped.is_err());
    assert!(project.state().join(PROFILE_MARKER).is_file());
    assert!(is_moved_marker(&project.legacy().join(PROFILE_MARKER)));
    assert!(project.legacy().join("memory.json").is_file());
}

/// A write that reaches the folder after it was set aside, followed by a
/// crash, stays there; the report names it.
#[test]
fn data_written_to_a_replaced_folder_before_a_crash_is_reported() {
    let _home = TestNibHome::isolated();
    let project = project_with_unused_new_folders();
    AFTER_SET_ASIDE.set(Some(|aside: &Path| {
        fs::write(aside.join("cron.json"), "{\"jobs\":[\"late\"]}").expect("late write");
        panic!("crash (test)");
    }));
    let root = project.root.clone();
    assert!(std::panic::catch_unwind(|| load_profiles(&root)).is_err());

    load_profiles(&project.root).expect("profiles");

    let late: Vec<PathBuf> = replaced_folders(&project.state())
        .into_iter()
        .filter(|folder| folder.join(DAEMONS).join("cron.json").is_file())
        .collect();
    assert_eq!(late.len(), 1);
    assert_eq!(
        relink::layout_report(&project.root)
            .expect("layout")
            .replaced,
        late
    );
}

const OLDER_MEMORY: &str = "{\"user\":{\"older\":\"memory\"}}";
const OWN_MEMORY: &str = "{\"user\":{\"own\":\"memory\"}}";

/// A folder from before profiles that holds only project memory.
fn folder_with_older_memory() -> LegacyProject {
    let directory = tempfile::tempdir().expect("project");
    let root = directory.path().canonicalize().expect("canonical project");
    let project = LegacyProject {
        _directory: directory,
        root,
    };
    project.write("memory.json", OLDER_MEMORY);
    project
}

/// Profiles named by id and root; the first one is the default.
fn profiles(roots: &[(&str, &Path)]) -> crate::config::ProfilesConfig {
    crate::config::ProfilesConfig {
        default: roots[0].0.to_string(),
        active: roots
            .iter()
            .map(|(id, root)| crate::config::ProfileConfig {
                id: (*id).to_string(),
                root: root.to_path_buf(),
                ..Default::default()
            })
            .collect(),
    }
}

/// Loads `project` as the second profile root of another project.
fn load_as_second_root(project: &LegacyProject) -> Result<(), String> {
    let base = tempfile::tempdir().expect("base");
    let config = profiles(&[("default", Path::new(".")), ("other", &project.root)]);
    crate::profile::ProfileRegistry::load(base.path(), &config)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

fn default_memory(project: &LegacyProject) -> PathBuf {
    project.state().join("profiles/default/memory.json")
}

fn read_text(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

/// What the default profile's migration marker says about older memory.
fn memory_copied(project: &LegacyProject) -> bool {
    let marker = fs::read(project.state().join(PROFILE_MARKER)).expect("marker");
    let marker: serde_json::Value = serde_json::from_slice(&marker).expect("marker JSON");
    marker["memory_copied"].as_bool().expect("memory_copied")
}

/// The older memory `nib doctor` reports for a folder that is opened
/// directly, and where the default profile keeps its memory.
fn unused_memory(project: &LegacyProject) -> Option<(PathBuf, PathBuf)> {
    load_profiles(&project.root)
        .expect("profiles")
        .unused_project_memory(&project.root)
}

/// A folder whose older memory moved with the state while an earlier version
/// opened it without using that memory.
fn folder_with_unused_older_memory() -> LegacyProject {
    let project = folder_with_older_memory();
    load_as_second_root(&project).expect("second root");
    project.write_state(
        PROFILE_MARKER,
        "{\"version\":1,\"profile_id\":\"default\",\"session_count\":0,\"memory_copied\":false}",
    );
    project
}

impl LegacyProject {
    fn write_state(&self, relative: &str, content: &str) {
        let path = self.state().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
}

#[test]
fn older_memory_moved_as_a_second_root_reaches_the_default_profile() {
    for interrupted in [true, false] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        if interrupted {
            STOP_AFTER_RENAMES.set(Some(0));
        }
        assert_eq!(load_as_second_root(&project).is_err(), interrupted);

        load_profiles(&project.root).expect("opened directly");

        let context = format!("interrupted: {interrupted}");
        let memory = read_text(&default_memory(&project));
        assert_eq!(memory.as_deref(), Some(OLDER_MEMORY), "{context}");
        assert!(memory_copied(&project), "{context}");
        // It is a copy: the older file stays.
        assert_eq!(
            read_text(&project.state().join("memory.json")).as_deref(),
            Some(OLDER_MEMORY),
            "{context}"
        );
        assert_eq!(unused_memory(&project), None, "{context}");
    }
}

#[test]
fn a_later_default_profile_does_not_start_with_older_memory() {
    let _home = TestNibHome::isolated();
    let project = folder_with_older_memory();
    load_profiles(&project.root).expect("first default");
    assert!(memory_copied(&project));

    let config = profiles(&[("second", Path::new("."))]);
    let registry =
        crate::profile::ProfileRegistry::load(&project.root, &config).expect("second default");

    assert!(!registry.default_profile().memory_path().exists());
    assert_eq!(registry.unused_project_memory(&project.root), None);
}

#[test]
fn memory_a_profile_already_has_is_kept_beside_the_older_memory() {
    let _home = TestNibHome::isolated();
    let project = folder_with_older_memory();
    load_as_second_root(&project).expect("second root");
    project.write_state("profiles/default/memory.json", OWN_MEMORY);

    for _ in 0..2 {
        load_profiles(&project.root).expect("profiles");

        assert_eq!(
            read_text(&default_memory(&project)).as_deref(),
            Some(OWN_MEMORY)
        );
        assert_eq!(
            read_text(&project.state().join("memory.json")).as_deref(),
            Some(OLDER_MEMORY)
        );
        assert!(!memory_copied(&project));
    }
}

#[test]
fn a_crash_between_the_memory_copy_and_its_marker_resumes() {
    let _home = TestNibHome::isolated();
    let project = folder_with_older_memory();
    load_as_second_root(&project).expect("second root");
    project.write_state("profiles/default/memory.json", OLDER_MEMORY);

    load_profiles(&project.root).expect("profiles");

    assert_eq!(
        read_text(&default_memory(&project)).as_deref(),
        Some(OLDER_MEMORY)
    );
    assert!(memory_copied(&project));
}

/// Does exactly what `nib doctor` prints, with and without current memory.
#[test]
fn older_memory_no_profile_took_is_reported_with_steps_that_work() {
    for own in [None, Some(OWN_MEMORY)] {
        let _home = TestNibHome::isolated();
        let project = folder_with_unused_older_memory();
        if let Some(own) = own {
            project.write_state("profiles/default/memory.json", own);
        }

        let (older, new) = unused_memory(&project).expect("reported");

        assert_eq!(older, project.state().join("memory.json"));
        assert_eq!(new, default_memory(&project));
        assert_eq!(read_text(&new).as_deref(), own);
        let outside = tempfile::tempdir().unwrap();
        if own.is_some() {
            fs::rename(&new, outside.path().join("memory.json")).expect("move the current one");
        }
        fs::rename(&older, &new).expect("move the older one");

        assert_eq!(unused_memory(&project), None);
        let registry = load_profiles(&project.root).expect("profiles");
        let store = registry.default_profile().memory_store();
        assert_eq!(
            store.load_result().expect("memory").user.get("older"),
            Some(&"memory".to_string())
        );
        // A later change of the memory does not bring the report back.
        fs::write(&new, OWN_MEMORY).unwrap();
        assert_eq!(unused_memory(&project), None);
    }
}

#[test]
fn older_memory_that_is_not_needed_can_be_moved_away() {
    let _home = TestNibHome::isolated();
    let project = folder_with_unused_older_memory();
    project.write_state("profiles/default/memory.json", OWN_MEMORY);
    let (older, new) = unused_memory(&project).expect("reported");

    let outside = tempfile::tempdir().unwrap();
    fs::rename(older, outside.path().join("memory.json")).expect("the step");

    assert_eq!(unused_memory(&project), None);
    assert_eq!(read_text(&new).as_deref(), Some(OWN_MEMORY));
}

#[test]
fn older_memory_that_was_copied_or_is_empty_is_not_reported() {
    let _home = TestNibHome::isolated();
    let copied = folder_with_older_memory();
    load_profiles(&copied.root).expect("profiles");
    fs::write(default_memory(&copied), OWN_MEMORY).unwrap();
    assert_eq!(unused_memory(&copied), None);

    let empty = folder_with_unused_older_memory();
    empty.write_state("memory.json", "{}");
    assert_eq!(unused_memory(&empty), None);
}

/// The folder was the default profile root of another project, whose own
/// migration left the marker there. The marker does not name its source, so
/// the folder's older memory is never copied, and it is reported only when
/// the other project had no memory to copy.
#[test]
fn older_memory_of_another_projects_default_root_is_never_mixed_in() {
    for other_memory in [None, Some(OWN_MEMORY)] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        let base = tempfile::tempdir().unwrap();
        if let Some(memory) = other_memory {
            fs::create_dir_all(base.path().join(".nib")).unwrap();
            fs::write(base.path().join(".nib/memory.json"), memory).unwrap();
        }
        let config = profiles(&[("default", &project.root)]);
        crate::profile::ProfileRegistry::load(base.path(), &config).expect("other project");

        let reported = unused_memory(&project);

        assert_eq!(
            read_text(&default_memory(&project)).as_deref(),
            other_memory
        );
        assert_eq!(
            read_text(&project.state().join("memory.json")).as_deref(),
            Some(OLDER_MEMORY)
        );
        let expected = other_memory.is_none().then(|| {
            (
                project.state().join("memory.json"),
                default_memory(&project),
            )
        });
        assert_eq!(reported, expected);
    }
}

fn stray_file(folder: &Path) -> PathBuf {
    let stray = folder.join("profiles/.DS_Store");
    fs::create_dir_all(stray.parent().unwrap()).unwrap();
    fs::write(&stray, "stray").unwrap();
    stray
}

#[test]
fn stray_files_beside_profiles_do_not_stop_a_start() {
    for in_state in [true, false] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        load_as_second_root(&project).expect("second root");
        let stray = stray_file(&if in_state {
            project.state()
        } else {
            project.legacy()
        });

        load_profiles(&project.root).expect("profiles");

        assert_eq!(
            read_text(&default_memory(&project)).as_deref(),
            Some(OLDER_MEMORY)
        );
        assert_eq!(read_text(&stray).as_deref(), Some("stray"));
    }
}

#[test]
fn stray_files_do_not_give_older_memory_to_a_later_default() {
    let _home = TestNibHome::isolated();
    let project = folder_with_older_memory();
    load_profiles(&project.root).expect("first default");
    stray_file(&project.state());
    stray_file(&project.legacy());

    let config = profiles(&[("second", Path::new("."))]);
    let registry =
        crate::profile::ProfileRegistry::load(&project.root, &config).expect("second default");

    assert!(!registry.default_profile().memory_path().exists());
}

/// Nothing is copied while an earlier marker may be out of sight. The start
/// still writes its own marker, so the memory is not copied later either: once
/// the folder can be inspected, the report names it, unless it was taken.
#[cfg(unix)]
#[test]
fn a_profile_folder_that_cannot_be_inspected_does_not_stop_a_start() {
    for taken in [false, true] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        load_as_second_root(&project).expect("second root");
        let hidden = project.state().join("profiles/old");
        fs::create_dir_all(hidden.parent().unwrap()).unwrap();
        // A link to itself can be listed but not entered, even by root.
        std::os::unix::fs::symlink(&hidden, &hidden).unwrap();

        for _ in 0..2 {
            load_profiles(&project.root).expect("profiles");
            assert!(!default_memory(&project).exists());
            assert!(!memory_copied(&project));
            assert_eq!(unused_memory(&project), None);
        }

        fs::remove_file(&hidden).unwrap();
        if taken {
            project.write_state(
                "profiles/old/.legacy-state-migration-v1.json",
                "{\"version\":1,\"profile_id\":\"old\",\"session_count\":0,\"memory_copied\":true}",
            );
            assert_eq!(unused_memory(&project), None);
            continue;
        }
        let (older, new) = unused_memory(&project).expect("reported again");
        assert!(!new.exists());
        fs::rename(older, &new).expect("the step");
        assert_eq!(unused_memory(&project), None);
        assert_eq!(read_text(&new).as_deref(), Some(OLDER_MEMORY));
    }
}

#[test]
fn broken_older_memory_does_not_matter_to_a_profile_with_memory() {
    for broken in ["", "{broken"] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        load_as_second_root(&project).expect("second root");
        project.write_state("memory.json", broken);
        project.write_state("profiles/default/memory.json", OWN_MEMORY);

        load_profiles(&project.root).expect("profiles");

        assert_eq!(
            read_text(&default_memory(&project)).as_deref(),
            Some(OWN_MEMORY)
        );
        assert_eq!(
            read_text(&project.state().join("memory.json")).as_deref(),
            Some(broken)
        );
    }
}

#[test]
fn broken_older_memory_names_a_step_that_works() {
    for broken in ["", "{broken"] {
        let _home = TestNibHome::isolated();
        let project = folder_with_older_memory();
        load_as_second_root(&project).expect("second root");
        project.write_state("memory.json", broken);
        let older = project.state().join("memory.json");

        let error = load_profiles(&project.root).expect_err("broken memory");

        assert!(error.contains(&older.display().to_string()), "{error}");
        assert!(
            error.contains(&format!(
                "Move that file to a folder outside {}, then start nib again",
                project.state().display()
            )),
            "{error}"
        );
        let outside = tempfile::tempdir().unwrap();
        fs::rename(&older, outside.path().join("memory.json")).expect("the step");
        load_profiles(&project.root).expect("profiles");
    }
}

/// An unfinished move whose "state moved" marker cannot be written, because a
/// plain file is in the place of the old profile folder.
fn project_with_a_file_as_profile_folder() -> (LegacyProject, PathBuf) {
    let project = folder_with_older_memory();
    fs::remove_file(project.legacy().join("memory.json")).unwrap();
    record_unfinished_move(&project);
    project.write("profiles/default", "a file");
    let folder = project.legacy().join("profiles/default");
    (project, folder)
}

#[test]
fn a_finished_move_with_only_conflicts_starts_without_its_marker() {
    let _home = TestNibHome::isolated();
    let (project, folder) = project_with_a_file_as_profile_folder();
    project.write("plans/plan-1.md", "old");
    project.write_state("plans/plan-1.md", "new");
    let unchanged = || {
        assert_eq!(
            read_text(&project.legacy().join("plans/plan-1.md")).as_deref(),
            Some("old")
        );
        assert_eq!(
            read_text(&project.state().join("plans/plan-1.md")).as_deref(),
            Some("new")
        );
    };

    for _ in 0..2 {
        load_profiles(&project.root).expect("profiles");
        unchanged();
        // Not recorded as finished, so each start tries again.
        assert_eq!(record_status(&project), "moving");
    }

    fs::remove_file(&folder).unwrap();
    load_profiles(&project.root).expect("profiles");
    unchanged();
    assert_eq!(record_status(&project), "done");
    assert!(is_moved_marker(&project.legacy().join(PROFILE_MARKER)));
}

#[test]
fn a_file_in_place_of_the_old_profile_folder_names_a_step_that_works() {
    let _home = TestNibHome::isolated();
    let (project, folder) = project_with_a_file_as_profile_folder();
    project.write("plans/plan-1.md", "old");

    let error = load_profiles(&project.root).expect_err("no marker");

    assert!(
        error.contains(&format!(
            "make sure {} is a folder you can write to, not a file or a link, then start nib again",
            folder.display()
        )),
        "{error}"
    );
    assert!(project.legacy().join("plans/plan-1.md").is_file());
    fs::remove_file(&folder).unwrap();
    fs::create_dir(&folder).unwrap();
    load_profiles(&project.root).expect("profiles");
    assert_eq!(record_status(&project), "done");
    assert!(project.state().join("plans/plan-1.md").is_file());
}

#[test]
fn a_file_in_place_of_the_process_records_names_a_step_that_works() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    record_unfinished_move(&project);
    let records = project.legacy().join("process-scopes");
    fs::remove_dir(&records).unwrap();
    fs::write(&records, "").unwrap();

    let error = assert_refused(&project, &records);

    assert!(
        error.contains("make it a folder you can read, then start nib again"),
        "{error}"
    );
    fs::remove_file(&records).unwrap();
    fs::create_dir(&records).unwrap();
    assert_finishes(&project);
}

/// Permissions that stop an unfinished move, and the step each message names.
#[cfg(unix)]
#[test]
fn missing_permissions_name_a_step_that_works() {
    use std::os::unix::fs::PermissionsExt;
    let set = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("permissions");
    };
    for (folder, mode, step) in [
        (
            "profiles/default",
            0o500,
            "check that you own both folders and may write to them",
        ),
        ("", 0o300, "make sure you may read it"),
        (
            "process-scopes",
            0o300,
            "make it a folder you can read, then start nib again",
        ),
    ] {
        let _home = TestNibHome::isolated();
        let project = LegacyProject::new();
        record_unfinished_move(&project);
        let folder: PathBuf = project.legacy().join(folder).components().collect();
        set(&folder, mode);
        let restricted = if mode == 0o500 {
            fs::File::create(folder.join("probe")).is_err()
        } else {
            fs::read_dir(&folder).is_err()
        };
        // Permissions do not restrict root.
        if restricted {
            let error = load_profiles(&project.root).expect_err("no permission");
            assert!(error.contains(&folder.display().to_string()), "{error}");
            assert!(error.contains(step), "{error}");
        }
        set(&folder, 0o700);
        assert_finishes(&project);
    }
}

/// One profile whose marker cannot be written does not keep the others without.
#[test]
fn every_other_profile_gets_its_marker() {
    let _home = TestNibHome::isolated();
    let (project, folder) = project_with_a_file_as_profile_folder();
    project.write("plans/plan-1.md", "old");
    project.write_state("plans/plan-1.md", "new");
    let config = profiles(&[("default", Path::new(".")), ("second", Path::new("."))]);

    crate::profile::ProfileRegistry::load(&project.root, &config).expect("profiles");

    assert!(folder.is_file());
    assert_eq!(record_status(&project), "moving");
    let second = PROFILE_MARKER.replace("default", "second");
    assert!(is_moved_marker(&project.legacy().join(second)));
}

/// A plain file where nib expects a folder, in either place.
#[test]
fn a_file_in_place_of_a_folder_names_a_step_that_works() {
    for in_state in [true, false] {
        let _home = TestNibHome::isolated();
        let project = LegacyProject::new();
        record_unfinished_move(&project);
        let (parent, name) = if in_state {
            (project.state().join("profiles"), "default")
        } else {
            fs::remove_dir_all(project.legacy().join("profiles")).unwrap();
            (project.legacy(), "profiles")
        };
        fs::create_dir_all(&parent).unwrap();
        let file = parent.join(name);
        fs::write(&file, "a file").unwrap();

        let error = load_profiles(&project.root).expect_err("a file");

        assert!(error.contains(&file.display().to_string()), "{error}");
        assert!(error.contains("start nib again"), "{error}");
        let outside = tempfile::tempdir().unwrap();
        fs::rename(&file, outside.path().join(name)).expect("the step");
        load_profiles(&project.root).expect("profiles");
        assert_eq!(record_status(&project), "done");
    }
}

/// Where a real process is killed: read by [`kill_point`].
#[cfg(unix)]
const KILL_AT: &str = "NIB_UNIT_TEST_KILL_AT";
#[cfg(unix)]
const KILL_ROOT: &str = "NIB_UNIT_TEST_KILL_ROOT";

/// Kills this process at the step named by [`KILL_AT`], in a child started by
/// [`kill_a_start`] only.
#[cfg(unix)]
pub(in crate::state_migration) fn kill_point() {
    static STEP: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let Some(at) = std::env::var(KILL_AT)
        .ok()
        .and_then(|at| at.parse::<usize>().ok())
    else {
        return;
    };
    if STEP.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == at {
        // SAFETY: signals this process only.
        unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    }
}

/// Not a test of its own: the process [`kill_a_start`] starts and kills.
#[cfg(unix)]
#[test]
fn killed_start() {
    if let Some(root) = std::env::var_os(KILL_ROOT) {
        load_profiles(Path::new(&root)).expect("start");
    }
}

/// Starts a process that loads the profiles and is killed at step `at`.
/// Returns whether it was; otherwise it finished.
#[cfg(unix)]
fn kill_a_start(root: &Path, at: usize) -> bool {
    use std::os::unix::process::ExitStatusExt;
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "state_migration::tests::resume::killed_start",
            "--test-threads=1",
        ])
        .env(KILL_ROOT, root)
        .env(KILL_AT, at.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("start");
    assert!(status.success() || status.signal() == Some(libc::SIGKILL));
    !status.success()
}

/// The files of the state directory, without what the replacement and a
/// killed write leave beside them.
#[cfg(unix)]
fn moved_files(project: &LegacyProject) -> Files {
    let mut files = state_files(&project.state());
    files.retain(|(path, bytes)| {
        let path = slashed(path);
        !path.starts_with("replaced-")
            && !path.contains(".nib-state-")
            && !(bytes.is_empty() && path.contains("/.nib-lock-"))
    });
    files
}

#[cfg(unix)]
#[test]
fn a_killed_first_move_resumes_from_every_step() {
    for second in [None, Some(9)] {
        let mut at = 0;
        loop {
            let _home = TestNibHome::isolated();
            let project = LegacyProject::new();
            project.write("sessions/old-1.json", &legacy_session("old-1", "old"));
            let mut before = movable_files(&project.legacy());
            before.retain(|(path, bytes)| {
                !path.starts_with("sessions")
                    && !(bytes.is_empty() && slashed(path).contains("/.nib-lock-"))
            });
            let sessions = session_files(&project.legacy());
            if !kill_a_start(&project.root, at) {
                break;
            }
            if let Some(second) = second {
                kill_a_start(&project.root, second);
            }

            load_profiles(&project.root).unwrap_or_else(|error| panic!("kill {at}: {error}"));

            let context = format!("killed at {at}, then {second:?}");
            assert_eq!(moved_files(&project), before, "{context}");
            let copies = legacy_copies(&project.legacy());
            for (path, bytes) in &sessions {
                let kept = copies
                    .iter()
                    .map(|copy| copy.join("sessions"))
                    .chain([project.legacy()])
                    .any(|home| fs::read(home.join(path)).is_ok_and(|kept| kept == *bytes));
                assert!(kept, "{context}: {} is lost", path.display());
            }
            assert_eq!(database_sessions(&project.state()).len(), 2, "{context}");
            assert!(!NibPaths::has_legacy_state(&project.root), "{context}");
            assert_eq!(record_status(&project), "done", "{context}");
            at += 1;
        }
        println!("first move, second kill {second:?}: {at} steps");
        assert!(at > 40, "only {at} steps");
    }
}

#[cfg(unix)]
#[test]
fn a_killed_replacement_resumes_from_every_step() {
    let mut at = 0;
    loop {
        let _home = TestNibHome::isolated();
        let project = project_with_unused_new_folders();
        let before = movable_files(&project.legacy());
        if !kill_a_start(&project.root, at) {
            break;
        }

        load_profiles(&project.root).unwrap_or_else(|error| panic!("kill {at}: {error}"));

        assert_eq!(moved_files(&project), before, "killed at {at}");
        assert!(!NibPaths::has_legacy_state(&project.root), "killed at {at}");
        at += 1;
    }
    println!("replacement: {at} steps");
    assert!(at > 40, "only {at} steps");
}

/// Antivirus programs and indexers hold a file for a moment.
#[cfg(windows)]
#[test]
fn a_file_held_for_a_moment_does_not_fail_an_unfinished_move() {
    let _home = TestNibHome::isolated();
    let project = LegacyProject::new();
    record_unfinished_move(&project);
    let held = fs::File::open(project.legacy().join(DAEMONS).join("cron.json")).expect("open");
    let holder = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(held);
    });

    let loaded = load_profiles(&project.root);

    holder.join().unwrap();
    loaded.expect("profiles");
    assert_eq!(record_status(&project), "done");
}
