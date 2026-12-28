# T124: Keep the Work of an Ended Subagent

State: test
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge f50e4b908e1246092a9f68c83ca01874b6869566 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; data-integrity review approved 13decd8; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; an older block after an interrupted start is recorded as T125; main delivery remains pending.

## Problem and Outcome

While nib starts a subagent, it keeps a preparation file. If a start is interrupted, the next
start, read or list of subagents uses this file to finish the start or to remove what it left:
record, worktree and branch. To decide, nib checked whether the subagent had run. It took a missing process
scope as "never ran". The scope is also removed after a subagent has run and ended.

If the preparation file outlives its subagent, the next list therefore deletes the record with
the answer, the worktree and the branch. It reports nothing.

**Reproduced on Linux** at `693faeb` with real processes and the mock model. Another process
watched the start and acted after the subagent was launched, but before the preparation file was
removed:

| What happened to nib | The subagent | The next list, before the change |
| --- | --- | --- |
| paused for about 7 seconds, then continued | `completed`, with its answer | everything deleted |
| killed | `failed`, interrupted | everything deleted |
| its folder for preparation files was read-only | `cancelled`, because the start failed | everything deleted |

In the first case the start reports an error, because its time limit has passed, but the subagent
finishes. The other two lose the record of an interrupted subagent, not finished work.

**What is lost,** tried with a file added by hand to the worktree of a completed subagent:

- **Not committed:** the file is gone. `git fsck` and the reflog do not know it.
- **Committed on the subagent's branch:** the worktree folder is deleted. The branch, the commit
  and the record stay, but every later list or read of a subagent in the project fails with
  "failed to reconcile prepared worktree".

A spawned subagent is refused every tool that changes files. The usual loss is its answer and its
session, and changes that somebody else made in the worktree.

**How likely:** the preparation file was still there for 8 to 19 ms after the launch, in 12 starts
of a debug build. nib must be interrupted in this window, or fail to remove the file. A kill or
restart later, while the subagent runs, does not lead here.

**Older versions:** the same three cases delete the same on Linux with the sources of 0.8.3
(`e4670d9`) and of `cfcb80f`, which does not contain T120. T120 therefore did not cause it. From
reading, 0.3.1 decides in the same way.

**Outcome:** a missing process scope is no longer a proof that a subagent never ran. A subagent
whose record has ended keeps its record, worktree and branch, unless the record proves that it
never started.

## Scope

- `spawn_handoff_has_execution_evidence`: without a scope, the ended record decides. A proof of a
  finished cleanup means "ran". A proof that the launch was stopped before it began means "never
  ran". Without either proof, a record with a committed handoff counts as "ran".
- `reconcile_spawn_preparations` does not ask for a proof if there is neither a scope nor a proof.
- In these cases only the preparation file is removed.

### Non-Goals

- Bringing back what was deleted before.
- A record that is still `running` without a scope. It is treated as before: as never started. nib
  removes the scope of a subagent that ran only after its record has ended.
- The deletion of a worktree that is interrupted; see
  [T123](../../backlog/tools-sandbox/T123_recover_state_left_by_an_interrupted_operation.md).
- Stopping the subagent after a start that failed at its last step.

## Acceptance Criteria

| ID | Observable criterion | Evidence |
| --- | --- | --- |
| AC-1 | An ended subagent that ran keeps its record, its answer, its worktree with changes that are not committed, and its branch. The preparation file is removed, and listing twice gives the same result. | `a_leftover_preparation_keeps_the_work_of_a_subagent_that_ran`; it fails before the change. |
| AC-2 | The same holds for a commit on its branch, and the list does not fail. | The same test. |
| AC-3 | The same holds for an ended record without any proof. | The same test. |
| AC-4 | A subagent whose record still has its handoff and proves that it never started is removed completely, as before. This does not cover a real interrupted start whose record has lost the handoff; see Risks. | `a_leftover_preparation_of_a_subagent_that_never_started_is_removed`; it passes before and after. |
| AC-5 | Interrupted starts are reconciled as before. | The existing delegation tests. Only time limits of some of them changed later; see the events below. |
| AC-6 | The three cases of the table keep the record, worktree and branch. | Run once with real processes; not part of the test suite, because it depends on timing. |
| AC-7 | The full gates pass, including macOS and Windows before main delivery. | `task verify` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-28 against `68575023c60901e90d3189de9db2e77b9d7d482e`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083).

- **AC-1, AC-2, AC-3: met.** `a_leftover_preparation_keeps_the_work_of_a_subagent_that_ran`.
- **AC-4: met.** `a_leftover_preparation_of_a_subagent_that_never_started_is_removed`.
- **AC-5: met.** The delegation tests.
- **AC-6: met on Linux only.** The runs with real processes, repeated by the independent review.
- **AC-7: met.** `task verify` passed on Linux with 2,296 tests, and run [52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083)
  passed on Linux, macOS and Windows. The revision delivered to `main` still needs its own full pass.

## Affected Areas

`src/tools/delegation/part_01.rs`, `src/tools/delegation/part_01b.rs` and
`src/tools/delegation/handoff_tests.rs`. For the time limits of existing tests: `part_00.rs`,
`part_05.rs`, `part_06b.rs`, `test_part_0.rs` and `test_part_1.rs` in the same folder.

## Implementation Plan

1. Reproduce the loss with real processes, and write the failing tests.
2. Let the ended record decide when the scope is missing.
3. Join the open 0.8.4 reservation, obtain independent review and run the final gates.

## Validation Gates

- During development: the delegation tests, `task check`, `task docs:check` and
  `task versions:check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.
- Independent review, because the change decides about the deletion of work.

## Risks and Compatibility

- **More is kept:** a subagent that was interrupted or cancelled during its start now stays in the
  list, with its worktree. Before, it disappeared. nib has no command to remove it from the list;
  that already applies to every failed subagent. nib accepts at most 10,000 records.
- **Not fixed: an interrupted start can block subagents.** If nib is killed after it saved the
  `HandoffProven` phase and before the subagent starts, or is paused for more than 5 seconds
  shortly before that, every later list and start in the project fails. A pause after the launch
  also led to it once: the subagent's work was kept, but list and start were blocked. This is the
  same without T124, and no work is lost.
  - **Repair, tried on Linux:** close nib and move `subagents/.preparations/<id>.json` in nib's
    state folder of the project to another place. List and start then work.
  - [T125](../../backlog/tools-sandbox/T125_interrupted_start_blocks_subagents.md) records the messages, the cause and
    the correction.
- **Two exceptions still delete work that is not committed, without a warning.** The review built
  both by hand, each with a leftover preparation file:
  - **A `running` record without a scope.** From reading, this happens only if somebody changes nib's
    files, because nib removes a scope only after the ended record is saved.
  - **A missing record.** While the scope exists, nib refuses to delete once the subagent may have
    run. From reading, finished work is lost only if somebody deletes the record, or if nib is killed
    while it replaces the record after the scope is gone. A merge can do such a replacement. With
    real kills the record was missing at 3 of 39 points, each time before the subagent had started.
- **Saved data:** no format change. **Rollback:** revert the change.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-folder-name-fixes | Compatible correction that prevents a loss of data; joins the unreleased 0.8.4, which T105 applied, without another bump. |

## Memory Impact

Status: updated
Rationale: The rule for deciding whether a subagent ran is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development. The suspicion came from reading during the planning of
  T123 and was then reproduced as described above. No version reserved.
- **2026-12-28:** On Linux, single-threaded, the 139 delegation tests of the library and the 27
  tests of `tests/delegation.rs` pass. No existing test was changed. `task verify`, macOS and
  Windows have not been run.
- **2026-12-28:** The independent data-integrity review approved `13decd8`. It repeated the cases on
  Linux with real processes, a local fake provider and a file that was not committed in each
  worktree:

  | Case, preparation file left over | Before | After |
  | --- | --- | --- |
  | Paused for 7 seconds after the launch; `completed` | everything deleted | kept |
  | The same with a slow subagent; `cancelled` | deleted in 11 of 11 runs | kept in 10 of 10 |
  | Killed after the launch; `failed` | deleted at 3 of 4 points; at the fourth the preparation file was already gone | kept at 4 of 4 |
  | Folder for preparation files read-only | deleted | kept |

  In one more run with a pause after the change, the work was kept but T125 blocked list and start.
  The review found no other place that takes something missing as proof that nothing ran. It did not
  cover macOS, Windows or `task verify`.
- **2026-12-28:** After the review, AC-4 and the Risks were corrected. No code changed.
- **2026-12-28:** The full CI run 52360702489 of `b2e101b` passed on macOS (2,246 tests) and Windows
  (2,089 tests). On Linux the first pass of all tests was green. In the second pass, which measures
  coverage, two older tests failed:
  - `spawn_intent_and_session_atomic_phase_crashes_reconcile_exactly`: its child process ended after
    5.34 seconds, before it reached the point at which the test kills it.
  - `expired_spawn_preparation_retains_intent_until_fresh_restart_cleanup`: the list after the restart
    failed with "subagent cancellation reconciliation deadline elapsed".

  **Cause, inferred:** the machine stalled for several seconds, and steps with a fixed limit of 5
  seconds ran out of time. The review reproduced both failures by adding one stall of about 5
  seconds. The new code of T124 does not run in these tests, T120 adds no waiting, and `693faeb` and
  `13decd8` behave in the same way. The log does not show the stall itself.

  **Repair:** these tests check the recovery, not the limit. They now set longer limits, also for the
  owner leases and the subagents folder, which ignored the setting before. A third test that kills
  nib during a start gets the same limit on every system. nib itself keeps its limits of 5 seconds;
  only test builds can set others. As a result, these tests no longer notice if a start takes more
  than 5 seconds. The repair needs its own independent review.

  **Remaining:** `expired_spawn_preparation_retains_intent_until_fresh_restart_cleanup` keeps the
  limit of 5 seconds for the start itself, because it lets that limit expire on purpose. It can still
  fail if a stall of several seconds hits the start before the intended point.
- **2026-12-28:** Decision: joins the open 0.8.4 reservation without another bump, because nib must
  not delete finished work without a warning and 0.8.4 is not published yet.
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
