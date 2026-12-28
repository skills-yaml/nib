# T103: Reliable Subagent Cleanup Lease Removal

State: development
Primary Feature: tools-sandbox
Status Rationale: Active implementation on 2026-12-28 after a failed Linux test in CI run 52208986079; patch 0.8.3 (nib-subagent-cleanup-lease) applied once; independent review and integration remain pending.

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
  `recovery_required`.

**Target outcome:** removing one subagent's lease never disturbs another operation, and a
finished subagent keeps its result when its lease cannot be removed in time.

## Scope

- Remove a cleanup lease only under the lock its readers hold.
- Keep the finished output when the lease cannot be removed, and remove a lease that was
  left behind when the finished subagent is next read.
- Use the saved scope record when saving it reports an error too late.
- Describe files that disappear during the check before an unfinished state move
  correctly (follow-up to
  [T099](../../test/architecture/T099_reliable_state_migration_resume.md)).

### Non-Goals

- Changing the lock time limit.
- Automatic recovery of a lost supervisor on macOS and Windows.
- Changing the format of saved results.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A cleanup lease is not removed while another operation holds the store lock. | Tests for a finished and for a rejected launch, with a fixed order of events. |
| AC-2 | Reading, listing and finishing other subagents do not fail because a lease is being removed, and a subagent's finished output is not discarded because its cleanup lease cannot be removed in time. | Tests with a real supervised process, a scan during a removal and a busy lock; delegation tests with several subagents. |
| AC-3 | A lease that is missing without proof of cleanup is still reported. | Existing scope and delegation tests stay unchanged and pass. |
| AC-4 | An interrupted removal can still be recovered. | Existing quarantine tests, with every assertion kept. |
| AC-5 | A lease left by a supervisor that has ended is removed when the finished subagent is next read, on every platform. A lease that is still held, or belongs to another run, is kept. | Portable scope and delegation tests. |
| AC-6 | If saving the completed scope reports an error after the record was saved, the saved record is used. | Unit test for a completed and an uncompleted scope. |
| AC-7 | The check before an unfinished state move does not ask the user to move a file that no longer exists, and does not count a file that disappeared as an ended process. | Tests with one disappearing file and with one in each check. |
| AC-8 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Test Evidence

Recorded 2026-12-28 on Linux, before review:

- The tests for AC-1, AC-2 (a scan during a removal), AC-5, AC-6 and AC-7 failed without the
  fix and pass with it. For AC-6 and AC-7 the old behavior was put back for the failing run.
- The busy-lock test for AC-2 passed before this task, up to the check of its output. It
  failed when only the lock was added to the removal, which is why the finished output is
  now kept when the lease cannot be removed.
- In the real delegation flow, with the same temporary pause as under "Problem and
  Outcome", both subagents kept their summaries.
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
  - If the scope cannot be marked complete within its time limit, for example because the
    lock stays busy, the output is still lost and the subagent is not recorded as
    completed.
  - If a supervisor is killed after cleanup but before it saves the outcome, the subagent
    is recorded as failed, as before. With a busy lock this window is up to 1 second
    longer.
  - An older nib that reads the same project cannot read a finished subagent whose lease
    was left behind until this version has removed the lease.
  - A supervisor of an older nib that is still running removes its lease without the lock.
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
