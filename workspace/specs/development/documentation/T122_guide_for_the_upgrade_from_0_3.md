# T122: Guide for the Upgrade From 0.3.x

State: development
Primary Feature: documentation
Status Rationale: Active documentation work on 2026-12-28; the guide and the notice were tried on Linux with 0.3.1 and 0.8.3 and approved after two corrections; a section about blocked subagents was added, tried and approved; a second one about interrupted starts was added, tried and approved; member of patch 0.8.5 (nib-session-continuity), applied once with T112; integration remains pending.

## Problem and Outcome

An upgrade from 0.3.x to 0.8.x moves the configuration and the state of a project. Waiting timers
and running commands end without a message, a configuration that Git tracks is refused, and
returning to the old version needs several steps. The user guide did not explain this for users of
0.3.x.

**Target outcome:** a user can upgrade, and go back, by following the guide literally, without
losing the text of timers, private settings or a teammate's file.

## Scope

- The section "Upgrading from 0.3.x" in `workspace/docs/user/guide.md`, with its parts "If
  `.nib/config.toml` is in Git" and "If nib stops with "atomic state target"".
- The steps for going back and the related sentences in "Runtime state from older versions" and
  "Configuration layers".
- The section "If subagents fail with "requiring exact physical recovery"". It is not about the
  upgrade, but it is a manual repair like the section before it, so it is delivered here.
  [T123](../../backlog/tools-sandbox/T123_recover_state_left_by_an_interrupted_operation.md) records
  what nib itself should do.
- The section "If subagents fail after an interrupted start", for the block that
  [T125](../../backlog/tools-sandbox/T125_interrupted_start_blocks_subagents.md) records.
- A short notice for users that points to the guide. It is kept outside the repository; the
  owner of the project decides whether and where to publish it.

### Non-Goals

- Changing nib.
  [T113](../../backlog/tools-sandbox/T113_recover_and_report_problems_after_an_upgrade.md) and
  [T116](../../backlog/tools-sandbox/T116_recover_an_interrupted_state_write.md) record what
  nib itself should do.
- Steps for macOS and Windows that differ from Linux. The guide says that they were not tested.

## Acceptance Criteria

All evidence is from Linux on 2026-12-28, with the published 0.3.1 and 0.8.3, temporary home
folders and made-up keys.

| ID | Observable criterion | Evidence |
| --- | --- | --- |
| AC-1 | The steps before the upgrade keep the text of every timer in the usual place, and jobs can end before the copy is made. | Tried with no timer and with one and several timers, with text of several lines and a repeating timer. A background command and a due timer finished after the session was closed. The copy was identical. |
| AC-2 | The text of a timer that was cancelled too early can still be found, before and after the upgrade. | Tried with timers created in 0.3.1, also with a text of 8,000 characters. |
| AC-3 | The Git steps move key, endpoint, API mode, approval mode and folder permission out of a tracked configuration. The commit changes the file and does not delete it. | Tried; 0.8.3 starts and runs with the cleaned file tracked again. |
| AC-4 | A teammate can pull the cleaned file and enter key, endpoint and API mode again. A branch or worktree with the old file is refused without a change to that file. | Tried with an unchanged and a changed file, and with `nib auth` for OpenAI. Anthropic and Google refuse `api`, as the guide says. |
| AC-5 | The steps for going back give 0.3.1 its sessions, tasks and subagents again. | Tried without starting 0.3.1 first, after a refused start and after a real run. |
| AC-6 | The steps for "atomic state target" let nib start again without loss. | Tried at all 5 points at which a kill caused this message. |
| AC-7 | The guide and the notice name the tested versions and systems. | Reading. |
| AC-8 | An independent reviewer can follow the guide literally. | Review; see the events below. |
| AC-9 | After the steps for "requiring exact physical recovery", subagents can be listed and started again, whether nib was killed or stayed open during the failed start, and whichever message comes first. | Tried with the published 0.8.3; see the table below. |
| AC-10 | After the steps for an interrupted start, subagents can be listed and started again, and the interrupted subagent keeps its record, worktree and branch. | Tried with the published 0.8.3; see the second table below. |

### Trial for AC-9

On Linux on 2026-12-28, with the published 0.8.3, a temporary home folder and nib's MCP server. Each
start failed after its worktree was created.

| What happened to nib | Renamed folder | Files | Result |
| --- | --- | --- | --- |
| Paused for 6 seconds during the start, then stayed open | Worktree | 40,000 | works after one move and a second list, in all 3 runs |
| Killed during the start; the next list reached its limit of 3 seconds | Worktree | 40,000 | works after one move |
| Killed during the start, and again while it removed the Git registration | Git registration | 200 | works after one move |
| The same, and two files of the registration also deleted by hand | Git registration | 200 | works after one move |
| Killed during the start, and again while it removed the Git registration | Git registration, then the worktree | 40,000 | works after two moves |

- **The first two rows** follow the present text of the guide. The other three were tried with its
  first version, which had the same place for the folder and the same move.
- **When nib stayed open,** the open nib showed "partial worktree cleanup deadline exceeded" and then
  "failed to validate managed worktree path". After a restart came the message with the path. After
  the move, the first list failed once with "no longer has its exact durable ownership receipt", and
  the second one worked.
- The last row gave the same result with a debug build of `b2e101b`.
- After each repair a new subagent started, and no renamed folder or preparation file remained.
- In one more run the folder was moved while nib was open, and that worked too; the guide still says
  to close nib. The command for the 64 characters gave the right name each time.

### Trial for AC-10

On Linux on 2026-12-28, in the same way. Another process stopped nib after the preparation had reached
the phase `HandoffProven` and before the handoff was committed in the record. A file that was not
committed was added to the worktree.

| What happened to nib | Message | Result after the file was moved |
| --- | --- | --- |
| Killed, 2 runs | "terminal subagent handoff has no exact persisted process authority" | works in both |
| Paused for 6 seconds, then continued, 2 runs | "subagent record does not exactly match preparation intent", also while nib was still open | works in both |

- **After the repair** the interrupted subagent was listed as `failed`, and its record, worktree, added
  file and branch were kept. In 2 of these runs a new subagent was followed to its end and completed;
  in the other 2 it was started.
- **A subagent that had run:** the block did not occur by itself in 6 pauses after the launch. Its
  state was therefore made by hand from two real runs: the fields that nib drops were removed from the
  record. The same message appeared. After the repair, a completed subagent kept its status and answer,
  and both kept their worktree, the added file and the branch.
- **0.8.3 only:** in the 6 pauses after the launch, 0.8.3 deleted the subagent at the next list without
  a message. That is the loss T124 corrects, and no repair by hand can prevent it.
- When nib was stopped a little earlier, before `HandoffProven`, it recovered by itself (one kill, one
  pause).

## Affected Areas

`workspace/docs/user/guide.md` and the record of T113. No code, tests or configuration.

## Implementation Plan

1. Try the upgrade and the way back with the published versions.
2. Write the guide and the notice, and mark what was not tested.
3. Try the text literally, correct it, and obtain independent review.
4. Apply the version of the shared patch and integrate with T112, T114 and T115.

## Validation Gates

- `task docs:check`, `task check` and `git diff --check`.
- A trial of each changed step with the published versions.
- Independent review, because wrong steps can lose data of the user.
- Frozen candidate: `task verify`, together with the shared patch.

## Risks

- **Not tried:** macOS, Windows and other shells than those of Linux; profiles with a `state_dir`
  outside the usual place; going back with several profiles or with sessions from before
  profiles; the last `git restore` before a second upgrade.
- **Not tried for blocked subagents:** macOS and Windows; several blocked starts at once; a move to
  another disk; the message without a path after a restart ("managed worktree intent has a persisted
  directory quarantine"), which is known only from reading.
- **Several interrupted starts at once:** in 1 of 25 tries, two copies of nib in the same project were
  stopped so that two files remained, one from a kill and one from a pause. The message named no id,
  and the guide then says to move nothing. A list that names a second id after the first file was moved
  did not occur: 55 further tries with two pauses left one file each. The guide therefore does not
  describe this case.
- **Not tried for interrupted starts:** macOS and Windows; a repair with more than one file in
  `.preparations`; moving the file back.
- **From reading:** Grok, OpenRouter and Meta accept `api`, and a missing `api` means
  `chat_completions`.
- **Later versions:** the steps were tried with 0.8.3. A change of the state move or of the
  configuration needs a new trial.
- **Rollback:** revert the text.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | patch | nib-session-continuity | Documentation only; delivered with T112, T114 and T115 and their shared patch 0.8.5, applied once with T112. |

## Memory Impact

Status: none
Rationale: The guide holds the steps, and T113 and T116 hold the open problems. No new durable decision.

## Evidence and Lifecycle Events

- **2026-12-28:** The first version of the guide was written from an upgrade trial and rejected in
  review. Followed literally, its steps lost the text of cancelled timers and deleted the tracked
  configuration of teammates through Git, and going back could stop with an error.
- **2026-12-28:** The steps were corrected and tried again. The next review followed the whole
  guide successfully but did not accept it yet: teammates were not told to enter the API mode
  again. The notice was approved apart from one sentence.
- **2026-12-28:** The API mode was added and tried for OpenAI, Anthropic and Google. The guide and
  the notice were then approved.
- **2026-12-28:** This record was created afterwards, because the guide had no active spec of its
  own. No version reserved.
- **2026-12-28:** The section about blocked subagents was added after the trial above. Its
  independent review is pending.
- **2026-12-28:** The review rejected that section: when nib stays open after the failed start, its
  errors name no path, and the steps led nowhere. The section was rewritten. A literal trial then
  showed one more error after the move, so step 5 now says to list once more. The next review
  approved it at `7aa7bf9`.
- **2026-12-28:** Step 1 now says to repeat it once if the error still names no path. The section about
  interrupted starts was added after the trial for AC-10. Their review is pending.
- **2026-12-28:** The review approved both at `e571bc3`. Two interrupted starts at once were then tried; the
  result is in the trial above, and the guide was not changed.
- **2026-12-28:** The section about interrupted starts now names other examples of a stall: a very slow
  disk, an overloaded computer or a stopped nib process. Only the stopped process was tried. It also says
  that several files without an id have no tried repair yet. The review of this correction is pending.
- **2026-12-28:** The review approved these changes at `5ab520d` and asked for one more sentence: step 3 now
  also says that subagents stay blocked in this case.
- **2026-12-28:** Joined patch 0.8.5, applied once with T112.
