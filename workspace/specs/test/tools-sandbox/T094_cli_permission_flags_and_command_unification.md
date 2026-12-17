# T094: CLI Permission Flags, Interactive Command Unification, and Usage Updates

State: test
Primary Feature: tools-sandbox
Status Rationale: Confirmed shared development merge 6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6 via PR #83 on 2026-12-17 after independent Claude Opus reviews, full host task verify and task smoke:interactive, and hosted Linux/macOS CI; applied minor 0.8.0 (nib-cli-permissions); main delivery and publication remain separate.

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
- **Rollback:** All changes are additive CLI/command/doc updates; reverting the commit restores prior CLI and slash-command behavior with no persisted state or schema migration required.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | minor | nib-cli-permissions | Adds compatible CLI permission/sandbox flags across interactive and one-shot entrypoints, unifies `/permissions` and `/mode`, and adds `/sandbox`; reserved and applied once at development start (0.7.3 -> 0.8.0). |

## Memory Impact

Status: pending

Rationale: Implementation active under T094; durable CLI/permission decisions and usage facts will be classified as updated or none upon completion.

## Evidence and Lifecycle Events

- **2026-12-15:** Created `T094` in `backlog` from user-approved scope decisions (CLI flag parity, default `ask` retention, `/permissions` + `/mode` + `/sandbox` unification, and usage documentation updates). No implementation or version bump performed.
- **2026-12-17:** Promoted `T094` from `backlog` to `development` on `feature/t094-cli-permissions`; reconciled published `0.7.3` (`development-latest` at `643a9b6532fffa7bfc15a0d655cbd8efa1885ce9`) and applied fresh minor reservation `0.8.0` (`nib-cli-permissions`) to `Cargo.toml`, `Cargo.lock`, and `skills.yaml`.
- **2026-12-17:** Completed all subtasks (`ST-1`..`ST-4`) through Codex Sol (`xhigh`) Planners/Developers and independent Claude Opus Reviewers (`VERDICT: APPROVE`), passed host `task verify` and `task smoke:interactive`, passed Stage 5 final Claude Opus integration review (`VERDICT: APPROVE`), passed hosted `CI/Validate` and `CI/macOS Tests`, and merged PR #83 into `development` at `6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6`.

## Integration Evidence

Revision: 6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6
Outcome: passed

PR [#83](https://github.com/skills-yaml/nib/pull/83) merged into shared `development` at `6ecc8bb459d6f1cc0997a82a9b2f178b790a24c6` (pinned to verified head `98db1f2`) on 2026-12-17 after independent Claude Opus reviews, full host `task verify` and `task smoke:interactive`, and hosted `CI/Validate` + `CI/macOS Tests`. Moves `T094` to `test` under applied minor reservation `0.8.0` (`nib-cli-permissions`); main delivery and publication remain separate.
