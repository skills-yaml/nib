# T096: Workspace and Session Storage Documentation

State: backlog
Primary Feature: documentation

## Problem and Outcome

Two defaults changed, but overview documents still describe the old behavior.
Source: the architecture review of 2026-12-22
(`workspace/docs/work/2026-12-22-architecture-review.md`, PR 84). Line numbers
below are at development revision `a7157c7`.

**Where edits go (high priority).** The
[README](../../../../README.md) says "Mutating work remains on a `nib/session/*`
worktree branch until you review and merge it" (line 145). Lines 3 and 9 also
present worktree isolation as the normal case. Since
[T080](../../done/tools-sandbox/T080_workspace_sandbox_and_permission_modes.md)
the default is `in_place` (`src/config/split_00.rs:191`), and a new ordinary
session edits the current checkout (`src/tools/workspace.rs:33-61`). A user who
follows the quick start can find nib's edits mixed with uncommitted work.

**Where sessions are stored (medium priority).** README line 7 places session
history in the project's `.nib/profiles/<id>/sessions/`.
`workspace/docs/architecture/architecture.md` lines 3, 102 and 371-378 describe
sessions as JSON files in profile state, and line 376 says there is no
SQLite. Since
[T082](../../done/architecture/T082_user_home_runtime_state_and_sqlite_sessions.md)
sessions in user-home state are rows in `nib.db` (`src/session/database.rs:1`,
`src/paths.rs:153`). A backup of only the project's old sessions folder can miss
current history.

The [user guide](../../../docs/user/guide.md) already describes both behaviors
("Where nib works", line 1504, and the state layout from line 76).

**Target outcome:** a reader of the README or the architecture document can tell
which files nib will edit, how to ask for isolation, and where session history is.

## Why One Spec

Both errors are stale descriptions of a changed default, share the README Features
list, and need the same review and gates. Workspace wording comes first. If the
storage part stalls, split it into a linked spec instead of delaying the workspace
correction.

## Scope

1. **README workspace wording:** correct lines 3, 9 and 145. Say that sessions edit
   the current folder by default, uncommitted, on the current branch.
2. **README quick start:** show `nib run --worktree` and `nib --worktree` for
   isolation, say that a worktree starts from the last commit, and link to
   "Where nib works" for project requirements, existing sessions and `/land`.
3. **Isolation versus sandboxing:** keep the choice of workspace distinct from the
   `bwrap` sandbox.
4. **README storage wording:** correct line 7.
5. **Architecture persistence:** correct lines 3, 102, 179, 304-305 and 371-378. Describe
   `nib.db`, its project and profile scopes, and the cases that still use files.
   Keep the true statement that there is no global Projects/Tasks/Epics backlog
   database.
6. **Architecture workspace wording:** correct line 310 ("edit within the managed
   worktree") and check lines 26, 73, 175, 391 and 392 against the current defaults.
7. **User guide:** check for contradictions and correct only those found, such as
   the description of project `.nib/` contents at line 1758.

### Non-Goals

- Changing the default workspace, the sandbox, session storage or migration code.
- Changing CLI flags, `--help` text or in-app help.
- Editing governed instructions under `workspace/instructions/`. Known stale
  storage text there (`permissions.md:232`, `sdlc.md:27`,
  `ecosystem_integration.md:125`) needs separate human approval.
- Rewriting done specs, or a general rewrite of the README or architecture document.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | README, architecture document and user guide contain no statement that ordinary session edits stay on a session branch or worktree by default. | Reviewed search for `worktree`, `nib/session` and `isolat` in the three files, with each match classified. |
| AC-2 | README states the in-place default before or beside the first `nib run` example and shows the `--worktree` form. | README inspection. |
| AC-3 | README says a worktree starts from the last commit, so uncommitted changes stay in the folder, and links to the guide section on where nib works. | README inspection; `task docs:check` for the file link, manual check of the heading anchor. |
| AC-4 | The documented default matches behavior: with an uncommitted edit in a temporary Git repository, a default run records the workspace `in_place` in its `run_started` event, edits the current folder and creates no session worktree. | Recorded offline run with the Mock provider and an isolated `NIB_HOME`, plus the existing tests `sessions_work_in_place_by_default` and `a_default_session_edits_the_main_checkout_in_place`. |
| AC-5 | The documented isolation example matches behavior: in the same repository, `nib run --worktree` records the workspace `worktree`, uses a worktree based on the last commit and leaves the uncommitted edit unchanged in the folder. | Recorded offline run, including `git worktree list` and `git status` before and after. |
| AC-6 | README and architecture document name `nib.db` under `NIB_HOME`, or `~/.nib` by default, as the normal session store, and describe project and profile scoping. | Inspection against `src/paths.rs:150-185` and `src/session/database.rs:1-23`. |
| AC-7 | The architecture document lists the cases that keep sessions as files: managed worktrees, projects whose legacy state has not moved, a profile with a custom `state_dir`, and no resolvable user home or project folder. | Inspection against `src/paths.rs:156-185` and `src/paths.rs:257-281`. |
| AC-8 | Backup and rollback text no longer implies that copying a project sessions folder is sufficient. It says to stop nib first and accounts for SQLite write-ahead files. | Inspection of architecture lines 304-305 and any text added. |
| AC-9 | No runtime source, governed instruction or done spec changes. | Diff inspection. |

## Affected Areas

- `README.md`
- `workspace/docs/architecture/architecture.md`
- `workspace/docs/user/guide.md`, only for contradictions found
- Read-only references: `src/config/split_00.rs`, `src/tools/workspace.rs`,
  `src/paths.rs`, `src/session/database.rs`, `src/state_migration_sessions.rs`

## Implementation Plan

1. Recheck the cited lines against current `development`.
2. Record the AC-4 and AC-5 runs. If behavior differs from this spec, stop and
   revise the spec before editing documentation.
3. Correct the README workspace text, then its storage line.
4. Correct the architecture document, then check the guide for contradictions.
5. Classify the AC-1 search results, obtain independent review and run the gates.

## Validation Gates

- Backlog record: `task workspace:check` and `task docs:check`.
- During development: `task docs:check`.
- Frozen candidate: `task verify` and independent review.

## Risks

- **Overcorrection:** some work does use worktrees: subagents, scheduled runs,
  MCP-server calls and projects that require it. Qualify statements instead of
  removing every mention.
- **Unqualified isolation promise:** a project that is itself a linked Git worktree
  works in place (`src/tools/workspace.rs:39`). Link to the guide rather than
  promising that `--worktree` always applies.
- **Sandbox confusion:** a worktree is not an operating-system sandbox.
- **Drift:** duplicated detail becomes stale again. Keep the README short and let
  the guide hold the rules.
- **Rollback:** revert the documentation commit; no state is affected.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no shipped artifact changes. Expected to remain none for documentation-only edits; reassess at development start, and reserve a patch if any help text or shipped file must change. |

## Memory Impact

Status: none
Rationale: This proposal records no new durable decision; the defaults are already recorded under T080 and T082. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-27:** Created in backlog from the 2026-12-22 architecture review. No
  documentation correction, version reservation or bump performed.
