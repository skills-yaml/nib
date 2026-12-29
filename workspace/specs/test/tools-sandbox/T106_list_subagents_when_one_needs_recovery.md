# T106: List Subagents When One Needs Recovery

State: test
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge f50e4b908e1246092a9f68c83ca01874b6869566 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; member of patch 0.8.4 (nib-folder-name-fixes), applied once with T105; development publication of 0.8.4 verified at f50e4b9; main delivery remains pending.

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
- The MCP tool `nib_get_status` fails for a healthy subagent too, because it uses the list
  (`src/integrations/mcp_server/split_01.rs`).
- The list also fails for a short time when nib is killed while its subagent runs. In 16 of
  20 trials with real subagents, at least one status call failed within the first 0.1
  seconds; from 0.25 seconds on, no call failed. See "Test Evidence".

**From reading, not observed:**

- On macOS and Windows this code cannot start subagents: `ProcessScopeBackend::production()`
  always refuses there (`src/sandbox/process/split_00.rs`). The defect matters on those
  systems only for records created elsewhere or by an older version. Whether an older version
  could start subagents there was not checked.

The same error is in `main`. It is older than
[T103](../../done/tools-sandbox/T103_reliable_subagent_cleanup_lease_removal.md), whose tests
showed it.

**Target outcome:** the list shows every subagent. One that needs recovery is marked, named
and explained. nib still never claims a cleanup that it did not prove.

## Scope

- List all subagents when one or more of them need recovery, or are still being cleaned up
  after nib has ended.
- Explain the state in that subagent's own entry, and in the error when it is cancelled.
- Keep the lease files and the process record of such a subagent.

### Non-Goals

- A way for the user to close a subagent that nib cannot recover, or to cancel it without
  proof of cleanup. It stays in the list as `running` until nib can recover it.
- Automatic recovery in more cases.
- Other damaged records, which still make the list fail.
- Messages to a subagent that has ended.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | The list returns all subagents when one needs recovery, also on repeated calls. | Tests with a missing cleanup lease and with a missing scope record; they fail before the change. |
| AC-2 | That entry shows `recovery_required`, the subagent's ID, its worktree and its branch. | The same tests. |
| AC-3 | Its lease files and process record are kept. This also holds for a lease file that an interrupted deletion has renamed, and for a subagent whose record was saved after the list was read, apart from the rare case under "Known limits". While a record cannot be read, no lease is removed. | The same tests, and tests with a renamed lease, an old list and an unclear record. |
| AC-4 | `nib_get_status` works for the other subagents. | MCP server test. |
| AC-5 | Cancelling it still fails, and the error names it and says why. | Cancellation test that also checks its status and files. |
| AC-6 | A subagent whose nib has ended while cleanup is still running does not break the list. | Test with a held cleanup lease, and one run on Linux with a real subagent before and after the change. |
| AC-7 | Leases without a running record are still removed. | Existing tests, with every assertion kept. |

## Acceptance Evidence

Recorded 2026-12-28 against `68575023c60901e90d3189de9db2e77b9d7d482e`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083).

- **AC-1: met.** `a_subagent_that_needs_recovery_does_not_hide_the_others` lists one
  lost, one live and one completed subagent three times.
  `an_unfinished_subagent_without_its_cleanup_lease_needs_recovery` and
  `dead_anchor_only_record_without_process_scope_requires_recovery` list a subagent without a
  cleanup lease and one without a scope record.
- **AC-2: met.** The same tests check the outcome, the ID, the worktree and the
  branch, and that the explanation is not saved in the subagent record.
- **AC-3: met**, apart from the rare case under "Known limits". The same tests, and
  `listing_keeps_every_lease_file_of_a_subagent_that_needs_recovery`,
  `a_renamed_lease_file_of_a_live_subagent_is_kept`,
  `a_sweep_with_an_old_list_keeps_the_lease_of_a_new_running_subagent` and
  `a_sweep_removes_no_lease_while_a_record_is_unclear`.
- **AC-4: met.** `nib_get_status_works_while_another_subagent_needs_recovery`.
- **AC-5: met.** `cancelling_a_subagent_that_needs_recovery_fails_and_names_it`.
- **AC-6: met.** `a_subagent_that_is_still_cleaned_up_does_not_break_the_list`. The trials with real
  subagents below ran on Linux only.
- **AC-7: met.** The existing tests pass with every assertion kept, and the AC-1
  test also checks that an unused lease is removed while a lost subagent is listed.
- **Full gates: met.** `task verify` passed on Linux with 2,296 tests, and run [52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083)
  passed on Linux, macOS and Windows. The revision delivered to `main` still needs its own full pass.

## Test Evidence

Recorded 2026-12-28 on Linux, before review:

- The tests for AC-1, AC-2, AC-4, AC-5 and AC-6 failed before the change and pass with it.
- The AC-3 test with a renamed lease failed with a first version of the change. The old error
  ended the lease check before its last step, which deletes leftover renamed files. Without
  that error, the step would have deleted a file of the lost subagent, so it now skips the
  files of such a subagent.
- An independent review found that the lease check decided from the list of records read
  before it. If another nib started a subagent after that and was killed, its lease files
  were deleted, and reading it failed from then on. The tests with an old list and with an
  unclear record failed before the correction and pass with it. So does the test with a
  renamed lease file of a live subagent, which had made the whole list fail.
- **Cost of reading the records again,** measured once with a debug build and small records:
  nothing is read when no lease is about to be deleted. Deleting one unused lease took 0.08
  seconds with 1,000 records and 0.7 seconds with 10,000. With 20 unused leases and 10,000
  records, 3 were deleted in 2.7 seconds and the rest were kept for the next list.
- **Trials with real subagents:** in a temporary home and project, one nib started a subagent
  whose model request stayed open. Two other nib processes called `nib_get_status` all the
  time while the first nib was killed. The model was a local test server.
  - Before the change, a call failed in 16 of 20 trials, with "running subagent owner lease is
    unlocked".
  - With the change, no call failed in 20 trials. In between, the subagent was shown as
    `running` with a note. In all trials it was then recorded as `failed`, as before.
  - The outcome `recovery_required` can also be temporary: it was shown once in a trial, and
    the next call found the subagent recovered.
- **Readers of `error`:** a search of the source found no code that treats the `error` inside
  a subagent's entry as final. The MCP server takes success from the tool call, the task
  manager is updated from `status` and the saved record, and the TUI has no reader for the
  field. The model reads the entry as text.
- **Errors of the MCP server,** after the combined review: in a project folder whose name
  contains a configured secret, tests cancel a subagent that needs recovery, let a
  cancellation reach its time limit, prevent the audit session from being created, and use a
  changed profile and a profile that cannot be loaded. The secret comes from the provider
  configuration or from the profile environment. The tests pass with the change: the saved
  event and the responses contain no secret and still give the reason, except for a profile
  that cannot be loaded, where the text is fixed. They failed before it; the test with a
  changed profile was added later and failed when redaction was switched off
  (`src/integrations/mcp_server/public_text_tests.rs`).

## Affected Areas

`src/tools/delegation/part_05.rs` (list, lease check, displayed record),
`src/tools/delegation/part_06.rs` (cancellation error), `src/integrations/mcp_server/` and
`src/tools/executor/split_01.rs` (redaction of errors), the delegation, executor and MCP
server tests, and `workspace/docs/user/guide.md`.

## Implementation Plan

1. Reserve and apply a patch version, then add the failing tests. Observe the case in AC-6
   with a real subagent.
2. Let the lease check keep every lease file of a running subagent and return its lease
   instead of failing. Its other errors stay. Before it deletes a lease, and while it holds
   that lease's lock, it reads the records again.
3. Explain the state in the list entry and in the cancellation error. This text is shown and
   not saved in the subagent record.
4. Obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the delegation and MCP server tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because the lease check protects running work.

## Risks and Compatibility

- **A process that still runs:** possible, as before. The entry must say so.
- **External MCP clients:** `error` may now be filled for a running subagent. A client that treats any
  `error` as final could misread it.
- **Text only:** the state of a subagent is still `status` and `result.outcome`. `error`
  explains it and is not saved in the subagent record. When an MCP client cancels such a
  subagent, the session keeps the explanation, redacted.
- **Order of the second read:** a nib creates a lease under the lock that the lease check
  also holds, locks the lease at once, and keeps it locked until the record is saved. So
  when the check holds a lease's lock, no first record that names it can still follow. This
  is from reading.
- **Known limits:**
  - An existing record is replaced in steps, and for a moment only its temporary names exist.
    The check then keeps all leases. In rare cases a read of the folder shows neither the
    record nor its temporary names. In review, one running record was replaced without pause,
    1,511 times in 60 seconds, in a folder of about 3,000 records, and 1 of 339 reads missed
    it. A needed lease file is deleted only if, in addition, nobody holds the lease and the
    record is not in the list read before. See
    [T109](../../backlog/tools-sandbox/T109_unclear_records_during_the_lease_check.md).
  - A lost subagent can appear without its note in one list, if another process holds its
    lease for a moment.
  - Unused leases stay while a record cannot be read, or when reading takes more than half of
    the check's time.
  - A leftover `.tmp` file in the records folder can stay for good, because it is removed only
    when the same record is saved again. While it exists, unused leases are not removed. This
    was reproduced in review with files placed by hand. From reading, the leases grow slowly,
    and beyond 11,024 entries listing and starting subagents would fail. T109 covers this too.
  - Cancelling such a subagent repeats the check until its time limit, as before.
  - Other damaged records still make the whole list fail, for example a missing anchor file.
  - `updated_at` of such a subagent changes each time it is read, as before.
- **Saved data:** no format change. **Rollback:** revert the change.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-folder-name-fixes | Compatible correction of the subagent list; joins the unreleased 0.8.4, which T105 applied, without another bump. |

## Memory Impact

Status: updated
Rationale: The rule that one subagent's state must not fail the whole list, and that the lease
files of a running subagent are kept, is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from a finding while testing T103 AC-3. No code change or
  version reservation.
- **2026-12-28:** Moved to development. No version is reserved or applied here.
- **2026-12-28:** An independent review approved `3ace79b` without blocking findings. Its
  optional finding about new subagents was corrected afterwards.
- **2026-12-28:** An independent review approved the correction, `788efd6`, without blocking
  findings and confirmed the order of the second read. It observed the two remaining limits
  that T109 records.
- **2026-12-28:** Combined with T105 and added to its 0.8.4 reservation without another bump.
- **2026-12-28:** The combined review of T105 and T106 at `c1b18de` requested one change: the
  MCP server saved and returned cancellation errors without redaction. The route is older than
  this task. [T111](../../backlog/tools-sandbox/T111_redact_errors_in_state_files_and_on_stderr.md)
  records the places that remain.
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
