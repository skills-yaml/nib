# T094: CLI Permission Flags, Interactive Command Unification, and Usage Updates

**Status:** Done.
State: done
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge 6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6 via PR #83 on 2026-12-17 after independent Claude Opus reviews, full host task verify and task smoke:interactive, and hosted Linux/macOS CI; applied minor 0.8.0 (nib-cli-permissions); development publication of 0.8.0 verified at a7157c7; acceptance evidence recorded 2026-12-27; AC-2 and AC-5 completed by T098, integrated at 5b363af; Windows evidence recorded 2026-12-28 from CI run 52196160798 of 3cf6037, which contains this change; verified main delivery bf76e8e via PR #85 on 2026-12-28, pinned to head e4670d9 with an identical tree, after CI run 52273584995 passed on Linux, macOS and Windows at that head; publication tracked separately.

## Problem and Outcome

`nib` already implements layered permission rules, sandbox levels (`read-only`, `workspace-write`, `full-access`), and permission modes (`plan`, `ask`, `accept-edits`, `auto`, `policy`) from [T080](../../done/tools-sandbox/T080_workspace_sandbox_and_permission_modes.md). However, the CLI surface, interactive commands, and user-facing usage documentation are inconsistent:

1. **Interactive CLI parity gap:** `nib`, `nib chat`, and `nib tui` ([src/chat/split_00.rs](../../../../src/chat/split_00.rs)) accept no permission or sandbox flags at startup, whereas `nib run` ([src/run.rs](../../../../src/run.rs)) accepts `--permission-mode`, `--sandbox`, and `--yes`.
2. **Missing explicit skip-prompts flag:** Users who want to run a session or one-shot task without interactive approval prompts have `--yes` on `nib run` only, with no shared `--dangerously-skip-permissions` flag across interactive and one-shot entrypoints.
3. **Split interactive command vocabulary:** `/mode` uses `ask|accept-edits|plan|auto|policy|default`, while `/permissions` still exposes legacy names `manual|smart|policy|off` ([src/interactive/split_00.rs](../../../../src/interactive/split_00.rs)), and there is no `/sandbox` slash command to inspect or switch the session sandbox level interactively.
4. **Incomplete usage docs:** `README.md`, `workspace/docs/user/guide.md`, CLI `--help` descriptions, and in-app help/completions do not document a unified CLI and slash-command permission workflow.

**Target outcome:** Users can configure permission mode, sandbox level, and explicit skip-permissions posture consistently from the CLI (`nib`, `nib chat`, `nib tui`, `nib run`) and interactively (`/mode`, `/permissions`, `/sandbox`), with aligned `--help` text and user documentation, while preserving `ask` as the default mode and maintaining T080's security boundaries.

## Scope

### In Scope

1. **CLI flags across interactive and one-shot entrypoints:**
   - Add the following flags to `ChatArgs` (shared by bare `nib`, `nib chat`, and `nib tui`) and align `RunArgs` (`nib run`):
     - `--permission-mode <plan|ask|accept-edits|auto|policy>` — sets the session/run permission mode. Keep `nib run --mode <execute|plan>` unchanged for agent execution mode.
     - `--sandbox <read-only|workspace-write|full-access>` — sets the session/run sandbox level (`danger-full-access` remains accepted as a config/internal alias only if explicitly preserved, with canonical CLI help showing `read-only`, `workspace-write`, `full-access`).
     - `--dangerously-skip-permissions` — explicitly skips interactive approval prompts for the session/run (equivalent to `auto` approval posture for interactive sessions and consistent with `--yes` on `nib run`). Must conflict with `--permission-mode` on the CLI to avoid ambiguous posture, and must display a visible warning badge/banner in both plain and TUI sessions and `nib run` startup posture output.
   - Preserve `ask` as the default permission mode and `workspace-write` as the default sandbox level when flags are omitted.
   - Preserve `auto` mode semantics: everything allowed by the active sandbox and rules runs without prompting; outside-sandbox retries still require explicit escalation unless `--sandbox full-access` is active and permitted.
   - Preserve T080 security invariants:
     - Project-pinned sandbox/boundary directives (`nib-sandbox: require-bwrap`, `nib-boundary: disable-network`, `nib-boundary: profile <name>`) remain authoritative; `--sandbox full-access` and `/sandbox full-access` fail closed when pinned.
     - Explicit `deny` rules in `~/.nib/config.toml`, `~/.nib/permissions.json`, `AGENTS.md`/`CLAUDE.md`, or active skills remain enforced even under `--dangerously-skip-permissions` or `auto`.
     - Untrusted-project restrictions for `full-access` and `AGENTS.md` allow rules remain enforced.

2. **Interactive slash-command unification:**
   - Unify `/permissions` and `/mode` around canonical mode names: `ask`, `accept-edits`, `auto`, `plan`, `policy` (plus `default` on `/mode` to return to configured mode).
   - Keep legacy `/permissions` aliases `manual` (`ask`), `smart` (`accept-edits`), and `off` (`auto`) accepted for backward compatibility, while displaying canonical names in usage text, completions, `/status`, and `/permissions` output.
   - Add `/sandbox [read-only|workspace-write|full-access|default]` to inspect or switch the current session's sandbox level, enforcing the same trust and project-pinning checks as `--sandbox` and updating the visible status badge.

3. **Usage, help, and documentation updates:**
   - Update CLI `--help` docstrings (`clap`) for `nib`, `nib chat`, `nib tui`, and `nib run`.
   - Update interactive `/help` text, TUI slash-command completions, and startup/status posture summaries.
   - Update `README.md` and `workspace/docs/user/guide.md` with clear usage examples for CLI flags, `/mode`, `/permissions`, `/sandbox`, and `--dangerously-skip-permissions` warnings.

### Non-Goals and Exclusions

- No changes to `nib`'s default permission mode (`ask` remains default).
- No LLM-based or heuristic auto-evaluation of outside-sandbox commands in `auto` mode.
- No changes to the underlying `bwrap` mount plan, `.git` read-only protections, checkpointing (`/rewind`), or worktree isolation rules.
- No changes to governed instruction files under `workspace/instructions/`.
- No removal of `nib run --mode` or `nib run --yes` (preserved for backward compatibility).

## Approval and Dependencies

- **Product decisions supplied by user (2026-12-15):**
  1. Expose `--permission-mode`, `--sandbox`, and `--dangerously-skip-permissions` on `nib` / `nib chat` / `nib tui` and `nib run`, keeping `nib run --mode` for `execute|plan`.
  2. Keep `ask` as default mode and keep existing `auto` behavior (sandbox + rules govern execution without prompting).
  3. Unify `/permissions` and `/mode` around `ask|accept-edits|auto|plan|policy` (keeping `manual|smart|off` as aliases) and add `/sandbox`.
  4. Start this spec in `backlog` without applying a version bump yet.
- **Dependencies:** Builds directly on completed [T080](../../done/tools-sandbox/T080_workspace_sandbox_and_permission_modes.md) (`done`).
- **Release prerequisite before development:** `workspace/releases.json` currently has an open `applied` patch reservation (`nib-default-keymap-label`, `0.7.3`) for already-completed `T092`/`T093`. Before moving `T094` to `development`, reconcile `0.7.3` to `released` (or supersede per versioning policy) and reserve a fresh `minor` target (`0.8.0`).

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | `nib`, `nib chat`, `nib tui`, and `nib run` all parse `--permission-mode <plan\|ask\|accept-edits\|auto\|policy>`, `--sandbox <read-only\|workspace-write\|full-access>`, and `--dangerously-skip-permissions`, rejecting invalid values and rejecting conflicting `--dangerously-skip-permissions` + `--permission-mode` combinations. | Unit tests in `src/main.rs` (`cli_tests`) and `tests/interactive_cli.rs`. |
| AC-2 | Interactive sessions (`plain` and `tui`) apply startup `--permission-mode`, `--sandbox`, and `--dangerously-skip-permissions` to the initial session posture, display the active posture and warning badge when skipping permissions or using `full-access`, and preserve `ask` + `workspace-write` defaults when omitted. | Deterministic tests in `src/interactive/` and `src/tui/tests/`, plus `task test:interactive`. |
| AC-3 | `nib run --mode` (`execute\|plan`) and `nib run --yes` remain backward-compatible; `--dangerously-skip-permissions` works on `nib run` with visible posture output and fails closed on pinned sandbox/boundary or explicit `deny` rules. | Unit/integration tests in `src/run.rs` and `tests/executor.rs`. |
| AC-4 | `/permissions` accepts canonical modes (`ask`, `accept-edits`, `auto`, `plan`, `policy`) and legacy aliases (`manual`, `smart`, `off`), displays canonical names in usage, completions, and status output, and stays consistent with `/mode`. | Unit tests in `src/interactive/test_part_0.rs`, `src/interactive/test_part_1.rs`, and `src/tui/tests/render.rs`. |
| AC-5 | `/sandbox [read-only\|workspace-write\|full-access\|default]` inspects and updates the session sandbox level, enforces project trust and `nib-sandbox:` / `nib-boundary:` pinning (refusing `full-access` when disallowed), and reflects the change in `/status` and TUI chrome. | Unit tests in `src/interactive/` and `src/tui/tests/`, plus `tests/executor.rs`. |
| AC-6 | CLI `--help`, in-app `/help`, `README.md`, and `workspace/docs/user/guide.md` document the updated CLI flags, `/mode`, `/permissions`, and `/sandbox` usage accurately with no stale or contradictory mode names. | Inspection of `README.md`, `workspace/docs/user/guide.md`, CLI help snapshots, and `task docs:check`. |
| AC-7 | Full repository quality gates pass on the frozen implementation candidate without warnings or regressions. | `task verify` (`task check` + `task test`) and `task smoke:interactive` during implementation. |

## Acceptance Evidence

Recorded 2026-12-27 against `a7157c76fa20f8c29b2ac9fca759164941cdfb62`. Line numbers refer to that revision. Verdicts below cover Linux and macOS at that revision; "Windows evidence" covers Windows.

- **AC-1: met on Linux/macOS.** `PermissionArgs` (`src/main.rs:23`) defines the three flags and the `--dangerously-skip-permissions` / `--permission-mode` conflict. It is flattened into `ChatArgs` (`src/chat/split_00.rs:8`), `TuiArgs` (`src/main.rs:452`) and `RunArgs` (`src/run.rs:142`). Tests: `permission_flags_share_canonical_values_and_defaults` (`src/main.rs:213`) and `permission_flags_reject_invalid_values_aliases_and_conflicts` (`src/main.rs:241`).
- **AC-2: met on Linux/macOS, together with [T098](../../done/tools-sandbox/T098_session_change_posture_visibility.md).** T094 alone met it only in part: plain mode showed no posture or warning after changing session, and `full-access` had a label but no warning line. The first version of this record wrongly said met. T098 corrected both at `5b363af`; its evidence is in that spec. The references below cover startup and the TUI footer. `resolve_startup_session` (`src/tui/mod.rs:89`) checks and saves the startup posture for plain mode (`src/chat/split_00.rs:597`) and the TUI (`src/tui/mod.rs:217`). `footer_line` (`src/tui/chrome.rs:707`) and `apply_permission_warning` (`src/tui/state.rs:99`) show the TUI warnings. Plain-mode tests in `tests/interactive_cli.rs`: defaults (`:63`), applied and preserved posture with warnings (`:85`), and refusal of untrusted full access before a session is created (`:153`). TUI tests: `src/tui/mod.rs:323` and `:351`, and `src/tui/tests/render.rs:1054` and `:1070`.
- **AC-3: met on Linux/macOS.** `run_posture` (`src/run.rs:182`) prints the posture and warnings, and refuses a `--sandbox` level that cannot apply. In `src/tools/executor/split_01.rs`, the deny check (`:1562`) runs before the `auto` grant (`:1692`). Tests: `run_keeps_agent_mode_and_yes_flags` (`src/main.rs:310`), `run_refuses_full_access_where_the_sandbox_is_required` (`src/run.rs:724`), `tests/interactive_cli.rs:1056` (denial without input) and `:1087` (deny rules under `--dangerously-skip-permissions`), and `tests/executor.rs:396` (deny under `auto` and `--yes`) and `:477` (project pins under `auto`).
- **AC-4: met on Linux/macOS.** `project_permission_mode` (`src/interactive/split_02.rs:688`) maps canonical names and legacy aliases. Tests: parsing (`src/interactive/test_part_0.rs:993`), help and completions (`src/interactive/test_part_0.rs:1075`), saved canonical names and `/mode` precedence (`src/interactive/test_part_1.rs:360`), and completion rows (`src/tui/tests/render.rs:1196`).
- **AC-5: met on Linux/macOS, together with T098.** T094 alone met it only in part: with a separate profile root, `/status` and `/sandbox` checked the launch folder instead of the folder the run uses. T098 corrected this at `5b363af`. `session_sandbox_command` (`src/interactive/split_02.rs:826`) enforces trust and calls `sandbox_boundary_pin` (`:800`). `session_execution_posture` (`src/interactive/split_01.rs:1712`) supplies the displayed posture, and `resolve_sandbox_override` (`src/agent/loop/inner.rs:8`) applies the level to a run. Tests in `src/interactive/test_part_1.rs`: trust, pins and idle requirement (`:426`), recovery with `/sandbox default` (`:492`), and forks (`:530`). Further tests: completions (`src/tui/tests/render.rs:1238`) and override precedence and saved full-access trust (`src/agent/loop/inner.rs:1967-2030`).
- **AC-6: met on Linux/macOS.** `README.md` and `workspace/docs/user/guide.md` cover the flags and commands. `/help` is built by `interactive_help()` (`src/interactive/split_00.rs:669`) from the command list, and `src/context/help.rs` supplies the plain-language help. Tests: CLI help (`src/main.rs:287`) and in-app help and completions (`src/interactive/test_part_0.rs:1075`).
- **AC-7: met on Linux/macOS.** Hosted CI `Validate` (Linux) and `macOS Tests` passed in runs [50058588424](https://github.com/skills-yaml/nib/actions/runs/50058588424) (`98db1f2`), [50066439169](https://github.com/skills-yaml/nib/actions/runs/50066439169) (`6ecc8bb`) and [50066620145](https://github.com/skills-yaml/nib/actions/runs/50066620145) (`a7157c7`). `Windows Tests` was skipped in all three.

Windows evidence, recorded 2026-12-28: full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037` (unmodified workflow), which contains T094 and T098, passed on Windows.

- **AC-1, AC-2, AC-4 and AC-5: met on Windows.** Every test named for them above, and the tests of T098 that complete AC-2 and AC-5, ran and passed there.
- **AC-3: met on Windows.** The tests named above passed there, including the deny rules under `--dangerously-skip-permissions`, except `one_shot_without_input_denies_prompts_instead_of_waiting`, which runs only on Unix. That case is not part of the criterion and has no Windows evidence.
- **AC-6: met on Windows.** The help and completion tests passed there; the documents are the same on every platform.
- **AC-7: met for that revision.** The Windows job passed the checks, the full tests and the native interactive smoke. `task verify` and `task smoke:interactive` ran on Linux.

Evidence for the delivery to `main`, recorded 2026-12-28: full CI run [52273584995](https://github.com/skills-yaml/nib/actions/runs/52273584995) of `e4670d9`, whose files are identical to the merge into `main`, passed on Linux, macOS and Windows, including the native interactive smoke on each. Every test named for AC-1 to AC-6 passed there on all three platforms, except the Unix-only one named under AC-3 for Windows. **All criteria are met.**

Limits of this evidence:

- Known limit, reproduced with 0.7.3 in the final review for `main`: if a version of nib older than 0.8.0 saves a session that 0.8.x created or used, it drops the session's saved sandbox level. 0.8.x then uses and shows the default, which from reading the code is the configured level. The level must be chosen again in that session.
- No pseudo-terminal test launches the TUI with the new flags. TUI coverage uses in-process state and rendering tests.
- The `--dangerously-skip-permissions` deny test covers `config.toml`, `permissions.json` and `AGENTS.md`, but not a deny from a skill or `CLAUDE.md`.
- CLI and in-app help are checked by assertions, not snapshots.
- The local `task verify` and `task smoke:interactive` results and the model reviews are recorded only in the PR #83 body and this spec. GitHub shows no review on PR #83.
- No end-to-end test runs `nib run --sandbox full-access` in an untrusted project. A unit test covers the override (`src/agent/loop/inner.rs:1967`).
- `Windows Tests` does not run for `development` pushes, so no Windows pass is claimed for `a7157c7`. In PR run [52114876064](https://github.com/skills-yaml/nib/actions/runs/52114876064) at `5b363af` it failed on existing library test failures on Windows, which are a separate follow-up. The same library tests failed in run [52099482678](https://github.com/skills-yaml/nib/actions/runs/52099482678), which did not include T098.

## Affected Areas

- **CLI argument parsing & startup wiring:** `src/main.rs`, `src/chat/split_00.rs`, `src/run.rs`
- **Interactive commands, session posture, and TUI presentation:** `src/interactive/split_00.rs`, `src/interactive/split_01.rs`, `src/interactive/split_02.rs`, `src/tui/chrome.rs`, `src/tui/draw.rs`, `src/tui/state.rs`, `src/context/help.rs`
- **Permission & sandbox posture enforcement:** `src/tools/models.rs`, `src/tools/executor/`, `src/sandbox/level.rs`
- **Tests:** `src/main.rs` (`cli_tests`), `src/interactive/test_part_0.rs`, `src/interactive/test_part_1.rs`, `src/tui/tests/render.rs`, `tests/interactive_cli.rs`, `tests/executor.rs`
- **User documentation:** `README.md`, `workspace/docs/user/guide.md`
- **Exclusions:** `workspace/instructions/` (governed policies), `src/sandbox/project_mounts.rs` (Linux `bwrap` mount plan), `src/tools/checkpoints.rs` (checkpoint/rewind engine).

## Ordered Implementation Plan

1. **CLI flag parity:** Add shared `--permission-mode`, `--sandbox`, and `--dangerously-skip-permissions` options to `ChatArgs` (and ensure `nib tui` and `nib run` share the same parsers and conflict rules). Wire startup posture into plain, TUI, and one-shot execution while preserving `ask` / `workspace-write` defaults and `nib run --mode` / `--yes`.
2. **Interactive command unification:** Update `/permissions` to accept canonical modes (`ask`, `accept-edits`, `auto`, `plan`, `policy`) with legacy aliases (`manual`, `smart`, `off`), align `/mode` and `/permissions` output/completions, and add `/sandbox [read-only|workspace-write|full-access|default]` with trust and pinning enforcement.
3. **Warning visibility & safety tests:** Surface clear text badges/warnings for `--dangerously-skip-permissions` and `full-access` in TUI chrome, plain mode, and `nib run` posture output; add regression tests proving `deny` rules and `nib-sandbox:`/`nib-boundary:` pins still fail closed.
4. **Usage & documentation updates:** Reconcile CLI `--help`, interactive `/help`, `README.md`, and `workspace/docs/user/guide.md` with the new flags and commands.
5. **Independent review and verification:** Because this change touches public CLI interfaces and security posture controls, obtain independent exact-candidate review and run the full validation gates before integration.

## Validation Gates

- **Planning-artifact gates (run now for this backlog spec):**
  - `task workspace:check` (structure, catalog, memory, versions, coordination)
  - `task docs:check` (workspace governance + `docs_integrity` links and spec checks)
- **Planned implementation gates (required before integration once promoted to `development`):**
  - Fast iteration: `task check`, `task test:interactive`, `task test:workspace`
  - Security/executor coverage: `cargo test --test executor` (via `task test`)
  - Frozen candidate completion: `task verify` (`task check` + full serial `task test`) and `task smoke:interactive`
  - Independent exact-candidate review (mandatory per SDLC for public CLI interfaces and security/permission controls).

## Risks and Compatibility

- **Security / accidental privilege escalation:** `--dangerously-skip-permissions` lowers friction for autonomous execution. Mitigations: explicit long flag name (no short alias), conflict with `--permission-mode`, visible warning badge/text in all renderers, `deny` rules remain enforced, and project-pinned sandbox/boundary policies still fail closed.
- **CLI & script backward compatibility:** Existing scripts using `nib run --mode execute|plan`, `nib run --permission-mode ...`, `nib run --sandbox ...`, `nib run --yes`, or `/permissions manual|smart|off` continue to work without breaking changes.
- **Rollback:** All changes are additive CLI/command/doc updates; reverting the commit restores prior CLI and slash-command behavior without a migration. An older version drops the saved sandbox level of a session when it saves that session; see the known limit under "Acceptance Evidence".

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | minor | nib-cli-permissions | Adds compatible CLI permission/sandbox flags across interactive and one-shot entrypoints, unifies `/permissions` and `/mode`, and adds `/sandbox`; reserved and applied once at development start (0.7.3 -> 0.8.0). |

## Memory Impact

Status: updated
Rationale: The shared startup flags, sandbox precedence, trust and pin rules, and the
`/permissions` and `/mode` split are recorded in
[workspace/agents/memory/decisions.md](../../../agents/memory/decisions.md)
and [workspace/agents/memory/changelog.md](../../../agents/memory/changelog.md).

## Evidence and Lifecycle Events

- **2026-12-15:** Created `T094` in `backlog` from user-approved scope decisions (CLI flag parity, default `ask` retention, `/permissions` + `/mode` + `/sandbox` unification, and usage documentation updates). No implementation or version bump performed.
- **2026-12-17:** Promoted `T094` from `backlog` to `development` on `feature/t094-cli-permissions`; reconciled published `0.7.3` (`development-latest` at `643a9b6532fffa7bfc15a0d655cbd8efa1885ce9`) and applied fresh minor reservation `0.8.0` (`nib-cli-permissions`) to `Cargo.toml`, `Cargo.lock`, and `skills.yaml`.
- **2026-12-17:** Completed all subtasks (`ST-1`..`ST-4`) through Codex Sol (`xhigh`) Planners/Developers and independent Claude Opus Reviewers (`VERDICT: APPROVE`), passed host `task verify` and `task smoke:interactive`, passed Stage 5 final Claude Opus integration review (`VERDICT: APPROVE`), passed hosted `CI/Validate` and `CI/macOS Tests`, and merged PR #83 into `development` at `6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6`.
- **2026-12-27:** Recorded acceptance evidence for AC-1 to AC-7 on Linux/macOS and resolved Memory Impact to `updated`. Verified that public `development-latest/nib-release.json` binds `0.8.0` to `a7157c76fa20f8c29b2ac9fca759164941cdfb62` with all four native archives (Release Artifacts run [50066620165](https://github.com/skills-yaml/nib/actions/runs/50066620165)), and marked `nib-cli-permissions` `released`. `T094` stays in `test`; Windows verification, main delivery and production publication remain pending.
- **2026-12-27:** The final review for main found that AC-2 and AC-5 were recorded as met too early. Corrected both to partly met; [T098](../../done/tools-sandbox/T098_session_change_posture_visibility.md) completes them under patch `0.8.1`. `T094` stays in `test`.
- **2026-12-27:** [T098](../../done/tools-sandbox/T098_session_change_posture_visibility.md) was integrated at `5b363afc93c8e7b297e72775a8d2640960ec9e20` via PR #88. AC-2 and AC-5 are now met on Linux/macOS by both specs together. `T094` stays in `test`.
- **2026-12-28:** Recorded the Windows evidence from full CI run [52196160798](https://github.com/skills-yaml/nib/actions/runs/52196160798) of `3cf6037`. `T094` stays in `test`; main delivery and production publication remain pending.
- **2026-12-28:** PR [#85](https://github.com/skills-yaml/nib/pull/85) merged `development`
  into `main` as `bf76e8e47abd3d44a093daaca9019b58a0e44376`. Moved to `done`. Added the known
  limit for sessions that an older nib saves.

## Integration Evidence

Revision: 6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6
Outcome: passed

PR [#83](https://github.com/skills-yaml/nib/pull/83) merged into shared `development` at `6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6` (pinned to verified head `98db1f2`) on 2026-12-17 after independent Claude Opus reviews, full host `task verify` and `task smoke:interactive`, and hosted `CI/Validate` + `CI/macOS Tests`. Moves `T094` to `test` under applied minor reservation `0.8.0` (`nib-cli-permissions`); main delivery and publication remain separate.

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
