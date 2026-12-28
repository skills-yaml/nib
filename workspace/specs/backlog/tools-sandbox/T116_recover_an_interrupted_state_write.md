# T116: Recover an Interrupted State Write

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

nib replaces a state file in steps. If the replacement stops in a short window between them, the
file is missing or its old version remains beside it, and nib refuses to continue. There are two
ways into this state:

- nib is killed during the replacement.
- In versions without T120: a time limit expires during the replacement while nib keeps running.
  nib then reports an error, and the state remains. If the new file is already in place and its old
  version remains, the file can be read, but every later save refuses.

[T120](../../development/tools-sandbox/T120_complete_the_replacement_of_a_state_file.md)
lets the replacement finish, so an expired time limit no longer leaves this state. It reproduced the
state on Linux. It does not repair files that are already in it, and it does not cover a kill. Both
stay in this record.

**Observed on Linux on 2026-12-28:**

- **Sessions in files** (profiles with their own `state_dir`, and all sessions of 0.3.1): the
  session file is missing, and every session of that profile is refused, also new ones, with
  "atomic state target is missing while an unproven prior artifact exists". Nothing was lost.
  Renaming `.nib-session-*.previous-<id>.json` to `<id>.json` and moving the matching `.tmp`
  file away repaired it. Sessions in the database of the user home are not affected.
- **Configuration:** a kill while `.nib/config.toml` is replaced has the same effect, or leaves
  both files: "atomic state target and an ambiguous prior artifact both exist".

**From reading:** other state files use the same code in `src/daemons/state/dir_atomic.rs`; the
messages come from `recover_atomic_transaction_once`. For a subagent record, the subagent is
reported as not found and is missing from the list, although its old record is complete.

**Target outcome:** nib recovers by itself where the files prove what happened. Otherwise it
names the file and the step that repairs it.

## Scope

- If the file is missing, and its old version and the unfinished new one exist without a
  living writer: restore the old version.
- If the file is provably the finished new version: keep it and remove the old one.
- If both exist without that proof: keep the file, move the old version aside and name it.
- In every other case: refuse as today, and name the file and the step.
- Repair files that an older nib left in this state, after a kill or an expired time limit.
- One recovery for all state files that use this code.

### Non-Goals

- Recovering while another process may be writing.
- Deleting a version whose origin is not proven.
- Changing how files are written or stored. T120 already changes what a time limit may interrupt.
- Unfinished deletions and the session folder of a launch;
  [T123](T123_recover_state_left_by_an_interrupted_operation.md) records them.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After a kill at any step of a session or configuration write, nib starts with the complete old or new content. | Test that kills a real process at each step; it fails before the change. |
| AC-2 | A write that nib reported as saved is never replaced by older content. | The same test, with a check of the reported writes. |
| AC-3 | Recovery never acts while a writer lives, and two recoveries at once give one result. | Tests with a live writer and with parallel starts. |
| AC-4 | An unproven version is never deleted, and the message names it and a step that works. | Tests of each remaining case. |
| AC-5 | One damaged session does not block the other sessions of the profile after recovery. | Test with several sessions. |
| AC-6 | Messages show no content of the files. | Test with a key in the old configuration. |
| AC-7 | A file left by an expired time limit, missing or beside its old version, can be read and saved again. | Test with both states of a subagent record; it fails before the change. |

## Affected Areas

`src/daemons/state/dir_atomic.rs`, its callers for sessions, configuration and subagent
records, their tests, and `workspace/docs/user/guide.md`.

## Implementation Plan

1. Write a test that stops a real process at each step, for Linux, macOS and Windows.
2. Record the proof for each case, including what a loss of power can leave.
3. Implement the recovery and the messages.
4. Reserve and apply a patch version, obtain independent review, update the guide and run the
   final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the state, session, configuration, delegation and migration tests, and
  `task check`.
- Frozen candidate: `task verify`, and hosted CI for macOS and Windows.
- Independent review, because a wrong recovery can lose data.

## Risks

- **Wrong recovery:** restoring an old version over newer data. Recovery never replaces an
  existing file.
- **Different systems:** Linux publishes the new file differently from macOS and Windows, so
  the remaining files prove less there.
- **Private data:** a version that was moved aside can contain API keys or conversations. It
  stays readable only for the owner, and the message says that it can be deleted.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog after tests with interrupted writes. No code change or
  version reservation.
- **2026-12-28:** Corrected: an expired time limit in a running process leads to the same state,
  not only a kill. Took over the recovery of an interrupted configuration change from
  [T113](T113_recover_and_report_problems_after_an_upgrade.md).
