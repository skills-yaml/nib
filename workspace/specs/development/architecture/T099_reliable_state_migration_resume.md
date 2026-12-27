# T099: Reliable Resume of the Runtime State Move

State: development
Primary Feature: architecture

## Problem and Outcome

Follow-up to [T082](../../done/architecture/T082_user_home_runtime_state_and_sqlite_sessions.md)
and [T089](../../done/architecture/T089_long_lived_store_reresolve.md).

nib moves runtime state of older versions from `<project>/.nib` to the user home. If that
move stops partway, the next start creates new profile folders before it resumes. The
resumed move then treats those folders as conflicting state. Scheduled jobs, durable
tasks and managed skills can stay in `.nib`, unused. If the move stopped early, profile
memory can be left behind in the same way. The files are not deleted.

On Windows, a folder cannot be renamed while another process has it open, so a second
running nib can cause such a stop.

**Target outcome:** an interrupted move resumes completely, an avoidable interruption is
prevented, and affected projects are repaired when that is unambiguous.

## Scope

- Finish an unfinished move before profile folders are created.
- Replace an unused destination folder, keeping it aside.
- On Windows, postpone the move while its files or folders are open elsewhere.
- Name leftover profile entries in `nib doctor`.
- Make the migration tests portable to Windows.

### Non-Goals

- Merging two folders that both hold content.
- Detecting idle older nib processes on Linux or macOS.
- Changing the state record format, session import or project re-linking.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After an interruption at any rename, loading the profiles moves every remaining entry with unchanged content. | Interruption tests through `ProfileRegistry::load`. |
| AC-2 | A destination folder with only folders and zero-length files is kept aside and the legacy entry moves in. | Test with a destination made by the real task store. |
| AC-3 | When both places hold content, neither changes and `nib doctor` names the entry. | Migration and layout report tests. |
| AC-4 | On Windows, an open file or folder postpones a new move without changes; the move completes once it is closed. | Held-store test on Windows CI. |
| AC-5 | On Windows, an unfinished move with an open entry reports what to close, and finishes afterwards. | Windows-only test. |
| AC-6 | No step deletes user content or follows links. | Tests and independent review. |
| AC-7 | The user guide describes this, and the full gates pass, including Windows before main delivery. | `task docs:check`, `task verify` and hosted CI. |

## Affected Areas

`src/state_migration.rs`, `src/state_relink.rs`, `src/profile/mod.rs`, their tests,
`src/store_relocation_tests.rs`, `workspace/docs/user/guide.md`, and version files.

## Implementation Plan

1. Reserve and apply patch 0.8.2.
2. Add the resume test and record that it fails.
3. Resume before creating profile folders.
4. Add unused-folder handling and its recheck.
5. Add the Windows check before the first record.
6. Name leftovers in the layout report; make the tests portable.
7. Update the guide and records, obtain independent review, run the final gates.

## Validation Gates

- During development: `task test:store-reresolve`, focused `state_migration::` and
  `profile::` tests, `task test:doctor`, `task check`, `task docs:check`.
- Frozen candidate: `task verify`.
- Independent data-integrity review.
- Windows Tests before main delivery.

## Risks and Compatibility

- A recovered scheduled job that is overdue may run once.
- On Windows, state stays in the project for longer while another program has it open.
- Versions 0.6.0 to 0.8.1 can read the result; the record format is unchanged.
- Rollback: revert the change. Moved state stays valid.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-reliability-fixes | Compatible correction of the state move; 0.8.2 from published 0.8.1. |

## Memory Impact

Status: pending
Rationale: Record the resume order and unused-folder rule in decisions.md and changelog.md before done.

## Evidence and Lifecycle Events

- **2026-12-27:** Created in development after Windows CI run 52099482678 and source review.
