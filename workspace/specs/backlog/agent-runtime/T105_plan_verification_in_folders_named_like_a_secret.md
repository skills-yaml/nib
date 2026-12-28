# T105: Plan Verification in Folders Whose Name Looks Like a Secret

State: backlog
Primary Feature: agent-runtime

## Problem and Outcome

In some project folders, a run stops with an error after a required check of its plan has
passed. The error starts with "resolve verification worktree".

nib hides text that looks like an API key before it saves a tool call. Some folder names
look like one, as described in
[T104](../../test/tools-sandbox/T104_subagent_merge_with_redacted_paths.md). After a check
passes, `src/agent/loop/verify.rs` reads the folder of the check from the saved tool call.
The redacted path does not exist, so the check cannot be recorded.

- **Observed on Linux:** a session in a separate worktree of a project folder named `flask`
  stops this way.
- **From reading:** the same happens to a session that works in place when the project path
  itself matches, for example `task-manager`.
- **From reading:** in such folders, the record of a run lists its changed files as unknown
  (`src/agent/loop/workspace_record.rs`).

Files are kept, and nothing is marked as verified by mistake: the error comes before the
result of the check is saved.

**Target outcome:** a plan's checks can be recorded whatever the project folder is called,
and they stay as strict as they are now.

## Scope

- Use the real folder when nib records a passed check and compares files with it later.
- Do the same for the changed files in the record of a run, if the reading is confirmed.
- Keep saved and displayed text redacted.

### Non-Goals

- Changing the secret pattern or what is redacted.
- Subagent merges, which T104 covers.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A passed check is recorded and the run continues in a separate worktree of `flask` and in place in `task-manager`. | Tests that fail before the change. |
| AC-2 | A check is still refused or marked stale in every case in which it is today. | Existing verification tests, with every assertion kept. |
| AC-3 | Saved and displayed text stays redacted, and a path that contains a configured secret is not saved. | Tests of the saved session and of the displayed text. |
| AC-4 | The record of a run lists the changed files in such a folder. | Test in `task-manager`; not applicable if the reading is refuted. |

## Affected Areas

`src/agent/loop/verify.rs`, `src/agent/loop/workspace_record.rs`, the tool call records they
read, and their tests.

## Implementation Plan

1. Reproduce the in-place case and the changed files case, and record the results.
2. Decide how the real folder reaches the check without saving a secret.
3. Reserve and apply a patch version, then implement the change with its tests.
4. Obtain independent security review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the plan verification tests and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes a verification control next to redaction.

## Risks

- **A secret in a path:** saving the real path could store a secret that redaction hides
  today. AC-3 covers this.
- **A weaker check:** the real folder must come from nib itself, not from command output.
- **Rollback:** revert the change. If the saved format changes, the plan must cover sessions
  saved by either version.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from a finding during T104. No code change or version
  reservation.
