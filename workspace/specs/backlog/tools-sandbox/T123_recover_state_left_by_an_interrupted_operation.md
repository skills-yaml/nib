# T123: Recover State Left by an Interrupted Operation

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

**Priority: high.** This is the next change after 0.8.4.

### Main item: a failed start can block subagents in a large repository

When the start of a subagent fails, or nib is killed, after its worktree is created and before it
is handed over, the next list or start of a subagent deletes that worktree. This has a fixed limit
of 3 seconds (`SUBAGENT_PRECOMMIT_CLEANUP_TIMEOUT`). nib first renames the worktree folder, or its
Git registration, and then deletes the content. If the limit ends in between, nib refuses the
renamed folder from then on, and every list and start in that project fails.

**Measured** with the production limit on one Linux machine, with small files on a local disk:

| Files | Unoptimized build | Optimized build |
| --- | --- | --- |
| 10,000 | works | works |
| 20,000 | blocked | works, right at the limit (3.02 s) |
| 40,000 | blocked | blocked |

- After the trigger, a large repository is blocked nearly every time. A slower disk is expected to
  block with fewer files.
- In a whole run with 20,000 files (unoptimized), the first list failed after 3 seconds, and so did
  the next three.
- Starts that succeed are not affected; one with 40,000 files worked.

**The messages do not help to repair it:**

- In the same process: "failed to validate managed worktree path: No such file or directory".
- After a restart: "persisted cleanup quarantine requiring exact physical recovery". It names the
  original path, not the renamed folder.

**No work is lost, from reading:** the worktree of a failed start was never handed to a subagent, a
merge commits first, `/land` shows a preview first, and a folder that changes while it is renamed
is not deleted. A renamed and possibly half deleted folder remains.

### Further items: rarer leftovers

From reading, not observed:

- **When nib is killed** while it prepares or removes the session folder of a launch, or creates the
  subagents folder for the first time: an empty identity marker, a renamed marker or anchor, or a
  subagents folder without its receipt. nib refuses each of them.
- **When saving the first record of a subagent is interrupted:** its temporary file remains, because
  its name is never used again. As long as it exists, nib deletes no unused owner lease (since
  T106).
- **When nib is killed while it saves the main configuration:** reading the configuration during a
  cancellation waits until its time limit, as long as the temporary file exists.

[T120](../../development/tools-sandbox/T120_complete_the_replacement_of_a_state_file.md) lets nib
finish short steps when a time limit expires, but covers none of the states above.

**Target outcome:** a failed start never blocks subagents in a project, whatever its size. nib
recovers the other states by itself, or names the exact file and the safe repair. It never deletes
something that it cannot attribute.

## Scope

- **Main item:** design how nib finishes the deletion of a renamed worktree folder or Git
  registration, over several attempts if needed, and how listing and starting work meanwhile. The
  saved ownership proof holds the identity of both folders.
- **Main item:** an error about a renamed folder names that folder.
- Recover the rarer leftovers listed above. They can move to their own spec if they delay the main
  item.
- Decide whether the shared deletion of state files follows the rule of T120 after the rename.

### Non-Goals

- Records that are damaged or missing after a crash during their replacement. A separate spec
  covers them; both must agree on when nib may delete a file.
- Deleting a folder or file whose owner is unknown.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | With the production limit and a worktree of at least 40,000 files, subagents can be listed and started after a start failed before the handover, and the worktree is deleted in the end. | An end-to-end test or a recorded run that fails before the change, also after a restart. |
| AC-2 | After a time limit ends at any point of a worktree deletion, a later cleanup finishes it. | A test that ends the limit at every step; it fails before the change. |
| AC-3 | If nib refuses a renamed folder, the error names that folder and the safe repair, in the same process and after a restart. | A test of both messages. |
| AC-4 | A renamed folder with another identity, or without a proof, is kept and refused. | Tests, and the existing ones unchanged. |
| AC-5 | After nib is killed at the listed points, subagents can be listed and started, or the error names the file and the safe repair. | Tests with the states written by hand. |
| AC-6 | A leftover temporary record no longer prevents the deletion of unused leases, and a lease that is in use is kept. | A test for each. |

## Affected Areas

`src/fs_security.rs`, `src/sandbox/worktree/`, `src/session/`, `src/tools/delegation/`,
`src/daemons/state/`, `src/config/`, and their tests.

## Implementation Plan

1. Reproduce the block with a large worktree and the production limit.
2. Decide the recovery of a renamed worktree folder, with an independent review of the decision.
   Raising the limit alone only moves the size at which it blocks.
3. Reproduce each of the rarer leftovers with a test.
4. Reserve and apply a patch version, then implement the change with its tests.
5. Obtain independent data-integrity review and run the final gates.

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
- **2026-12-28:** The second review of T120 measured the worktree block in large repositories.
  It became the main item with high priority, next after 0.8.4.
