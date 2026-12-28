//! T082 phases 3 and 4: moves a project's runtime state out of
//! `<project>/.nib`.
//!
//! Older versions kept memory, daemons, plans, subagent records, process
//! scopes, owner leases, worktree receipts and remembered command prefixes in
//! the project's own `.nib`, and each profile's memory, context, daemons,
//! managed skills, checkpoints, read ledgers, presence and sessions in
//! `.nib/profiles/<id>`. This module moves them to the project's user-home
//! state directory (`~/.nib/projects/<key>`) and imports the JSON sessions
//! into the session database (`~/.nib/nib.db`, see
//! [`sessions`]); the original session files are kept in
//! `<project>/.nib/legacy-<time>/sessions/`. Managed worktrees created by
//! older versions stay where they are.
//!
//! The migration runs when a project's profiles are loaded and is:
//! - **lossless**: every entry is renamed, never copied, so its content and
//!   the file identities that subagent receipts and locks are bound to are
//!   kept. A destination that already exists is accepted only when it is an
//!   identical file (an interrupted earlier move); the legacy duplicate is
//!   then kept under `<project>/.nib/legacy-<time>/state/`. A copy that holds
//!   nothing of the user (only folders, zero-length files, nib's own
//!   maintenance records, or an unchanged copy of the older project memory)
//!   gives way to the other copy and is kept too, in `<state>/replaced-<time>/`
//!   when it was the destination. Anything else stops the migration before it
//!   changes anything;
//! - **deferred while the state is in use**: a live session heartbeat, a
//!   held session run lease, a subagent owner lease or a recorded managed
//!   process leaves the state in place, and
//!   [`crate::paths::NibPaths::project_state`] keeps resolving to it, until a
//!   later run finds the project idle. On Windows, which cannot rename an open
//!   file or a folder with one, a program that has an entry open defers it too;
//! - **resumable and idempotent**: a state record written before the first
//!   move makes every later run resolve to the user home, and each run moves
//!   whatever legacy entries are still left. The record is written again
//!   before each step, so it names every entry a stopped run moved, and a
//!   later run that finds nothing left finishes it. The profiles load only
//!   after that run, so it never competes with newly created folders. An
//!   unfinished move that cannot finish is an error: nib would otherwise run
//!   with part of its state;
//! - **closed to older versions first**: the "state moved" marker is written
//!   before the other entries move, so versions that would start a second copy
//!   of the state refuse to start even when the run stops early;
//! - **serialized**: runs hold a file lock in the state directory.
//!
//! A user home on another file system than the project cannot take a rename;
//! the state then stays in the project and the migration says why.

use crate::paths::{
    NibPaths, LEGACY_PROFILE_SESSIONS, LEGACY_PROFILE_STATE_ENTRIES, LEGACY_STATE_ENTRIES,
    PROJECT_IDENTITY_FILE, STATE_RECORD_FILE,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Version of the state record format.
const STATE_RECORD_VERSION: u32 = 1;

/// Lock that serializes migrations of one state directory.
const MIGRATION_LOCK_FILE: &str = ".state-migration.lock";

/// Prefix of the directory that keeps legacy duplicates, shared with the
/// configuration migration of phase 2.
const LEGACY_DIRECTORY_PREFIX: &str = "legacy-";

/// Prefix of the directory in a state directory that keeps the unused folders
/// legacy entries replaced (T099).
const REPLACED_DIRECTORY_PREFIX: &str = "replaced-";

/// Largest schedule or audit recognized as nib's own maintenance record.
const MAX_MAINTENANCE_RECORD_BYTES: u64 = 1024 * 1024;

/// Most entries a folder may have to be recognized as unused.
const MAX_UNUSED_TREE_ENTRIES: usize = 4_096;

/// Probe file used to check that a rename reaches the user home.
const RENAME_PROBE_PREFIX: &str = ".nib-state-move-probe-";

/// Most profile directories migrated in one project.
const MAX_PROFILE_DIRS: usize = 256;

/// Largest legacy file compared byte for byte against an existing copy.
const MAX_COMPARED_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Largest state record read back.
const MAX_STATE_RECORD_BYTES: u64 = 256 * 1024;

/// Live entries that make the migration wait.
const OWNER_LEASES_ENTRY: &str = "subagent-owner-leases";
const PROCESS_SCOPES_ENTRY: &str = "process-scopes";
const PRESENCE_ENTRY: &str = "presence";

/// What a migration run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateMigration {
    /// The folder keeps its state in place: a managed worktree, or there is
    /// no user home.
    NotApplicable,
    /// Nothing was left to move.
    Current,
    /// These entries, relative to `<project>/.nib`, were moved.
    Moved(Vec<String>),
    /// The state stays in the project for now, for this reason.
    Deferred(String),
}

/// The record in a state directory (`state.toml`).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
struct StateRecord {
    version: u32,
    /// `moving` while a run moves entries, then `done`.
    status: String,
    /// The project folder the state belongs to.
    root: PathBuf,
    started_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed_at: Option<String>,
    /// Entries moved from the project, relative to its `.nib`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    moved: Vec<String>,
    /// Where legacy duplicates of already-moved entries and the original
    /// session files were kept.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    kept: Vec<PathBuf>,
    /// Session directories imported into the session database, with the
    /// number of sessions each held.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    imported: Vec<String>,
    /// Session files in the legacy copy that are not in the session
    /// database: files nib could not read, and files a writer of an older
    /// version changed after their import.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    not_imported: Vec<PathBuf>,
}

/// Version of the "state moved" marker. Older versions accept only
/// version 1 of the profile migration marker it replaces.
const MOVED_MARKER_VERSION: u32 = 2;

/// The "state moved" marker. It has the fields of the profile migration
/// marker of older versions, so they parse it and reject its version.
#[derive(Debug, Serialize, Deserialize)]
struct MovedMarker {
    version: u32,
    profile_id: String,
    session_count: usize,
    memory_copied: bool,
    state_moved_to: PathBuf,
    note: String,
}

/// One legacy entry and where it goes.
struct Move {
    relative: PathBuf,
    source: PathBuf,
    destination: PathBuf,
    /// Where the project memory from before profiles is: in the project, or
    /// moved to the state directory.
    older_memories: [PathBuf; 2],
}

impl Move {
    fn new(legacy: &Path, state: &Path, relative: PathBuf) -> Self {
        Self {
            source: legacy.join(&relative),
            destination: state.join(&relative),
            older_memories: [state, legacy].map(|folder| folder.join("memory.json")),
            relative,
        }
    }
}

/// What happens to the entries whose destination already exists.
#[derive(Default)]
struct Destinations {
    /// The legacy copy is an identical file or holds nothing of the user: it
    /// is kept aside in the project.
    duplicates: Vec<PathBuf>,
    /// The destination holds nothing of the user: it is kept aside in the
    /// state directory and the legacy entry takes its place.
    replace: Vec<PathBuf>,
    /// Both hold content: neither changes.
    left: Vec<PathBuf>,
}

/// What a run does, decided before it changes anything.
struct MovePlan {
    moves: Vec<Move>,
    destinations: Destinations,
    /// Entries that wait because the new state is in use, and why.
    waiting: Option<(Vec<PathBuf>, String)>,
    imports: Vec<sessions::SessionDirImport>,
    pre_profile: Option<PathBuf>,
}

/// Where a run keeps what it does not move into place.
struct Asides {
    /// `<project>/.nib/legacy-<time>`.
    legacy: PathBuf,
    /// `<state>/replaced-<time>`.
    replaced: PathBuf,
}

/// Creates a state directory. Directories created inside the user home are
/// private (`0700`), from the user home down; elsewhere the directory is
/// created as before. Returns its canonical path.
pub(crate) fn ensure_state_directory(directory: &Path) -> io::Result<PathBuf> {
    if let Some(home) = user_home_containing(directory) {
        let mut current = home.clone();
        ensure_private_directory(&current)?;
        if let Ok(relative) = directory.strip_prefix(&home) {
            for component in relative.components() {
                current.push(component);
                ensure_private_directory(&current)?;
            }
        }
    }
    crate::fs_security::ensure_directory_without_symlinks(directory)
}

/// The parent a project's state directory is opened from, so the state
/// directory itself is a direct child of a retained capability: the project
/// for legacy state, `<user home>/projects` (created privately) otherwise.
pub(crate) fn ensure_state_parent(state: &Path) -> io::Result<PathBuf> {
    let parent = state.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("nib state directory has no parent: {}", state.display()),
        )
    })?;
    if user_home_containing(parent).is_some() {
        ensure_state_directory(parent)?;
    }
    Ok(parent.to_path_buf())
}

/// The user home, as `directory` spells it, when `directory` is inside it.
pub(crate) fn user_home_containing(directory: &Path) -> Option<PathBuf> {
    let home = NibPaths::state_home()?;
    let canonical = home.canonicalize().ok();
    [Some(home), canonical]
        .into_iter()
        .flatten()
        .find(|home| directory.starts_with(home))
}

fn ensure_private_directory(path: &Path) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(_) => crate::fs_security::verify_directory_without_symlinks(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            crate::fs_security::ensure_directory_without_symlinks(path)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            }
            Ok(())
        }
        Err(error) => Err(error),
    }
}

/// Moves the legacy runtime state of the folder at `project_root` to its
/// user-home state directory. `keep` lists configured profile state
/// directories, which stay where they are configured; `profiles` names the
/// profiles whose default state lives here, which get a "state moved"
/// marker for older versions.
pub fn migrate_project_state(
    project_root: &Path,
    keep: &[PathBuf],
    profiles: &[String],
) -> Result<StateMigration, String> {
    let root = project_root
        .canonicalize()
        .map_err(|error| format!("the project folder cannot be resolved: {error}"))?;
    if NibPaths::is_managed_worktree(&root) {
        return Ok(StateMigration::NotApplicable);
    }
    let Some(state) = NibPaths::user_state_dir(&root) else {
        return Ok(StateMigration::NotApplicable);
    };
    let state = ensure_state_directory(&state).map_err(|error| {
        format!(
            "nib's state directory {} is unusable: {error}",
            state.display()
        )
    })?;
    let lock = state.join(MIGRATION_LOCK_FILE);
    crate::daemons::state::with_file_lock_in(&lock, &state, |_| {
        migrate_locked(&root, &state, keep, profiles)
    })
}

/// Whether a run that moves the state of the folder at `project_root` stopped
/// before it finished.
pub(crate) fn is_move_unfinished(project_root: &Path) -> Result<bool, String> {
    if NibPaths::is_managed_worktree(project_root) {
        return Ok(false);
    }
    let Some(state) = NibPaths::user_state_dir(project_root) else {
        return Ok(false);
    };
    let record = read_record(&state.join(STATE_RECORD_FILE))?;
    Ok(record.is_some_and(|record| record.status != "done"))
}

fn migrate_locked(
    root: &Path,
    state: &Path,
    keep: &[PathBuf],
    profiles: &[String],
) -> Result<StateMigration, String> {
    relink::finish_pending(state)?;
    record_identity(state, root)?;
    let legacy = NibPaths::project_dir(root);
    // A `.nib` that is a symbolic link may point at another project's state;
    // it is never moved (and never used, see `NibPaths::has_legacy_state`).
    let has_legacy = NibPaths::has_legacy_state(root);
    let record_path = state.join(STATE_RECORD_FILE);
    let existing = read_record(&record_path)?;
    let unfinished = existing
        .as_ref()
        .is_some_and(|record| record.status != "done");
    let mut moves = if has_legacy {
        legacy_moves(&legacy, state, keep, existing.is_some())?
    } else {
        Vec::new()
    };
    let mut imports = if has_legacy {
        plan_imports(&legacy, state, keep)?
    } else {
        Vec::new()
    };
    let pre_profile = if has_legacy {
        retired_pre_profile_sessions(&legacy, state, profiles)
    } else {
        None
    };
    if moves.is_empty() && imports.is_empty() && pre_profile.is_none() {
        finish_current(root, state, profiles, existing)?;
        return Ok(StateMigration::Current);
    }
    // Before the first move nib still runs in `.nib` and cleans up there.
    let in_use = if existing.is_some() {
        verified_activity(&legacy)
    } else {
        live_activity(&legacy)
    };
    if let Some(reason) = in_use {
        return postponed(&legacy, state, unfinished, reason);
    }
    let mut destinations = classify_destinations(&moves, existing.is_some())?;
    let waiting = destinations_in_use(state, &moves, &destinations.replace);
    if let Some((_, reason)) = waiting
        .as_ref()
        .filter(|_| unfinished || existing.is_none())
    {
        return postponed(&legacy, state, unfinished, reason.clone());
    }
    retain_movable(&mut moves, &destinations.left, waiting.as_ref());
    let conflicts: Vec<String> = imports
        .iter()
        .flat_map(|import| &import.conflicts)
        .map(|path| path.display().to_string())
        .collect();
    if !conflicts.is_empty() {
        if existing.is_none() {
            return Err(format!(
                "nib cannot import {}: the session database already holds different sessions with these ids; nothing was moved. Compare them and remove the one you do not need.",
                conflicts.join(", ")
            ));
        }
        for import in imports.iter().filter(|import| !import.conflicts.is_empty()) {
            destinations.left.push(import.relative.clone());
        }
        imports.retain(|import| import.conflicts.is_empty());
    }
    if moves.is_empty() && imports.is_empty() && pre_profile.is_none() {
        // Everything that can move has moved, so a stopped run ends here. What
        // is left is looked at again on every start.
        let finished = finish_current(root, state, profiles, existing);
        let mut reasons = unmoved_reasons(&legacy, &destinations.left, waiting);
        // Nothing is left to move, so nib can run; the next start tries again.
        reasons.extend(finished.err());
        return Ok(StateMigration::Deferred(reasons.join("; ")));
    }
    if !moves.is_empty() {
        if let Err(error) = probe_rename(&legacy, state) {
            let reason = if unfinished {
                format!("a file cannot be renamed from .nib to the user home ({error}); check free space, permissions and that both are on the same file system")
            } else {
                format!(
                    "nib's user home {} cannot take a rename from {} ({error}); the runtime state stays in the project",
                    state.display(),
                    legacy.display()
                )
            };
            return postponed(&legacy, state, unfinished, reason);
        }
    }

    if let Some(path) = open_source(&moves, &imports, pre_profile.as_deref()) {
        return postponed_by_open_entry(&path, existing.as_ref());
    }

    let plan = MovePlan {
        moves,
        destinations,
        waiting,
        imports,
        pre_profile,
    };
    run_plan(plan, root, state, profiles, existing)
}

/// Drops the entries that stay in the project. A subagent owner lease and its
/// anchor stay together.
fn retain_movable(
    moves: &mut Vec<Move>,
    left: &[PathBuf],
    waiting: Option<&(Vec<PathBuf>, String)>,
) {
    let stays = |relative: &Path| {
        left.iter()
            .chain(waiting.iter().flat_map(|(entries, _)| entries))
            .any(|entry| entry == relative)
    };
    let leases_stay = stays(Path::new(OWNER_LEASES_ENTRY));
    moves.retain(|entry| {
        !stays(&entry.relative) && !(leases_stay && is_lease_anchor(&entry.relative))
    });
}

/// Carries out what [`migrate_locked`] decided, recording each step before it
/// runs.
fn run_plan(
    plan: MovePlan,
    root: &Path,
    state: &Path,
    profiles: &[String],
    existing: Option<StateRecord>,
) -> Result<StateMigration, String> {
    let MovePlan {
        moves,
        mut destinations,
        waiting,
        imports,
        pre_profile,
    } = plan;
    let legacy = NibPaths::project_dir(root);
    let record_path = state.join(STATE_RECORD_FILE);
    // From here on the project resolves to the user home, so no process
    // writes new legacy state while the entries move.
    let mut record = existing.unwrap_or_else(|| new_record(root, "moving"));
    record.status = "moving".to_string();
    record.completed_at = None;
    write_record(&record_path, &record)?;
    let Asides {
        legacy: backup,
        replaced,
    } = aside_directories(&legacy, state);
    // The profile markers go first: once the "state moved" marker is in their
    // place, older versions refuse to start here, however this run ends.
    let (markers, moves): (Vec<Move>, Vec<Move>) = moves.into_iter().partition(|entry| {
        entry
            .relative
            .file_name()
            .is_some_and(|name| name == LEGACY_PROFILE_STATE_ENTRIES[0])
    });
    let mut moved = Vec::new();
    for group in [markers, moves] {
        moved.extend(move_entries(
            &group,
            &mut destinations,
            &backup,
            &replaced,
            &mut record,
            &record_path,
        )?);
        for profile in profiles {
            write_moved_marker(&legacy, state, profile)?;
        }
    }
    if !imports.is_empty() {
        let database = open_session_database()?;
        for import in &imports {
            moved.push(import_directory(
                import,
                &database,
                &backup,
                &mut record,
                &record_path,
            )?);
        }
    }
    if let Some(sessions) = &pre_profile {
        moved.push(retire_directory(
            sessions,
            &backup,
            &mut record,
            &record_path,
        )?);
    }
    finish_record(&record_path, &mut record)?;
    for reason in unmoved_reasons(&legacy, &destinations.left, waiting) {
        tracing::warn!("{reason}");
    }
    Ok(StateMigration::Moved(moved))
}

fn open_session_database(
) -> Result<std::sync::Arc<crate::session::database::SessionDatabase>, String> {
    crate::session::database::SessionDatabase::for_user_home().map_err(|error| error.to_string())
}

/// The legacy session directories of `legacy` and their sessions, compared
/// with the session database.
fn plan_imports(
    legacy: &Path,
    state: &Path,
    keep: &[PathBuf],
) -> Result<Vec<sessions::SessionDirImport>, String> {
    let state_key = state
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("nib's state directory {} has no key", state.display()))?;
    sessions::plan(
        legacy,
        state_key,
        keep,
        &legacy_profile_ids(legacy)?,
        &open_session_database,
    )
}

/// Records a folder with nothing left to move: a new record, or the end of
/// a run that stopped after its last step, whose markers and status are
/// left to write.
fn finish_current(
    root: &Path,
    state: &Path,
    profiles: &[String],
    existing: Option<StateRecord>,
) -> Result<(), String> {
    let record_path = state.join(STATE_RECORD_FILE);
    match existing {
        None => write_record(&record_path, &new_record(root, "done")),
        Some(mut record) if record.status != "done" => {
            let legacy = NibPaths::project_dir(root);
            if fs::symlink_metadata(&legacy).is_ok_and(|metadata| metadata.is_dir()) {
                // One profile that fails does not keep the others without a
                // marker: it is what older versions refuse to start on.
                let failed: Vec<String> = profiles
                    .iter()
                    .filter_map(|profile| write_moved_marker(&legacy, state, profile).err())
                    .collect();
                if !failed.is_empty() {
                    return Err(failed.join("; "));
                }
            }
            finish_record(&record_path, &mut record)
        }
        Some(_) => Ok(()),
    }
}

fn finish_record(path: &Path, record: &mut StateRecord) -> Result<(), String> {
    record.status = "done".to_string();
    record.completed_at = Some(chrono::Utc::now().to_rfc3339());
    write_record(path, record)
}

/// The pre-profile session directory (`<project>/.nib/sessions`) once the
/// profile migration imported it: a profile whose default state lives here
/// has its profile migration marker, in the user home or still in the
/// project. Older versions copied these sessions into the default profile;
/// this version imports them into the session database.
fn retired_pre_profile_sessions(
    legacy: &Path,
    state: &Path,
    profiles: &[String],
) -> Option<PathBuf> {
    let sessions = legacy.join(LEGACY_PROFILE_SESSIONS);
    let directory = fs::symlink_metadata(&sessions).is_ok_and(|metadata| {
        metadata.is_dir() && !crate::fs_security::metadata_is_link_or_reparse(&metadata)
    });
    let imported = profiles.iter().any(|profile| {
        [state, legacy].iter().any(|base| {
            let marker = base
                .join("profiles")
                .join(profile)
                .join(LEGACY_PROFILE_STATE_ENTRIES[0]);
            fs::symlink_metadata(&marker).is_ok_and(|metadata| metadata.is_file())
                && !is_moved_marker(&marker)
        })
    });
    (directory && imported).then_some(sessions)
}

/// Keeps the imported pre-profile session directory and its lock anchors
/// under `<backup>/sessions/`, so the project holds no legacy state.
fn retire_directory(
    sessions: &Path,
    backup: &Path,
    record: &mut StateRecord,
    record_path: &Path,
) -> Result<String, String> {
    let kept_root = backup.join("sessions");
    let kept = kept_root.join(LEGACY_PROFILE_SESSIONS);
    create_parent(&kept, false)?;
    let anchors = sessions
        .parent()
        .map(sessions::session_lock_anchors)
        .unwrap_or_default();
    if !record.kept.contains(&kept_root) {
        record.kept.push(kept_root);
    }
    write_record(record_path, record)?;
    move_entry(sessions, &kept)?;
    sync_parent(sessions);
    move_anchors(&anchors, &kept)?;
    Ok(format!(
        "{LEGACY_PROFILE_SESSIONS} (imported earlier, kept in {})",
        kept.display()
    ))
}

/// Renames each entry to the user home, or, for a duplicate of what the user
/// home already holds, into `<backup>/state/`. A destination that gives way is
/// first set aside in `replaced`. Returns the moved entries.
fn move_entries(
    moves: &[Move],
    destinations: &mut Destinations,
    backup: &Path,
    replaced: &Path,
    record: &mut StateRecord,
    record_path: &Path,
) -> Result<Vec<String>, String> {
    let mut moved = Vec::new();
    for entry in moves {
        let relative = entry.relative.display().to_string();
        // Recorded before the rename, so a stopped run still names it.
        let newly_named = !record.moved.contains(&relative);
        if newly_named {
            record.moved.push(relative.clone());
        }
        if destinations.replace.contains(&entry.relative)
            && !set_aside(entry, replaced, record, record_path)?
        {
            if newly_named {
                record.moved.retain(|name| *name != relative);
            }
            write_record(record_path, record)?;
            destinations.left.push(entry.relative.clone());
            continue;
        }
        if destinations.duplicates.contains(&entry.relative) {
            let kept_root = backup.join("state");
            let kept = kept_root.join(&entry.relative);
            create_parent(&kept, false)?;
            if !record.kept.contains(&kept_root) {
                record.kept.push(kept_root);
            }
            write_record(record_path, record)?;
            move_entry(&entry.source, &kept)?;
            sync_parent(&kept);
        } else {
            create_parent(&entry.destination, true)?;
            write_record(record_path, record)?;
            move_entry(&entry.source, &entry.destination)?;
        }
        sync_parent(&entry.source);
        sync_parent(&entry.destination);
        moved.push(relative);
    }
    Ok(moved)
}

/// Keeps the destination of `entry`, which gives way, under `replaced`, so the
/// legacy entry can take its place. It is checked again once it is out of
/// reach: if something was written to it meanwhile, it goes back and the
/// result is `false`.
fn set_aside(
    entry: &Move,
    replaced: &Path,
    record: &mut StateRecord,
    record_path: &Path,
) -> Result<bool, String> {
    let aside = replaced.join(&entry.relative);
    create_parent(&aside, true)?;
    let newly_kept = !record.kept.iter().any(|kept| kept == replaced);
    if newly_kept {
        record.kept.push(replaced.to_path_buf());
    }
    write_record(record_path, record)?;
    move_entry(&entry.destination, &aside)?;
    sync_parent(&aside);
    sync_parent(&entry.destination);
    #[cfg(test)]
    if let Some(hook) = tests::AFTER_SET_ASIDE.take() {
        hook(&aside);
    }
    if holds_only_nib_data(&entry.relative, &aside, &entry.older_memories) {
        return Ok(true);
    }
    retry_sharing_violation(|| rename_no_replace(&aside, &entry.destination)).map_err(|error| {
        format!(
            "nib could not put {} back to {}: {error}; move it there yourself, then start nib again",
            aside.display(),
            entry.destination.display()
        )
    })?;
    sync_parent(&entry.destination);
    sync_parent(&aside);
    if newly_kept {
        record.kept.retain(|kept| kept != replaced);
    }
    Ok(false)
}

/// Imports the sessions of one legacy session directory, then keeps the
/// directory (the original files, locks and identity marker) and its lock
/// anchors under `<backup>/sessions/`. The import is recorded before the
/// rename, so the directory's recorded path reaches the session database
/// even when the run stops right after it. Returns what it reports as moved.
fn import_directory(
    import: &sessions::SessionDirImport,
    database: &crate::session::database::SessionDatabase,
    backup: &Path,
    record: &mut StateRecord,
    record_path: &Path,
) -> Result<String, String> {
    let imported = sessions::import_sessions(import, database)?;
    #[cfg(test)]
    if let Some(hook) = tests::AFTER_IMPORT.take() {
        hook(&import.source);
    }
    for (path, reason) in &import.unreadable {
        tracing::warn!(
            "nib could not import {} ({reason}); it is kept with the original sessions",
            path.display()
        );
    }
    let kept_root = backup.join("sessions");
    let kept = kept_root.join(&import.relative);
    create_parent(&kept, false)?;
    let anchors = import
        .source
        .parent()
        .map(sessions::session_lock_anchors)
        .unwrap_or_default();
    let relative = import.relative.display().to_string();
    let prefix = format!("{relative}:");
    record.imported.retain(|entry| !entry.starts_with(&prefix));
    record.imported.push(format!(
        "{relative}: {} sessions in the session database ({imported} imported now), {} unreadable files kept",
        import.sessions(),
        import.unreadable.len()
    ));
    if !record.kept.contains(&kept_root) {
        record.kept.push(kept_root);
    }
    for (path, _) in &import.unreadable {
        if let Some(name) = path.file_name() {
            add_not_imported(record, kept.join(name));
        }
    }
    write_record(record_path, record)?;
    move_entry(&import.source, &kept)?;
    sync_parent(&import.source);
    sync_parent(&kept);
    move_anchors(&anchors, &kept)?;
    #[cfg(test)]
    if tests::STOP_AFTER_IMPORT_RENAME.take() {
        return Err("stopped after the rename (test)".to_string());
    }
    // A writer that opened the directory before the migration may have
    // saved a session between its import and the rename; that save is only
    // in the legacy copy, so it is reported, never dropped silently.
    let changed = sessions::changed_after_import(import, &kept);
    for path in &changed {
        tracing::warn!(
            "{} changed after nib imported it; the change is only in this legacy copy",
            path.display()
        );
        add_not_imported(record, path.clone());
    }
    if !changed.is_empty() {
        write_record(record_path, record)?;
    }
    Ok(format!(
        "{relative} ({} sessions imported)",
        import.sessions()
    ))
}

fn add_not_imported(record: &mut StateRecord, path: PathBuf) {
    if !record.not_imported.contains(&path) {
        record.not_imported.push(path);
    }
}

/// Moves the lock anchors of a session directory next to its legacy copy
/// `kept`.
fn move_anchors(anchors: &[PathBuf], kept: &Path) -> Result<(), String> {
    let Some(kept_parent) = kept.parent() else {
        return Ok(());
    };
    for anchor in anchors {
        if let Some(name) = anchor.file_name() {
            move_entry(anchor, &kept_parent.join(name))?;
        }
    }
    if !anchors.is_empty() {
        sync_parent(kept);
    }
    Ok(())
}

/// Where the sessions of a legacy profile session directory
/// (`<project>/.nib/profiles/<id>/sessions`) went, once the migration imported
/// them and kept the folder as a legacy copy: the profile's session directory
/// in the user home. Records written before the import (a scheduled task's
/// session directory, for one) then reach the session database instead of
/// starting a second, empty store in the project.
pub(crate) fn moved_sessions_dir(sessions_dir: &Path) -> Option<PathBuf> {
    if fs::symlink_metadata(sessions_dir).is_ok()
        || sessions_dir.file_name()? != LEGACY_PROFILE_SESSIONS
    {
        return None;
    }
    let profile = sessions_dir.parent()?;
    let profiles = profile.parent()?;
    let legacy = profiles.parent()?;
    if profiles.file_name()? != "profiles" || !NibPaths::is_project_dir_name(legacy.file_name()?) {
        return None;
    }
    let state = NibPaths::user_state_dir(legacy.parent()?)?;
    let record = read_record(&state.join(STATE_RECORD_FILE)).ok()??;
    let relative = Path::new("profiles")
        .join(profile.file_name()?)
        .join(LEGACY_PROFILE_SESSIONS);
    let prefix = format!("{}:", relative.display());
    record
        .imported
        .iter()
        .any(|entry| entry.starts_with(&prefix))
        .then(|| state.join(relative))
}

/// The user-home path of a legacy state entry that was renamed in place, when
/// `path` no longer exists and `state.toml` records the move as done.
///
/// The returned directory is the same inode the holder already has open.
/// Session directories are imported, not renamed, so they are not returned
/// here; [`moved_sessions_dir`] is their record.
pub(crate) fn migrated_counterpart(path: &Path) -> Option<PathBuf> {
    if fs::symlink_metadata(path).is_ok() {
        return None;
    }
    let (legacy, relative) = legacy_state_relative(path)?;
    let project = legacy.parent()?;
    if NibPaths::is_managed_worktree(project) {
        return None;
    }
    let state = NibPaths::user_state_dir(project)?;
    if state == legacy {
        return None;
    }
    let record = read_record(&state.join(STATE_RECORD_FILE)).ok()??;
    if record.status != "done" || !moved_covers(&record.moved, relative) {
        return None;
    }
    let candidate = state.join(relative);
    (candidate != path).then_some(candidate)
}

/// `<project>/.nib` and the path of `path` relative to it.
fn legacy_state_relative(path: &Path) -> Option<(&Path, &Path)> {
    let mut cursor = path;
    loop {
        if NibPaths::is_project_dir_name(cursor.file_name()?) {
            let relative = path.strip_prefix(cursor).ok()?;
            if relative.as_os_str().is_empty() {
                return None;
            }
            return Some((cursor, relative));
        }
        cursor = cursor.parent()?;
    }
}

/// Whether `relative` is a moved entry or a file inside one.
fn moved_covers(moved: &[String], relative: &Path) -> bool {
    let relative = relative.to_string_lossy();
    moved.iter().any(|entry| {
        relative == entry.as_str()
            || relative
                .strip_prefix(entry.as_str())
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('\\'))
    })
}

/// The profile folders of a legacy `.nib`, sorted.
fn legacy_profile_ids(legacy: &Path) -> Result<Vec<std::ffi::OsString>, String> {
    let profiles = legacy.join("profiles");
    let entries = match fs::read_dir(&profiles) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(cannot_read(&profiles, &error)),
    };
    let mut ids = Vec::new();
    for entry in entries.take(MAX_PROFILE_DIRS) {
        let entry = entry.map_err(|error| cannot_read(&profiles, &error))?;
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            ids.push(entry.file_name());
        }
    }
    ids.sort();
    Ok(ids)
}

/// Decides what happens to the entries whose destination already exists.
/// Identical files and copies that hold nothing of the user give way to the
/// other copy; everything else is left in place. Before the first move a
/// differing destination stops the migration: nothing has been decided yet, so
/// the user chooses. Once the project's state lives in the user home, legacy
/// entries that reappeared (an older version wrote them) and conflict are left
/// in place and reported instead.
fn classify_destinations(moves: &[Move], recorded: bool) -> Result<Destinations, String> {
    let mut destinations = Destinations::default();
    for entry in moves {
        if !exists(&entry.destination)? {
            continue;
        }
        let gives_way =
            |path: &Path| holds_only_nib_data(&entry.relative, path, &entry.older_memories);
        if identical_files(&entry.source, &entry.destination)?
            || is_unused_tree(&entry.source, false)
            || same_profile_marker(&entry.source, &entry.destination)
        {
            destinations.duplicates.push(entry.relative.clone());
        } else if gives_way(&entry.destination) {
            destinations.replace.push(entry.relative.clone());
        } else if gives_way(&entry.source) {
            destinations.duplicates.push(entry.relative.clone());
        } else if recorded {
            destinations.left.push(entry.relative.clone());
        } else {
            return Err(format!(
                "nib cannot move {} to {}: the destination already exists and differs; nothing was moved. Compare the two and remove the one you do not need.",
                entry.source.display(),
                entry.destination.display()
            ));
        }
    }
    Ok(destinations)
}

/// Whether the copy of the entry `relative` at `path` holds only what nib
/// wrote by itself: nothing at all, its maintenance records in `daemons`, or an
/// unchanged copy of the project memory from before profiles, which is still at
/// one of `older_memories`.
fn holds_only_nib_data(relative: &Path, path: &Path, older_memories: &[PathBuf]) -> bool {
    let named = |name: &str| relative.file_name().is_some_and(|entry| entry == name);
    let is_profile_memory = named("memory.json") && relative.starts_with("profiles");
    is_unused_tree(path, named("daemons"))
        || is_profile_memory
            && older_memories
                .iter()
                .any(|older| identical_files(path, older).unwrap_or(false))
}

/// Whether both files are profile migration markers of the same profile. They
/// differ only in what each migration counted.
fn same_profile_marker(first: &Path, second: &Path) -> bool {
    let profile = |path: &Path| {
        let regular = fs::symlink_metadata(path).is_ok_and(|metadata| {
            metadata.file_type().is_file() && metadata.len() <= MAX_STATE_RECORD_BYTES
        });
        if !regular || path.file_name()? != LEGACY_PROFILE_STATE_ENTRIES[0] {
            return None;
        }
        let marker: serde_json::Value = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
        (marker["version"] == 1)
            .then(|| marker["profile_id"].as_str().map(str::to_string))
            .flatten()
    };
    profile(first).is_some_and(|id| Some(id) == profile(second))
}

/// Whether `path`, directly in a `daemons` folder, is the schedule or audit
/// nib's own maintenance writes in every turn.
fn is_maintenance_record(path: &Path, length: u64) -> bool {
    let recognized: fn(&[u8]) -> bool = match path.file_name().and_then(|name| name.to_str()) {
        Some("cron.json") => crate::daemons::cron::is_own_schedule,
        Some("audit.jsonl") => crate::daemons::task::is_maintenance_audit,
        _ => return false,
    };
    length <= MAX_MAINTENANCE_RECORD_BYTES && fs::read(path).is_ok_and(|bytes| recognized(&bytes))
}

/// Whether `path` is a folder nib created but never stored anything in: its
/// tree holds only folders and zero-length files, such as locks. With
/// `maintenance` it may also hold nib's own maintenance records. Links, other
/// content, large trees and read errors count as used.
fn is_unused_tree(path: &Path, maintenance: bool) -> bool {
    let is_plain_directory = |metadata: &fs::Metadata| {
        metadata.is_dir() && !crate::fs_security::metadata_is_link_or_reparse(metadata)
    };
    if !fs::symlink_metadata(path).is_ok_and(|metadata| is_plain_directory(&metadata)) {
        return false;
    }
    let top = path;
    let mut pending = vec![path.to_path_buf()];
    let mut seen = 0;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            return false;
        };
        for entry in entries {
            seen += 1;
            let Ok(entry) = entry else {
                return false;
            };
            let path = entry.path();
            let Ok(metadata) = fs::symlink_metadata(&path) else {
                return false;
            };
            if seen > MAX_UNUSED_TREE_ENTRIES {
                return false;
            }
            if is_plain_directory(&metadata) {
                pending.push(path);
            } else if !metadata.file_type().is_file()
                || crate::fs_security::metadata_is_link_or_reparse(&metadata)
                || metadata.len() != 0
                    && !(maintenance
                        && directory == top
                        && is_maintenance_record(&path, metadata.len()))
            {
                return false;
            }
        }
    }
    true
}

/// The destinations that give way but cannot be set aside now, because the
/// state in the user home is in use, and why.
fn destinations_in_use(
    state: &Path,
    moves: &[Move],
    replace: &[PathBuf],
) -> Option<(Vec<PathBuf>, String)> {
    if replace.is_empty() {
        return None;
    }
    if let Some(reason) = verified_activity(state) {
        return Some((replace.to_vec(), reason));
    }
    let mut waiting = Vec::new();
    let mut open = Vec::new();
    for entry in moves
        .iter()
        .filter(|entry| replace.contains(&entry.relative))
    {
        if let Some(path) = open_elsewhere(&entry.destination) {
            waiting.push(entry.relative.clone());
            open.push(path.display().to_string());
        }
    }
    (!waiting.is_empty()).then(|| {
        (
            waiting,
            format!(
                "another program has {} open; the runtime state moves once it is closed",
                open.join(", ")
            ),
        )
    })
}

/// Why entries stay in `legacy`, one line per reason.
fn unmoved_reasons(
    legacy: &Path,
    left: &[PathBuf],
    waiting: Option<(Vec<PathBuf>, String)>,
) -> Vec<String> {
    let names = |paths: &[PathBuf]| {
        let names: Vec<String> = paths
            .iter()
            .map(|path| path.display().to_string())
            .collect();
        names.join(", ")
    };
    let mut reasons = Vec::new();
    if !left.is_empty() {
        reasons.push(format!(
            "{} still holds {} after the state moved to nib's user home; they differ from the moved state and were left in place",
            legacy.display(),
            names(left)
        ));
    }
    if let Some((entries, reason)) = waiting {
        reasons.push(format!(
            "{} still holds {}: {reason}",
            legacy.display(),
            names(&entries)
        ));
    }
    reasons
}

/// The first entry of this run that another program has open.
fn open_source(
    moves: &[Move],
    imports: &[sessions::SessionDirImport],
    pre_profile: Option<&Path>,
) -> Option<PathBuf> {
    let session_directories: Vec<&Path> = imports
        .iter()
        .map(|import| import.source.as_path())
        .chain(pre_profile)
        .collect();
    let anchors = session_directories
        .iter()
        .filter_map(|directory| directory.parent())
        .flat_map(sessions::session_lock_anchors);
    moves
        .iter()
        .map(|entry| entry.source.clone())
        .chain(session_directories.iter().map(|path| path.to_path_buf()))
        .chain(anchors)
        .find_map(|source| open_elsewhere(&source))
}

/// The outcome of a run that finds `path` open in another program. Nothing
/// has changed yet, so a new move waits. A move that already began cannot:
/// nib would start with part of its state.
fn postponed_by_open_entry(
    path: &Path,
    existing: Option<&StateRecord>,
) -> Result<StateMigration, String> {
    if existing.is_some_and(|record| record.status != "done") {
        return Err(format!(
            "another program has {} open, so nib cannot finish moving this project's runtime state; close that program and start nib again",
            path.display()
        ));
    }
    Ok(StateMigration::Deferred(format!(
        "another program has {} open; the runtime state moves once it is closed",
        path.display()
    )))
}

/// The first entry in the tree at `path` that is open elsewhere. Windows
/// refuses to rename an open file and a folder with one below it. Only a
/// sharing violation counts: another error may be permanent, and the rename
/// reports it. Links are checked themselves, never followed.
#[cfg(windows)]
fn open_elsewhere(path: &Path) -> Option<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
    use windows_sys::Win32::Storage::FileSystem::{
        DELETE, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY,
    };
    /// Most entries checked; the rename decides about the rest.
    const MAX_CHECKED_ENTRIES: usize = 100_000;

    let mut pending = vec![path.to_path_buf()];
    let mut found = 1;
    while let Some(current) = pending.pop() {
        let opened = retry_sharing_violation(|| {
            fs::OpenOptions::new()
                .access_mode(DELETE | FILE_LIST_DIRECTORY)
                .share_mode(0)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&current)
        });
        if let Err(error) = &opened {
            if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
                return Some(current);
            }
        }
        // Closed before the children are listed: it shares nothing.
        drop(opened);
        let is_directory = fs::symlink_metadata(&current).is_ok_and(|metadata| {
            metadata.is_dir() && !crate::fs_security::metadata_is_link_or_reparse(&metadata)
        });
        if !is_directory {
            continue;
        }
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            if found >= MAX_CHECKED_ENTRIES {
                break;
            }
            found += 1;
            pending.push(entry.path());
        }
    }
    None
}

/// Elsewhere an open file or folder can be renamed.
#[cfg(not(windows))]
fn open_elsewhere(_path: &Path) -> Option<PathBuf> {
    None
}

/// Repeats an operation that fails because another program has the file open:
/// antivirus programs and indexers hold files briefly on Windows.
fn retry_sharing_violation<T>(mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    #[cfg(windows)]
    for wait in [50, 100, 200] {
        use windows_sys::Win32::Foundation::ERROR_SHARING_VIOLATION;
        match operation() {
            Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                std::thread::sleep(std::time::Duration::from_millis(wait));
            }
            result => return result,
        }
    }
    operation()
}

/// Leaves a "state moved" marker where an older version looks for its
/// profile migration marker (`.nib/profiles/<id>/.legacy-state-migration-v1.json`).
/// Older versions reject its version and stop before they touch any state,
/// so they cannot start a second copy of it in the project. This version
/// never reads it.
fn write_moved_marker(legacy: &Path, state: &Path, profile: &str) -> Result<(), String> {
    let directory = legacy.join("profiles").join(profile);
    let path = directory.join(LEGACY_PROFILE_STATE_ENTRIES[0]);
    if is_moved_marker(&path) {
        return Ok(());
    }
    crate::fs_security::ensure_directory_without_symlinks(&directory)
        .map_err(|error| cannot_create(&directory, &error))?;
    let marker = MovedMarker {
        version: MOVED_MARKER_VERSION,
        profile_id: profile.to_string(),
        session_count: 0,
        memory_copied: false,
        state_moved_to: state.to_path_buf(),
        note: "nib keeps this project's runtime state in its user home; use nib 0.6 or later"
            .to_string(),
    };
    let bytes = serde_json::to_vec_pretty(&marker)
        .map_err(|error| format!("cannot encode {}: {error}", path.display()))?;
    write_private_file(&path, &bytes, false).map_err(|error| needs_folder(&directory, &error))
}

/// Whether `path` is a "state moved" marker.
pub(crate) fn is_moved_marker(path: &Path) -> bool {
    let regular = fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.file_type().is_file() && metadata.len() <= MAX_STATE_RECORD_BYTES
    });
    regular
        && fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<MovedMarker>(&bytes).ok())
            .is_some_and(|marker| marker.version == MOVED_MARKER_VERSION)
}

/// The hard-linked anchor of a subagent owner lease, directly in a state
/// directory.
fn is_lease_anchor(relative: &Path) -> bool {
    use crate::tools::delegation::{OWNER_LEASE_ANCHOR_PREFIX, OWNER_LEASE_ANCHOR_SUFFIX};
    relative.to_str().is_some_and(|name| {
        name.starts_with(OWNER_LEASE_ANCHOR_PREFIX) && name.ends_with(OWNER_LEASE_ANCHOR_SUFFIX)
    })
}

/// The lease anchors in `legacy`, sorted.
fn lease_anchors(legacy: &Path) -> Result<Vec<PathBuf>, String> {
    let unreadable = |error| cannot_read(legacy, &error);
    let mut anchors = Vec::new();
    for entry in fs::read_dir(legacy).map_err(unreadable)? {
        let name = PathBuf::from(entry.map_err(unreadable)?.file_name());
        if is_lease_anchor(&name) {
            anchors.push(name);
        }
    }
    anchors.sort();
    Ok(anchors)
}

/// The legacy entries still in `legacy` and where each one goes. Once a move
/// is `recorded`, leases of ended processes move too, after their anchors:
/// a stopped run then still finds the lease folder and moves the rest.
fn legacy_moves(
    legacy: &Path,
    state: &Path,
    keep: &[PathBuf],
    recorded: bool,
) -> Result<Vec<Move>, String> {
    let kept = |path: &Path| {
        keep.iter()
            .any(|kept| path.starts_with(kept) || kept.starts_with(path))
    };
    let mut moves = Vec::new();
    let mut add = |relative: PathBuf| -> Result<(), String> {
        let source = legacy.join(&relative);
        if !exists(&source)? || kept(&source) || is_moved_marker(&source) {
            return Ok(());
        }
        let metadata =
            fs::symlink_metadata(&source).map_err(|error| cannot_read(&source, &error))?;
        if crate::fs_security::metadata_is_link_or_reparse(&metadata) {
            return Err(format!(
                "nib will not move the symbolic link {}; replace it with the directory or file it points to",
                source.display()
            ));
        }
        moves.push(Move::new(legacy, state, relative));
        Ok(())
    };
    if recorded && exists(&legacy.join(OWNER_LEASES_ENTRY))? {
        for anchor in lease_anchors(legacy)? {
            add(anchor)?;
        }
    }
    for entry in LEGACY_STATE_ENTRIES {
        add(PathBuf::from(entry))?;
    }
    for id in legacy_profile_ids(legacy)? {
        for entry in LEGACY_PROFILE_STATE_ENTRIES {
            add(Path::new("profiles").join(&id).join(entry))?;
        }
    }
    Ok(moves)
}

/// The outcome of a run that has to wait: a new move leaves the state in the
/// project. An unfinished one is an error, because nib would run with part of
/// its state.
fn postponed(
    legacy: &Path,
    state: &Path,
    unfinished: bool,
    reason: String,
) -> Result<StateMigration, String> {
    if unfinished {
        return Err(cannot_finish(legacy, state, &reason));
    }
    Ok(StateMigration::Deferred(reason))
}

fn cannot_finish(legacy: &Path, state: &Path, reason: &str) -> String {
    format!(
        "an earlier start of nib stopped while moving this project's runtime state from {} to {}, and nib cannot finish it now: {reason}. Close any other nib in this project and start nib again; a session that crashed counts as running for two minutes. `nib doctor` shows both folders",
        legacy.display(),
        state.display()
    )
}

/// Why the legacy state is in use, if it is: a live session heartbeat, a
/// subagent owner lease or a recorded managed process.
fn live_activity(legacy: &Path) -> Option<String> {
    for (entry, what) in [
        (OWNER_LEASES_ENTRY, "a nib process owns running subagents"),
        (PROCESS_SCOPES_ENTRY, "nib still tracks managed processes"),
    ] {
        let has_entries =
            fs::read_dir(legacy.join(entry)).is_ok_and(|mut entries| entries.next().is_some());
        if has_entries {
            return Some(format!(
                "{what} ({}); the runtime state moves once they have finished",
                legacy.join(entry).display()
            ));
        }
    }
    session_activity(legacy)
}

/// Like [`live_activity`], for a folder this nib no longer runs in: nothing
/// cleans up there, so an entry counts only while its process lives.
fn verified_activity(state: &Path) -> Option<String> {
    liveness::running_owner(&state.join(OWNER_LEASES_ENTRY))
        .or_else(|| liveness::running_scope(&state.join(PROCESS_SCOPES_ENTRY)))
        .or_else(|| session_activity(state))
}

/// The session that runs on the state in `state`, if any.
fn session_activity(state: &Path) -> Option<String> {
    let pre_profile = state.join(LEGACY_PROFILE_SESSIONS);
    if let Some(lease) = sessions::held_run_lease(&pre_profile) {
        return Some(format!(
            "a nib session run is active in this project ({}); the runtime state moves once it has ended",
            lease.display()
        ));
    }
    let profiles = fs::read_dir(state.join("profiles")).ok()?;
    for profile in profiles.filter_map(Result::ok).take(MAX_PROFILE_DIRS) {
        let presence = profile.path().join(PRESENCE_ENTRY);
        if crate::session::presence::any_live_in(&presence) {
            return Some(format!(
                "a nib session is running in this project ({}); the runtime state moves once it has ended",
                presence.display()
            ));
        }
        let sessions = profile.path().join(LEGACY_PROFILE_SESSIONS);
        if let Some(lease) = sessions::held_run_lease(&sessions) {
            return Some(format!(
                "a nib session run is active in this project ({}); the runtime state moves once it has ended",
                lease.display()
            ));
        }
    }
    None
}

/// Checks that an entry renamed from the project reaches the user home, so a
/// migration never stops halfway on a cross-device move.
fn probe_rename(legacy: &Path, state: &Path) -> io::Result<()> {
    #[cfg(test)]
    if tests::FAIL_PROBE.take() {
        return Err(io::Error::other("probe failed (test)"));
    }
    let name = format!("{RENAME_PROBE_PREFIX}{}", uuid::Uuid::new_v4().simple());
    let source = legacy.join(&name);
    let destination = state.join(&name);
    fs::File::create_new(&source)?;
    let result = rename_no_replace(&source, &destination);
    let _ = fs::remove_file(&source);
    let _ = fs::remove_file(&destination);
    result
}

/// The directories a run keeps things aside in. Legacy duplicates go to the
/// `state/` of the one in the project, the original session files to its
/// `sessions/`.
fn aside_directories(legacy: &Path, state: &Path) -> Asides {
    let time = chrono::Utc::now().format("%Y%m%dT%H%M%S%.6fZ");
    Asides {
        legacy: legacy.join(format!("{LEGACY_DIRECTORY_PREFIX}{time}")),
        replaced: state.join(format!("{REPLACED_DIRECTORY_PREFIX}{time}")),
    }
}

fn create_parent(path: &Path, private: bool) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    let created = if private {
        ensure_state_directory(parent).map(|_| ())
    } else {
        crate::fs_security::ensure_directory_without_symlinks(parent).map(|_| ())
    };
    #[cfg(all(test, unix))]
    tests::resume::kill_point();
    created.map_err(|error| cannot_create(parent, &error))
}

fn move_error(source: &Path, destination: &Path, error: &io::Error) -> String {
    format!(
        "nib could not move {} to {}: {error}; check that you own both folders and may write to them; the entries moved so far are recorded and the next start resumes",
        source.display(),
        destination.display()
    )
}

/// Renames one entry of a migration, failing if `destination` exists.
fn move_entry(source: &Path, destination: &Path) -> Result<(), String> {
    #[cfg(test)]
    tests::interruption_point()?;
    #[cfg(all(test, unix))]
    tests::resume::kill_point();
    retry_sharing_violation(|| rename_no_replace(source, destination))
        .map_err(|error| move_error(source, destination, &error))?;
    #[cfg(all(test, unix))]
    tests::resume::kill_point();
    #[cfg(test)]
    tests::renamed()?;
    Ok(())
}

/// Renames `source` to `destination`, failing if `destination` exists.
fn rename_no_replace(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::ffi::OsStrExt;
        let from = std::ffi::CString::new(source.as_os_str().as_bytes())?;
        let to = std::ffi::CString::new(destination.as_os_str().as_bytes())?;
        // SAFETY: both paths are valid NUL-terminated strings for the call.
        let result = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if result == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EINVAL)) {
            return Err(error);
        }
    }
    // Without an atomic no-replace rename the check runs under the migration
    // lock, which every nib process of this version takes first.
    if fs::symlink_metadata(destination).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "the destination already exists",
        ));
    }
    fs::rename(source, destination)
}

fn cannot_read(path: &Path, error: &io::Error) -> String {
    format!(
        "cannot read {}: {error}; make sure you may read it and that everything above it is a folder, then start nib again",
        path.display()
    )
}

fn cannot_create(directory: &Path, error: &io::Error) -> String {
    needs_folder(
        directory,
        &format!("cannot create {}: {error}", directory.display()),
    )
}

fn needs_folder(directory: &Path, error: &str) -> String {
    format!(
        "{error}; make sure {} is a folder you can write to, not a file or a link, then start nib again",
        directory.display()
    )
}

fn exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(cannot_read(path, &error)),
    }
}

/// Whether both paths are regular files with the same bytes.
fn identical_files(first: &Path, second: &Path) -> Result<bool, String> {
    let regular = |path: &Path| {
        fs::symlink_metadata(path).is_ok_and(|metadata| {
            metadata.file_type().is_file() && metadata.len() <= MAX_COMPARED_FILE_BYTES
        })
    };
    if !regular(first) || !regular(second) {
        return Ok(false);
    }
    let read = |path: &Path| fs::read(path).map_err(|error| cannot_read(path, &error));
    Ok(read(first)? == read(second)?)
}

fn new_record(root: &Path, status: &str) -> StateRecord {
    StateRecord {
        version: STATE_RECORD_VERSION,
        status: status.to_string(),
        root: root.to_path_buf(),
        started_at: chrono::Utc::now().to_rfc3339(),
        completed_at: (status == "done").then(|| chrono::Utc::now().to_rfc3339()),
        moved: Vec::new(),
        kept: Vec::new(),
        imported: Vec::new(),
        not_imported: Vec::new(),
    }
}

fn read_record(path: &Path) -> Result<Option<StateRecord>, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(cannot_read(path, &error)),
    };
    if !metadata.file_type().is_file() || metadata.len() > MAX_STATE_RECORD_BYTES {
        return Err(format!(
            "nib's state record {} is not a regular file of at most {MAX_STATE_RECORD_BYTES} bytes",
            path.display()
        ));
    }
    let text = fs::read_to_string(path).map_err(|error| cannot_read(path, &error))?;
    let record: StateRecord = toml::from_str(&text)
        .map_err(|error| format!("nib's state record {} is invalid: {error}", path.display()))?;
    if record.version != STATE_RECORD_VERSION {
        return Err(format!(
            "nib's state record {} has unsupported version {}",
            path.display(),
            record.version
        ));
    }
    Ok(Some(record))
}

/// Writes the record atomically, owner-only.
fn write_record(path: &Path, record: &StateRecord) -> Result<(), String> {
    let text = toml::to_string_pretty(record)
        .map_err(|error| format!("cannot encode nib's state record: {error}"))?;
    write_private_file(path, text.as_bytes(), true)
}

/// Creates the user-home state directory of the folder at `project_root`
/// and records which folder it belongs to, so the worktrees nib creates in
/// it can be traced back to their project. Folders whose state stays in
/// their own `.nib` need no record.
pub(crate) fn ensure_state_identity(project_root: &Path) -> Result<(), String> {
    let root = project_root
        .canonicalize()
        .map_err(|error| format!("the project folder cannot be resolved: {error}"))?;
    let state = NibPaths::project_state(&root);
    if state.starts_with(NibPaths::project_dir(&root)) {
        return Ok(());
    }
    let state = ensure_state_directory(&state).map_err(|error| {
        format!(
            "nib's state directory {} is unusable: {error}",
            state.display()
        )
    })?;
    record_identity(&state, &root)
}

/// Records which folder the state directory belongs to, as the settings
/// directory of phase 2 does, unless the file exists.
fn record_identity(state: &Path, root: &Path) -> Result<(), String> {
    let path = state.join(PROJECT_IDENTITY_FILE);
    if exists(&path)? {
        return Ok(());
    }
    let mut identity = toml::Table::new();
    identity.insert("version".to_string(), 1.into());
    identity.insert("root".to_string(), root.display().to_string().into());
    let text = toml::to_string_pretty(&identity)
        .map_err(|error| format!("cannot encode {}: {error}", path.display()))?;
    write_private_file(&path, text.as_bytes(), false)
}

/// Writes `bytes` to `path` through a private temporary file; `replace`
/// selects whether an existing file is replaced or kept.
fn write_private_file(path: &Path, bytes: &[u8], replace: bool) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent", path.display()))?;
    let write = || -> io::Result<()> {
        let mut file = tempfile::Builder::new()
            .prefix(".nib-state-")
            .tempfile_in(parent)?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        if replace {
            file.persist(path).map_err(|error| error.error)?;
        } else {
            match file.persist_noclobber(path) {
                Ok(_) => {}
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.error),
            }
        }
        Ok(())
    };
    #[cfg(all(test, unix))]
    tests::resume::kill_point();
    write().map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    #[cfg(all(test, unix))]
    tests::resume::kill_point();
    sync_parent(path);
    Ok(())
}

fn sync_parent(path: &Path) {
    #[cfg(unix)]
    if let Some(parent) = path.parent() {
        let _ = fs::File::open(parent).and_then(|directory| directory.sync_all());
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[path = "state_migration_liveness.rs"]
mod liveness;

#[path = "state_migration_sessions.rs"]
mod sessions;

#[path = "state_relink.rs"]
pub mod relink;

#[cfg(test)]
#[path = "state_migration_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "store_relocation_tests.rs"]
mod store_relocation_tests;
