# T125: An Interrupted Start Blocks Every List and Start

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

**Priority: high.** Planned together with
[T123](T123_recover_state_left_by_an_interrupted_operation.md).

If nib is killed or paused at the end of a subagent start, every later list and start of subagents
in that project fails, also after a restart. No work is lost: in the usual case the subagent never
started, and the block deletes nothing.

**Reproduced** on Linux on 2026-12-28 in the review of
[T124](../../development/tools-sandbox/T124_keep_the_work_of_an_ended_subagent.md), with real
processes and debug builds. A tracer stopped or killed nib at chosen file operations. The result was
the same with and without T124. Both triggers were later reproduced with the published 0.8.3.

| Trigger | Result | Message |
| --- | --- | --- |
| nib is **killed** after it saved the `HandoffProven` phase and before the subagent starts | 15 of 39 kill points blocked | "terminal subagent handoff has no exact persisted process authority" |
| nib is **paused** for more than 5 seconds, between about the registration of the supervisor and the saved commit of the handoff | blocked at nearly every point tried | "subagent record does not exactly match preparation intent" |

- **How likely:** the time from saving `HandoffProven` to the saved commit was 13 to 27 ms in 6
  starts. The window for a pause is longer and ends within about 230 ms after the process scope file
  appears.
- **The limit of 5 seconds applies in normal use.** From reading, every stall of several seconds there
  can lead to the same block, for example a very slow disk or an overloaded computer. nib does not have
  to be paused on purpose. A CI run of T124 probably had such a stall: two tests of interrupted starts ran
  out of time. That is inferred, and it did not show this block.
- **Once also after the launch:** nib was paused later, and the subagent had already run and was
  cancelled. Its work was kept, but list and start were blocked.

**Repair by hand, tried on Linux for both triggers:** close nib and move
`subagents/.preparations/<id>.json` in nib's state folder of the project to another place. List and
start then work. The message for the pause names the id; the one for the kill names nothing. The user
guide describes the steps; see
[T122](../../development/documentation/T122_guide_for_the_upgrade_from_0_3.md).

**Cause:**

- **Pause:** `src/tools/delegation/part_05.rs` replaces the result of the record with
  `ownership_reconciliation` and drops the receipt of the worktree and the handoff. The comparison
  of the record with the preparation file then refuses.
- **Kill, from reading:** the record is still `running` and its scope is `Complete`. nib does not use
  the proof in the scope that the launch was stopped before it began.

**Target outcome:** after an interrupted start, subagents can be listed and started without a repair
by hand. nib deletes a worktree only with a proof that its subagent never started.

## Scope

- **Pause:** keep the internal fields when `part_05.rs` replaces the result, with
  `preserve_spawn_internal_authority`, as the other places do. The review tried this in a copy: all
  4 pause points tried then recovered by themselves.
- **Kill:** for a `running` record with a `Complete` scope, use the scope's own proof that the launch
  was stopped. Not tried.
- **A committed handoff without a scope is always kept,** also when the record is still `running`:
  drop that condition in `spawn_handoff_ran_without_scope`. This should close the first exception
  named in T124. Not tried; an existing test requires that no `running` record remains after such a
  kill, so the record must still end.
- **A missing record with a leftover `.nib-subagent-*.previous-*` file:** restore the record or
  refuse, instead of deleting the worktree. In the review, 3 of 39 kill points left a missing record.
  The worktree was then removed, new starts worked, and every later list failed with "subagent
  record has an invalid filename".
  A separate spec covers the recovery of such files in general; both must agree.
- **A test with a real `ownership_reconciliation` record,** as nib writes it.

### Non-Goals

- Large worktrees whose deletion does not finish (T123).
- Bringing back deleted worktrees.

## Open Question

How can a user remove an ended subagent from the list, with its worktree and branch? nib has no
command for it: `manage_subagents` offers list, get, cancel and terminate, and cancel refuses an
ended subagent. This applies to every failed subagent. nib accepts at most 10,000 records. It is not
part of this scope and needs a decision first.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After nib is killed at any point of a start, subagents can be listed and started. | Test with real kills at every point; it fails before the change. |
| AC-2 | The same after a pause longer than the limit. | Test with an expired limit at every point; it fails before the change. |
| AC-3 | An ended subagent that ran keeps its record, answer, worktree and branch in all these cases. | The tests of T124, and one with a real `ownership_reconciliation` record. |
| AC-4 | A committed handoff without a scope never leads to a deletion, whatever the status of the record. | Test with a `running` record and a file that is not committed. |
| AC-5 | A missing record with its earlier version still present never leads to a deletion. | Test with a file that is not committed. |
| AC-6 | A subagent that provably never started is still removed completely. | Test with the record that a real interrupted start writes. |
| AC-7 | A project that is already blocked recovers at the next list or start. | Test with both states, written by the code before the change. |

## Affected Areas

`src/tools/delegation/part_01.rs`, `src/tools/delegation/part_01b.rs`,
`src/tools/delegation/part_05.rs` and their tests.

## Implementation Plan

1. Write the failing tests for both triggers.
2. Keep the internal fields in `part_05.rs`, and use the proof of the scope for the kill.
3. Close the two exceptions named in T124.
4. Agree with T123 on the order, and reserve and apply a patch version.
5. Obtain independent data-integrity review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the delegation, process and worktree tests, `tests/delegation.rs`, and
  `task check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.
- Independent review, because the change decides about the deletion of work.

## Risks

- **Deleting too much:** resolving the block lets nib delete worktrees that it refuses today. Without
  a proof that the subagent never started, it must keep them.
- **Not tried:** macOS and Windows.
- **Rollback:** revert the change; no saved format changes are planned.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the independent review of T124. No code change or version
  reservation.
- **2026-12-28:** Both blocks and the repair were tried on Linux with the published 0.8.3, and the repair
  was added to the user guide with T122.
- **2026-12-28:** The examples of a stall were corrected. Only a stopped nib process was tried.
