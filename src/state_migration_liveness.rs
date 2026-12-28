//! T099: whether the processes that own the leases and process records of a
//! state folder still run. Used for a folder nib no longer runs in, where
//! nothing removes the entries of processes that were killed.

use super::sessions::open_no_follow;
use crate::sandbox::process::{
    try_cleanup_lease_lock, ProcessScopeRecord, ProcessScopeStatus, CLEANUP_LEASE_SUFFIX,
};
use crate::tools::delegation::OWNER_LEASE_SUFFIX;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// What an interrupted deletion of a lease leaves in the lease folder. The
/// file is still the lease, so its lock still tells whether the owner lives.
const OWNER_LEASE_QUARANTINES: [&str; 2] = [
    ".nib-subagent-owner-visible-delete-",
    ".nib-subagent-owner-create-visible-delete-",
];

/// The nib process that still holds a subagent owner lease in `directory`.
pub(super) fn running_owner(directory: &Path) -> Option<String> {
    let paths = match directory_paths(directory) {
        Ok(paths) => paths,
        Err(reason) => return Some(reason),
    };
    paths.into_iter().find_map(|path| {
        let name = path.file_name()?.to_string_lossy().into_owned();
        let is_lease = name.ends_with(OWNER_LEASE_SUFFIX)
            || name.ends_with(".quarantine")
                && OWNER_LEASE_QUARANTINES
                    .iter()
                    .any(|prefix| name.starts_with(prefix));
        if !is_lease {
            return Some(unverifiable(&path, "unknown file"));
        }
        match open_no_follow(&path).map(|file| file.try_lock()) {
            // The owner has ended.
            Ok(Ok(())) => None,
            Ok(Err(fs::TryLockError::WouldBlock)) => {
                Some(format!("a running nib owns subagents ({})", path.display()))
            }
            Ok(Err(fs::TryLockError::Error(error))) | Err(error) => {
                Some(unverifiable(&path, error))
            }
        }
    })
}

/// The managed process recorded in `directory` that still runs.
pub(super) fn running_scope(directory: &Path) -> Option<String> {
    let paths = match directory_paths(directory) {
        Ok(paths) => paths,
        Err(reason) => return Some(reason),
    };
    // The records name the process, so they are checked before the leases.
    let (records, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|path| {
        path.extension()
            .is_some_and(|extension| extension == "json")
            && !is_temporary(path)
    });
    records
        .iter()
        .find_map(|path| recorded_process(path))
        .or_else(|| others.iter().find_map(|path| cleanup_lease(path)))
}

/// A lock, or what an interrupted write or deletion of a record leaves. It
/// names no process of its own.
fn is_temporary(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    name.starts_with('.')
        && (name.ends_with(".lock")
            || name.starts_with(".nib-daemon-")
            || name.starts_with(".nib-process-"))
}

fn recorded_process(path: &Path) -> Option<String> {
    let record = open_no_follow(path)
        .map_err(|error| error.to_string())
        .and_then(|file| {
            crate::sandbox::process::read_bounded_json::<ProcessScopeRecord>(&file, path)
        })
        .and_then(|record| {
            crate::sandbox::process::validate_record(&record)?;
            Ok(record)
        });
    match record {
        Ok(record) if record.status == ProcessScopeStatus::Complete => None,
        Ok(record) => running_process(&record, path),
        Err(error) => Some(unverifiable(path, error)),
    }
}

#[cfg(target_os = "linux")]
fn running_process(record: &ProcessScopeRecord, path: &Path) -> Option<String> {
    [
        Some(&record.owner),
        record.supervisor.as_ref(),
        record.direct_child.as_ref(),
    ]
    .into_iter()
    .flatten()
    .find_map(|identity| {
        match crate::sandbox::process::linux_identity_still_matches(identity) {
            Ok(false) => None,
            Ok(true) => Some(format!(
                "nib process {} still manages a command ({})",
                identity.pid,
                path.display()
            )),
            Err(error) => Some(unverifiable(path, error)),
        }
    })
}

/// nib supervises commands on Linux only, so nothing here can tell.
#[cfg(not(target_os = "linux"))]
fn running_process(_record: &ProcessScopeRecord, path: &Path) -> Option<String> {
    Some(unverifiable(path, "a command it records has not ended"))
}

fn cleanup_lease(path: &Path) -> Option<String> {
    if is_temporary(path) {
        return None;
    }
    if !path.to_string_lossy().ends_with(CLEANUP_LEASE_SUFFIX) {
        return Some(unverifiable(path, "unknown file"));
    }
    match open_no_follow(path).map(|file| try_cleanup_lease_lock(&file)) {
        Ok(Ok(())) => None,
        Ok(Err(fs::TryLockError::WouldBlock)) => Some(format!(
            "a running nib still ends a command ({})",
            path.display()
        )),
        Ok(Err(fs::TryLockError::Error(error))) | Err(error) => Some(unverifiable(path, error)),
    }
}

fn unverifiable(path: &Path, why: impl std::fmt::Display) -> String {
    format!(
        "nib cannot tell whether {} is still in use ({why}); make sure no nib runs in this project, then move that file to a folder outside .nib",
        path.display()
    )
}

fn unreadable(directory: &Path, error: &io::Error) -> String {
    format!(
        "nib cannot read {} ({error}), so it cannot tell whether another nib still runs; make it a folder you can read, then start nib again",
        directory.display()
    )
}

/// The entries of `directory`, sorted; none if it does not exist.
fn directory_paths(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        entries => entries.map_err(|error| unreadable(directory, &error))?,
    };
    let mut paths = entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<Vec<PathBuf>>>()
        .map_err(|error| unreadable(directory, &error))?;
    paths.sort();
    Ok(paths)
}
