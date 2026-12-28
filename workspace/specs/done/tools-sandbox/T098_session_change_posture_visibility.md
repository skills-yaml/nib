# T098: Visible Permission Posture After Session Changes

**Status:** Done.
State: done
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge 5b363afc93c8e7b297e72775a8d2640960ec9e20 via PR #88 on 2026-12-27, pinned to independently reviewed head 3af063f with an identical tree; hosted Linux/macOS CI passed; patch 0.8.1 (nib-session-posture) applied once; development publication of 0.8.1 verified at 5b363af; AC-6 met on 2026-12-28 by CI run 52196160798 of 3cf6037, which contains this change; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

Follow-up to [T094](../../done/tools-sandbox/T094_cli_permission_flags_and_command_unification.md).
The final review for main found that plain mode changes session without showing the new
session's permissions. Resuming a session saved with `auto` or `full-access` prints no
posture and no warning, although T094 AC-2, the README and the user guide promise one.
`/new`, `/clear` and `/fork` have the same gap.

Two related display defects would make the new output wrong or incomplete:

- With a profile root other than the launch folder, `/status`, `/permissions` and
  `/sandbox` read the launch folder, while runs use the profile root.
- `full-access` has a label but no warning line in `/status` and `/permissions`.

**Target outcome:** after every session change, plain mode shows the posture the next
run will use, with a warning when prompts are skipped or the sandbox is off.

## Scope

- Print the session status after each plain-mode session change, and report a failure
  to read it.
- Base the displayed posture on the folder the run works in.
- Refuse `/sandbox full-access` when the launch folder or the profile root is untrusted
  or pinned, as the startup flag does.
- Add a warning line for `full-access`.
- Document that `/new` and `/clear` use configured defaults, and that subagents do not
  inherit session settings.

### Non-Goals

- Changing which instruction files, pins or rules a run enforces.
- Changing TUI session switching, whose footer already follows the active session.
- Changing defaults, saved session data or subagent permissions.
- Reordering the `nib run` posture line and its refusal, or removing unused fields.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | In plain mode, `/session`, `/resume`, `/new`, `/clear` and `/fork` show the new session's permission mode and sandbox level, with the `auto` and `full-access` warnings when they apply. | Portable redirected-input test in `tests/interactive_cli.rs`. |
| AC-2 | If the posture cannot be read after a session change, plain mode says so. | Code inspection in independent review. |
| AC-3 | With a separate profile root, `/status`, `/permissions`, `/sandbox` and the TUI footer show the posture of the profile root. | Unit test in `src/interactive/test_part_1.rs`. |
| AC-4 | `/sandbox full-access` is refused when either folder is untrusted or pinned. | Same unit test. |
| AC-5 | `/status` and `/permissions` warn when `full-access` is in effect, and not otherwise. | Extended sandbox test in `src/interactive/test_part_1.rs`. |
| AC-6 | The user guide describes these behaviors, and the full gates pass, including Windows before main delivery. | `task docs:check`, `task verify`, `task smoke:interactive` and hosted CI. |

## Acceptance Evidence

Recorded 2026-12-27 against `5b363afc93c8e7b297e72775a8d2640960ec9e20`. Line numbers refer to that revision. Verdicts for AC-1 to AC-5 cover Linux and macOS at that revision; their tests also passed on Windows in run 52196160798 of `3cf6037`.

- **AC-1: met on Linux/macOS.** `print_session_posture` (`src/chat/split_00.rs:574`) runs at startup (`:659`), after `/new`, `/clear` and `/fork` (`:828`), and after `/session` and `/resume` (`:838`). Test: `redirected_plain_shows_posture_after_every_session_change` (`tests/interactive_cli.rs:153`). It checks only output printed after the change.
- **AC-2: met.** The same function reports a failure (`src/chat/split_00.rs:584`). The independent reviewer confirmed it in a run: with a configuration broken during the session, `/new` said that it could not show the permissions. No automated test covers this.
- **AC-3: met on Linux/macOS.** `session_execution_posture` (`src/interactive/split_01.rs:1714`) uses `ProfileRegistry::execution_root` (`src/profile/mod.rs:292`). Test: `status_and_sandbox_use_the_profile_root` (`src/interactive/test_part_1.rs:501`), which covers `/status`, `/permissions`, `/sandbox` and the TUI footer's sandbox value.
- **AC-4: met on Linux/macOS.** `session_sandbox_command` (`src/interactive/split_02.rs:836`) checks trust, and `sandbox_boundary_pin` (`:802`) checks pins, in both folders. Tests: the AC-3 test, and `sandbox_changes_are_session_local_and_require_idle_trust_and_an_unpinned_boundary` (`src/interactive/test_part_1.rs:426`) for an untrusted or pinned launch folder.
- **AC-5: met on Linux/macOS.** `format_effective_execution_posture` adds the warning (`src/interactive/split_01.rs:1772`). The test at `src/interactive/test_part_1.rs:426` checks that it appears with `full-access` and not after `/sandbox default`.
- **AC-6: met on 2026-12-28 for a later revision that contains this change.** `workspace/docs/user/guide.md` describes these behaviors: the `/new` and `/clear` entry covers AC-1 and AC-2, and "Sandbox levels" covers AC-3 to AC-5. The text for AC-2 to AC-5 was completed after `5b363af`, in PR [#89](https://github.com/skills-yaml/nib/pull/89). The gates pass on Linux and macOS as listed below. At `5b363af`, `Windows Tests` did not pass: in PR run [52114876064](https://github.com/skills-yaml/nib/actions/runs/52114876064) its "Run tests" step failed on existing library test failures on Windows, which are a separate follow-up. The same library tests failed in run [52099482678](https://github.com/skills-yaml/nib/actions/runs/52099482678), which did not include T098. The step stopped there, so the integration tests, including the AC-1 test, did not run in run 52114876064. The AC-1 test passed on Windows in a separate diagnostic run of `3af063f` with an edited workflow ([52104529517](https://github.com/skills-yaml/nib/actions/runs/52104529517)). That run failed overall and is not gate evidence. With those library tests corrected by T099 to T101, full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037` (unmodified workflow) passed on Linux, macOS and Windows, including the AC-1 test, and `task verify` passed on Linux. The revision delivered to `main` needs its own passing run.

The new and extended tests failed before the fix and passed after it, as reported by the developer.

Gates:

- Local, on `3af063f`: `task check`, `task docs:check`, `task versions:check`, `task test:interactive` and `task smoke:interactive` passed. The full test suite passed as two separate `cargo test` runs with 0 failures and 2 ignored tests, not as one `task verify` run.
- Hosted, on `3af063f`: run [52104365100](https://github.com/skills-yaml/nib/actions/runs/52104365100) passed on Linux, and on macOS at the second attempt. The first macOS attempt failed in an existing test, `scripted_form_fixture_waits_for_delayed_payload_on_a_nonblocking_accepted_socket`, whose fixture accepts a connection without waiting for it.
- Hosted, on `5b363af`: push run [52114870958](https://github.com/skills-yaml/nib/actions/runs/52114870958) passed on Linux and macOS.

## Affected Areas

`src/chat/split_00.rs`, `src/interactive/split_01.rs`, `src/interactive/split_02.rs`,
`src/profile/mod.rs`, `src/interactive/test_part_1.rs`, `tests/interactive_cli.rs`,
`workspace/docs/user/guide.md`, version files, and T094's evidence.

## Implementation Plan

1. Reserve and apply patch 0.8.1.
2. Add the tests and record that they fail.
3. Resolve the run's folder for posture and `/sandbox` checks.
4. Add the warning and print posture after session changes.
5. Update the guide, records and T094's evidence.
6. Obtain independent exact-candidate review and run the final gates.

## Validation Gates

- During development: `task test:interactive`, `task check`, `task docs:check`.
- Frozen candidate: `task verify` and `task smoke:interactive`.
- Independent review, because this is a permission display and control.
- Windows Tests before main delivery; they do not run for `development`.

## Risks and Compatibility

- Session changes print more lines in plain mode. Scripts that read this text may need
  to allow for them.
- `/sandbox full-access` is refused in more cases when a separate profile root is
  untrusted or pinned. This matches the startup flag.
- Rollback: revert the change; no saved data changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-session-posture | Compatible correction of permission display and `/sandbox` checks; fresh 0.8.1 from published 0.8.0. |

## Memory Impact

Status: updated
Rationale: The folder used for displayed posture and `/sandbox` checks is recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-27:** Created in development from the final review of T094 for main. The
  reviewer reproduced the silent plain-mode switch and the profile-root status mismatch.
- **2026-12-27:** Independent Claude Opus review approved `3af063f4e63cf7a033e6a8d08db6df57e93758b5`. PR #88 merged it into `development` as `5b363afc93c8e7b297e72775a8d2640960ec9e20`, together with the commits of PRs #84 and #87. Moved to `test`. The review is recorded here; GitHub shows no review on PR #88.
- **2026-12-27:** Verified that public development-latest/nib-release.json binds 0.8.1 to 5b363afc93c8e7b297e72775a8d2640960ec9e20 with all four native archives (Release Artifacts run 52114870931, attempt 2). Marked nib-session-posture released.
- **2026-12-27:** Completed the user guide text for AC-2 to AC-5 in PR #89. It documents behavior already released in 0.8.1, so no version change applies. AC-6 stayed open for Windows only.
- **2026-12-28:** AC-6 met: full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037`, which contains this change, passed on Linux, macOS and Windows.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`.

## Integration Evidence

Revision: 5b363afc93c8e7b297e72775a8d2640960ec9e20
Outcome: passed

PR [#88](https://github.com/skills-yaml/nib/pull/88) merged into shared `development` on 2026-12-27T13:21:56Z, pinned to reviewed head `3af063f4e63cf7a033e6a8d08db6df57e93758b5`. The merged tree is identical to that head. Hosted Linux and macOS CI passed on both revisions. No second version bump was applied. AC-6 was open for Windows only at that point, and main delivery and production publication remain separate.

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
