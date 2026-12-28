# T108: Redact Timer Errors Saved in Sessions

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

When a timer cannot be created, nib saves the error in the session without redaction. The error can contain the path of nib's state folder, which
includes the name of the project folder. If that name contains a configured secret, the
secret is saved with it.

**From reading at `bef7276`, not observed:**

- The event `timer_schedule_failed` (`record_schedule_failure` in `src/tools/core.rs`) saves
  the error as it is. The code that writes it has no access to the configured secrets.
- The same error is also written to the daemon audit log.
- The event `timer_failed` has the same defect, but current nib runs do not produce it. Only
  `TaskManager::spawn_session_timer` (`src/daemons/task.rs`) writes it, and its only caller
  in this repository is a test. The function is public, so code outside this repository
  could call it.
- A path appears in the error only when nib's own task or session files are damaged or
  cannot be read or written.
- The session details and activity list redact text before they show it. The saved session
  is what holds the raw error.

**Checked and not affected:** the event `scheduled_agent_run_failed`.

- During recovery (`reconcile_expired_job` in `src/daemons/workload/split_01.rs`) its error
  is always the same fixed text, "worker lease expired; completion is unknown and the job was
  not replayed". The only caller outside tests passes that constant, so no path can appear.
  The code does not redact it, so a later caller with another error would have to.
- If saving that event fails, the failure text goes to the task record, not to the session.
- For a scheduled run that failed, the error is a fixed text or is redacted with the
  configured secrets before it is saved.

[T105](../../development/agent-runtime/T105_plan_verification_in_folders_named_like_a_secret.md)
names the timer errors as a known limit.

**Target outcome:** timer errors saved in a session or in the daemon audit log contain no
configured secret, and still say what failed.

## Scope

- Redact the error of `timer_schedule_failed` and of its audit log entry before they are
  saved.
- For `timer_failed`, either remove the unused `spawn_session_timer` with its event, or
  redact its error in the same way.

### Non-Goals

- Changing the secret pattern.
- Cleaning sessions or logs that were saved before.
- The name of the project folder in nib's own state files, which nib needs to find the
  project.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | `timer_schedule_failed` does not save a configured secret that is part of the state folder's path. | Test that causes the error with damaged or unwritable files; it fails before the change. |
| AC-2 | The daemon audit log entry of this error does not contain it either. | The same test. |
| AC-3 | The saved error still names the failed step and the reason. | The same test. |
| AC-4 | No code saves an unredacted `timer_failed` error. | The function is removed, or a test as for AC-1. |

## Affected Areas

`src/tools/core.rs`, `src/daemons/task.rs`, the code that gives them the configured secrets,
and their tests.

## Implementation Plan

1. Reproduce the error with a configured secret in the folder name.
2. Decide how this code gets the configured secrets without saving them, and whether
   `spawn_session_timer` is removed. It is public, so removal can affect other users of the
   library.
3. Reserve and apply a patch version, then implement the change with its tests.
4. Obtain independent security review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the timer, daemon and executor tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes what is redacted before it is saved.

## Risks

- **Secrets in more places:** the code must receive the configured secrets, and must not
  write them to a task record.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the security review of T105. No code change or
  version reservation.
- **2026-12-28:** Corrected after the review of T105: current nib runs do not produce
  `timer_failed`.
