# T113: Recover and Report Problems After an Upgrade

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

An upgrade from 0.3.x to 0.8.x loses no stored data in the tested cases, but nib does not tell
the user about two problems, or how to solve them.

**Observed on Linux on 2026-12-28** with the published 0.3.1 and 0.8.3:

- **Interrupted configuration change:** nib was killed before each of its first 640 calls
  that change files. At 5 of these points, neither version could load the project afterwards.
  The message is "atomic state target is missing while an unproven prior artifact exists" or
  "atomic state target and an ambiguous prior artifact both exist". It names
  `.nib/config.toml`, but not the file to restore or a next step.
  - In all 5 cases the prior file was identical to the old configuration. Renaming it, or
    moving it away when both files existed, let nib load the project and finish the migration.
- **Running jobs of the old version:** a background command and a timer of 0.3.1 ended when
  `nib doctor` of 0.8.3 moved the state. No message says so. Their records stay `running`, and
  `nib doctor` reports that everything looks good. `nib task reconcile` marks such a record as
  `failed` after its lease has expired.
- **Text of a timer:** cancelling a timer, or closing its record with `nib task reconcile`,
  replaces the text in the record with "[removed after schedule completion]".
  `nib task list` and `nib task get` do not show the text before that. The session that
  created the timer still holds it, but nib does not say so.
- **Going back:** every start of 0.3.1 after the upgrade creates empty folders, even when it
  refuses to load the project. Moving the saved folders over them nests them. 0.3.1 then stops
  with "session directory identity marker is missing while its persistent anchor remains".

**From reading:**

- The two messages come from `recover_atomic_transaction_once` in
  `src/daemons/state/dir_atomic.rs`. Other changes of `config.toml` and other state files use
  the same code, so an interruption there can have the same effect.
- The text of a release is fixed in `scripts/publish-release.sh`. A release cannot carry a
  notice for users.
- When a profile's environment file is missing or cannot be opened, `nib doctor` reports the
  error without the name of the file (`load_env_file` in `src/profile/mod.rs`). The MCP server
  sends users to `nib doctor` when a profile cannot be loaded. This is not specific to an
  upgrade.
- nib does not migrate a configuration that Git tracks. The message names the settings to
  remove, but not how to keep their values. The guide describes a way through Git's index.

The user guide describes these problems and the manual steps.

**Target outcome:** a user who meets one of these problems learns from nib what happened and
what to do, and can read about it before the upgrade.

## Scope

- Name the prior file and the recovery step in both messages. Recover automatically instead
  only if it can be proven that no newer data is lost and no other process is writing.
- `nib doctor` reports jobs that are recorded as running but whose worker is gone, and names
  the command that closes them.
- The state move warns about jobs of the old version that are recorded as running.
- `nib doctor` names the environment file that it cannot read.
- A release can carry a short notice that is reviewed in the repository.
- nib shows the text of a waiting timer, and `nib task cancel` and `nib task reconcile` show
  it or keep it before they remove it.
- The message about a tracked configuration names the steps that keep the values.

### Non-Goals

- Keeping jobs of an old version alive through the move, or running them again.
- Changing what the move or the migration transfers.
- Changing releases that are already published.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After an interruption at any point of a configuration change, nib either starts or names the file and the step that restores it. | Test that stops the change at each step; it fails before the change. |
| AC-2 | Following the named step makes nib start with the old or the new configuration, complete. | The same test. |
| AC-3 | Automatic recovery, if added, never replaces newer data and never acts while another process writes. | Tests with a live writer and with changed files, and the recorded proof. |
| AC-4 | `nib doctor` lists a job whose worker is gone, and does not list a job that still runs. | Tests with an ended and with a live worker. |
| AC-5 | The state move names running jobs of the old version before it moves their state. | Test with a running job. |
| AC-6 | `nib doctor` names a missing or unreadable environment file of a profile, and never shows its content. | Tests with a missing file and with one that cannot be opened. |
| AC-7 | A release shows its notice, and a release without one is unchanged. | Tests of the release script. |
| AC-8 | The text of a timer can be read before and after it is cancelled or reconciled. | Tests of both commands; they fail before the change. |
| AC-9 | The message about a tracked configuration names a step that keeps the values, and shows no value. | Test with a tracked file that holds a key. |

## Affected Areas

`src/daemons/state/dir_atomic.rs`, `src/daemons/workload/`, `src/state_migration.rs`,
`src/doctor.rs`, `src/profile/mod.rs`, `src/task_cmd.rs`, `src/config/layers.rs`,
`scripts/publish-release.sh`, their tests, and `workspace/docs/user/guide.md`.

## Implementation Plan

1. Add failing tests for the interrupted change and for a job whose worker is gone.
2. Decide between a better message and automatic recovery, and record the reasons.
3. Decide whether the state move only warns about running jobs or waits for them.
4. Reserve and apply a patch version, then implement the change with its tests.
5. Obtain independent review, update the guide and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the state, migration, workload, doctor and release script tests, and
  `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this concerns data integrity and release controls.

## Risks

- **Wrong recovery:** restoring the old file over a newer one would lose a change. The code
  stops today for this reason.
- **False reports:** a job whose lease was not renewed for a moment can still run.
- **Secrets:** the prior file can contain API keys. Messages name it but never show its
  content.
- **Private text:** nib removes the text of finished jobs on purpose, and it can contain
  private data. Decide where it may be shown or kept, and for how long.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from an upgrade test with published versions. The user
  guide was corrected at the same time. No code change or version reservation.
- **2026-12-28:** Extended after the security review of `cfcb80f` with the name of the
  environment file.
- **2026-12-28:** Extended after the review of the upgrade guide with the text of timers, the
  tracked configuration and an older nib that is started before going back.
