# T101: Portable Windows and macOS Tests

**Status:** Done.
State: done
Primary Feature: build-quality
Status Rationale: Confirmed shared development merge 035377b6e99fddace235f33c3a7772ba23ff039a via PR #92 on 2026-12-28, pinned to independently reviewed head 1025011 with an identical tree; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; test-only change without a version impact; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

Several library tests assume Unix path separators, an older state location, a particular
Git line-ending setting or a path form that Git for Windows rejects. They fail on Windows
although the behavior they check is correct in the parts that ran. One HTTP fixture test
also accepts a connection without waiting for it and failed once on macOS.

**Target outcome:** these tests check the same behavior reliably on every platform.

## Scope

- Correct expected locations and path forms.
- Fix the Git line-ending setting in fixtures and test the converting setting separately.
- Wait, with a limit, for the fixture connection.

### Non-Goals

- Changing product behavior, CI workflows or test selection.
- Skipping or disabling a test on any platform.
- Migration tests, which belong to T099.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | The affected tests pass on Windows without being skipped. | Hosted Windows run. |
| AC-2 | With `core.autocrlf=true`, stale edits are refused, consecutive edits work and a rewind restores the original bytes. | New test on all platforms. |
| AC-3 | The fixture waits for its connection for a limited time. | Repeated local runs and hosted macOS CI. |
| AC-4 | No product code changes, and the full gates pass, including Windows before main delivery. | Diff review, `task verify` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-28 against `3cf6037bb048cdc21799e2db12a282a0111dc251`. Hosted CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) passed on Linux,
macOS and Windows.

- **AC-1: met.** The affected tests ran and passed on Windows. The only ignored tests there
  are the opt-in qualification tests for live models and the release binary.
- **AC-2: met.** `edits_and_rewind_work_when_git_converts_line_endings` passed on all platforms.
- **AC-3: met.** The fixture test passed in 50 repeated local runs on Linux and in the hosted
  macOS run.
- **AC-4: met.** The changes of this task are in test code only;
  `task verify` on Linux and the hosted run passed, including Windows. The
  revision delivered to `main` passed in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) on all three platforms.

## Affected Areas

Tests under `src/config`, `src/integrations/mcp_server`, `src/tools/delegation`,
`src/tools/executor`, `src/sandbox` and `src/agent/loop`.

## Implementation Plan

1. Correct the path and location expectations.
2. Fix the Git fixtures and add the line-ending test.
3. Add the limited wait.
4. Run focused tests, a hosted Windows run, review and the final gates.

## Validation Gates

- During development: `task test:worktree`, `task test:sandbox-mounts`, focused tests and
  `task check`.
- Frozen candidate: `task verify`.
- Windows Tests before main delivery.

## Risks and Compatibility

- Later assertions in these tests may show further Windows differences.
- Rollback: revert the change; nothing shipped changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Test-only change; the shipped program is unchanged. |

## Memory Impact

Status: none
Rationale: Test corrections record no new durable decision.

## Evidence and Lifecycle Events

- **2026-12-27:** Created in development after Windows CI run 52099482678 and macOS CI run 52104365100.
- **2026-12-28:** An independent review approved this task at e02a61b. The later follow-up
  was read in the T099 reviews and found correct.
- **2026-12-28:** Full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) (unmodified workflow) passed for 3cf6037
  on Linux, macOS and Windows, and `task verify` passed on Linux with 2,226 tests.
- **2026-12-28:** PR [#92](https://github.com/skills-yaml/nib/pull/92) merged this task into `development` as
  `035377b6e99fddace235f33c3a7772ba23ff039a`. Moved to `test`. An independent review approved the later follow-up at `1025011`.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`.

## Integration Evidence

Revision: 035377b6e99fddace235f33c3a7772ba23ff039a
Outcome: passed

PR [#92](https://github.com/skills-yaml/nib/pull/92) merged into shared `development` on 2026-12-28T02:22:18Z, pinned to
head `1025011f7792e761edc3a9781247b6ebbc9497af`. The merged tree is identical to that head. Pull request run [52203351530](https://github.com/skills-yaml/nib/actions/runs/52203351530) passed on
Linux and macOS; `Windows Tests` does not run for pull requests into `development`. It
passed in run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037`, whose code and tests are identical; only spec files
changed after it. Main delivery and publication are separate.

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
recorded; this evidence does not rely on them. This task changes tests only. Publication is
tracked separately: a production release needs the approval of the owner and is not part of
this evidence.
