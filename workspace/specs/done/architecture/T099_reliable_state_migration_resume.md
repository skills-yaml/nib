# T099: Reliable Resume of the Runtime State Move

**Status:** Done.
State: done
Primary Feature: architecture
Status Rationale: Confirmed shared development merge 035377b6e99fddace235f33c3a7772ba23ff039a via PR #92 on 2026-12-28, pinned to head 1025011 with an identical tree, whose code was independently reviewed at 3cf6037; hosted Linux/macOS CI passed on that head, and CI run 52196160798 passed on Linux, macOS and Windows for the same code; patch 0.8.2 (nib-reliability-fixes) applied once; development publication of 0.8.2 verified at 035377b; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

Follow-up to [T082](../../done/architecture/T082_user_home_runtime_state_and_sqlite_sessions.md)
and [T089](../../done/architecture/T089_long_lived_store_reresolve.md).

nib moves runtime state of older versions from `<project>/.nib` to the user home. If that
move stops partway, the next start creates new profile folders before it resumes. The
resumed move then treats those folders as conflicting state. Durable background tasks
and timers, managed skills, or profile memory can stay in `.nib`, unused. The files are
not deleted.

On Windows, a folder cannot be renamed while another process has it open, so a second
running nib can cause such a stop.

**Target outcome:** an interrupted move resumes completely, an avoidable interruption is
prevented, and affected projects are repaired when that is unambiguous.

## Scope

- Finish an unfinished move before anything else uses the state. If it cannot finish,
  nib does not start in that project and says why.
- Replace an unused destination folder, keeping it aside, unless the new state is in use.
- Recognise a new folder that holds only nib's own maintenance records as unused.
- On Windows, postpone the move while its files or folders are open elsewhere.
- Name leftover entries in `nib doctor`, with the steps to use the old copy.
- Make the migration tests portable to Windows.

### Non-Goals

- Merging two folders that both hold content.
- Detecting idle older nib processes on Linux or macOS.
- Changing the state record format, session import or project re-linking.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | After an interruption at any rename, loading the profiles moves every remaining entry with unchanged content. | Interruption tests through `ProfileRegistry::load`. |
| AC-2 | A destination that holds only folders, zero-length files, nib's own maintenance schedule and audit, or an unchanged copy of the older project memory is kept aside and the legacy entry moves in. | Tests with destinations made by the real task store and by a real agent turn. |
| AC-3 | When both places hold content, neither changes and `nib doctor` names the entry and prints the steps to choose the old copy. | Migration and layout report tests. |
| AC-4 | On Windows, an open file or folder postpones a new move without changes; the move completes once it is closed. | Held-store test on Windows CI. |
| AC-5 | On Windows, an unfinished move with an open entry reports what to close, and finishes afterwards. | Windows-only test. |
| AC-6 | No step deletes user content or follows links. | Tests and independent review. |
| AC-7 | The user guide describes this, and the full gates pass, including Windows before main delivery. | `task docs:check`, `task verify` and hosted CI. |
| AC-8 | While another nib uses the old folder, or a new folder that has to be replaced, an unfinished move stops nib with the reason and changes nothing. Entries of processes that have ended do not block it, and `nib doctor` still reports. | Lease, process record and heartbeat tests; doctor command test. |
| AC-9 | An unfinished move in one profile root does not change how another root is migrated. | Test with two profile roots. |
| AC-10 | Project memory from before profiles reaches the default profile when the folder is first opened directly, even if it was moved earlier as another project's profile root. It never replaces memory the profile has, and it is not given to a later default profile while the marker of an earlier one can be found. | Tests with a second profile root and with a changed default. |

## Acceptance Evidence

Recorded 2026-12-28 against `3cf6037bb048cdc21799e2db12a282a0111dc251`. Unless an entry says otherwise, its
tests passed on Linux, macOS and Windows in hosted CI run
[52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798). Two tests,
`a_profile_folder_that_cannot_be_inspected_does_not_stop_a_start` and
`missing_permissions_name_a_step_that_works`, run on Linux and macOS only.

- **AC-1: met.** The interruption tests load the profiles after a stop at each rename.
  The tests that kill a real process run on Linux and macOS only.
- **AC-2: met.** Tests use folders made by the real task store and by a real agent turn.
- **AC-3: met.** The migration, layout report and `nib doctor` tests follow the printed steps.
- **AC-4: met.** `held_stores_follow_a_migration_without_losing_or_duplicating_writes`
  passed on Windows: open stores postpone the move without a state record, and it
  completes once they are closed.
- **AC-5: met.** `an_unfinished_move_names_the_open_file_and_finishes_once_it_is_closed`
  passed on Windows.
- **AC-6: met.** Tests on Linux and macOS cover links; the independent data-integrity
  review approved the change.
- **AC-7: met.** The guide describes the behavior; `task docs:check`,
  `task verify` on Linux and the hosted run passed, including Windows. The
  revision delivered to `main` passed in run
  [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) on all three platforms.
- **AC-8: met.** Lease, heartbeat and doctor command tests. The test with a record of
  a live process runs on Linux only, where nib supervises commands.
- **AC-9: met.** Test with two profile roots.
- **AC-10: met.** Tests with a second profile root and with a changed default.

## Affected Areas

`src/state_migration.rs`, `src/state_migration_liveness.rs`,
`src/state_migration_sessions.rs`, `src/state_relink.rs`, `src/profile/mod.rs`,
`src/profile/migration.rs`,
`src/session/presence.rs`, `src/daemons/cron.rs`, `src/daemons/task.rs`, `src/doctor.rs`,
their tests, `src/store_relocation_tests.rs`, `tests/doctor_cli.rs`,
`workspace/docs/user/guide.md`, and version files.

## Implementation Plan

1. Reserve and apply patch 0.8.2.
2. Add the resume test and record that it fails.
3. Resume before creating profile folders.
4. Add unused-folder handling and its recheck.
5. Add the Windows check before the first record.
6. Name leftovers in the layout report; make the tests portable.
7. Update the guide and records, obtain independent review, run the final gates.

## Validation Gates

- During development: `task test:store-reresolve`, focused `state_migration::` and
  `profile::` tests, `task test:doctor`, `task check`, `task docs:check`.
- Frozen candidate: `task verify`.
- Independent data-integrity review.
- Windows Tests before main delivery.

## Risks and Compatibility

- A recovered timer that is overdue may run once.
- nib refuses to start in a project with an unfinished move while another nib uses the
  old folder, or a new folder that has to be replaced.
- On Windows, state stays in the project for longer while another program has it open.
- Versions 0.6.0 to 0.8.1 can read the result; the record format is unchanged.
- Rollback: revert the change. Moved state stays valid.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-reliability-fixes | Compatible correction of the state move; 0.8.2 from published 0.8.1. |

## Memory Impact

Status: updated
Rationale: The resume order and the rules for which copy gives way are recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md) and
[workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-27:** Created in development after Windows CI run 52099482678 and source review.
- **2026-12-27:** The resume test failed before the fix: `cron.json` and the managed
  skill were not moved, and the profile memory held the older project memory. It passes
  with the fix, as do tests that interrupt the move before the first rename and after
  each of its 18 renames, and interrupt the resumed run again.
- **2026-12-27:** Windows run 52180712276, a diagnostic run with an edited workflow on the
  earlier version e02a61b, compiled the Windows-only code of that version, and its
  "affected tests" job passed. It is not gate evidence. Full CI of 1c57bef is run
  52189051876 (unmodified workflow). Linux Validate and macOS (2,159 tests) passed.
  Windows: 1,772 passed, 1 failed,
  `doctor_and_help_work_while_an_unfinished_state_move_stops_nib`. All 21 tests that
  failed on Windows before pass there, and the Windows-only code of this task up to
  1c57bef compiled and its library tests passed. The cause of the failure is in the test:
  it expected the short, non-canonical form of the user home and forward slashes, while
  nib's report was complete and correct. The test files after `doctor_cli` did not run on
  Windows, so this run left AC-4, AC-5 and the Windows part of AC-7 open.
- **2026-12-28:** The doctor tests now expect the canonical paths nib prints. With a
  temporary directory written in a non-canonical form, both tests that compare these
  paths failed on Linux before this change and pass with it.
- **2026-12-27:** Independent data-integrity review requested changes. It reproduced two
  cases that left data unused: nib started on partly moved state while the move had to
  wait, and an unfinished move in one profile root skipped the older profile migration of
  another.
- **2026-12-27:** The new tests for both cases, for ended processes, for nib's own
  records, for the older memory, for the markers and for the doctor report failed before
  the follow-up fix and pass with it. A test runs a real agent turn and shows that it
  writes only `cron.json` and `audit.jsonl` with content to the new `daemons` folder.
  Other tests kill a real process at each of 95 steps of a first move and 100 steps of a
  replacement; the next start completes every one.
- **2026-12-27:** A second independent data-integrity review confirmed these fixes and
  reproduced one more case: project memory from before profiles stayed unused, without a
  report, when the folder was first loaded as another project's profile root. The tests for
  this case, for a stop between the copy and its marker, and for the doctor report failed
  before the fix and pass with it. The tests that a later default profile gets no older
  memory and that a profile keeps its own memory passed before and after.
- **2026-12-28:** A third independent data-integrity review reproduced one more case: a
  plain file beside the profile folders stopped nib from starting. Every refusal added to
  profile loading was then checked. The tests for the refusals that were wrong failed
  before the fix and pass with it. The refusals that remain for files, folders and
  permissions name the path and a step; tests do that step for the common ones and start
  again. If a "state moved" marker cannot be written while the only entries left in the
  project are ones that cannot be moved, such as conflicting copies, nib starts, and every
  later start tries again. If no entry is left at all, nib stops, and the message names the
  folder and a step that works. The kill tests completed again at every step.
- **2026-12-28:** The independent data-integrity review approved the range
  7d946c7..3cf6037 without blocking findings.
- **2026-12-28:** Full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) (unmodified workflow) passed for 3cf6037
  on Linux, macOS and Windows with no failed test. It tested the merge of 3cf6037 into
  `main`, whose files are identical to 3cf6037. The 21 tests that failed on Windows before
  all pass there. `task verify` on 3cf6037 passed on Linux: 2,226 tests, no failures.
- **2026-12-28:** PR [#92](https://github.com/skills-yaml/nib/pull/92) merged this task into `development` as
  `035377b6e99fddace235f33c3a7772ba23ff039a`. Moved to `test`.
- **2026-12-28:** Verified that public `development-latest/nib-release.json` binds `0.8.2` to
  `035377b6e99fddace235f33c3a7772ba23ff039a` with all four native archives (Release Artifacts run
  [52208980495](https://github.com/skills-yaml/nib/actions/runs/52208980495)). Marked `nib-reliability-fixes` `released`.
- **2026-12-28:** CI at `035377b` after the merge: push run [52208980518](https://github.com/skills-yaml/nib/actions/runs/52208980518)
  passed on Linux and macOS, with Windows skipped. Run [52208986079](https://github.com/skills-yaml/nib/actions/runs/52208986079) for pull
  request [#85](https://github.com/skills-yaml/nib/pull/85) into `main` passed on Windows and macOS and failed on Linux.
  The Linux steps after the failed test (runtime coverage, release binary qualification,
  interactive smoke and owner-loss smoke) were skipped, so that run gives no Linux result
  for them at `035377b`.
- **Held back the delivery to `main`, resolved on 2026-12-28:** in run 52208986079 the Linux test
  `dropping_the_runtime_cannot_leave_a_spawned_record_running` (`tests/delegation.rs:388`)
  failed, because a process cleanup lease file no longer existed when it was re-opened. The
  same test passed in the other runs of this code. A test that fixes the order of events
  reproduces the error: nib removes the lease without the lock its readers hold.
  [T103](../tools-sandbox/T103_reliable_subagent_cleanup_lease_removal.md)
  fixes this and is integrated into `development` at `e12c14a`. T099 did not introduce it:
  nothing in `src/sandbox/process` or `src/daemons/state` changed between `7d946c7` and
  `035377b`. With that fix, the test and the full suite passed on Linux, macOS and Windows in
  run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) of the revision that went to `main`; this test runs on Linux only.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`.
- Known follow-ups from the review, not fixed: the message for a full disk does not name a
  step; the reason why a "state moved" marker could not be written is not shown to the
  user; `nib doctor` prints paths that start with `\\?\` on Windows.
- Known limits: two copies that both hold user content are not merged. An older nib process
  that starts between the check and the first rename can still use the old folder. A
  detached background worker or sleeping timer of an older nib is not detected. nib
  processes in containers with separate process IDs that share a project may not see each
  other's supervised commands. Older project memory of a folder that was the default
  profile root of another project is not copied; `nib doctor` names it, unless the other
  project's own older memory was copied into that profile. If the first default profile
  used a configured `state_dir` that the configuration no longer names, its marker is not
  found, and a new default profile gets a copy of the older memory. If nib cannot inspect a
  profile folder, it starts without copying older memory, also later, and `nib doctor` does
  not name that memory until the folder is readable. A broken or unsupported `state.toml`
  still stops nib; the message names the file but no repair. After a failed marker write,
  older versions are not kept out until a later start succeeds.

## Integration Evidence

Revision: 035377b6e99fddace235f33c3a7772ba23ff039a
Outcome: passed

PR [#92](https://github.com/skills-yaml/nib/pull/92) merged into shared `development` on 2026-12-28T02:22:18Z, pinned to
head `1025011f7792e761edc3a9781247b6ebbc9497af`. The merged tree is identical to that head. Pull request run [52203351530](https://github.com/skills-yaml/nib/actions/runs/52203351530) passed on
Linux and macOS; `Windows Tests` does not run for pull requests into `development`. It
passed in run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037`, whose code and tests are identical; only spec files
changed after it. No second version bump was applied. Main delivery and publication are separate.

## Main Merge Evidence

Revision: bf76e8e47abd3d44a093daaca9019b58a0e44376
Outcome: passed

PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development` into shared `main` on
2026-12-28T11:01:15Z, pinned to head `e4670d9499de5f195b2d9eea6dc41fc5022b3394`. The merged
tree is identical to that head.

Full CI run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) passed
on that head with no failed test: 4,843 test results on Linux, where the suite runs more than
once, 2,191 on macOS and 2,035 on Windows. An independent final review approved the head
without blocking findings and also ran the full suite on Linux: 2,241 tests passed. The review
is recorded here, not on GitHub.

CI and the production build for the merge commit itself had not finished when this was
recorded; this evidence does not rely on them. Publication is tracked separately: a production
release needs the approval of the owner and is not part of this evidence.
