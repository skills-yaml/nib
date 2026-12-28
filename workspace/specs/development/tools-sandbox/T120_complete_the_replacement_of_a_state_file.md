# T120: Complete the Replacement of a State File

State: development
Primary Feature: tools-sandbox
Status Rationale: Active implementation on 2026-12-28 after a macOS CI failure of the 0.8.4 candidate and a reproduction on Linux; the defect is older than 0.8.4; member of patch 0.8.4 (nib-folder-name-fixes) without another bump; independent data-integrity review and integration remain pending.

## Problem and Outcome

nib replaces a state file in steps: it writes the new content to a temporary file, moves the old
file aside, publishes the new one and removes the old one. Some writers pass a check with a time
limit. This check was also made after the old file had been moved. When the limit expired there,
nib stopped, and the attempt to move the old file back stopped at the same check.

**Observed on Linux** at `cfcb80f`, with a check that expires at one call after the other while an
existing file is replaced:

| The check expires at call | State left behind | Next save |
| --- | --- | --- |
| 1 to 9 | old file complete | works |
| 10, 11, 12 | file missing; old content only in the `.previous` file | refused |
| 13, 14 | new file complete; the `.previous` file remains | refused |
| later | new file complete | works |

Creating a file that does not exist yet had no such position.

For a subagent record, the first state means that reading the subagent reports "not found" and
the list omits it, although its processes or worktree may still exist. No content is lost.

**How it was found:** the macOS CI run of pull request #99 failed in
`cancelling_a_subagent_that_needs_recovery_fails_and_names_it`, because the record was missing
after the cancellation. Cancelling such a subagent rewrites its record until the time limit, so
the limit can fall into a replacement. The same test, unchanged, failed with the same error on
Linux in 8 of 260 runs at `cfcb80f`. The exact point at which the CI run was interrupted is
inferred: its log does not list the folder's content.

From reading, `src/daemons/state/dir_atomic.rs` is the same in 0.3.1 and 0.8.3, so both have the
defect.

**Outcome:** a time limit can stop the replacement of a file only before the old file is moved.

## Scope

- `save_bytes_atomically_expected_with_all_hooks_guarded`: after the old file is moved, or a new
  file is published, the remaining steps finish. The last check still reports the expired limit.
- A failed publication moves the old file back also after the limit has expired. If that fails,
  the error says so.
- Every caller that passes such a check is reviewed for the case "error, but saved".

## Non-Goals

- Repairing files that are already in one of these states. This needs a separate spec.
- The deletion of state files, which has a similar gap (see Risks).
- Avoiding the repeated rewriting of an unchanged record during a cancellation.

## Acceptance Criteria

- **AC-1:** For every position at which the check can expire, an existing file is complete
  afterwards, with its old or its new content, no `.previous` file remains, and the next save works.
- **AC-2:** For every position, a file that did not exist is absent or complete afterwards, and the
  next save works.
- **AC-3:** An expired limit is still reported, and the error carries the receipt exactly when the
  new content was saved.
- **AC-4:** When publishing fails after the limit has expired, the old file is back in place.
- **AC-5:** A subagent can be read and listed after the limit expired during a change of its record.
- **AC-6:** The checks of file identity and the rule that nothing is overwritten are unchanged. The
  existing tests for expired limits, conflicts and crashes pass unchanged.

## Acceptance Evidence

- **AC-1, AC-2, AC-3:** `an_expired_guard_never_interrupts_the_replacement_of_a_file` failed before
  the change at calls 10 to 14 and passes now. `an_expired_guard_leaves_a_new_file_absent_or_complete`
  passed before and after.
- **AC-4:** `a_failed_publication_restores_the_old_file_after_the_guard_expired` (Linux and macOS)
  failed before and passes now.
- **AC-5:** `a_subagent_stays_visible_when_the_limit_expires_during_a_record_revision` failed before
  with "not found" and passes now. The test from the CI failure failed in 8 of 260 runs before
  the change and in none of 260 after it, on Linux. With 2 ms added to each folder sync it passed
  in all 260 runs, before and after, so that comparison shows nothing.
- **AC-6:** on Linux, single-threaded, the 847 library tests of the state, delegation, process,
  session, configuration and migration groups passed, one of them only after the `nib` program it
  starts had been built, and so did 64 integration tests. No existing test was changed.

## The Callers

After the old file has been moved, stopping protects nothing: the file would be missing, and a
second writer cannot be overwritten anyway, because publishing never replaces a file and the
identities are checked. So no check may stop the write from there on, and none needs to restore
the old file. The last check reports a lost authority or folder as before.

| Caller | The check tests | After "error, but saved" |
| --- | --- | --- |
| Subagent record, change (`part_06.rs`) | time | The caller continues with the saved file as its expected file; nothing is undone. |
| Subagent record, reconciliation and cancellation (`part_05.rs`, `part_07.rs`) | time | Reports the error. Every later attempt reads the record again. |
| First subagent record and handoff (`part_00.rs`) | time, two locks, records folder | First record: removed again by its receipt, or kept for recovery at the next start. Handoff: reads the record again and reports the error; the launch is cancelled. |
| Spawn preparation (`part_01.rs`) | time, two locks, records folder | The launch stops. The preparation file is kept, and the next start reconciles it. |
| Receipt of the offline lock migration (`part_07.rs`) | time, records folder | Tries once more with the file it then finds; after the limit it reports the error. |
| Configuration of a new worktree (`config/split_00.rs`) | time, the launch's authority | Only creates a file. The launch stops and removes its worktree, or leaves it for the next start. |
| New session of a launch (`session/split_02.rs`) | time, sessions folder, the launch's authority | Only creates a file. The launch stops; the preparation file names the planned session for the next start. |
| Session files with a time limit (`session/split_02.rs`) | time | Reports the error. The two writers, the audit events of subagents and of cancelled MCP requests, look for their identifier first, so a second attempt adds nothing. |
| Process scope, create and change (`process/split_00.rs`) | time | Reports the error. Later attempts read the record again and check its state. |
| Cleanup lease (`process/split_00.rs`) | time | Only creates a file. A later attempt takes over an equal, unlocked lease. |

This case existed before: the last check could already fail after a complete save. It is now the
only result of a limit that expires after the move. The table is from reading.

## Affected Areas

`src/daemons/state/dir_atomic.rs`, and tests in `src/daemons/state/test_part_0.rs` and
`src/tools/delegation/test_part_3.rs`.

## Implementation Plan

1. Add the tests that let the check expire at every call, and record which positions fail.
2. Stop asking the caller's check once the old file is moved or the new file is published, and
   always move the old file back when publishing fails.
3. Review every caller and the related functions.
4. Obtain independent data-integrity review and run the final gates, with CI on macOS and Windows.

## Validation Gates

- During development: the state, delegation, process, session, configuration and migration tests,
  `task check`, `task docs:check` and `task versions:check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.
- Independent review, because the change protects saved data.

## Risks and Compatibility

- **Longer than the limit:** a save can exceed its time limit by the remaining steps, which are a
  few file and folder syncs, while it holds its locks.
- **A crash is not covered:** when nib is killed between these steps, the states above can still
  occur.
- **Similar gap when a file is deleted**, from reading: `remove_file_if_matches_with_guard`
  (`src/daemons/state/split_00.rs`) renames the file before it removes it. If the limit expires in
  between, the renamed file remains. The file was meant to be deleted, and several stores finish
  the deletion later. Not every caller was checked. Not changed here.
- **Moving files back** (`restore_exact_previous_artifact_with_guard` and
  `restore_visible_file_no_replace_if_matches_with_guard`), from reading: if the limit expires
  after the move, the file is already back in place. No change needed.
- **Saved data:** no format change. **Rollback:** revert the change.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-folder-name-fixes | Compatible correction of saved state; joins the unreleased 0.8.4, which T105 applied, without another bump. |

## Memory Impact

Status: updated
Rationale: The rule that a check may stop the replacement of a state file only before the old file
is moved is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development after the macOS CI failure of pull request #99, and added
  to the open 0.8.4 reservation without another bump.
