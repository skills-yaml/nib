use super::{Profile, ProfileError};
use crate::session::memory::MemoryStoreData;
use crate::session::Session;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MIGRATION_VERSION: u32 = 1;
const MARKER_FILE: &str = ".legacy-state-migration-v1.json";
const MAX_LEGACY_SESSION_FILES: usize = 10_000;
const MAX_LEGACY_SESSION_BYTES: u64 = 64 * 1024 * 1024;
const MAX_LEGACY_SESSION_AGGREGATE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_LEGACY_MEMORY_BYTES: u64 = 8 * 1024 * 1024;
const MAX_MIGRATION_MARKER_BYTES: u64 = 64 * 1024;

#[derive(Debug, Serialize, Deserialize)]
struct MigrationMarker {
    version: u32,
    profile_id: String,
    session_count: usize,
    memory_copied: bool,
}

struct CopyCandidate {
    source: PathBuf,
    destination: PathBuf,
    bytes: Vec<u8>,
}

/// Copies the sessions and memory from before profiles into `profile`, once.
/// `state_dirs` are the state directories of every configured profile.
pub(super) fn migrate_legacy_state(
    base: &Path,
    profile: &Profile,
    state_dirs: &[PathBuf],
) -> Result<(), ProfileError> {
    profile.ensure_state_dirs()?;
    let marker_path = profile.state_dir().join(MARKER_FILE);
    if path_exists(&marker_path)? {
        validate_marker(&marker_path, profile.id())?;
        return Ok(());
    }

    let base = base.canonicalize()?;
    let legacy_state = crate::paths::NibPaths::project_dir(&base);
    let mut candidates = legacy_session_candidates(&legacy_state, profile)?;
    let memory = match legacy_memory_candidate(&legacy_state, profile)? {
        Some(memory) => Some(memory),
        None => moved_memory_candidate(&base, profile, state_dirs)?,
    };
    let memory_copied = memory.is_some();
    candidates.extend(memory);

    // A profile whose sessions live in the session database (T082 phase 4)
    // receives the legacy sessions as rows instead of files.
    let database = crate::session::StoreDatabase::for_sessions_dir(profile.sessions_dir())
        .map_err(migration_error)?;
    let (session_rows, files): (Vec<CopyCandidate>, Vec<CopyCandidate>) =
        candidates.into_iter().partition(|candidate| {
            database.is_some() && candidate.destination.parent() == Some(profile.sessions_dir())
        });
    let mut rows = Vec::with_capacity(session_rows.len());
    if let Some(store) = &database {
        for candidate in session_rows {
            let session: Session = serde_json::from_slice(&candidate.bytes).map_err(|error| {
                migration_error(format!(
                    "failed to parse legacy session {}: {error}",
                    candidate.source.display()
                ))
            })?;
            let sha256 = sha256_hex(&candidate.bytes);
            if store
                .database
                .import_status(&store.scope, &session, &sha256)
                .map_err(|error| migration_error(error.to_string()))?
                == crate::session::database::ImportOutcome::Conflict
            {
                return Err(migration_error(format!(
                    "migration conflict: the session database holds a different session {} than legacy source {}",
                    session.id,
                    candidate.source.display()
                )));
            }
            rows.push((candidate.source, session, sha256));
        }
    }

    // Detect every conflict before copying anything. A previous interrupted migration
    // may have left identical complete files, which are safe to resume.
    for candidate in &files {
        validate_existing_destination(candidate)?;
    }
    for candidate in &files {
        atomic_create_or_verify(candidate)?;
    }
    if let Some(store) = &database {
        for (source, session, sha256) in &rows {
            store
                .database
                .import(
                    &store.scope,
                    session,
                    source,
                    sha256,
                    std::time::SystemTime::now(),
                )
                .map_err(|error| migration_error(error.to_string()))?;
        }
    }
    let session_count = files.len() - usize::from(memory_copied) + rows.len();

    let marker = MigrationMarker {
        version: MIGRATION_VERSION,
        profile_id: profile.id().to_string(),
        session_count,
        memory_copied,
    };
    let marker_bytes = serde_json::to_vec_pretty(&marker)
        .map_err(|error| migration_error(format!("failed to serialize marker: {error}")))?;
    let _ = atomic_create_bytes(&marker_path, &marker_bytes)?;
    validate_marker(&marker_path, profile.id())
}

#[expect(clippy::too_many_lines, reason = "legacy function recorded by T044")]
fn legacy_session_candidates(
    legacy_state: &Path,
    profile: &Profile,
) -> Result<Vec<CopyCandidate>, ProfileError> {
    let source_dir = legacy_state.join("sessions");
    let metadata = match fs::symlink_metadata(&source_dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(migration_error(format!(
            "legacy sessions path must be a local directory: {}",
            source_dir.display()
        )));
    }
    crate::fs_security::verify_directory_without_symlinks(&source_dir)?;
    ensure_legacy_path_is_local(legacy_state, &source_dir, "legacy sessions")?;

    let mut sources = Vec::new();
    for entry in fs::read_dir(&source_dir)? {
        let path = entry?.path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        if sources.len() >= MAX_LEGACY_SESSION_FILES {
            return Err(migration_error(format!(
                "legacy sessions exceed the {MAX_LEGACY_SESSION_FILES}-file migration limit"
            )));
        }
        sources.push(path);
    }
    sources.sort();

    let mut candidates = Vec::with_capacity(sources.len());
    let mut aggregate_bytes = 0u64;
    for source in sources {
        let file_name = source
            .file_name()
            .ok_or_else(|| migration_error("legacy session has no file name"))?
            .to_os_string();
        let expected_id = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|id| !id.is_empty())
            .ok_or_else(|| {
                migration_error(format!(
                    "legacy session has an invalid file name: {}",
                    source.display()
                ))
            })?;
        let bytes = read_bounded_regular_file(&source, MAX_LEGACY_SESSION_BYTES, "legacy session")?;
        let source_bytes = bytes.len() as u64;
        aggregate_bytes = aggregate_bytes
            .checked_add(source_bytes)
            .ok_or_else(|| migration_error("legacy session aggregate size overflow"))?;
        if aggregate_bytes > MAX_LEGACY_SESSION_AGGREGATE_BYTES {
            return Err(migration_error(format!(
                "legacy sessions exceed the {MAX_LEGACY_SESSION_AGGREGATE_BYTES}-byte aggregate migration limit"
            )));
        }
        let raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|error| {
            migration_error(format!(
                "failed to parse legacy session {}: {error}",
                source.display()
            ))
        })?;
        let needs_index_migration = raw
            .get("messages")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .chain(
                raw.get("events")
                    .and_then(serde_json::Value::as_array)
                    .into_iter()
                    .flatten(),
            )
            .any(|entry| entry.get("index").is_none());
        let mut session: Session = serde_json::from_slice(&bytes).map_err(|error| {
            migration_error(format!(
                "failed to parse legacy session {}: {error}",
                source.display()
            ))
        })?;
        if session.id != expected_id {
            return Err(migration_error(format!(
                "legacy session file {} contains id {}",
                source.display(),
                session.id
            )));
        }
        // Pre-profile sessions did not persist message/event indices. Serde fills
        // those fields with zero, so normalize their legacy order before applying
        // the current invariants and writing the migrated representation.
        if needs_index_migration {
            for (index, message) in session.messages.iter_mut().enumerate() {
                message.index = index;
            }
            for (index, event) in session.events.iter_mut().enumerate() {
                event.index = index;
            }
        }
        session.validate().map_err(|error| {
            migration_error(format!(
                "legacy session {} is invalid: {error}",
                source.display()
            ))
        })?;
        let migrated_bytes = if needs_index_migration {
            serde_json::to_vec_pretty(&session).map_err(|error| {
                migration_error(format!(
                    "failed to serialize legacy session {}: {error}",
                    source.display()
                ))
            })?
        } else {
            bytes
        };
        if migrated_bytes.len() as u64 > MAX_LEGACY_SESSION_BYTES {
            return Err(migration_error(format!(
                "migrated session {} exceeds the {MAX_LEGACY_SESSION_BYTES}-byte limit",
                source.display()
            )));
        }
        aggregate_bytes = aggregate_bytes
            .checked_sub(source_bytes)
            .and_then(|bytes| bytes.checked_add(migrated_bytes.len() as u64))
            .ok_or_else(|| migration_error("legacy session aggregate size overflow"))?;
        if aggregate_bytes > MAX_LEGACY_SESSION_AGGREGATE_BYTES {
            return Err(migration_error(format!(
                "migrated sessions exceed the {MAX_LEGACY_SESSION_AGGREGATE_BYTES}-byte aggregate migration limit"
            )));
        }
        candidates.push(CopyCandidate {
            source,
            destination: profile.sessions_dir().join(file_name),
            bytes: migrated_bytes,
        });
    }
    Ok(candidates)
}

fn legacy_memory_candidate(
    legacy_state: &Path,
    profile: &Profile,
) -> Result<Option<CopyCandidate>, ProfileError> {
    let source = legacy_state.join("memory.json");
    match fs::symlink_metadata(&source) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    let bytes = read_bounded_regular_file(&source, MAX_LEGACY_MEMORY_BYTES, "legacy memory")?;
    ensure_legacy_path_is_local(legacy_state, &source, "legacy memory")?;
    serde_json::from_slice::<MemoryStoreData>(&bytes).map_err(|error| {
        migration_error(format!(
            "failed to parse legacy memory {}: {error}",
            source.display()
        ))
    })?;
    Ok(Some(CopyCandidate {
        source,
        destination: profile.memory_path().to_path_buf(),
        bytes,
    }))
}

/// The state directory in the user home, resolved like the project path is;
/// none while the state is in the project.
fn moved_state(base: &Path) -> Result<Option<PathBuf>, ProfileError> {
    let state = crate::paths::NibPaths::project_state(base);
    if state == crate::paths::NibPaths::project_dir(base) {
        return Ok(None);
    }
    match state.canonicalize() {
        Ok(state) => Ok(Some(state)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The project memory from before profiles, when the state move took it to the
/// user home first: the folder was another project's profile root (T099). Only
/// the first profile migration of the folder uses it, so a later default
/// profile does not start with older memory.
fn moved_memory_candidate(
    base: &Path,
    profile: &Profile,
    state_dirs: &[PathBuf],
) -> Result<Option<CopyCandidate>, ProfileError> {
    let Some(state) = moved_state(base)? else {
        return Ok(None);
    };
    if !migration_markers(base, &state, state_dirs).is_empty() {
        return Ok(None);
    }
    match legacy_memory_candidate(&state, profile) {
        // Memory the profile already has is the user's.
        Ok(candidate) => {
            Ok(candidate.filter(|candidate| validate_existing_destination(candidate).is_ok()))
        }
        Err(_) if !matches!(path_exists(profile.memory_path()), Ok(false)) => Ok(None),
        Err(error) => {
            let reason = match error {
                ProfileError::Migration(reason) => reason,
                error => error.to_string(),
            };
            Err(migration_error(format!(
                "nib cannot use the older project memory {}: {reason}. Move that file to a folder outside {}, then start nib again",
                state.join("memory.json").display(),
                state.display()
            )))
        }
    }
}

/// The profile migration markers of the folder, without "state moved" ones.
/// A path that cannot be inspected counts as one: it may be a marker, so no
/// older memory is copied, and nib still starts.
fn migration_markers(base: &Path, state: &Path, state_dirs: &[PathBuf]) -> Vec<PathBuf> {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    let absent = |error: &std::io::Error| matches!(error.kind(), NotFound | NotADirectory);
    let mut directories = state_dirs.to_vec();
    let mut markers = Vec::new();
    for parent in [
        state.to_path_buf(),
        crate::paths::NibPaths::project_dir(base),
    ] {
        let profiles = parent.join("profiles");
        let entries = fs::read_dir(&profiles)
            .and_then(|entries| entries.collect::<std::io::Result<Vec<_>>>());
        match entries {
            Ok(entries) => directories.extend(entries.iter().map(fs::DirEntry::path)),
            Err(error) if absent(&error) => {}
            Err(error) => {
                tracing::warn!("cannot read {}: {error}", profiles.display());
                markers.push(profiles);
            }
        }
    }
    for directory in directories {
        let marker = directory.join(MARKER_FILE);
        match fs::symlink_metadata(&marker) {
            Ok(_) if crate::state_migration::is_moved_marker(&marker) => {}
            Ok(_) => markers.push(marker),
            Err(error) if absent(&error) => {}
            Err(error) => {
                tracing::warn!("cannot inspect {}: {error}", marker.display());
                markers.push(marker);
            }
        }
    }
    markers
}

/// The moved project memory from before profiles that no profile migration of
/// the folder copied, and where `profile` keeps its memory.
pub(super) fn unused_project_memory(
    base: &Path,
    profile: &Profile,
    state_dirs: &[PathBuf],
) -> Option<(PathBuf, PathBuf)> {
    let base = base.canonicalize().ok()?;
    let state = moved_state(&base).ok()??;
    let candidate = legacy_memory_candidate(&state, profile).ok()??;
    let memory: MemoryStoreData = serde_json::from_slice(&candidate.bytes).ok()?;
    if memory.environment.is_empty() && memory.user.is_empty() {
        return None;
    }
    let markers = migration_markers(&base, &state, state_dirs);
    let taken = markers.iter().any(|path| {
        read_bounded_regular_file(path, MAX_MIGRATION_MARKER_BYTES, "migration marker")
            .ok()
            .and_then(|bytes| serde_json::from_slice::<MigrationMarker>(&bytes).ok())
            // An unreadable marker proves nothing, so nothing is claimed.
            .is_none_or(|marker| marker.memory_copied)
    });
    // Named as the other paths of the report are.
    let older = crate::paths::NibPaths::project_state(&base).join("memory.json");
    (!markers.is_empty() && !taken).then_some((older, candidate.destination))
}

fn validate_existing_destination(candidate: &CopyCandidate) -> Result<(), ProfileError> {
    let metadata = match fs::symlink_metadata(&candidate.destination) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(migration_error(format!(
            "migration destination must be a regular file: {}",
            candidate.destination.display()
        )));
    }
    if metadata.len() != candidate.bytes.len() as u64 {
        return Err(migration_error(format!(
            "migration conflict: {} differs from legacy source {}",
            candidate.destination.display(),
            candidate.source.display()
        )));
    }
    let existing = read_bounded_regular_file(
        &candidate.destination,
        candidate.bytes.len() as u64,
        "migration destination",
    )?;
    if existing != candidate.bytes {
        return Err(migration_error(format!(
            "migration conflict: {} differs from legacy source {}",
            candidate.destination.display(),
            candidate.source.display()
        )));
    }
    Ok(())
}

fn atomic_create_or_verify(candidate: &CopyCandidate) -> Result<(), ProfileError> {
    if atomic_create_bytes(&candidate.destination, &candidate.bytes)? {
        Ok(())
    } else {
        validate_existing_destination(candidate)
    }
}

fn atomic_create_bytes(path: &Path, bytes: &[u8]) -> Result<bool, ProfileError> {
    let parent = path.parent().ok_or_else(|| {
        migration_error(format!(
            "migration destination has no parent: {}",
            path.display()
        ))
    })?;
    crate::fs_security::ensure_directory_without_symlinks(parent)?;
    let mut temporary = tempfile::Builder::new()
        .prefix(".nib-migration-")
        .suffix(".tmp")
        .tempfile_in(parent)?;
    temporary.write_all(bytes)?;
    temporary.as_file_mut().sync_all()?;
    match temporary.persist_noclobber(path) {
        Ok(_) => {
            sync_parent_directory(parent)?;
            Ok(true)
        }
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(error) => Err(error.error.into()),
    }
}

fn validate_marker(path: &Path, profile_id: &str) -> Result<(), ProfileError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(migration_error(format!(
            "migration marker must be a regular file: {}",
            path.display()
        )));
    }
    let marker_bytes =
        read_bounded_regular_file(path, MAX_MIGRATION_MARKER_BYTES, "migration marker")?;
    let marker: MigrationMarker = serde_json::from_slice(&marker_bytes).map_err(|error| {
        migration_error(format!(
            "failed to parse migration marker {}: {error}",
            path.display()
        ))
    })?;
    if marker.version != MIGRATION_VERSION || marker.profile_id != profile_id {
        return Err(migration_error(format!(
            "migration marker {} does not match version {MIGRATION_VERSION} and profile {profile_id}",
            path.display()
        )));
    }
    Ok(())
}

fn read_bounded_regular_file(
    path: &Path,
    max_bytes: u64,
    label: &str,
) -> Result<Vec<u8>, ProfileError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(migration_error(format!(
            "{label} must be a regular file: {}",
            path.display()
        )));
    }
    if metadata.len() > max_bytes {
        return Err(migration_error(format!(
            "{label} {} exceeds the {max_bytes}-byte limit",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        crate::fs_security::verify_directory_without_symlinks(parent)?;
    }
    let file = fs::File::open(path)?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.is_file() || opened_metadata.len() > max_bytes {
        return Err(migration_error(format!(
            "{label} {} exceeds the {max_bytes}-byte limit or is not a regular file",
            path.display()
        )));
    }
    let mut bytes = Vec::with_capacity(opened_metadata.len() as usize);
    file.take(max_bytes + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > max_bytes {
        return Err(migration_error(format!(
            "{label} {} exceeds the {max_bytes}-byte limit",
            path.display()
        )));
    }
    let post_metadata = fs::symlink_metadata(path)?;
    if post_metadata.file_type().is_symlink()
        || !post_metadata.is_file()
        || post_metadata.len() > max_bytes
    {
        return Err(migration_error(format!(
            "{label} {} changed or exceeds the {max_bytes}-byte limit",
            path.display()
        )));
    }
    if let Some(parent) = path.parent() {
        crate::fs_security::verify_directory_without_symlinks(parent)?;
    }
    Ok(bytes)
}

fn ensure_legacy_path_is_local(
    legacy_state: &Path,
    path: &Path,
    label: &str,
) -> Result<(), ProfileError> {
    let project_root = legacy_state
        .parent()
        .ok_or_else(|| migration_error("legacy state has no project parent"))?;
    let canonical = path.canonicalize()?;
    if !canonical.starts_with(project_root) {
        return Err(migration_error(format!(
            "{label} path escapes the project: {}",
            path.display()
        )));
    }
    Ok(())
}

fn path_exists(path: &Path) -> Result<bool, ProfileError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn migration_error(message: impl Into<String>) -> ProfileError {
    ProfileError::Migration(message.into())
}

#[cfg(unix)]
fn sync_parent_directory(parent: &Path) -> Result<(), ProfileError> {
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn sync_parent_directory(_parent: &Path) -> Result<(), ProfileError> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProfilesConfig;
    use crate::profile::ProfileRegistry;
    use tempfile::tempdir;

    /// Where the state migration kept a pre-profile session file of the
    /// project at `root`: `.nib/legacy-<time>/sessions/sessions/<name>`.
    fn kept_pre_profile_session(root: &Path, name: &str) -> PathBuf {
        let copies: Vec<PathBuf> = fs::read_dir(root.join(".nib"))
            .expect("project .nib")
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("legacy-"))
            .map(|entry| entry.path())
            .collect();
        assert_eq!(copies.len(), 1, "{copies:?}");
        copies[0].join("sessions/sessions").join(name)
    }

    #[test]
    fn migrates_legacy_state_once_without_removing_sources() {
        let root = tempdir().expect("root");
        let legacy_sessions = root.path().join(".nib/sessions");
        fs::create_dir_all(&legacy_sessions).expect("legacy sessions");
        let legacy_session = valid_session("legacy", "original");
        let legacy_session_path = legacy_sessions.join("legacy.json");
        fs::write(&legacy_session_path, &legacy_session).expect("legacy session");
        let legacy_memory = br#"{
  "environment": {"build": "task test"},
  "user": {"style": "concise"}
}"#;
        let legacy_memory_path = root.path().join(".nib/memory.json");
        fs::write(&legacy_memory_path, legacy_memory).expect("legacy memory");

        let registry = ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect("migrate legacy state");
        let profile = registry.default_profile();
        // The project's sessions live in the session database (T082 phase 4).
        let store = crate::session::SessionStore::at_dir(profile.sessions_dir().to_path_buf());
        assert!(store.database.is_some());
        let original: Session = serde_json::from_slice(&legacy_session).expect("legacy JSON");
        assert_eq!(store.load("legacy").expect("migrated session"), original);
        assert_eq!(
            fs::read(profile.memory_path()).expect("migrated memory"),
            legacy_memory
        );
        // The source is kept in the legacy copy once imported (T082).
        assert!(!legacy_session_path.exists());
        let legacy_session_path = kept_pre_profile_session(root.path(), "legacy.json");
        assert_eq!(
            fs::read(&legacy_session_path).expect("preserved session"),
            legacy_session
        );
        // The legacy project memory moved with the runtime state (T082).
        assert_eq!(
            fs::read(crate::paths::NibPaths::project_state(root.path()).join("memory.json"))
                .expect("preserved memory"),
            legacy_memory
        );
        let marker_path = profile.state_dir().join(MARKER_FILE);
        validate_marker(&marker_path, profile.id()).expect("durable marker");

        let changed_legacy = valid_session("legacy", "changed after migration");
        fs::write(&legacy_session_path, changed_legacy).expect("change legacy source");
        ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect("marker makes migration one-time");
        assert_eq!(store.load("legacy").expect("unchanged session"), original);
    }

    #[test]
    fn migration_rejects_destination_conflicts_without_copying() {
        let root = tempdir().expect("root");
        let legacy_sessions = root.path().join(".nib/sessions");
        let destination_sessions = root.path().join(".nib/profiles/default/sessions");
        fs::create_dir_all(&legacy_sessions).expect("legacy sessions");
        fs::create_dir_all(&destination_sessions).expect("destination sessions");
        let legacy_session = valid_session("conflict", "legacy");
        let destination_session = valid_session("conflict", "profile");
        fs::write(legacy_sessions.join("conflict.json"), &legacy_session).expect("legacy session");
        let destination_path = destination_sessions.join("conflict.json");
        fs::write(&destination_path, &destination_session).expect("profile session");
        let legacy_memory_path = root.path().join(".nib/memory.json");
        fs::write(&legacy_memory_path, br#"{"environment":{"key":"value"}}"#)
            .expect("legacy memory");

        let error = ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect_err("conflict must fail closed")
            .to_string();
        assert!(error.contains("migration conflict"), "{error}");
        assert_eq!(
            fs::read(&destination_path).expect("preserved destination"),
            destination_session
        );
        assert_eq!(
            fs::read(legacy_sessions.join("conflict.json")).expect("preserved source"),
            legacy_session
        );
        assert!(!root
            .path()
            .join(".nib/profiles/default/memory.json")
            .exists());
        assert!(!root
            .path()
            .join(".nib/profiles/default")
            .join(MARKER_FILE)
            .exists());
    }

    #[test]
    fn migration_validates_every_session_before_copying_or_marking() {
        let root = tempdir().expect("root");
        let legacy_sessions = root.path().join(".nib/sessions");
        fs::create_dir_all(&legacy_sessions).expect("legacy sessions");
        fs::write(
            legacy_sessions.join("a-valid.json"),
            valid_session("a-valid", "valid"),
        )
        .expect("valid legacy session");
        fs::write(
            legacy_sessions.join("z-invalid.json"),
            br#"{
  "id": "z-invalid",
  "messages": [
    {"index": 0, "role": "user", "content": "one"},
    {"index": 1, "role": "tool", "content": "tool without assistant authority"}
  ]
}"#,
        )
        .expect("invalid legacy session");

        let error = ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect_err("invalid role sequence must stop migration")
            .to_string();
        assert!(error.contains("role transition"), "{error}");
        let profile_state = root.path().join(".nib/profiles/default");
        assert!(!profile_state.join("sessions/a-valid.json").exists());
        assert!(!profile_state.join(MARKER_FILE).exists());
        assert!(legacy_sessions.join("a-valid.json").exists());
        assert!(legacy_sessions.join("z-invalid.json").exists());
    }

    #[test]
    fn migration_normalizes_pre_index_session_messages() {
        let root = tempdir().expect("root");
        let legacy_sessions = root.path().join(".nib/sessions");
        fs::create_dir_all(&legacy_sessions).expect("legacy sessions");
        let source = br#"{
  "id": "pre-index",
  "messages": [
    {"role": "user", "content": "question"},
    {"role": "assistant", "content": "answer"}
  ],
  "tool_calls": []
}"#;
        let source_path = legacy_sessions.join("pre-index.json");
        fs::write(&source_path, source).expect("legacy session");

        let registry = ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect("migrate pre-index state");
        let store = crate::session::SessionStore::at_dir(
            registry.default_profile().sessions_dir().to_path_buf(),
        );
        let migrated = store.load("pre-index").expect("read migrated session");

        migrated.validate().expect("strict current invariants");
        assert_eq!(migrated.messages[0].index, 0);
        assert_eq!(migrated.messages[1].index, 1);
        assert!(!source_path.exists());
        assert_eq!(
            fs::read(kept_pre_profile_session(root.path(), "pre-index.json"))
                .expect("preserved source"),
            source
        );
    }

    #[test]
    fn migration_rejects_oversized_legacy_state_without_copying() {
        let root = tempdir().expect("root");
        let legacy_sessions = root.path().join(".nib/sessions");
        fs::create_dir_all(&legacy_sessions).expect("legacy sessions");
        let source = legacy_sessions.join("oversized.json");
        fs::File::create(&source)
            .and_then(|file| file.set_len(MAX_LEGACY_SESSION_BYTES + 1))
            .expect("oversized sparse session");

        let error = ProfileRegistry::load(root.path(), &ProfilesConfig::default())
            .expect_err("oversized state must fail closed")
            .to_string();

        assert!(error.contains("exceeds"), "{error}");
        assert!(source.exists(), "legacy source remains intact");
        assert!(!root
            .path()
            .join(".nib/profiles/default/sessions/oversized.json")
            .exists());
        assert!(!root
            .path()
            .join(".nib/profiles/default")
            .join(MARKER_FILE)
            .exists());
    }

    fn valid_session(id: &str, content: &str) -> Vec<u8> {
        serde_json::to_vec_pretty(&serde_json::json!({
            "id": id,
            "messages": [{"index": 0, "role": "user", "content": content}],
            "tool_calls": []
        }))
        .expect("serialize session")
    }
}
