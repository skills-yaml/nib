# T121: A Message That Arrives While the History Is Compressed

State: backlog
Primary Feature: agent-runtime

## Problem and Outcome

When a session grows long, nib asks the model for a summary of the older messages before it
continues. If another message is saved in the session during that request, for example the result
of a background command, the run ends with `compression_failed`.

**Reproduced** on Linux on 2026-12-28 with a real background worker, at `2b7d239` and with the
published 0.8.3:

- No message or result is lost.
- At `2b7d239` the next prompt works. 0.8.3 refused that prompt too; see
  [T114](../../development/agent-runtime/T114_resume_a_session_that_ends_with_a_tool_result.md).
- The user sees "LLM request failed [LLM-PROTOCOL]" and the advice "Run `nib doctor` and verify
  provider compatibility before retrying." This is misleading: the provider answered correctly.

**Cause, from reading:**

- `compress_session` in `src/context/compression.rs` saves the summary only if all messages are
  the same as before the request. One added message is enough to refuse it, with "session history
  changed while compression was in flight".
- That error is passed on as plain text. The conversion of text in `src/llm/error.rs` makes every
  such error a protocol error of the provider.
- `src/agent/loop/inner.rs` ends the run on every error of the compression, although its own
  comment calls automatic compression optional.

**Also from reading:**

- The run's unfinished plan is cleared, as after other failed runs.
- The request for the summary was paid for, and its result is thrown away.
- `/compact` refuses in the same way, but it does not interrupt other work.
- A message to a subagent during its compression has the same effect.

**Target outcome:** a message that arrives during the compression does not end the run, is not
hidden by the summary, and is never reported as an error of the provider.

## Scope

Proposed direction, from reading only:

- Save the summary if the earlier summary is unchanged and the messages known before the request
  are an unchanged beginning of the current ones. The summary ends at the last message that the
  model read, so later messages stay complete behind it.
- If the history changed in another way, drop the summary and continue the run without it. The
  next check may compress again.
- Report a refused summary as a change of the session, not as a protocol error, and without
  advice about the provider.

### Non-Goals

- Holding back messages, or locking the session, while the model writes the summary.
- Changing when or how much nib compresses.
- Continuing a run after a real error of the provider during compression.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A run completes when a background result arrives during automatic compression, and the result is saved once. | Test with a real worker; it fails before the change. |
| AC-2 | The summary never covers a message that the model did not read, and the next request contains that message. | Tests with one and with several added messages. |
| AC-3 | If an earlier message or the summary changed, the new summary is not saved and the run continues. | Test for each change. |
| AC-4 | The same holds for a message to a subagent. For `/compact`, the summary is saved or the message names the real reason. | One test for each. |
| AC-5 | A change of the session is never shown as `LLM-PROTOCOL`. Real errors of the provider are shown as before. | Tests of both texts. |
| AC-6 | A run cannot compress again and again without progress. | Test with a message during every compression. |

## Affected Areas

`src/context/compression.rs`, `src/agent/loop/inner.rs`, `src/agent/loop/entry.rs`,
`src/llm/error.rs` and their tests.

## Implementation Plan

1. Write the failing tests and correct this record if a case does not fail.
2. Confirm that the end of the summary is always taken from the messages the model read. A
   comment in the code gives this as the reason for the strict check.
3. Accept added messages, and continue without a summary in the other cases. Limit repeats where
   `src/agent/loop/inner.rs` counts the turn of a compression (see Risks).
4. Give a refused summary its own error.
5. Reserve and apply a patch version, obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the context, session, agent loop and delegation tests,
  `tests/durable_tasks.rs` and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because a wrong summary can hide a message from the model.

## Risks

- **Hidden message:** if the summary covered a message that it does not contain, the model would
  never learn of it. AC-2 checks this.
- **Too long history:** without a summary, the next request can exceed the limit of the model.
  The existing limit check must still stop it with its own message.
- **Repeated cost:** each dropped summary was paid for. AC-6 limits this. From reading,
  `src/agent/loop/inner.rs` counts a turn for the compression only when it succeeds
  (`if let Some(report) = compression`). If the run continues after a dropped summary, that request
  would not count, so this is the place to limit repeats.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog after the case was reproduced while checking
  [T115](../../development/agent-runtime/T115_background_result_during_a_running_tool.md). Cause
  and direction come from reading the code. No code change or version reservation.
