# T114: Resume a Session That Ends With a Tool Result

State: development
Primary Feature: agent-runtime
Status Rationale: Active implementation on 2026-12-28 after a session with a late background result accepted no new prompt on Linux with 0.3.1 and 0.8.3; the next patch after 0.8.4 is expected and not reserved yet; independent review and integration remain pending.

## Problem and Outcome

When a background command finishes after its run has ended, its result becomes the last
message of the session. The next prompt then fails with "failed to launch agent: invalid
session role transition: Some("tool") -> user". The conversation is kept, but the session
accepts no new prompt.

**Seen** on Linux on 2026-12-28 with 0.3.1 and 0.8.3.

**Reproduced by tests** before the change, each with this error:

- a prompt after a background command that completed, failed or was cancelled;
- a prompt after a run that was cancelled, or whose provider failed, behind a tool result;
- continuing a plan or a discussion, a scheduled run, and a message to a subagent;
- `/rewind`: the files were rewound, but the command reported an error and saved neither its
  note nor its event.

**From reading only:** the next plan step and the escalation note of an active run add a user
message too. A background result that arrives just before would stop the run with this error.

**Cause:** the rule for stored messages does not allow `user` directly after `tool`, and the
places that add a user message did not consider a tool result as the last message.

**Target outcome:** a session that ends with a tool result accepts the next message, and
existing sessions work again without a change to their stored messages.

## Scope

- When a user message follows a tool result, save a short assistant boundary message before
  it, in the same write.
- Use this wherever nib adds a user message: prompts, plan continuation, question discussion,
  the rewind note, messages to subagents, the next plan step and the escalation note. Timers
  already add their own boundary.
- Do not show the new boundary in the conversation history or the session preview, and do not
  let `/copy` take it for an answer.

### Non-Goals

- Changing which message orders a stored session may have.
- Changing or removing stored messages.
- A background result that arrives while a run is saving its own tool result; see
  [T115](../../backlog/agent-runtime/T115_background_result_during_a_running_tool.md).
- The display of the boundary messages that nib already writes.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After a background command completes, fails or is cancelled when its run is over, the session accepts a new prompt. | Test that fails before the change. |
| AC-2 | The same holds after a run is cancelled, or the provider fails, after a tool result. | Two tests that fail before the change. |
| AC-3 | Continue, discussion, rewind, scheduled runs and messages to subagents work in such a session. | One test for each; they fail before the change. |
| AC-4 | A session stored before the change works, and its earlier messages stay identical. | Test with stored sessions in the database and in files. |
| AC-5 | The boundary and the user message are saved together, and only when the last message is a tool result. | Tests for each last role and for an open provider continuation. |
| AC-6 | The planner and the model receive the tool result and then the new prompt. The history, the session preview and `/copy` do not show the boundary. | Tests of the requests and of these three displays. |
| AC-7 | The rule for stored message orders is unchanged, so older versions can load the session. | Existing role tests, and a run of the published 0.3.1. |
| AC-8 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Affected Areas

`src/session/split_01.rs`, `src/session/split_02.rs`, `src/agent/loop/finish.rs`,
`src/agent/loop/discussion.rs`, `src/agent/loop/inner_exec.rs`,
`src/agent/loop/escalation.rs`, `src/interactive/rewind.rs`,
`src/interactive/split_00.rs`, `src/interactive/split_01.rs`,
`src/interactive/split_02.rs`, `src/tools/delegation/part_04b.rs`, and their tests, mainly
`src/agent/loop/resume_tests.rs`.

## Implementation Plan

1. Write the failing tests and correct this record if a case does not fail.
2. Add one function that appends a user message and, after a tool result, the boundary first.
3. Use it in the places in Scope and hide the boundary.
4. Check the session with the published 0.3.1.
5. Reserve and apply the version, obtain independent review and run the final gates.

## Validation Gates

- During development: the session, agent loop, daemon, interactive, rewind and delegation
  tests, `tests/test_runtime_e2e.rs`, `task check`, `task docs:check` and
  `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes what is saved in a session.
- Windows Tests before main delivery.

## Risks and Compatibility

- **Wrong message index:** the boundary moves the user message by one. Its origin and the
  record of the user's request use the new index.
- **Boundary in the model's context:** the model sees it as short assistant text, like the
  boundaries that nib already writes. It is only added where the write failed before, so
  sessions that worked send the same messages as before.
- **Older versions:** they load the session, but show the boundary as text.
- **Rollback:** revert the change; the saved format stays the same.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | next patch after 0.8.4 | Compatible reliability fix; to be reserved and applied once before integration. |

## Memory Impact

Status: updated
Rationale: How nib adds a user message after a tool result is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development. No version reserved.
- **2026-12-28:** On Linux, the tests for AC-1 to AC-4 failed before the change with the error
  above and pass with it. The tests that no boundary is added after other messages, that an
  interrupted provider turn keeps its one boundary, and that the role rule still refuses
  `user` after `tool` passed before and after.
- **2026-12-28:** The published 0.3.1 for Linux loaded a session file with the new boundary
  and completed a new run in it with the mock provider. The same file without the boundary was
  refused with the error above. The boundary was added to a file that 0.3.1 had written.
- **2026-12-28:** From reading: compression and the escalation context pass the boundary on as
  short assistant text. It takes one of the places for recent messages in the escalation
  context.
- **2026-12-28:** Passed on Linux, run one test at a time: 917 library tests of the session,
  agent, daemon, interactive, context, delegation and checkpoint groups, 27 tests in
  `tests/delegation.rs`, 17 in `tests/session_roundtrip.rs` and 71 in
  `tests/test_runtime_e2e.rs`. macOS and Windows have not run this change.
- **Open:** `task versions:check` refuses a development spec whose version is not reserved, and
  `task docs:check` and `task check` stop at that step. Their other steps pass.
