# T104: Subagent Merges in Folders Whose Name Looks Like a Secret

State: development
Primary Feature: tools-sandbox
Status Rationale: Active implementation on 2026-12-28; joins the unreleased patch 0.8.3 (nib-subagent-cleanup-lease) without another bump; independent review and integration remain pending.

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
- Other places that use redacted text, outside the check of the verification folder.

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
