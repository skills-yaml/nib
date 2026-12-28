# T126: Tests of Interrupted Starts Survive a Stall

State: development
Primary Feature: build-quality
Status Rationale: Active test-only follow-up to T124 on 2026-12-28: a stall while a test's child process opens the subagents folder, or while nib is listed after the kill, could still fail four tests; no product code and no version; independent review and integration remain pending.

## Problem and Outcome

This follows [T124](../tools-sandbox/T124_keep_the_work_of_an_ended_subagent.md), which is delivered
with 0.8.4 and not changed afterwards.

T124 gave the tests of interrupted starts longer limits, because two of them failed in CI run
52360702489 when steps with a limit of 5 seconds ran out of time. Its review found places that still
used the limit of 5 seconds:

- **Both child processes** that a test kills during a start, `fallback_preparation_crash_child` and
  `spawn_handoff_crash_child`: opening the subagents folder and creating the owner lease.
- **The list after the kill** in two tests.

A stall of about 5 seconds there still fails the test, although nib works as intended.

**Correction to T124:** T124 speaks of one stall as the cause of the CI failure. There were at least
two. The first test failed at 19:10:16, and the second one ran from about 19:10:26 to 19:11:05, so one
stall of about 5 seconds cannot explain both. That the machine stalled is still inferred.

**Outcome:** a stall of several seconds at these places no longer fails the tests.

## Scope

- Both child processes set the limit for the reconciliation to 15 seconds, like the limit for the
  start. The test waits 20 seconds for them.
- `killed_spawn_handoff_boundaries_never_leave_unlaunchable_running_state` and
  `killed_fallback_namespace_phases_reconcile_exact_planned_artifacts` set it to 30 seconds for the
  list after the kill, like the tests changed in T124.

### Non-Goals

- Changing nib or its limits of 5 seconds, or what the tests check.
- `expired_spawn_preparation_retains_intent_until_fresh_restart_cleanup`, which lets the limit of the
  start expire on purpose. A stall before the intended point can still fail it.
- `killed_fallback_preparation_is_reconciled_without_orphans` and
  `killed_planned_intent_precedes_every_spawn_resource_and_reconciles`: their child process gets the
  longer limit, but their list after the kill keeps 5 seconds.

## Acceptance Criteria

| ID | Observable criterion | Evidence |
| --- | --- | --- |
| AC-1 | The tests still stop nib at the same points and check the same states. | Only limits are added; no assertion or point changes. |
| AC-2 | The delegation tests pass. | Linux run, see the events. |
| AC-3 | No product code changes, and the full gates pass. | Diff review, `task verify` and hosted CI on all three systems. |

## Affected Areas

`src/tools/delegation/test_part_0.rs`.

## Implementation Plan

1. Set the limits.
2. Run the delegation tests, obtain independent review and run the final gates with the next patch.

## Validation Gates

- During development: the delegation tests and `task check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.

## Risks

- **Not tried:** the places above with an injected stall.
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
