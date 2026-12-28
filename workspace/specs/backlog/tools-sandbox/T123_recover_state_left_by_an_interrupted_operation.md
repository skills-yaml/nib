# T123: Recover State Left by an Interrupted Operation

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

[T120](../../development/tools-sandbox/T120_complete_the_replacement_of_a_state_file.md) lets
nib finish short steps when a time limit expires. Some states remain that nib does not recover.
Several of them stop the cleanup that runs before subagents are listed or started.

**Observed on Linux:** a time limit that ends while a worktree is deleted leaves its folder, or
its Git registration, under a new name. Every later cleanup refuses it with "persisted cleanup
quarantine requiring exact physical recovery". T120 lists the measurements.

**From reading, not observed:**

- **When nib is killed** while it prepares or removes the session folder of a launch, or creates the
  subagents folder for the first time: an empty identity marker, a renamed marker or anchor, or a
  subagents folder without its receipt. nib refuses each of them.
- **When saving the first record of a subagent is interrupted:** its temporary file remains, because
  its name is never used again. As long as it exists, nib deletes no unused owner lease (since
  T106).
- **When nib is killed while it saves the main configuration:** reading the configuration during a
  cancellation waits until its time limit, as long as the temporary file exists.

**Target outcome:** nib recovers these states by itself, or names the exact file and the safe repair,
and never deletes something that it cannot attribute.

## Scope

- Design how nib finishes the deletion of a renamed worktree folder or Git registration. The saved
  ownership proof holds the identity of both folders.
- Recover the states of a killed nib listed above.
- Decide whether the shared deletion of state files follows the rule of T120 after the rename.

### Non-Goals

- Records that are damaged or missing after a crash during their replacement. A separate spec
  covers them; both must agree on when nib may delete a file.
- Deleting a folder or file whose owner is unknown.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After a time limit ends at any point of a worktree deletion, the next cleanup finishes it. | A test that ends the limit at every step; it fails before the change. |
| AC-2 | A renamed folder with another identity, or without a proof, is kept and refused. | Tests, and the existing ones unchanged. |
| AC-3 | After nib is killed at the listed points, subagents can be listed and started, or the error names the file and the safe repair. | Tests with the states written by hand. |
| AC-4 | A leftover temporary record no longer prevents the deletion of unused leases, and a lease that is in use is kept. | A test for each. |

## Affected Areas

`src/fs_security.rs`, `src/sandbox/worktree/`, `src/session/`, `src/tools/delegation/`,
`src/daemons/state/`, `src/config/`, and their tests.

## Implementation Plan

1. Reproduce each state from reading with a test.
2. Decide the recovery of a renamed worktree folder, with an independent review of the decision.
3. Reserve and apply a patch version, then implement the change with its tests.
4. Obtain independent data-integrity review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the worktree, session, delegation, state and configuration tests, and
  `task check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.
- Independent review, because the change deletes files and folders.

## Risks

- **Deleting too much:** a worktree can hold work that was never committed. nib may only finish a
  deletion that it started and can prove.
- **Different systems:** renaming and deleting open folders differs on Windows.
- **Rollback:** revert the change; no saved format changes are planned.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the review and second revision of T120. No code change or
  version reservation.
