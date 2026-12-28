# T112: Time Limits of the Offline Lock Migration

State: development
Primary Feature: tools-sandbox
Status Rationale: Active implementation on 2026-12-28 after one macOS CI run on main failed on this; the misleading error is reproduced on Linux; patch 0.8.5 (nib-session-continuity) applied once; independent review approved 2b7d239, which contains this change; integration remains pending.

## Problem and Outcome

`nib doctor --fix --confirm-no-legacy-processes` removes the subagent locks of older nib
versions. One limit of 5 seconds covered preparing the lock, waiting for it and the whole
migration. On a slow disk the migration can run out of time, and the error then named only
the lock: "delegation state lock deadline elapsed". The same text appeared when another
process held the lock, and an error of the work itself was dropped.

**Failed CI run:** in run [52281086385](https://github.com/skills-yaml/nib/actions/runs/52281086385) on `main` (`bf76e8e`), attempt 1, `macOS Tests` failed in
`global_subagent_legacy_lock_migration_is_bounded_and_fails_closed_for_live_owner` with this
error. The identical tree had passed on macOS in run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995). The
Linux and Windows jobs of the failed run passed. Attempt 2 of the
macOS job was cancelled, because GitHub had no free machine; that gives no result. Attempt 3
passed, so the run is now green on Linux, macOS and Windows for the same commit, which does not
contain this change.

**Cause:** unproven, also after attempt 3. Slow work is strongly supported. Neighbouring tests were 2.5 to 7
times slower in the failed run, and the old error cannot tell the two cases apart.

**Reproduced on Linux** at `cfcb80f`, with the 96 lock pairs of that test and a pause of 5.1
seconds during the scan:

- Without another holder, the migration failed with exactly this error after 5.2 seconds, and
  all pairs were left.
- With another holder and no pause, the text was the same, after 5.0 seconds.
- A second run without the pause removed all pairs in 0.9 seconds.

**Target outcome:** the error says what happened, and a slow disk does not stop the migration
after 5 seconds.

## Scope

- A timeout error of a delegation lock keeps its present text as its start and adds the
  phase: nib was preparing the lock; another process or thread held it; or the lock was
  acquired after a given time and the work did not finish. An error of the work is added.
  If another holder was seen before the lock was acquired, the error says that too.
- The offline migration keeps 5 seconds for preparing and acquiring its lock. Its work then
  has its own limit of 60 seconds. At that limit the error asks for the same command again.
  If the migration was already recorded as completed, the error says so instead.

### Non-Goals

- Changing the limits of ordinary operations or of cancellation.
- Making the migration itself faster.
- The locks of sessions, the configuration, daemons and managed processes, which have their
  own code.
- Redacting errors that nib does not redact today; see
  [T111](../../backlog/tools-sandbox/T111_redact_errors_in_state_files_and_on_stderr.md).

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | Work that passes its deadline without another holder is reported as slow work, with its own error, and not as a held lock. | Test for both error texts; it fails before the change. |
| AC-2 | Another holder is named, and the migration then stops at the 5 second limit, also when it waits for the lock of one subagent record. | Tests with a held lock; the one for the migration lock fails before the change. |
| AC-3 | Migration work may take longer than 5 seconds. | Test with a pause of 5.1 seconds; it fails before the change. |
| AC-4 | If the work runs out of time after some pairs are removed, the receipt stays pending, the error names the command, and the next run removes the rest. | Test that stops after two of six pairs. |
| AC-5 | Another nib that waits for a running migration fails within its own limit and does not disturb the migration. | Test with an ordinary operation during the migration. |
| AC-6 | The longer text is redacted wherever the old one was. | Extended test of the MCP server, and reading of the other places. |
| AC-7 | The CI test that failed and all other existing assertions stay unchanged. | Review of the difference. |
| AC-8 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Affected Areas

`src/tools/delegation/part_00.rs`, `part_01.rs`, `part_05.rs`, `part_07.rs`, the tests in
`src/tools/delegation/test_lock_limits.rs`, one MCP server test and
`workspace/docs/user/guide.md`.

## Implementation Plan

1. Reproduce the error with slow work and with a holder.
2. Add the failing tests.
3. Record the phase of a lock and add it to the error.
4. Give the work of the migration its own limit, and keep its receipt pending at that limit.
5. Update the guide and records, reserve and apply the version, obtain independent review
   and run the final gates.

## Validation Gates

- During development: the delegation library tests, `tests/delegation.rs`, `task test:doctor`,
  `task check`, `task docs:check` and `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes a lock and the deletion of files.
- Windows Tests before main delivery.

## Risks and Compatibility

- **Waiting:** the migration can hold its lock for up to 60 seconds. Another nib in the same
  project waits at most its own limit, usually 5 seconds, and then says that the lock is held.
  While old locks exist, ordinary subagent operations are refused anyway. Without old locks
  the migration has almost nothing to do.
- **Longer errors:** when locks are nested, the error of the inner lock follows that of the
  outer one. The start of the text is unchanged.
- **Not covered:** a single step that hangs in the operating system is not interrupted, as
  before. If 60 seconds are not enough, the command must be run again.
- **Rollback:** revert the change; the receipt format does not change.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-session-continuity | Compatible reliability fix; published 0.8.4 is closed, so patch 0.8.5 is reserved and applied once. |

## Memory Impact

Status: updated
Rationale: The rule for limits and timeout errors of delegation locks is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development after the macOS failure described above. No version
  reserved.
- **2026-12-28:** On Linux, the tests for AC-1, AC-3 and the migration lock of AC-2 failed
  before the change and pass with it. The test for a held subagent record lock (AC-2) fails if
  that lock may wait for the whole 60 seconds. The receipt stayed pending before the change
  too; new in AC-4 are the error text and the longer limit, and its test fails if running out
  of time is treated as a rejection.
- **2026-12-28:** Passed on Linux, run one test at a time: 140 delegation library tests,
  including the unchanged test that failed in CI, 44 tests of the MCP server, 27 tests in
  `tests/delegation.rs` and 27 doctor tests. macOS and Windows have not run this change.
- **2026-12-28:** For AC-6, from reading: tool results and the errors of the MCP server are
  redacted as a whole, so the added text is covered. The error in a saved subagent record and
  the output of `nib doctor` were not redacted before and still are not (T111).
- **2026-12-28:** An independent review approved this change without blocking findings. In that
  review a real migration of 600 pairs was killed 23 times and always resumed. Its optional
  findings were then added: the error names an earlier holder, a migration that was completed
  too late is not to be continued, and the tests wait less on Windows. The tests for the first
  two failed before this follow-up and pass with it.
- **2026-12-28:** Attempt 3 of the failed run on `main` passed on macOS. This does not explain the
  first failure.
- **2026-12-28:** Published 0.8.4 is bound to `f50e4b9` and closed. Patch 0.8.5 was reserved and applied
  once for T112, T114, T115 and T122.
