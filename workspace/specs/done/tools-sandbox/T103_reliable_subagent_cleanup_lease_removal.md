# T103: Reliable Subagent Cleanup Lease Removal

**Status:** Done.
State: done
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge e12c14ad7220f138d8a3ababd7ce7a80a198acf9 via PR #96 on 2026-12-28, pinned to head 6ee56c6 with an identical tree; independently reviewed at ebcd7f6 for locking and data integrity; hosted Linux/macOS CI passed on that head, and CI run 52230970954 passed on Linux, macOS and Windows for the same commit; patch 0.8.3 (nib-subagent-cleanup-lease) applied once; AC-3 narrowed on 2026-12-28 to reading a subagent and met on Linux, macOS and Windows; listing is T106; development publication of 0.8.3 verified at e12c14a; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

CI run [52208986079](https://github.com/skills-yaml/nib/actions/runs/52208986079) at `035377b` failed on Linux in
`dropping_the_runtime_cannot_leave_a_spawned_record_running` with "failed to re-open
….cleanup.lease: No such file or directory".

nib keeps a cleanup lease for each running subagent. When the subagent has finished, its
supervisor removes that lease without the lock that all readers of the folder hold. A
reader that has just found the lease can then fail to open it. Effects:

- **Observed in tests:** reading a lease while it is removed fails with the CI error.
- **Observed in the real delegation flow**, on Linux, with a temporary pause that fixed the
  order of events: two subagents finished together. One was recorded as `failed` with
  `supervisor_result_lost_after_verified_cleanup`, and its summary was lost although its
  work was complete. Its worktree was kept.
- **From reading:** listing subagents, messaging one and merging one can fail once and
  work on a retry. On macOS and Windows the affected subagent would stay `running` with
  `recovery_required` (wrong, corrected below).
- **Correction of 2026-12-28:** the last sentence above was wrong. This code cannot start
  subagents on macOS and Windows, because `ProcessScopeBackend::production()` always refuses
  there. It can matter on those systems only for records created elsewhere or by an older
  version.
- **Addition of 2026-12-28:** while a subagent stays `running` with `recovery_required`,
  listing fails every time, not once, and cancelling it fails too. Reading it by its ID
  works. This was observed on Linux with a missing cleanup lease. See
  [T106](../../development/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md).

**Target outcome:** removing one subagent's lease never disturbs another operation, and a
finished subagent keeps its result when its lease cannot be removed in time.

## Scope

- Remove a cleanup lease only under the lock its readers hold.
- Keep the finished output when the lease cannot be removed, and remove a lease that was
  left behind when the finished subagent is next read.
- Use the saved scope record when saving it reports an error too late.
- Describe files that disappear during the check before an unfinished state move
  correctly (follow-up to
  [T099](../../done/architecture/T099_reliable_state_migration_resume.md)).

### Non-Goals

- Changing the lock time limit.
- Automatic recovery of a lost supervisor on macOS and Windows.
- Changing the format of saved results.
- Listing subagents while one of them needs recovery ([T106](../../development/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md)).

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A cleanup lease is not removed while another operation holds the store lock. | Tests for a finished and for a rejected launch, with a fixed order of events. |
| AC-2 | Reading, listing and finishing other subagents do not fail because a lease is being removed, and a subagent's finished output is not discarded because its cleanup lease cannot be removed in time. | Tests with a real supervised process, a scan during a removal and a busy lock; delegation tests with several subagents. |
| AC-3 | Reading a subagent whose lease is missing without proof of cleanup still reports that. Narrowed on 2026-12-28, see below. | Existing scope and delegation tests stay unchanged and pass; a test that reads such a subagent. |
| AC-4 | An interrupted removal can still be recovered. | Existing quarantine tests, with every assertion kept. |
| AC-5 | A lease left by a supervisor that has ended is removed when the finished subagent is next read, on every platform. A lease that is still held, or belongs to another run, is kept. | Portable scope and delegation tests. |
| AC-6 | If saving the completed scope reports an error after the record was saved, the saved record is used. | Unit test for a completed and an uncompleted scope. |
| AC-7 | The check before an unfinished state move does not ask the user to move a file that no longer exists, and does not count a file that disappeared as an ended process. | Tests with one disappearing file and with one in each check. |
| AC-8 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

**AC-3 was narrowed on 2026-12-28**, after the merge into `development`. It read "A lease
that is missing without proof of cleanup is still reported" and did not say by which
operation. The new test showed that listing subagents fails in this case instead of
reporting the subagent. That defect is older than this task, which did not change the code
concerned, and has its own spec, [T106](../../development/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md).

## Acceptance Evidence

Recorded 2026-12-28 against `6ee56c6d95b5209122b04b0f2bad40542bf0eb77`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954).

- **AC-1: met.** `a_cleanup_lease_cannot_disappear_while_the_store_lock_is_held` and
  `an_aborted_launch_lease_cannot_disappear_while_the_store_lock_is_held`.
- **AC-2: met.** The AC-1 tests show that no reader that holds the lock sees a lease
  disappear. `another_subagent_keeps_its_result_while_a_lease_is_removed`,
  `a_busy_store_lock_does_not_lose_a_finished_result` and
  `subagents_that_finish_together_keep_their_results` use real supervised processes and
  run on Linux only.
- **AC-3 as narrowed: met.**
  `an_unfinished_subagent_without_its_cleanup_lease_needs_recovery` was added after
  `6ee56c6`. It passed on Linux, macOS and Windows in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) of `e4670d9`. It reads a subagent twice, before and after its
  cleanup began: the subagent stays `running` with `recovery_required`, and its scope record
  is kept.
- **AC-4: met.** `cleanup_lease_final_delete_preserves_quarantine_after_deadline_expiry` and
  `launch_abort_lease_delete_preserves_quarantine_and_retries_with_fresh_deadline`, with
  every assertion kept.
- **AC-5: met.** `retiring_removes_a_lease_its_supervisor_left`,
  `retiring_keeps_a_lease_that_is_held_or_foreign` and
  `a_finished_subagent_with_a_leftover_lease_can_be_read_and_listed`.
- **AC-6: met.** `a_completion_saved_before_its_limit_is_used`.
- **AC-7: met.** `a_file_that_disappears_during_the_check_is_not_named_as_a_file_to_move`.
  For Windows, see the known limits.
- **AC-8: met.** `task verify` on Linux and the hosted run passed,
  including Windows. The
  revision delivered to `main` passed in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) on all three platforms.

## Test Evidence

Recorded 2026-12-28 on Linux, before review, except for the AC-3 test, which was added after
the merge:

- The tests for AC-1, AC-2 (a scan during a removal), AC-5, AC-6 and AC-7 failed without the
  fix and pass with it. For AC-6 and AC-7 the old behavior was put back for the failing run.
- The busy-lock test for AC-2 passed before this task, up to the check of its output. It
  failed when only the lock was added to the removal, which is why the finished output is
  now kept when the lease cannot be removed.
- In the real delegation flow, with the same temporary pause as under "Problem and
  Outcome", both subagents kept their summaries.
- The test for AC-3 passed without a product change. To show that it can fail, the code was
  changed temporarily in two ways, and the test failed both times. When the missing lease was
  ignored, no outcome was reported. When it was accepted for automatic recovery, the scope
  was marked complete with a proof of cleanup, and reading the subagent failed with an error.
- In the two quarantine tests for AC-4 the limit now also covers taking the lock, so it is
  longer; no assertion changed.

## Affected Areas

`src/sandbox/process/` (scope store, cleanup lease, supervisor), the tests of
`src/tools/delegation/`, `tests/delegation.rs`, `src/state_migration.rs`,
`src/state_migration_liveness.rs`, version files, and the records of T094 and T098 to T101.

## Implementation Plan

1. Reserve and apply patch 0.8.3.
2. Add the tests and record that they fail.
3. Remove the lease under the store lock.
4. Keep the finished output, remove leftover leases, and check the saved record.
5. Correct the text of the check before a state move.
6. Obtain independent review of locking and data integrity, then run the final gates.

## Validation Gates

- During development: the process, delegation and state migration tests; 50 repeats of the
  test that failed in CI; `task check`, `task docs:check`, `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes locking and data integrity.
- Windows Tests before main delivery; they do not run for `development`.

## Risks and Compatibility

- Lock order is unchanged: the subagent record lock, then the store lock. Removing a lease
  takes the store lock and never runs inside it.
- Known limits:
  - While one subagent needs recovery, for example because its cleanup lease is missing,
    listing subagents fails every time and that subagent cannot be cancelled. Reading a
    subagent by its ID works. This was observed on Linux. See [T106](../../development/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md).
  - If the scope cannot be marked complete within its time limit, for example because the
    lock stays busy, the output is still lost and the subagent is not recorded as
    completed.
  - If a supervisor is killed after cleanup but before it saves the outcome, the subagent
    is recorded as failed, as before. With a busy lock this window is up to 1 second
    longer.
  - An older nib that reads the same project cannot read a finished subagent whose lease
    was left behind until this version has removed the lease.
  - A supervisor of an older nib that is still running removes its lease without the lock.
  - On Windows, a file that is being deleted may report "access denied" instead of "not
    found". The check before an unfinished state move can then still show the older text
    that asks the user to move that file.
- Rollback: revert the change; no saved data format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-subagent-cleanup-lease | Compatible reliability fix; fresh 0.8.3 from published 0.8.2. |

## Memory Impact

Status: updated
Rationale: The rules for removing a cleanup lease and for keeping a finished output are
recorded in [workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development after CI run 52208986079 failed on Linux.
- **2026-12-28:** An independent review of locking and data integrity approved `ebcd7f6` without blocking
  findings.
- **2026-12-28:** Full CI run [52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954) (unmodified workflow) passed for `6ee56c6` on Linux,
  macOS and Windows with no failed test: 4,841 test results on Linux, where the suite runs
  more than once, 2,190 on macOS and 2,034 on Windows. `task verify` on `6ee56c6` passed on
  Linux: 2,240 tests, no failures.
- **2026-12-28:** PR [#96](https://github.com/skills-yaml/nib/pull/96) merged this task into `development` as
  `e12c14ad7220f138d8a3ababd7ce7a80a198acf9`. Moved to `test`.
- **2026-12-28:** AC-3 narrowed to reading a subagent and its test added, without a product
  change. Listing moved to T106. The statement about macOS and Windows under "Problem and
  Outcome" was corrected.
- **2026-12-28:** Verified that public `development-latest/nib-release.json` binds `0.8.3` to
  `e12c14ad7220f138d8a3ababd7ce7a80a198acf9` with all four native archives (Release Artifacts run
  [52246561205](https://github.com/skills-yaml/nib/actions/runs/52246561205), attempt 2). In attempt 1 the Apple Silicon build did not start,
  because GitHub had no free machine. Marked
  `nib-subagent-cleanup-lease` `released`.
- **2026-12-28:** CI at `e12c14a` after the merge is incomplete, because `macOS Tests` never
  started: GitHub had no free machine. This gives no macOS result, neither a pass nor a test
  failure, although GitHub shows both runs as failed.
  - Push run [52246561064](https://github.com/skills-yaml/nib/actions/runs/52246561064): Linux passed; macOS did not start in four attempts;
    Windows is skipped for pushes to `development`.
  - Run [52246569764](https://github.com/skills-yaml/nib/actions/runs/52246569764) for pull request
    [#85](https://github.com/skills-yaml/nib/pull/85) into `main`: Linux and Windows passed; macOS did
    not start.
  - The identical tree at `6ee56c6` passed on Linux, macOS and Windows in run 52230970954. The
    revision delivered to `main` still needs its own full pass.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`. AC-3 as narrowed
  and AC-8 are met on every platform.

## Integration Evidence

Revision: e12c14ad7220f138d8a3ababd7ce7a80a198acf9
Outcome: passed

PR [#96](https://github.com/skills-yaml/nib/pull/96) merged into shared `development` on 2026-12-28T07:17:45Z, pinned to
head `6ee56c6d95b5209122b04b0f2bad40542bf0eb77`. The merged tree is identical to that head. Pull request run [52239752152](https://github.com/skills-yaml/nib/actions/runs/52239752152) passed on
Linux and macOS; `Windows Tests` does not run for pull requests into `development`. It
passed in run [52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954) of the same commit. No second version bump was applied. Main delivery and publication are separate.

## Main Merge Evidence

Revision: bf76e8e47abd3d44a093daaca9019b58a0e44376
Outcome: passed

PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development` into shared `main` on
2026-12-28T11:01:15Z, pinned to head `e4670d9499de5f195b2d9eea6dc41fc5022b3394`. The merged
tree is identical to that head.

Full CI run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) passed
on that head with no failed test: 4,843 test results on Linux, where the suite runs more than
once, 2,191 on macOS and 2,035 on Windows. An independent final review approved the head
without blocking findings and also ran the full suite on Linux: 2,241 tests passed. The review
is recorded here, not on GitHub.

CI and the production build for the merge commit itself had not finished when this was
recorded; this evidence does not rely on them. Publication is tracked separately: a production
release needs the approval of the owner and is not part of this evidence.
