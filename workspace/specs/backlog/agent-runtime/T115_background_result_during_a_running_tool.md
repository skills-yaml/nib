# T115: Background Result During a Running Tool

State: backlog
Primary Feature: agent-runtime

## Problem and Outcome

A background command can finish while a run in the same session is executing another tool. The
run then fails with "invalid session role transition: Some("tool") -> tool".

- **Reproduced** on Linux on 2026-12-28 at `b8f4799`, with a real run of the mock provider that
  executed a terminal command for one second. A background result was delivered during that
  second. The run ended with this error. The result of the running command was in the list of
  tool calls, but not in the messages, so the model never received it. The plan step stayed
  `InProgress`.
- The next prompt in that session worked.
- **From reading:** the background result is saved as a `tool` message directly after the
  tool request of the run. The run then tries to save its own `tool` message, and the rule for
  stored messages does not allow two in a row.

[T114](../../development/agent-runtime/T114_resume_a_session_that_ends_with_a_tool_result.md)
covers a background result that arrives when no run is active.

**Target outcome:** a background result never stops an active run, and the model receives both
results.

## Scope

- Decide where a background result goes while the run waits for its own tool result, for
  example after that result, and implement it.

### Non-Goals

- Changing which message orders a stored session may have.
- Showing a background result to the model in the middle of a turn.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A run whose tool is executing completes when a background result arrives, and both results are saved once. | Test with a slow command that fails before the change. |
| AC-2 | The result of the run stays directly after its own tool request. | Same test. |
| AC-3 | A background result is not lost if the run or nib stops before it is placed. | Tests with an interrupted run. |
| AC-4 | Delivery when no run is active does not change. | Existing tests with every assertion kept. |

## Affected Areas

`src/daemons/task.rs`, `src/agent/loop/inner_exec.rs`, `src/session/` and their tests.

## Implementation Plan

1. Add the failing test.
2. Choose the place for the result and implement it.
3. Reserve and apply a patch version, obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the daemon, session and agent loop tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes what is saved in a session.

## Risks

- **Lost or doubled results:** a delayed result needs a durable place until it is saved.
- **Rollback:** revert the change; the message format should stay the same.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog during T114, after the error was reproduced with a
  temporary test. No code change or version reservation.
