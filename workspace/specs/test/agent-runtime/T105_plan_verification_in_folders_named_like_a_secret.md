# T105: Plan Verification in Folders Whose Name Looks Like a Secret

State: test
Primary Feature: agent-runtime
Status Rationale: Confirmed shared development merge f50e4b908e1246092a9f68c83ca01874b6869566 via PR #99 on 2026-12-28, pinned to independently reviewed head 6857502 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52378305083 passed on Linux, macOS and Windows for the same commit; security review approved ec0b24c; patch 0.8.4 (nib-folder-name-fixes) applied once; development publication of 0.8.4 verified at f50e4b9; main delivery remains pending.

## Problem and Outcome

In some project folders, a run stops with an error after a required check of its plan has
passed. The error starts with "resolve verification worktree".

nib hides text that looks like an API key before it saves a tool call. Some folder names
look like one, as described in
[T104](../../done/tools-sandbox/T104_subagent_merge_with_redacted_paths.md). After a check
passes, `src/agent/loop/verify.rs` reads the folder of the check from the saved tool call.
The redacted path does not exist, so the check cannot be recorded.

Reproduced on Linux on 2026-12-28:

- a session in a separate worktree of a project folder named `flask` stops this way;
- so does a session that works in place in a project folder named `task-manager`, because
  the project path itself matches;
- in `task-manager`, the record of a run lists its changed files as `unknown`
  (`src/agent/loop/workspace_record.rs`).

In place, the same steps work in a folder named `task-runner`, which does not match.

Files are kept, and nothing is marked as verified by mistake: the error comes before the
result of the check is saved.

**Target outcome:** a plan's checks can be recorded whatever the project folder is called,
and they stay as strict as they are now.

## Scope

- Use the real folder when nib records a passed check and compares files with it later.
- Do the same for the changed files in the record of a run.
- Keep the path redacted in displayed text, in the event of a finished check and in the
  recorded folder of a tool call.
- A run of the agent loop never saves a path that contains a configured secret in the
  session. The check then fails with a clear message, and the changed files are listed as
  unknown.

### Non-Goals

- Changing the secret pattern or what is redacted in tool output.
- Subagent merges, which T104 covers.

### Known Limits

- nib's own state files still contain the name of the project folder, because nib finds the
  project by it: the name of the state folder, the session keys in `nib.db`, `project.toml`,
  `state.toml`, the checkpoint index, and the ownership and `.git` files of worktrees.
- The error of a timer that cannot be created is saved in the session without this
  redaction. It can contain the path of the state folder when nib's own files are damaged.
  See
  [T108](../../backlog/tools-sandbox/T108_redact_timer_errors_in_sessions.md).
- Sessions saved by an older version keep what they already contain.
- Two places outside the saved session are unchanged by this task. The system prompt sends the
  real project path to the model provider (`src/context/budget.rs`). The live display of a
  tool call is not always redacted and can show its arguments as the model wrote them.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A passed check is recorded and the run continues in a separate worktree of `flask` and in place in `task-manager`. | Tests that fail before the change. |
| AC-2 | A check is still refused or marked stale in every case in which it is today. | Existing verification tests, with every assertion kept. |
| AC-3 | Displayed text, the event of a finished check and the recorded folder of a tool call stay redacted. | Tests of the saved session and of the displayed text. |
| AC-4 | The record of a run lists the changed files in `task-manager`. | Test that fails before the change. |
| AC-5 | What a run of the agent loop saves in the session does not contain a project path that holds a configured secret; the check is refused with a clear message, and the changed files are unknown. The errors of timers are not covered; see Known Limits. | Tests with a configured secret in the folder name, including unreadable project instructions at the start and during a run. |
| AC-6 | A session saved by an older version, with a redacted folder, is never treated as verified. | Unit tests. |
| AC-7 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-28 against `68575023c60901e90d3189de9db2e77b9d7d482e`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083).

- **AC-1: met.** `plan_check_passes_in_a_worktree_when_the_state_folder_looks_like_a_secret` and
  `plan_check_passes_in_place_when_the_project_path_looks_like_a_secret`.
- **AC-2: met.** The existing verification tests with every assertion kept,
  `a_check_in_a_secret_like_folder_goes_stale_when_its_file_changes` and
  `a_checked_folder_must_match_the_recorded_call`.
- **AC-3: met.** `status_and_plan_text_never_show_the_checked_folder` and
  `the_real_worktree_is_kept_apart_from_the_redacted_record`. The other readers of a saved plan or
  session were checked by reading.
- **AC-4: met.** `run_record_lists_changed_files_when_the_project_path_looks_like_a_secret`.
- **AC-5: met.** `a_folder_that_contains_a_configured_secret_is_never_saved`,
  `a_passed_grep_check_in_a_folder_with_a_configured_secret_is_refused`,
  `an_attempt_that_cannot_be_recorded_hides_a_configured_secret`,
  `maintenance_errors_never_save_a_configured_secret` and the three
  `unreadable_instructions_..._never_save_a_configured_secret` tests. The error of a background task that
  does not start is redacted, but no test covers it.
- **AC-6: met.** `a_check_saved_with_a_redacted_folder_is_never_verified` and
  `changes_saved_with_a_redacted_folder_keep_the_whole_folder`.
- **AC-7: met.** `task verify` passed on Linux with 2,296 tests, and run [52378305083](https://github.com/skills-yaml/nib/actions/runs/52378305083)
  passed on Linux, macOS and Windows. The revision delivered to `main` still needs its own full pass.

## Test Evidence

Recorded 2026-12-28 on Linux, before review:

- **AC-1, AC-4:** the tests for `flask` (separate worktree) and `task-manager` (in place)
  failed before the change with "resolve verification worktree: No such file or directory",
  and the changed files were `unknown`. The same steps passed in `task-runner`. All pass
  with the change.
- **AC-2:** existing assertions are unchanged. A new test shows that changing a checked
  file in `task-manager` makes the check stale, also from a store opened later.
- **AC-3:** tests cover the event, the recorded folder, and the status and plan text. The
  other readers of a saved plan or session were checked by reading.
- **AC-5:** `a_folder_that_contains_a_configured_secret_is_never_saved` runs in place and in
  a separate worktree. It found two events that saved such a path before this change:
  `run_started`, which now leaves it out, and `instruction_context_rebound`, which is now
  redacted.
  Review found another case: when project instructions could not be read, the error with the
  project path was saved in two events, the plan step and the session's messages. The error
  is now redacted before it is saved or shown. Tests cover the start of a run, a change
  during a run and a new worktree. The errors of automatic maintenance (tested) and of a
  background task that does not start (not tested) are redacted too. A passed `grep` check
  in such a folder is also refused.
  Work on the combined review with T106 found one more by reading: when nib could not record
  that a tool call was attempted, the error was returned and saved without redaction. `ToolExecutor::execute`
  now redacts every result, also when the call ends before the tool runs.
  `an_attempt_that_cannot_be_recorded_hides_a_configured_secret` failed before this change
  and passes with it.
- **AC-6:** a check or a change record with a redacted folder makes the check stale, or
  makes it cover the whole folder.

## Affected Areas

`src/agent/loop/` (`verify.rs`, `inner.rs`, `inner_exec.rs`, `finish.rs`, `support.rs`,
`workspace_record.rs`, `entry.rs`),
`src/tools/executor/`, their tests, and `tests/test_runtime_e2e.rs`.

## Implementation Plan

1. Reproduce both cases and the changed files case, with failing tests. Done.
2. Reserve patch 0.8.4 and apply it once.
3. Keep the real folder of the last tool call in the tool executor, apart from the saved
   call, and give it to the check.
4. Save the real folder in the check and in the changed files record, because both are
   compared with files later. Refuse a path with a configured secret.
5. Check every place that shows a saved plan or session.
6. Update the records, obtain independent review, run the final gates.

## Validation Gates

- During development: the plan verification tests, the agent loop, executor and session
  library tests, `tests/test_runtime_e2e.rs`, `task check`, `task docs:check`,
  `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes a verification control next to redaction.
- Windows Tests before main delivery; they do not run for `development`.

## Risks

- **A secret in a path:** saving the real path could store a secret that redaction hides
  today. AC-5 covers this. A path that only looks like a secret is saved in the session, as
  the project path already is when a run starts.
- **A weaker check:** the real folder must come from nib itself, not from command output.
- **Older sessions:** a redacted folder saved by an older version does not match a real one,
  so the check runs again or covers the whole folder.
- **Rollback:** revert the change. The saved format does not change; an older version
  compares the real folder with a redacted one, so changed files are unknown again.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-folder-name-fixes | Compatible fix; published 0.8.3 is closed, so patch 0.8.4 is reserved and applied once. |

## Memory Impact

Status: updated
Rationale: The rule for saving a real folder path is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from a finding during T104. No code change or version
  reservation.
- **2026-12-28:** Moved to development. The in-place case and the changed files case were
  reproduced, so both stay in scope. Patch 0.8.4 reserved and applied once.
- **2026-12-28:** Security review of `bef7276` requested one change: errors about project
  instructions saved the project path. AC-5 now says what it covers, and T108 was created for
  the errors of timers. The revision `ec0b24c` was approved.
- **2026-12-28:** The combined review of T105 and T106 at `c1b18de` requested one change. For
  T105 it adds the redaction of errors that end a tool call before the tool runs.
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
