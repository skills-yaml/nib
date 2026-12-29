# T120: Complete the Replacement of a State File

State: test
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge f50e4b908e1246092a9f68c83ca01874b6869566 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; data-integrity review approved the second revision at 693faeb; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; it ships with a known block after a failed start in a large repository, which T123 covers; main delivery remains pending.

## Problem and Outcome

nib replaces a state file in steps: it writes the new content to a temporary file, moves the old
file aside, publishes the new one and removes the old one. Some writers pass a check with a time
limit. This check was also made after the old file had been moved. When the limit expired there,
nib stopped, and the attempt to move the old file back stopped at the same check.

**Observed on Linux** at `cfcb80f`, with a check that expires at one call after the other while an
existing file is replaced:

| The check expires at call | State left behind | Next save |
| --- | --- | --- |
| 1 to 9 | old file complete; at call 4 also an empty temporary file, at calls 5 to 8 a complete one | works for the same file; see below for call 4 |
| 10, 11, 12 | file missing; old content only in the `.previous` file | refused |
| 13, 14 | new file complete; the `.previous` file remains | refused |
| later | new file complete | works |

Creating a file that does not exist yet had no such position.

For a subagent record, calls 10 to 12 mean that reading the subagent reports "not found" and that
listing the subagents of the project fails with "invalid filename", because of the `.previous`
file. Its processes or worktree may still exist. No content is lost.

**Found by the first review:** the empty temporary file of call 4 blocked every process scope of
the project. Loading a scope, preparing another one and listing the subagents failed with "EOF
while parsing a value". The first tests missed it, because they only repeated the same save.

**Observed on Linux** at `ce22974`, with a check that expires at one call after the other, followed
by a different operation of the same project:

| Interrupted operation | The check expires at call | What failed afterwards |
| --- | --- | --- |
| Replace or create a process scope, create a cleanup lease | 4 | every scope operation tried, and the subagent list |
| Prepare the session folder of a launch | 8, 9 | the cleanup: the identity marker is empty |
| Remove a planned session folder | 10 to 12, 18 to 20 | a renamed marker or anchor remains |
| Remove a prepared session, two ways | 6 to 8 and 13 to 15; 7 to 9 and 14 to 16 | a renamed marker or anchor remains |
| Create a session file (profile with its own state folder) | 6 | the cleanup: the temporary file is empty |
| Remove a worktree | 19, 20 of 28 | the next cleanup fails once; the one after it works |
| First use of the subagents folder | after the folder is created | the subagent list; the message asks to remove the folder by hand |

The cleanup runs before subagents are listed or started, so an error in it stops both.

**How it was found:** the macOS CI run of pull request #99 failed in
`cancelling_a_subagent_that_needs_recovery_fails_and_names_it`, because the record was missing
after the cancellation. Cancelling such a subagent rewrites its record until the time limit, so
the limit can fall into a replacement. The same test, unchanged, failed with the same error on
Linux in 8 of 260 runs at `cfcb80f`. The exact point at which the CI run was interrupted is
inferred: its log does not list the folder's content.

From reading, `src/daemons/state/dir_atomic.rs` is the same in 0.3.1 and 0.8.3, so both have the
defect.

**Outcome:** a time limit can stop the replacement of a file only before the old file is moved, and
an expired limit does not block other operations of the project, except in the case named under
Risks.

## Scope

- `save_bytes_atomically_expected_with_all_hooks_guarded`: after the old file is moved, or a new
  file is published, the remaining steps finish. The last check still reports the expired limit.
- A failed publication moves the old file back also after the limit has expired. If that fails,
  the error says so.
- Every caller that passes such a check is reviewed for the case "error, but saved".
- **Temporary files of process scopes and cleanup leases:** nib removes an unlocked one that is not
  one complete JSON value, because a writer publishes only complete, synced JSON. A complete one is
  handled as before.
- **Temporary file of a planned session:** the cleanup removes an unlocked one that holds only the
  beginning of the planned content, if the session itself does not exist.
- **Identity marker of the session folder:** nib creates and fills it, and deletes it and its
  anchor, without asking the check in between.
- **First use of the subagents folder:** the same for the folder and its receipt.
- **Worktree cleanup:** it accepts that an interrupted cleanup had already removed everything, if
  the saved proof for exactly this worktree says so.

## Non-Goals

- Repairing files that are already in one of these states. This needs a separate spec.
- The shared deletion of state files, which keeps its behaviour (see Risks).
- States that remain when nib is killed ([T123](../../backlog/tools-sandbox/T123_recover_state_left_by_an_interrupted_operation.md)).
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
- **AC-6:** The checks of file identity and the rule that nothing is overwritten are unchanged, and
  the shared deletion of state files keeps its behaviour. The existing tests for expired limits,
  conflicts and crashes pass unchanged.
- **AC-7:** After the check expires at any call of the operations in the second table, other
  operations of the same project work.
- **AC-8:** A locked, unknown or oversized temporary file that was refused before is still refused
  and kept.

## Acceptance Evidence

Recorded 2026-12-28 against `68575023c60901e90d3189de9db2e77b9d7d482e`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083).
`a_failed_publication_restores_the_old_file_after_the_guard_expired` does not exist on Windows. The
comparisons and single runs below were made on Linux before the merge. `task verify` passed on Linux with
2,296 tests.

- **AC-1, AC-2, AC-3:** `an_expired_guard_never_interrupts_the_replacement_of_a_file` failed before
  the change at calls 10 to 14 and passes now. `an_expired_guard_leaves_a_new_file_absent_or_complete`
  passed before and after.
- **AC-4:** `a_failed_publication_restores_the_old_file_after_the_guard_expired` (Linux and macOS)
  failed before and passes now.
- **AC-5:** `a_subagent_stays_visible_when_the_limit_expires_during_a_record_revision` failed before
  with "not found" and passes now. The test from the CI failure failed in 8 of 260 runs before
  the change and in none of 260 after it, on Linux. With 2 ms added to each folder sync it passed
  in all 260 runs, before and after, so that comparison shows nothing.
  The review repeated the comparison: 4 of 260 runs failed before the change, one of them because
  of the empty temporary file, and none after it. With real time limits, 3 of its 600 runs of a
  scope change left the scopes unusable at `ce22974`.
- **AC-6:** on Linux, single-threaded, the 870 library tests of the state, delegation, process,
  worktree, session, configuration and migration groups passed, one of them only when it was
  started where it finds the `nib` program, and so did 84 integration tests. No existing test was
  changed.
- **AC-7:** the tests in the four `expiry_tests.rs` files let the check expire at every call, or in
  the last 12 calls of the worktree cleanup, and then do something else. Those for the rows of the
  second table failed before the change and pass now.
- **AC-7, a whole launch, run once and not part of the test suite:** the start of a subagent with a
  check that expires at one call after the other, then a list and another start. In three
  variants with 271 to 288 positions each, listing failed before the change at 2 or 3 of them (empty
  identity marker, empty session file) and at none after it. At 32 more positions per variant, late
  in the start, listing failed only while the cancelled start still held its lease; it worked again
  after 0.13 to 0.31 seconds, and this is unchanged.
- **AC-7, creating a worktree, also run once:** none of the 49 positions blocked, before the change
  or after it, in both ways to create one.
- **AC-8:** `a_complete_unknown_or_oversized_temporary_file_is_kept_and_refused`,
  `a_locked_incomplete_temporary_file_is_kept` and
  `a_session_temporary_file_with_other_content_is_kept`. A complete temporary scope with a higher
  version but today's fields was already removed before this change, and still is.
- The message for a failed restore whose file is back in place is checked by reading only.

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

`src/daemons/state/dir_atomic.rs`, `src/daemons/state/split_00.rs` (one function is now used by
tests only), `src/sandbox/process/split_02.rs`, `src/sandbox/worktree/lifecycle.rs`,
`src/session/split_00.rs`, `src/session/split_02.rs` and `src/tools/delegation/part_06b.rs`. Tests
in `src/daemons/state/test_part_0.rs`, `src/tools/delegation/test_part_3.rs` and an
`expiry_tests.rs` in the process, worktree, session and delegation folders.

## Implementation Plan

1. Add the tests that let the check expire at every call, and record which positions fail.
2. Stop asking the caller's check once the old file is moved or the new file is published, and
   always move the old file back when publishing fails.
3. Review every caller and the related functions.
4. Let the check expire at every call of the related operations, run a different operation
   afterwards, and fix what blocks.
5. Obtain independent data-integrity review and run the final gates, with CI on macOS and Windows.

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
- **Not fixed: an expired limit while a worktree is deleted.** nib renames the worktree folder or
  its Git registration before it deletes the content. If the limit ends in between, every later
  cleanup refuses the renamed folder, and listing and starting subagents in that project fails from
  then on.
  - **Trigger:** the start of a subagent fails, or nib is killed, after its worktree is created and
    before it is handed over. The next list or start then deletes the worktree, with a fixed limit
    of 3 seconds. Starts that succeed are not affected; one with 40,000 files worked.
  - **It depends on the size of the repository.** After the trigger, a large repository is blocked
    nearly every time. Measured with the production limit on one Linux machine, with small files on
    a local disk:

    | Files | Unoptimized build | Optimized build |
    | --- | --- | --- |
    | 10,000 | works | works |
    | 20,000 | blocked | works, right at the limit (3.02 s) |
    | 40,000 | blocked | blocked |

    A slower disk is expected to block with fewer files. In a whole run with 20,000 files, the first
    list failed after 3 seconds, and so did the next three.
  - In a small repository, limits chosen to end during the deletion also caused it: 2 of 100 runs
    with limits from 0 to 99 ms, and 13 of 100 from 35 to 55 ms. These numbers show only that the
    gap exists, not how often it is hit.
  - A renamed and possibly half deleted folder remains. From reading, it holds no work of a
    subagent, because this worktree was never handed to one. Files that somebody else put there are
    deleted without a check. Without
    [T124](T124_keep_the_work_of_an_ended_subagent.md), this cleanup could also delete the worktree
    of a subagent that had ended; T124 names the cases that remain.
  - It is older than this change, and existing tests require that such a folder is kept. 0.8.4 ships
    with it, and [T123](../../backlog/tools-sandbox/T123_recover_state_left_by_an_interrupted_operation.md)
    follows next.
- **Second known block, also older and not fixed: an interrupted start.** If nib is killed or paused at
  the end of a subagent start, every later list and start in the project fails until one file is
  moved by hand. It does not depend on the size of the repository. 0.8.4 ships with it too, and
  [T125](../../backlog/tools-sandbox/T125_interrupted_start_blocks_subagents.md) records it.
- **An expired limit while a state file is deleted:** `remove_file_if_matches_with_guard`
  (`src/daemons/state/split_00.rs`) renames the file before it removes it, and the renamed file can
  remain. From reading in the review, owner leases, subagent records, preparation files, session
  files, process scopes and cleanup leases finish this deletion later. The review tested the anchor
  of a daemon lock. The marker and anchor of the session folder were not finished later, and are
  fixed here.
- **A removed temporary file:** the rule for process scopes looks only at the content. It runs under
  the lock of the store and skips a file that a writer has locked.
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
- **2026-12-28:** The first independent review confirmed the replacement at `ce22974` and requested
  changes: an expiry just after the temporary file is created blocked all process scopes of the
  project. The second revision fixes this and the other positions in the second table.
- **2026-12-28:** The second independent review approved the revision at `693faeb` and measured the
  remaining worktree block in large repositories. Decision: 0.8.4 ships with this block documented,
  and T123 comes next.
- **2026-12-28:** The final 0.8.4 candidate `6857502` was approved after independent review.
  PR [#99](https://github.com/skills-yaml/nib/pull/99) merged it into `development` as `f50e4b9`. Moved
  to `test`. No second version bump.
- **2026-12-28:** Release Artifacts run
  [52404856147](https://github.com/skills-yaml/nib/actions/runs/52404856147) published 0.8.4 as
  `development-latest` from `f50e4b9`. In attempt 2 GitHub refused one request (HTTP 422, "Reference
  update failed") and the script rolled back; attempt 3 published. That the refusal was a one-off is
  inferred. All four checksums match `nib-release.json`, and the published Linux program reports 0.8.4.
  The CI run of `development` at `f50e4b9`,
  [52404856074](https://github.com/skills-yaml/nib/actions/runs/52404856074), had not finished when this
  was recorded; this evidence does not rely on it.

## Integration Evidence

Revision: f50e4b908e1246092a9f68c83ca01874b6869566
Outcome: passed

PR [#99](https://github.com/skills-yaml/nib/pull/99) merged into shared `development` on
2026-12-28T23:04:40Z, pinned to head `68575023c60901e90d3189de9db2e77b9d7d482e`. The merged tree is identical
to that head. Pull request run
[52387397702](https://github.com/skills-yaml/nib/actions/runs/52387397702) passed on Linux and macOS;
`Windows Tests` does not run for pull requests into `development`. It passed in the full run
[52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083) of the same commit, together with
Linux (4,953 test results, where the suite runs twice) and macOS (2,246); Windows had 2,089. Main delivery is
separate.
