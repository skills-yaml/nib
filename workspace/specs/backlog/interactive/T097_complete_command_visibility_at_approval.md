# T097: Complete Command Visibility at TUI Approval

State: backlog
Primary Feature: interactive

## Problem and Outcome

A user approving a `run_terminal` call should be able to read what will run. The
architecture review of 2026-12-22
(`workspace/docs/work/2026-12-22-architecture-review.md`, PR 84) found code that may
hide part of the command while approval stays selectable.

**Status of the finding: static and not reproduced.** Everything below comes from
reading the code at development revision `a7157c7`. Reproduction is the first step of
this spec.

- The card places the command above the choices
  (`src/interaction_card.rs:245-266`).
- The renderer keeps only the last rows that fit and does not wrap lines
  (`src/tui/overlay.rs:657-682`). It adds no marker for hidden text.
- The card's text area is at most 92 cells wide in any terminal
  (`src/tui/overlay.rs:393-405`).
- The card's height is limited to what remains after the other rows and can be zero
  (`src/tui/overlay.rs:327-341`).
- The composer area also shows the command, limited to 120 bytes and ending in
  `...` when cut (`src/tools/executor/split_02.rs:66-72`), within six rows
  (`src/tui/chrome.rs:36-78`).
- The command key handler has no scroll or details action
  (`src/tui/input.rs:668-754`), and command approvals never reach the generic
  details view (`src/tui/input.rs:763-765`).
- The first choice, which grants, starts selected (`src/tui/state.rs:895`).

[T049](../../done/interactive/T049_interaction_card.md) chose that initial selection
on the stated basis that the full command is on the card.

Existing tests do not settle the finding:

- The details scrolling test (`src/tui/tests/session.rs:612`) covers the generic
  details view with an `apply_patch` request.
- The 80 x 24 render test (`src/tui/tests/lifecycle.rs:204`) uses the short command
  `task test`.
- `approval_card_states_the_command_and_keeps_choices_on_a_narrow_terminal`
  (`src/tui/tests/lifecycle.rs:299`) renders one short command at 40 x 24. It covers
  neither a long command nor a shorter terminal.

**Target outcome:** the risk is confirmed or refuted with recorded evidence. If it is
confirmed, a user can read the whole command and working directory before granting.

## Scope

### Phase 1: Reproduction (always)

Render the real session view with a pending `run_terminal` approval and send keys
through the real approval handler, with no production code change.

| Dimension | Cases |
| --- | --- |
| Size in cells | 40 x 12, 80 x 24, 120 x 40 |
| Command | short control; one line over 200 characters; 20 or more lines; wide characters |
| Working directory | absent; longer than 48 bytes |
| Change while pending | shrink 80 x 24 to 40 x 12, then grow back |

Use harmless `printf` commands with distinct markers at the start, middle and end.
Match what the live application shows during approval:

- Include the waiting meter (`src/tui/draw.rs:261-270`).
- Set the request's `target_scope` to an absolute path, as the executor does
  (`src/tools/executor/split_01.rs:1890`). The shared test helper
  (`src/tui/tests/mod.rs:38-43`) does not, so without a working directory the
  composer has one row fewer than in the live application.

For each case record which markers are visible anywhere in the frame, which choices
are visible, whether any documented input reveals the rest without deciding, and what
Enter, `y` and Escape send.

Repeat the one-line command of over 200 characters at 40 x 12 and 80 x 24 with the
real binary in a pseudo-terminal. The Mock provider cannot supply this command, so
use a loopback fixture:

- A test-only server on `127.0.0.1` answers exactly two `POST /v1/responses`
  requests: first with a `submit_plan` call, then with a `run_terminal` call with the
  long command and `"affected_paths": ["."]`. A denial ends the run without another
  model request, so the server must not wait for a third; record one as unexpected.
  Follow the existing fixtures in `tests/release_binary_qualification.rs:142-175` and
  `tests/llm_failure_cli.rs:49-60`.
- An isolated `NIB_HOME` configures the `openai` provider with that `base_url`,
  `api = "responses"` and a placeholder key. No real provider or credential is used.
- Set `agent.answer_only = false`, as `tests/llm_failure_cli.rs:207` does. With the
  default, the first request accepts only an answer or a `request_plan` call, and
  `submit_plan` ends the run before any approval. Also disable skills and daemons, as
  that fixture does.
- Isolate `HOME` as well, set `NIB_NO_UPDATE_CHECK=1`, and unset provider key and
  proxy variables, so that traffic stays on loopback.
- Start with `nib --tui --run "<goal>"`. A new `NIB_HOME` first shows "Work in this
  directory"; accept it with `y`, which releases the goal.
- The temporary repository's `AGENTS.md` contains
  `nib-policy: require-approval run_terminal`. Without it a one-line `printf` is
  classified safe and runs without a prompt. With it the "don't ask again" row is
  not offered, so the card has two choices.
- Record the screen as displayed, for example through a terminal multiplexer's
  screen capture. Raw output bytes are not enough, because the TUI sends only
  changed cells.
- Finish each case with Escape. Confirm that the command did not run and that the run
  ended as `tool_execution_failed`, the expected outcome of a denial. Then quit with
  Ctrl+Q twice.

Compare each pseudo-terminal case with a rendered case that has the same command and
size and `remember_exact` cleared. Otherwise the rendered card can have an extra
"don't ask again" row, which is an expected difference and not a disagreement.

Record whether the transcript shows the full command and can be scrolled or expanded
while approval is pending.

**Confirmed** means that in at least one case the user can grant while part of the
command or working directory, or the selected choice, is neither visible nor reachable
without deciding.

### Decision After Phase 1

- **Confirmed:** record the failing cases, and record the other cases as refuted.
  Settle the product decisions below, then continue with Phase 2 for the failing
  cases only.
- **Not confirmed:** no case fails. Make no production change. Keep the passing cases
  as regression tests and record why the static reading was wrong. Mark AC-4 to AC-7
  not applicable with evidence; AC-8 and AC-9 still apply. Ask the user to accept the
  reduced outcome. The spec then follows the normal lifecycle with version impact none.
- **Inconclusive:** the rendered tests and the pseudo-terminal disagree, or the
  pseudo-terminal case cannot be run. Do not start Phase 2 and do not close the
  finding as not confirmed. Resolve the cause, or move the spec to blocked with a
  resume condition. Only the user may accept a result without the pseudo-terminal
  evidence.

### Phase 2: Correction (only if confirmed)

Make the full command and working directory inspectable on the command card, and
prevent a grant when they cannot be inspected.

### Non-Goals

- Changing which commands need approval, permission modes, rules or redaction.
- Changing remembered-command matching or audit records.
- Plain mode, question forms, workspace consent and approvals of other tools.
- Refactoring the TUI or the executor beyond what the correction needs.
- Removing the 120-byte composer summary.

## Product Decisions Before Phase 2

1. **Grant rule when content does not fit.** Recommended: wrap and scroll the
   command while choices stay visible, and ignore grant keys until the end of the
   content has been shown. Alternatives: scroll only, with a visible notice of
   hidden rows; or start on No when content does not fit.
2. **Terminal too small for one command row and the choices.** Recommended: refuse
   to grant, ask for a larger terminal, and keep Escape working.
3. **Scroll keys.** Recommended: PageUp and PageDown, because Up and Down already
   move the selection.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | Every case in the Phase 1 matrix has a recorded result from the unmodified production code, including visible markers, visible choices and key outcomes. | Render and key tests in `src/tui/tests/`, with the baseline revision and results recorded in this spec. |
| AC-2 | Long-command results at 40 x 12 and 80 x 24 are observed with the real binary in a pseudo-terminal, with loopback traffic only and no real credential. | Recorded run against the loopback fixture: displayed screens, the captured fixture requests, and evidence that Escape prevented execution. |
| AC-3 | The finding is recorded as confirmed, not confirmed or inconclusive, with a result for each case, and the matching path above is followed. | Evidence section of this spec. |
| AC-4 | If confirmed: for every failing case, all of the command and working directory can be read before deciding, and hidden content is always indicated. | The same matrix passing, with every marker found. |
| AC-5 | If confirmed: scrolling, moving the selection and resizing never send a decision. | Key and resize tests that assert no reply was sent. |
| AC-6 | If confirmed: a grant follows the chosen grant rule in every case, including when the card has no rows. | Tests of Enter, `y` and `p` before and after inspection. |
| AC-7 | If confirmed: after a resize the content remains reachable, the scroll position is valid and the selection is unchanged. | Resize tests in both directions. |
| AC-8 | Escape denies from every size, scroll position and selection. | Key tests across the matrix. |
| AC-9 | Commands that fit keep the T049 text, shortcuts and initial selection. A command whose display-safe text differs from the actual command is still refused without a prompt (`src/tools/executor/split_01.rs:1725-1741`). | Existing T049 tests unchanged, plus a refusal case with a redacted secret. |

## Affected Areas

- Phase 1: `src/tui/tests/`, and new test-only files under `tests/` for the loopback
  fixture. If the pseudo-terminal case is kept as a repeatable check, also
  `Taskfile.yml` and `workspace/instructions/tech/task.md`; the instruction change
  needs prospective human approval. No file under `src/` changes outside test
  modules, including `src/llm/mock.rs`.
- Phase 2, if confirmed: `src/tui/overlay.rs`, `src/tui/input.rs`,
  `src/tui/state.rs`, `src/tui/activity.rs`, and `src/interaction_card.rs` only if
  the card's structure must separate content from choices.
- Documentation, if confirmed: `workspace/docs/user/guide.md`.

## Implementation Plan

1. Move to development with version impact none. Phase 1 changes only tests and
   records.
2. Build the matrix on `render_session_activities` and
   `handle_pending_interaction_key`. The test helper `render_current_session_view`
   passes no waiting meter, and `approval_request` sets no usable target scope, so
   neither is sufficient alone. Run the matrix, then build the loopback fixture and
   run the pseudo-terminal case.
3. Record the result and take the matching path.
4. If confirmed, settle the product decisions, reserve and apply a patch version,
   and update Version Impact before editing production code.
5. Implement the correction, reusing `wrapped_display_rows` and the existing
   `detail_offset` state where they fit. Turn failing cases into regression tests.
6. Update the guide, obtain independent security-focused review and run the gates.

Do not integrate failing tests. If the finding is confirmed, land the reproduction
together with the correction.

## Validation Gates

- Backlog record: `task workspace:check` and `task docs:check`.
- During development: `task test:interactive` and `task check`.
- Frozen candidate: `task verify` and `task smoke:interactive`.
- Independent review of the exact candidate, because approval is a security control.

## Risks

- **False confidence from rendered tests:** a test buffer may differ from a real
  terminal, so AC-2 is required.
- **Approval fatigue:** forced scrolling on ordinary commands trains users to skip
  it. Commands that fit must behave as they do now.
- **Muscle memory:** changing Enter behavior can surprise users. Limit the change to
  content that does not fit.
- **Lost denial path:** a new input state must not capture Escape.
- **Rollback:** revert the change; no persisted state is involved.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; reproduction changes only tests and records. If the finding is confirmed, a compatible patch is expected and must be reserved before production code changes. |

## Memory Impact

Status: none
Rationale: An unreproduced finding establishes no durable fact. Reset to pending when development starts, and record the result or any new approval rule before done.

## Evidence and Lifecycle Events

- **2026-12-27:** Created in backlog from the 2026-12-22 architecture review. The
  finding is static; no reproduction, code change, version reservation or bump
  performed.
