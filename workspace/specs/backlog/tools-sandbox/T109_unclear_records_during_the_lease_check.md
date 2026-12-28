# T109: Unclear Records During the Lease Check

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

Before nib deletes an unused owner lease of a subagent, it reads all subagent records again
([T106](../../development/tools-sandbox/T106_list_subagents_when_one_needs_recovery.md)).
While a record is being replaced, only its temporary names exist for a moment, and nib then
keeps all leases. Two problems remain.

**1. A record can be missed.** If a record is replaced while the folder is read, the read can
show neither the record nor its temporary names.

- **Observed on Linux** in the review of T106: one running record was replaced without pause,
  1,511 times in 60 seconds, in a folder of about 3,000 records. 1 of 339 reads missed it.
- nib deletes a needed lease file only if three more things come together: nobody holds the
  lease, the record is not in the list read before, and the replacement happens during that
  read. Reading that subagent and listing then fail. This full sequence was not observed.

**2. A leftover temporary file blocks the cleanup.** If nib ends while it saves a record, a
`.tmp` file can stay in the records folder. It is removed only when the same record is saved
again, so it can stay for good. Until then, no unused lease is removed.

- **Reproduced** in the same review, with files placed by hand.
- **From reading:** the leases then grow slowly. Beyond 11,024 entries, listing and starting
  subagents would fail.

**Target outcome:** a replacement never causes a needed lease to be deleted, and an abandoned
temporary file does not stop the cleanup.

## Scope

- Recognize that a record may have been missed, and keep the leases then.
- Tell an abandoned temporary file from one that is in use.

### Non-Goals

- Changing the format of records or leases.
- Changing which subagents need recovery.

## Suggestions

Nobody has built or tested these.

1. Read the folder names twice, and keep the leases if the two reads differ or show a
   temporary name. This makes a miss much less likely; whether it rules one out must be
   checked.
2. Use a file lock on the `.tmp` file to recognize an abandoned one. From reading, the writer
   already locks the file right after it creates it (`src/daemons/state/dir_atomic.rs`), but
   the lease check does not look at that lock. The moment between creating and locking must be
   covered. A `.previous-` name still counts as unclear, because it can hold the only copy of
   a record.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | A record that is replaced during the check never loses its lease files. | Test with a fixed order of events, and the repeated replacement from the review before and after the change. |
| AC-2 | An abandoned `.tmp` file does not stop the removal of unused leases. | Test that fails before the change. |
| AC-3 | With a `.tmp` file in use, a `.previous-` name or an unreadable record, all leases are kept. | Tests, and the existing T106 tests with every assertion kept. |

## Affected Areas

`src/tools/delegation/part_05.rs`, possibly `src/daemons/state/`, and their tests.

## Implementation Plan

1. Add the failing tests.
2. Check whether the suggestions close both problems; otherwise choose another way.
3. Reserve and apply a patch version, obtain independent review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the delegation and state tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this decides which files are deleted.

## Risks

- **Deleting too much:** a file in use must never be taken for an abandoned one. AC-3 covers
  this.
- **Cost:** a second read takes longer in large folders.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the review of T106. No code change or version
  reservation.
