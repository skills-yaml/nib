# T126: Tests of Interrupted Starts Survive a Stall

State: development
Primary Feature: build-quality
Status Rationale: Active test-only follow-up to T124 on 2026-12-28: a stall while a test's child process opens the subagents folder, or while the subagents are listed after the kill, could still fail five tests, and three of them failed when run alone; no product code and no version; independent review approved 5ab520d; integration remains pending.

## Problem and Outcome

This follows [T124](../../test/tools-sandbox/T124_keep_the_work_of_an_ended_subagent.md), which is delivered
with 0.8.4 and not changed afterwards.

T124 gave the tests of interrupted starts longer limits, because two of them failed in CI run
52360702489 when steps with a limit of 5 seconds ran out of time. Its review found places that still
used the limit of 5 seconds:

- **Both child processes** that a test kills during a start, `fallback_preparation_crash_child` and
  `spawn_handoff_crash_child`: opening the subagents folder and reconciling old preparations. The
  owner lease is not one of them: it uses the limit of the start, which T124 had already raised to
  15 seconds.
- **The list after the kill** in four of the five tests that use these child processes. One uses
  `spawn_handoff_crash_child`, the other four use `fallback_preparation_crash_child`.

A stall of about 5 seconds there still fails the test, although nib works as intended.

Three of the five tests also failed when they were run alone. They started the child process before
the temporary home that the tests share existed, so the child used a different one.

**Correction to T124:** T124 speaks of one stall as the cause of the CI failure. There were at least
two. The first test failed at 19:10:16, and the second one ran from about 19:10:26 to 19:11:05, so one
stall of about 5 seconds cannot explain both. That the machine stalled is still inferred.

**Outcome:** a stall of several seconds at these places no longer fails the tests, and each test also passes alone.

## Scope

- Both child processes set the limit for the reconciliation to 15 seconds, like the limit for the
  start. The test waits 20 seconds for them.
- These four tests set it to 30 seconds for the list after the kill, like the tests changed in T124:
  - `killed_spawn_handoff_boundaries_never_leave_unlaunchable_running_state`
  - `killed_fallback_namespace_phases_reconcile_exact_planned_artifacts`
  - `killed_fallback_preparation_is_reconciled_without_orphans`
  - `killed_planned_intent_precedes_every_spawn_resource_and_reconciles`
- The last three create the shared home before they start the child process.

### Non-Goals

- Changing nib or its limits of 5 seconds, or what the tests check.
- `expired_spawn_preparation_retains_intent_until_fresh_restart_cleanup`, which lets the limit of the
  start expire on purpose. A stall before the intended point can still fail it.

## Acceptance Criteria

| ID | Observable criterion | Evidence |
| --- | --- | --- |
| AC-1 | The tests still stop nib at the same points and check the same states. | Only limits and the early creation of the shared home are added; no assertion or point changes. |
| AC-2 | The delegation tests pass. | Linux run, see the events. |
| AC-3 | The five tests pass when each is run alone, and with a stall of 5.3 seconds at the places above. | Linux runs with a temporary stall that is not committed, see the events. |
| AC-4 | No product code changes, and the full gates pass. | Diff review, `task verify` and hosted CI on all three systems. |

## Affected Areas

`src/tools/delegation/test_part_0.rs`.

## Implementation Plan

1. Set the limits and create the shared home first.
2. Run the delegation tests, obtain independent review and run the final gates with the next patch.

## Validation Gates

- During development: the delegation tests and `task check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.

## Risks

- The stalls were injected on Linux only, one at a time.
- The tests no longer notice if these steps take more than 5 seconds.
- **Rollback:** revert the change; nothing shipped changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Test-only change; the shipped program is unchanged. |

## Memory Impact

Status: none
Rationale: Test limits record no new durable decision.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development from the review of the test limits in T124. `68575023`, the
  0.8.4 candidate with the limits of T124, had passed `task verify` on Linux (2,296 tests) and the full
  CI run 52378305083: Linux 4,953 in both passes, macOS 2,246 and Windows 2,089.
- **2026-12-28:** On Linux, single-threaded, the 147 delegation tests of the library pass with the change,
  and the changed tests passed in 2 more runs. `task verify`, macOS and Windows have not been run.
- **2026-12-28:** The independent review injected stalls of 5.3 seconds. While the child process
  opened the subagents folder, all five tests passed. In the list
  after the kill, three passed; `killed_fallback_preparation_is_reconciled_without_orphans` and
  `killed_planned_intent_precedes_every_spawn_resource_and_reconciles` failed, because they still used
  5 seconds there.
- **2026-12-28:** These two got the limit of 30 seconds as well. With a temporary stall of 5.3 seconds in
  the list after the kill, once while the subagents folder is opened and once while old preparations are
  reconciled, both pass with the new limit and fail without it. Before the change, the three tests named
  last in the scope failed when run alone; now each passes alone.
- **2026-12-28:** The independent review approved `5ab520d`, which contains this change. It is delivered with
  0.8.5 and adds no version of its own.
