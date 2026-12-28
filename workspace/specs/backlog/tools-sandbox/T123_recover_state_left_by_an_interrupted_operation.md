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

**Until this is fixed,** the user guide describes a repair by hand: move the renamed folder away. It
was tried on Linux; see
[T122](../../development/documentation/T122_guide_for_the_upgrade_from_0_3.md).

**What can be lost, from reading:** a worktree that was never handed to a subagent holds no work of
a subagent. nib does not check for files that somebody else put there; they are deleted with it. A
renamed and possibly half deleted folder remains. Before
[T124](../../development/tools-sandbox/T124_keep_the_work_of_an_ended_subagent.md), this cleanup
could also delete the worktree of a subagent that had ended. T124 stops that and names the cases
that remain.

### Planned together: an interrupted start of any size

[T125](T125_interrupted_start_blocks_subagents.md) records another way in which an interrupted start
blocks every list and start. It does not depend on the size of the repository, and the direction
below does not fix it.

### Rarer leftovers, for a later spec

They need other proofs than a worktree, so they move to their own spec, which is not written yet.
Until then they are recorded here. From reading, not observed:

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
never deletes something that it cannot attribute.

## Direction

From reading and planning; nothing is implemented or tried.

**nib deletes the worktree of a failed start in steps, and continues at the next list or start.
Meanwhile, listing and starting go on.** This is safe because a new subagent has its own id, path
and branch, and the old id stays protected by its preparation file and ownership record. Whether
listing and starting go on is still open as D3.

Resuming the deletion alone is not enough. These cases block every time, however often nib tries:

- more than 200,000 entries or more than 64 folder levels, because the scan before the deletion
  refuses them;
- a scan that needs the whole limit, because each attempt starts over;
- links or junctions inside the worktree on Windows;
- possibly a failed `git worktree add` that leaves a registration nib cannot attribute.

| Alternative | Why not |
| --- | --- |
| Finish the deletion once it has begun | It holds a lock, so other nib processes fail after 5 seconds. |
| Delete in the background | It needs its own lock and shutdown rules, and a short-lived nib must still resume. |
| A longer limit | It only moves the size at which it blocks. |

### When nib may delete the rest

Only if all of these hold:

1. The receipt id and the path match the preparation file, and nib holds the lock for preparations.
2. The saved phase shows that nib had begun this deletion (`Removing`), or that the creation of the
   worktree had not finished (`Intent`). In phase `Intent`, nib deletes without saving `Removing`
   first.
3. The original name does not exist.
4. The folder has exactly the reserved name for this path.
5. Its identity equals the saved one.
6. The worktree was never handed to a subagent.

nib keeps the folder and refuses, as today, if the identity differs, both names exist, or the
ownership record is missing or unreadable. The same holds for the worktree of a session and for one
in which a subagent worked. A device number that changed after a restart also means refusal.

## Open Decisions

| ID | Question | Proposal |
| --- | --- | --- |
| D1 | May nib also delete files that somebody wrote into such a folder after the deletion began? | Yes, but only in worktrees that were never handed to a subagent. Keeping the files needs a new saved field, which older versions may not accept. |
| D2 | Do worktrees of sessions, and those a subagent used, keep today's refusal? | Yes. They can hold real work and do not block the list. |
| D3 | Do listing and starting go on while a cleanup is unfinished, with a visible note? | Yes. |

All three are open. They must be decided before development starts.

## Scope

- Finish the deletion of a renamed worktree folder or Git registration as described under Direction,
  within the conditions above and the open decisions.
- An error or note about a renamed folder names that folder.

### Non-Goals

- The rarer leftovers above, and whether the shared deletion of state files follows the rule of T120
  after the rename. The later spec covers both.
- Worktrees of sessions and worktrees in which a subagent worked (D2), and deletion in the background.
- Records that are damaged or missing after a crash during their replacement. A separate spec
  covers them; both must agree on when nib may delete a file.
- Deleting a folder or file whose owner is unknown.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | With the production limit and a worktree of at least 40,000 files, and with more than 200,000 entries, subagents can be listed and started after a start failed before the handover, and the worktree is deleted in the end. | An end-to-end test or a recorded run that fails before the change, also after a restart. |
| AC-2 | After a time limit ends at any point of a worktree deletion, a later cleanup finishes it. | A test that ends the limit at every step; it fails before the change. |
| AC-3 | If nib refuses a renamed folder, the error names that folder and the safe repair, in the same process and after a restart. | A test of both messages. |
| AC-4 | A renamed folder with another identity, or without a proof, is kept and refused. | Tests, and the existing ones unchanged. |
| AC-5 | An entry that nib refuses to delete does not stop listing or starting; it is kept and named. | Tests with such an entry on Unix and on Windows. |
| AC-6 | Two unfinished cleanups together do not exceed the time limit of a list. | A test with two large worktrees. |
| AC-7 | A worktree in which a subagent ran is never deleted by this cleanup. | A test, and those of T124. |

For the later spec about the rarer leftovers:

- After nib is killed at the listed points, subagents can be listed and started, or the error names
  the file and the safe repair.
- A leftover temporary record no longer prevents the deletion of unused leases, and a lease that is
  in use is kept.

## Affected Areas

`src/fs_security.rs`, `src/sandbox/worktree/`, `src/tools/delegation/`, `src/tools/core.rs`, and
their tests.

## Implementation Plan

1. Decide D1 to D3, and write the later spec for the rarer leftovers.
2. Reserve and apply a patch version.
3. Reproduce the block with a large worktree and the production limit.
4. Add the deletion in steps with its tests, then use it for worktrees that were never handed over.
5. Let listing and starting go on, and show what is unfinished.
6. Repeat the recorded run with large worktrees, also after a restart.
7. Obtain independent data-integrity review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the worktree and delegation tests, and `task check`.
- Frozen candidate: `task verify`, and CI on Linux, macOS and Windows.
- Independent review, because the change deletes files and folders.

## Risks

- **Deleting too much:** a worktree can hold work that was never committed. nib may only finish a
  deletion that it started and can prove.
- **A partly deleted folder:** without the full scan, nib can delete a part and then stop at an entry
  it refuses. This is acceptable only for worktrees that were never handed over.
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
- **2026-12-28:** Planning recorded the direction, the conditions for a deletion and the open
  decisions D1 to D3, and moved the rarer leftovers to a later spec. T124 corrects the loss of work
  that was found during this planning.
- **2026-12-28:** A repair by hand was tried on Linux and added to the user guide with T122.
- **2026-12-28:** The review of T124 found a second block after an interrupted start, recorded as T125.
