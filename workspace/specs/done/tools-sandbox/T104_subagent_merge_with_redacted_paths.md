# T104: Subagent Merges in Folders Whose Name Looks Like a Secret

**Status:** Done.
State: done
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge e12c14ad7220f138d8a3ababd7ce7a80a198acf9 via PR #96 on 2026-12-28, pinned to head 6ee56c6 with an identical tree; independent security review at that head; hosted Linux/macOS CI passed on that head, and CI run 52230970954 passed on Linux, macOS and Windows for the same commit; member of patch 0.8.3 (nib-subagent-cleanup-lease), applied once; development publication of 0.8.3 verified at e12c14a; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

nib cannot merge a subagent's work in some project folders, for example `flask`.

- The state folder of a project is named `<folder name>-<hash>`. When the folder name ends
  in `sk` or `xai`, that name matches the pattern for API keys, so `flask-<hash>` is shown
  and saved as `fla[REDACTED]`.
- Before a merge, nib checks that the verification command ran in the subagent's worktree.
  It read that folder from the redacted command output. The redacted path does not exist,
  so the merge stopped with "verification terminal cwd is unavailable", also on every retry.
- The same happens when the project path itself matches, for example `task-manager`, and the
  worktree is in `<project>/.nib`, where older versions kept it.

The subagent's work, its worktree and its commit were kept, and nothing was merged in part.

The Linux test `branch_cleanup_failure_retains_merge_evidence_and_retries_after_lock_release`
failed once in CI run [52221420074](https://github.com/skills-yaml/nib/actions/runs/52221420074)
at `6c52464`. This defect causes the same failure when the random name of the test folder
ends in `sk`, which is rare. The test printed neither the error nor the folder name, so
**that failure could not be attributed with certainty to this defect**.

**Target outcome:** a subagent's work can be merged whatever the project folder is called,
and the check of where the verification ran stays as strict as before.

## Scope

- Check the real folder in which the verification command ran.
- Keep the saved and displayed output redacted.
- Make the merge tests print why a merge failed.

### Non-Goals

- Changing the secret pattern or what is redacted.
- Changing the format of saved subagent records.
- Other places that use redacted text, outside the check of the verification folder. One is
  known: a session in a separate worktree of a folder such as `flask` stops with an error
  after a required check passes (`src/agent/loop/verify.rs`). See
  [T105](../../development/agent-runtime/T105_plan_verification_in_folders_named_like_a_secret.md).

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A subagent's work can be merged in a project folder named `flask`. | Integration test with a merge and a retry. |
| AC-2 | The same works for a folder named `task-manager` with a worktree in `<project>/.nib`. | Integration test. |
| AC-3 | A verification that ran in another folder, or whose folder is unknown or missing, still refuses the merge, also when both paths look the same after redaction. | Unit tests. |
| AC-4 | The real folder is not part of the evidence, and the saved command output stays redacted. | Unit and integration tests. |
| AC-5 | The folder of an earlier command is never used for a later one. | Unit test of the tool executor. |
| AC-6 | A merge test that fails prints the merge error. | Test changes and independent review. |
| AC-7 | The full gates pass, including Windows before main delivery. | `task verify` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-28 against `6ee56c6d95b5209122b04b0f2bad40542bf0eb77`. The tests named here passed on
Linux, macOS and Windows in hosted CI run [52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954).

- **AC-1: met.** `merge_succeeds_when_the_state_folder_looks_like_a_secret`.
- **AC-2: met.** `merge_succeeds_when_the_project_path_looks_like_a_secret`.
- **AC-3: met.** `verification_evidence_is_checked_against_the_real_folder`. In the
  independent review each refusal check was disabled separately, and the test failed each
  time.
- **AC-4: met.** The AC-1 and AC-2 tests check that the saved output is redacted;
  `the_real_terminal_folder_is_kept_apart_from_the_redacted_result` checks the shown one.
  The folder in which the command ran is passed to the check separately and is not saved.
- **AC-5: met.** `the_real_terminal_folder_is_kept_apart_from_the_redacted_result`.
- **AC-6: met.** The merge tests print the merge error; confirmed in the independent review.
- **AC-7: met.** `task verify` on Linux and the hosted run passed,
  including Windows. The
  revision delivered to `main` passed in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) on all three platforms.

## Test Evidence

Recorded 2026-12-28 on Linux, before review:

- Without the fix, the merge tests for `flask` and `task-manager` failed with "verification
  terminal cwd is unavailable"; the same steps passed in a folder named `flaxx`. With the
  fix they pass.
- For AC-3 and AC-5 the old behavior was put back for a failing run; the tests pass with
  the fix.
- The test that failed in CI passed 200 of 200 repeats on an idle machine and 100 of 100
  under processor and disk load. This does not rule out another cause of the CI failure.

## Affected Areas

`src/tools/executor/`, `src/tools/delegation/`, their tests, and `tests/delegation.rs`.

## Implementation Plan

1. Join the 0.8.3 reservation without another bump.
2. Add the merge tests and record that they fail.
3. Pass the real folder to the check, separately from the evidence.
4. Add the unit tests, and repeat the test that failed in CI.
5. Update the records, obtain independent review, run the final gates.

## Validation Gates

- During development: the delegation tests, `tools::executor` tests, `task check`,
  `task docs:check`, `task versions:check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes a safety check before a merge.
- Windows Tests before main delivery; they do not run for `development`.

## Risks and Compatibility

- The check compares the same folders as before, only without redaction. Without a real
  folder the merge is refused.
- Saved records keep their format, so older versions can read them. A merge that failed
  because of this defect works on a retry with this version.
- Rollback: revert the change; no saved data changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-subagent-cleanup-lease | Compatible fix; joins the unreleased 0.8.3 without another bump. |

## Memory Impact

Status: updated
Rationale: The rule that checks use the real folder, not the redacted one, is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-28:** Created in development after the Linux test failure in CI run 52221420074.
- **2026-12-28:** An independent security review approved `6ee56c6` without blocking findings.
- **2026-12-28:** Full CI run [52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954) (unmodified workflow) passed for `6ee56c6` on Linux,
  macOS and Windows with no failed test: 4,841 test results on Linux, where the suite runs
  more than once, 2,190 on macOS and 2,034 on Windows. `task verify` on `6ee56c6` passed on
  Linux: 2,240 tests, no failures.
- **2026-12-28:** PR [#96](https://github.com/skills-yaml/nib/pull/96) merged this task into `development` as
  `e12c14ad7220f138d8a3ababd7ce7a80a198acf9`. Moved to `test`.
- **2026-12-28:** Verified that public `development-latest/nib-release.json` binds `0.8.3` to
  `e12c14ad7220f138d8a3ababd7ce7a80a198acf9` with all four native archives (Release Artifacts run
  [52246561205](https://github.com/skills-yaml/nib/actions/runs/52246561205), attempt 2). In attempt 1 the Apple Silicon build did not start,
  because GitHub had no free machine. Marked
  `nib-subagent-cleanup-lease` `released`.
- **2026-12-28:** CI at `e12c14a` after the merge is incomplete, because `macOS Tests` never
  started: GitHub had no free machine. This gives no macOS result, neither a pass nor a test
  failure, although GitHub shows both runs as failed.
  - Push run [52246561064](https://github.com/skills-yaml/nib/actions/runs/52246561064): Linux passed; macOS did not start in four attempts;
    Windows is skipped for pushes to `development`.
  - Run [52246569764](https://github.com/skills-yaml/nib/actions/runs/52246569764) for pull request
    [#85](https://github.com/skills-yaml/nib/pull/85) into `main`: Linux and Windows passed; macOS did
    not start.
  - The identical tree at `6ee56c6` passed on Linux, macOS and Windows in run 52230970954. The
    revision delivered to `main` still needs its own full pass.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`. AC-7 is met for
  the delivered revision.

## Integration Evidence

Revision: e12c14ad7220f138d8a3ababd7ce7a80a198acf9
Outcome: passed

PR [#96](https://github.com/skills-yaml/nib/pull/96) merged into shared `development` on 2026-12-28T07:17:45Z, pinned to
head `6ee56c6d95b5209122b04b0f2bad40542bf0eb77`. The merged tree is identical to that head. Pull request run [52239752152](https://github.com/skills-yaml/nib/actions/runs/52239752152) passed on
Linux and macOS; `Windows Tests` does not run for pull requests into `development`. It
passed in run [52230970954](https://github.com/skills-yaml/nib/actions/runs/52230970954) of the same commit. No second version bump was applied. Main delivery and publication are separate.

## Main Merge Evidence

Revision: bf76e8e47abd3d44a093daaca9019b58a0e44376
Outcome: passed

PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development` into shared `main` on
2026-12-28T11:01:15Z, pinned to head `e4670d9499de5f195b2d9eea6dc41fc5022b3394`. The merged
tree is identical to that head.

Full CI run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) passed
on that head with no failed test: 4,843 test results on Linux, where the suite runs more than
once, 2,191 on macOS and 2,035 on Windows. An independent final review approved the head
without blocking findings and also ran the full suite on Linux: 2,241 tests passed. The review
is recorded here, not on GitHub.

CI and the production build for the merge commit itself had not finished when this was
recorded; this evidence does not rely on them. Publication is tracked separately: a production
release needs the approval of the owner and is not part of this evidence.
