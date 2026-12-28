# T115: Background Result During a Running Tool

State: development
Primary Feature: agent-runtime
Status Rationale: Active implementation on 2026-12-28 after a background result stopped an active run on Linux with 0.3.1, 0.8.3 and the T114 commit; planned for the same patch as T114, which is not reserved yet; independent review and integration remain pending.

## Problem and Outcome

A background command can finish while a run in the same session is executing another tool. The
run then fails with "invalid session role transition: Some("tool") -> tool".

**Reproduced** on Linux on 2026-12-28 with real workers, with 0.3.1, 0.8.3 and `350d55c`:

- The command that was running completes and its effect remains, but the model never receives
  its result, not even at the next prompt. The result is only in the list of tool calls, so
  the model may repeat an action that already happened.
- The time spent waiting for an approval counts too. A background result that arrived while an
  approval was open stopped the run after the approved command had been executed.
- The background result itself is kept, and the next prompt works.

**Reproduced by tests** at `350d55c`:

- While a question waits for its answer, the run fails in the same way and the answer is not
  applied; the question stays pending.
- A subagent that receives a message while it executes a tool fails with
  "Some("user") -> tool".
- A background command that was prepared in the same group of tool calls does not start. Its
  task ends as failed, "prepared task was abandoned before its tool observation was persisted".

**Cause:** the run saves its request, and later its result. A message that another process
saves in between makes the result invalid under the rule for stored messages.

**Target outcome:** a background result or a message to a subagent that arrives while a run
executes a tool or waits for the user never stops that run, and both results are saved once.

## Scope

- When the run saves a tool result and the last message is a tool result or a user message,
  save the boundary of
  [T114](T114_resume_a_session_that_ends_with_a_tool_result.md) before it, in the same write.
- Use this wherever a run saves tool results, including answers to questions.

### Non-Goals

- Changing which message orders a stored session may have, or how background results are
  delivered.
- Showing a background result to the model in the middle of a turn.
- Results that are missing because a run was cancelled or killed, and sessions that already
  lost a result; see
  [T119](../../backlog/agent-runtime/T119_report_tool_results_a_run_did_not_save.md).
- A background result that arrives while nib compresses the history, see
  [T121](../../backlog/agent-runtime/T121_message_during_history_compression.md), or just before
  a run ends; see Risks.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A run that executes a tool completes when a background result arrives, and both results are saved once. | Tests for completed, failed, cancelled and two results; they fail before the change. |
| AC-2 | The same holds while an approval or a question is open; the approved command runs once and the answer is applied. | Two tests that fail before the change. |
| AC-3 | The same holds for a real worker process, and a background command prepared in the same group starts. | Test with real background commands, ordered by files instead of fixed waiting times; it fails before the change. |
| AC-4 | A subagent that executes a tool completes when it receives a message. | Test that fails before the change. |
| AC-5 | The model receives its own result in the same turn and both results when the context is rebuilt. | Tests of the requests. |
| AC-6 | Delivery without an active run, the rule for stored message orders, and sessions without such a message in between do not change. | Existing tests with every assertion kept. |
| AC-7 | Older versions can load a session with the new order. | Runs of the published 0.3.1 and 0.8.3. |
| AC-8 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Affected Areas

`src/session/split_01.rs`, `src/session/split_02.rs`, `src/agent/loop/inner_exec.rs`,
`src/agent/loop/question_forms.rs`, `src/llm/mock.rs`, and tests in
`src/agent/loop/resume_tests.rs`, `tests/durable_tasks.rs` and `tests/delegation.rs`.

## Implementation Plan

1. Write the failing tests and correct this record if a case does not fail.
2. Add one function that appends a tool result and, if needed, the boundary first.
3. Use it wherever a run saves tool results.
4. Check the session with the published 0.3.1 and 0.8.3.
5. Reserve and apply the version, obtain independent review and run the final gates.

## Validation Gates

- During development: the session, agent loop, daemon, interactive and delegation tests,
  `tests/durable_tasks.rs`, `tests/test_runtime_e2e.rs`, `task check`, `task docs:check` and
  `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes what is saved in a session.
- Windows Tests before main delivery.

## Risks and Compatibility

- **Order:** the run's result can follow a background result instead of its own request. It
  names its call, so the model can match them.
- **Hidden mistakes:** the function accepts orders that failed before. Only the places where a
  run saves its own tool results may use it.
- **Not covered, reproduced:** a message that arrives while nib compresses the history
  automatically still ends the run with `compression_failed`, because the history changed. This
  was seen on Linux with a real worker, at `2b7d239` and with 0.8.3; see
  [T121](../../backlog/agent-runtime/T121_message_during_history_compression.md).
- **Subagents:** a spawned subagent cannot run terminal commands. In practice, a message reaches
  it during its slow read-only tools.
- **Not covered, reproduced:** a background result that arrives after the last answer, but
  before the run has ended, is reported as the answer of the run; see T119.
- **`/rewind`, from reading:** nib refuses it while its own run is active, but it does not check
  for a run of another nib process in the same session. Its note no longer stops such a run,
  but the files are still changed under it, as before.
- **Rollback:** revert the change; the saved format stays the same.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | next patch after 0.8.4 | Compatible reliability fix, delivered with T114; to be reserved and applied once before integration. |

## Memory Impact

Status: updated
Rationale: How a run saves its tool result after another message is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog during T114, after the error was reproduced with a
  temporary test. No code change or version reservation.
- **2026-12-28:** Reproduced with real workers during the review of T114. Moved to development.
  No version reserved.
- **2026-12-28:** On Linux, the tests for AC-1 to AC-4 failed at `350d55c` with the errors above
  and pass with the change. The test that the role rule still refuses `tool` after `tool`
  passed before and after.
- **2026-12-28:** Two sessions with the new order were written by this change with a real
  worker, one in the database and one in a file. The published 0.8.3 completed a new run in
  both, and the published 0.3.1 in a copy of the file.
- **2026-12-28:** The planner and the model receive both results in order when the context is
  rebuilt (test). From reading: compression passes every message on by itself, and the
  escalation context shows the last six messages, of which a late result and its boundary use
  two. Queued prompts are kept outside the messages until they start as the next run.
- **2026-12-28:** Passed on Linux, run one test at a time: 936 library tests of the session,
  agent, daemon, interactive, context, delegation, checkpoint and mock provider groups, 5 tests
  in `tests/durable_tasks.rs`, 28 in `tests/delegation.rs`, 17 in
  `tests/session_roundtrip.rs` and 71 in `tests/test_runtime_e2e.rs`. macOS and Windows have
  not run this change.
- **2026-12-28:** The compression case was reproduced with a real worker and moved to T121.
- **Open:** `task versions:check` refuses a development spec whose version is not reserved, and
  `task docs:check` and `task check` stop at that step. Their other steps pass.
