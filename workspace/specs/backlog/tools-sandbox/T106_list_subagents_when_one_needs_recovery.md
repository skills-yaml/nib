# T106: List Subagents When One Needs Recovery

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

When a subagent is no longer supervised and nib cannot recover it automatically, listing
subagents fails every time, also for all other subagents. The error names an internal lease
instead of the subagent. Reading a subagent by its ID works, and no work is lost.

Such a subagent stays `running` with the outcome `recovery_required`, because nib cannot
prove that its processes have ended. The list then checks the leases that show which nib owns
a running subagent (`sweep_owner_lease_artifacts` in `src/tools/delegation/part_05.rs`) and
stops with "running subagent owner lease is unlocked; artifacts were preserved".

**Observed on Linux** at `e12c14a`, in temporary tests with a second, healthy subagent:

- Listing failed three times out of three, and again after an attempt to cancel. This was so
  when the cleanup lease was missing, when the scope record was missing, and when automatic
  recovery was not available, which was simulated with a scope record of another platform.
- Cancelling the lost subagent failed with "subagent cancellation is unresolved".
- Reading either subagent by its ID worked.
- With its cleanup lease and automatic recovery, the lost subagent was recorded as `failed`
  and the list worked.

**From reading, not observed:**

- The MCP tool `nib_get_status` fails for every ID, because it uses the list
  (`src/integrations/mcp_server/split_01.rs`).
- On Linux the list may also fail for a short time after nib has ended, while a supervisor is
  still cleaning up.
- On macOS and Windows this code cannot start subagents: `ProcessScopeBackend::production()`
  always refuses there (`src/sandbox/process/split_00.rs`). The defect matters on those
  systems only for records created elsewhere or by an older version. Whether an older version
  could start subagents there was not checked.

The same error is in `main`. It is older than
[T103](../../test/tools-sandbox/T103_reliable_subagent_cleanup_lease_removal.md), whose tests
showed it.

**Target outcome:** the list shows every subagent. One that needs recovery is marked, named
and explained. nib still never claims a cleanup that it did not prove.

## Scope

- List all subagents when one or more of them need recovery, or are still being cleaned up
  after nib has ended.
- Explain the state in that subagent's own entry, and in the error when it is cancelled.
- Keep the lease files and the process record of such a subagent.

### Non-Goals

- Closing or cancelling a subagent that needs recovery.
- Automatic recovery in more cases.
- Other damaged records, which still make the list fail.
- Messages to a subagent that has ended.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | The list returns all subagents when one needs recovery, also on repeated calls. | Tests with a missing cleanup lease and with a missing scope record; they fail before the change. |
| AC-2 | That entry shows `recovery_required`, the subagent's ID, its worktree and its branch. | The same tests. |
| AC-3 | Its lease files and process record are kept. | The same tests. |
| AC-4 | `nib_get_status` works for the other subagents. | MCP server test. |
| AC-5 | Cancelling it still fails, and the error names it and says why. | Cancellation test that also checks its status and files. |
| AC-6 | A subagent whose nib has ended while cleanup is still running does not break the list. | Test with a held cleanup lease, and one run on Linux with a real subagent before and after the change. |
| AC-7 | Leases without a running record are still removed. | Existing tests, with every assertion kept. |

## Affected Areas

`src/tools/delegation/part_05.rs` (list, lease check, displayed record),
`src/tools/delegation/part_06.rs` (cancellation error), and the delegation and MCP server
tests.

## Implementation Plan

1. Reserve and apply a patch version, then add the failing tests. Observe the case in AC-6
   with a real subagent.
2. Let the lease check keep the lease files of a running subagent and return them instead of
   failing. Its other errors stay.
3. Explain the state in the list entry and in the cancellation error. This text is shown, not
   saved.
4. Obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the delegation and MCP server tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because the lease check protects running work.

## Risks and Compatibility

- **A process that still runs:** possible, as before. The entry must say so.
- **Clients:** `error` may now be filled for a running subagent. A client that treats any
  `error` as final could misread it.
- **Saved data:** no format change. **Rollback:** revert the change.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from a finding while testing T103 AC-3. No code change or
  version reservation.
