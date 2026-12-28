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

#[cfg(test)]
thread_local! {
    /// Runs after a folder is listed and before its files are opened.
    pub(super) static AFTER_LISTING: std::cell::Cell<Option<fn(&Path)>> =
        const { std::cell::Cell::new(None) };
}

/// A listed file was gone when it was opened. That does not show that its
/// process has ended: a running nib moves a record aside while it writes it.
struct Disappeared;

type Scan = Result<Option<String>, Disappeared>;

/// Runs `scan` on the entries of `directory`, and once more if one disappears.
fn scan_twice(directory: &Path, scan: impl Fn(Vec<PathBuf>) -> Scan) -> Option<String> {
    for _ in 0..2 {
        let paths = match directory_paths(directory) {
            Ok(paths) => paths,
            Err(reason) => return Some(reason),
        };
        #[cfg(test)]
        if let Some(hook) = AFTER_LISTING.get() {
            hook(directory);
        }
        if let Ok(found) = scan(paths) {
            return found;
        }
    }
    Some(format!(
        "files in {} changed while nib checked them, so another nib is probably running",
        directory.display()
    ))
}

/// The first process that `check` finds.
fn first_running(paths: &[PathBuf], check: impl Fn(&Path) -> Scan) -> Scan {
    for path in paths {
        let found = check(path)?;
        if found.is_some() {
            return Ok(found);
        }
    }
    Ok(None)
}

fn open_listed(path: &Path) -> Result<io::Result<fs::File>, Disappeared> {
    match open_no_follow(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Disappeared),
        opened => Ok(opened),
    }
}

/// The nib process that still holds a subagent owner lease in `directory`.
pub(super) fn running_owner(directory: &Path) -> Option<String> {
    scan_twice(directory, |paths| first_running(&paths, owner_lease))
}

fn owner_lease(path: &Path) -> Scan {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_lease = name.ends_with(OWNER_LEASE_SUFFIX)
        || name.ends_with(".quarantine")
            && OWNER_LEASE_QUARANTINES
                .iter()
                .any(|prefix| name.starts_with(prefix));
    if !is_lease {
        return Ok(Some(unverifiable(path, "unknown file")));
    }
    Ok(match open_listed(path)?.map(|file| file.try_lock()) {
        // The owner has ended.
        Ok(Ok(())) => None,
        Ok(Err(fs::TryLockError::WouldBlock)) => {
            Some(format!("a running nib owns subagents ({})", path.display()))
        }
        Ok(Err(fs::TryLockError::Error(error))) | Err(error) => Some(unverifiable(path, error)),
    })
}

/// The managed process recorded in `directory` that still runs.
pub(super) fn running_scope(directory: &Path) -> Option<String> {
    scan_twice(directory, |paths| {
        // The records name the process, so they are checked before the leases.
        let (records, others): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && !is_temporary(path)
        });
        match first_running(&records, recorded_process)? {
            Some(running) => Ok(Some(running)),
            None => first_running(&others, cleanup_lease),
        }
    })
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

fn recorded_process(path: &Path) -> Scan {
    let record = open_listed(path)?
        .map_err(|error| error.to_string())
        .and_then(|file| {
            crate::sandbox::process::read_bounded_json::<ProcessScopeRecord>(&file, path)
        })
        .and_then(|record| {
            crate::sandbox::process::validate_record(&record)?;
            Ok(record)
        });
    Ok(match record {
        Ok(record) if record.status == ProcessScopeStatus::Complete => None,
        Ok(record) => running_process(&record, path),
        Err(error) => Some(unverifiable(path, error)),
    })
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

fn cleanup_lease(path: &Path) -> Scan {
    if is_temporary(path) {
        return Ok(None);
    }
    if !path.to_string_lossy().ends_with(CLEANUP_LEASE_SUFFIX) {
        return Ok(Some(unverifiable(path, "unknown file")));
    }
    Ok(
        match open_listed(path)?.map(|file| try_cleanup_lease_lock(&file)) {
            Ok(Ok(())) => None,
            Ok(Err(fs::TryLockError::WouldBlock)) => Some(format!(
                "a running nib still ends a command ({})",
                path.display()
            )),
            Ok(Err(fs::TryLockError::Error(error))) | Err(error) => Some(unverifiable(path, error)),
        },
    )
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
