# T119: Report Tool Results a Run Did Not Save

State: backlog
Primary Feature: agent-runtime

## Problem and Outcome

A run saves the results of a group of tool calls as one message after the last call. If the
run ends before that, the model does not learn that earlier commands were executed, and may
repeat them.

- **Reproduced** on Linux on 2026-12-28 for a run that a background result had stopped
  ([T115](../../development/agent-runtime/T115_background_result_during_a_running_tool.md)
  prevents that cause).
- **Reproduced** on Linux on 2026-12-28 with a real process: nib was killed after a command had
  completed and before its result was saved for the model. The next run did not report the
  command.
- **From reading:** cancelling a run after the first command of a group, and an internal error
  before the message is saved, have the same effect. If nib stops while a
  command runs, only the start of the command is recorded.

**Target outcome:** the next run tells the model which calls of the interrupted request were
executed, with their saved results, and which ones have an unknown outcome.

**Related, reproduced on Linux with a temporary test that times the arrival:** a run reports the
last stored message as its answer. If a background result arrives after the answer of the model,
but before the run has ended, that result is reported instead. This window was about 0.14 to
0.35 seconds long in a debug build. From reading, `nib run` prints it, a gateway
reply sends it, and a parent receives it from its subagent. The answer itself is saved.

## Scope

- At the start of a run, compare the last tool request with the saved results by the exact
  identity of each call, and add the missing results from the list of tool calls.
- Report a call that was started but has no result as unknown, never as failed or done.
- Report the answer of the model as the answer of a run, also after a late background result.

### Non-Goals

- Repeating or undoing commands.
- Results that were lost before a later answer of the model.
- Changing stored messages or the rule for their order.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After a run is cancelled or killed during the second command of a group, the next request to the model contains the result of the first one. | Tests that fail before the change. |
| AC-2 | A command that was started and has no result is reported as unknown. | Test with a run killed during a command. |
| AC-3 | Each result is added once, also if nib is killed during the repair, and only by exact identity. | Tests with repeated starts and similar calls. |
| AC-4 | A background command that was prepared but not started is not reported as started. | Test. |
| AC-5 | A background result that arrives after the answer is not reported as the answer. | Test that fails before the change. |
| AC-6 | Sessions with complete results do not change. | Existing tests with every assertion kept. |

## Affected Areas

`src/agent/loop/entry.rs`, `src/agent/loop/finish.rs`, `src/agent/loop/inner.rs`,
`src/session/` and their tests.

## Implementation Plan

1. Write the failing tests and correct this record if a case does not fail.
2. Add the repair at the start of a run, after the recovery of an interrupted provider turn.
3. Reserve and apply a patch version, obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the session, agent loop and executor tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because wrong information here can cause or prevent a repeated action.

## Risks

- **Wrong report:** a result must never be matched by name or arguments.
- **Private data:** use only the saved, redacted results.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog during the planning of T115. No code change or version
  reservation.
- **2026-12-28:** Added the case of a killed process, now reproduced, and the length of the window
  for a late result. The temporary test is not in the repository.
