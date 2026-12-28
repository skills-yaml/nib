# T110: Show Skipped Prompts With `nib run --yes`

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

`nib run --yes` skips eligible approval prompts, but its start line shows `permission=ask`
and says nothing about the skipped prompts. A reader of the output can conclude that nib
would have asked.

- **Reproduced** on Linux with 0.8.3: `nib run --yes` prints
  `permission=ask sandbox=workspace-write` without a further line. The final review for the
  delivery of 0.8.3 to `main` found this; older versions do the same.
- **From reading:** `run_posture` (`src/run.rs:182`) uses the permission flags, the session
  and the configuration, but not `--yes`. With `--dangerously-skip-permissions` it prints a
  warning.

What `--yes` allows is as documented. Only the display is incomplete.

**Target outcome:** the first lines of `nib run --yes` say that eligible prompts are skipped.

**Related, cosmetic:** a refused `nib run --session` prints a posture before it refuses.
The final review saw this. Nothing runs in that case.

## Scope

- Say at the start of `nib run --yes` that eligible approval prompts are skipped.
- Decide whether a refused `nib run --session` should refuse before it prints a posture.

### Non-Goals

- Changing what `--yes` allows, or the permission mode of the run or session.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | `nib run --yes` says at the start that eligible prompts are skipped. | Test that fails before the change. |
| AC-2 | Without `--yes`, the start lines do not change. | Existing posture tests with every assertion kept. |
| AC-3 | The text does not claim more than `--yes` does: `deny` rules and actions that always ask are not skipped, and `plan` and `policy` modes are described correctly. | Tests per mode and independent review. |

## Affected Areas

`src/run.rs`, its tests, `tests/interactive_cli.rs` and `workspace/docs/user/guide.md`.

## Implementation Plan

1. Add the failing test.
2. Add the line, and decide on the order for a refused session.
3. Reserve and apply a patch version, obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: `task test:interactive` and `task check`.
- Frozen candidate: `task verify` and `task smoke:interactive`.
- Independent review, because this is a permission display.

## Risks

- **Scripts:** one more line of output can affect scripts that read it.
- **Rollback:** revert the change; no saved data changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the final review for the delivery of 0.8.3 to
  `main`. No code change or version reservation.
