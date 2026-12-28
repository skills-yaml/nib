# T100: Windows Home Folder and External Editor

**Status:** Done.
State: done
Primary Feature: interactive
Status Rationale: Confirmed shared development merge 035377b6e99fddace235f33c3a7772ba23ff039a via PR #92 on 2026-12-28, pinned to independently reviewed head 1025011 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; member of patch 0.8.2 (nib-reliability-fixes), applied once; development publication of 0.8.2 verified at 035377b; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

Windows does not normally set `HOME`. Some nib features read only that variable, so on
Windows `nib skill list`, global skill installation and removal fail, and global skills
and the global `AGENTS.md` are not found.

The external editor also fails when Windows PowerShell cannot set permissions on the
private draft folder. The draft is kept, but nib does not show why it failed. A likely
cause is a module path inherited from PowerShell 7.

**Target outcome:** these features work on Windows without setting `HOME`, and the
editor opens or explains why it cannot.

## Scope

- Use one home lookup: `HOME`, then `USERPROFILE`, ignoring empty values.
- Apply it to global skills, the global `AGENTS.md` and `nib doctor`.
- Run the permission step without the inherited PowerShell module path and report its error.

### Non-Goals

- Changing `NIB_HOME`, `NIB_SKILLS_DIR` or sandbox environment handling.
- Changing skill folder locations or editor selection.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | Without `HOME`, global skill commands and discovery use the same folder below `USERPROFILE`. | Unit tests on all platforms. |
| AC-2 | Without `HOME`, the global `AGENTS.md` below `USERPROFILE` is applied. | Unit test. |
| AC-3 | `HOME` still takes precedence; without either variable, the error is clear. | Unit test. |
| AC-4 | On Windows the external editor works when nib inherits a PowerShell 7 module path. | Windows CI test. |
| AC-5 | If the private folder cannot be prepared, the draft is kept and the reason is shown. | Independent review. |
| AC-6 | The user guide describes the lookup, and the full gates pass, including Windows before main delivery. | `task docs:check`, `task verify` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-28 against `3cf6037bb048cdc21799e2db12a282a0111dc251`. Hosted CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) passed on Linux,
macOS and Windows.

- **AC-1: met.** The skill command, catalog and discovery tests without `HOME` passed on all
  platforms.
- **AC-2: met.** `global_instructions_use_the_user_folder_without_home` passed on all platforms.
- **AC-3: met.** The home lookup tests passed on all platforms.
- **AC-4: met.** `editor_opens_with_a_powershell_7_module_path` passed on Windows. It prepares
  the real private folder; a test function stands in for the editor program.
- **AC-5: met.** Confirmed by independent review.
  `private_editor_directory_failure_shows_a_bounded_reason` checks the text.
- **AC-6: met.** The guide describes the lookup; `task docs:check`,
  `task verify` and `task smoke:interactive` on Linux and the hosted run passed, including Windows. The
  revision delivered to `main` passed in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) on all three platforms.

## Affected Areas

`src/paths.rs`, `src/skill_cmd.rs`, `src/context/skill_catalog.rs`,
`src/context/skills.rs`, `src/context/agents.rs`, `src/doctor.rs`, `src/tui/editor.rs`,
`src/interactive/split_01.rs`,
their tests, and `workspace/docs/user/guide.md`.

## Implementation Plan

1. Join the 0.8.2 reservation without another bump.
2. Add the lookup tests and record that they fail.
3. Add the shared lookup and use it.
4. Fix and test the editor permission step.
5. Update the guide and records, obtain independent review, run the final gates.

## Validation Gates

- During development: `task test:skills`, `task test:agent-context`, `task test:doctor`,
  `task test:interactive`, `task check`, `task docs:check`.
- Frozen candidate: `task verify` and `task smoke:interactive`.
- Independent review, because instruction loading and draft permissions are affected.
- Windows Tests before main delivery.

## Risks and Compatibility

- On Windows, an existing global `AGENTS.md` and global skills start to apply.
- Behavior with a non-empty `HOME` does not change. An empty `HOME` now counts as unset:
  nib uses `USERPROFILE` if it is set, so a project whose state stayed in `.nib` moves to
  that user folder on the next start. Before, nib had no user home in that case, and
  global skills were looked up relative to the current folder.
- Rollback: revert the change; no saved data changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-reliability-fixes | Compatible Windows corrections; joins 0.8.2 without another bump. |

## Memory Impact

Status: updated
Rationale: The shared home lookup rule is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-27:** Created in development after Windows CI run 52099482678.
- **2026-12-27:** Review follow-up: a project in a home folder that is reached through a
  link read its `AGENTS.md` twice, and the folder label was wrong with an empty `HOME`.
  The tests for both failed before the fix and pass with it.
- **2026-12-28:** An independent review approved this task at e02a61b. The later follow-up
  was read in the T099 reviews and found correct.
- **2026-12-28:** Full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) (unmodified workflow) passed for 3cf6037
  on Linux, macOS and Windows, and `task verify` passed on Linux with 2,226 tests.
- **2026-12-28:** PR [#92](https://github.com/skills-yaml/nib/pull/92) merged this task into `development` as
  `035377b6e99fddace235f33c3a7772ba23ff039a`. Moved to `test`. An independent review approved the later follow-up at `1025011`.
- **2026-12-28:** Verified that public `development-latest/nib-release.json` binds `0.8.2` to
  `035377b6e99fddace235f33c3a7772ba23ff039a` with all four native archives (Release Artifacts run
  [52208980495](https://github.com/skills-yaml/nib/actions/runs/52208980495)). Marked `nib-reliability-fixes` `released`.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`.

## Integration Evidence

Revision: 035377b6e99fddace235f33c3a7772ba23ff039a
Outcome: passed

PR [#92](https://github.com/skills-yaml/nib/pull/92) merged into shared `development` on 2026-12-28T02:22:18Z, pinned to
head `1025011f7792e761edc3a9781247b6ebbc9497af`. The merged tree is identical to that head. Pull request run [52203351530](https://github.com/skills-yaml/nib/actions/runs/52203351530) passed on
Linux and macOS; `Windows Tests` does not run for pull requests into `development`. It
passed in run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037`, whose code and tests are identical; only spec files
changed after it. No second version bump was applied. Main delivery and publication are separate.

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
