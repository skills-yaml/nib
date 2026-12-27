# T098: Visible Permission Posture After Session Changes

State: development
Primary Feature: tools-sandbox

## Problem and Outcome

Follow-up to [T094](../../test/tools-sandbox/T094_cli_permission_flags_and_command_unification.md).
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
