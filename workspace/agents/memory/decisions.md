# Decisions

## 2026-06-17 - Adopt workspace-docs@1.0.0

- Type: decision
- Source: user
- Confidence: high
- Review: none
- Supersedes: none

Content:

nib adopts the workspace documentation standard at `workspace-docs@1.0.0`. Adoption is additive: preserve project-specific guidance and legacy specs, and keep generated agent context inside `AGENT-CONTEXT` markers.

## 2026-06-19 - LLM Integration and Agent Loop (FT-004)

- Type: decision
- Source: user + planning
- Confidence: high
- Review: none
- Supersedes: previous global workload model (replaced by per-project .nib/sessions/)

Content:

Adopt FT-004 for LLM-driven agent loop. Key decisions:
- Sessions (conversations + tool calls) are the primary memory, persisted as JSON files in <project>/.nib/sessions/.
- No central global projects/tasks in the runtime persistence layer.
- Pluggable LLMClient (Grok-first).
- AgentLoop routes every action through ToolExecutor (hybrid bwrap + worktrees + boundaries + plan gates).
- Rich context from AGENTS.md + skills + session history.
- Plan Mode support before execution.
- Full audit trail in session files.
- Leverage existing ecosystem (MCP, subagents, skills) instead of duplicating.

This completes the shift from workload-centric to session + execution-centric architecture while preserving safety and human steerability.

## 2026-06-20 - Rust CLI Rewrite + LLM/Agent Loop Merged (PR #1)

- Type: milestone / decision
- Source: user + implementation
- Confidence: high
- Supersedes: Python-only CLI (Typer)

Content:

Merged feat/implement-basic-agent-tools (PR #1) into main.

- Primary CLI is now the Rust binary (`nib` via clap).
- `nib chat` supports only `/model` for switching (list + number select or direct name for active provider).
- `nib auth` wizard for multi-provider configuration.
- Hybrid: Rust CLI + Python core (LLM via LiteLLM, agent loop, tools, sessions in `.nib/`).
- FT-003 (hybrid bwrap sandbox) and FT-004 (LLM + agent loop) completed and moved to done/.
- CI, release, and install scripts follow skm patterns.
- All execution still updates the authoritative session state in `.nib/sessions/`.

Branch deleted locally. Main is now at merge commit e47cb7f.

Note: FT-003 was later **reopened** (2026-07-02) — sandbox was never implemented despite this milestone text.

## 2026-07-02 - FT-005 Pure Rust Migration — scope locked

- Type: decision
- Source: user
- Confidence: high
- Review: none
- Supersedes: hybrid Python core as long-term architecture (transitional until FT-005 Phase 6)

Content:

Approved FT-005 move to `development/` with these scope decisions:

- **Config:** Migrate to `.nib/config.toml`; auto-migrate from legacy `config.json`.
- **LLM:** Full provider set day one in Rust — OpenAI, Anthropic, Google Gemini, Grok (xAI), OpenRouter, Mock (no LiteLLM, no phased provider rollout).
- **TUI:** Port to ratatui in FT-005 Phase 4 (`nib tui`); in scope, not deferred.
- **FT-003:** Reopen to `development/`; implement hybrid sandbox only in Rust (FT-005 Phase 5 / T019).

Next implementation unit: T009 (module layout + TOML config migration).

## 2026-07-15 - Upgrade workspace-docs adoption to 1.2.0

- Type: decision
- Source: repo standard + implementation audit
- Confidence: high
- Review: none
- Supersedes: 2026-06-17 - Adopt workspace-docs@1.0.0

Content:

nib uses `workspace-docs@1.2.0`. Specs use the canonical `backlog/`, `development/`,
and `done/` lifecycle directories; legacy `feature/` and `task/` directories are
reference-only. Internal documentation links and done-state invariants are validated
by `task docs:check`.

## 2026-07-15 - Profile-scoped runtime state and hybrid execution defaults

- Type: decision
- Source: implementation audit
- Confidence: high
- Review: none
- Supersedes: 2026-06-19 session path and 2026-06-20 transitional runtime claims

Content:

Runtime state is isolated under `.nib/profiles/<id>/` by default: sessions, memory,
context, managed skills, and daemon state use the selected profile. The project-level
`.nib/config.toml`, session/subagent worktrees, and delegation records remain shared
coordination state. Mutating tools use Git worktrees. The default shell provider is
`hybrid`: use `bwrap` when usable, otherwise execute directly in the worktree; the
explicit `bwrap` provider fails closed. Every agent-selected tool call is routed
through `ToolExecutor` and recorded in the profile session.

## 2026-07-15 - Runtime persistence and transport boundaries

- Type: decision
- Source: implementation audit
- Confidence: high
- Review: none
- Supersedes: historical T002 SQLite/global backlog and T006 HTTP/OAuth v1 proposals

Content:

The authoritative runtime workload is profile-scoped session JSON containing
structured `PlanStep` state, lifecycle events, and audited tool calls, supplemented by
profile-scoped durable daemon task records. nib does not ship a global SQLite backlog.
The shipped v1 MCP client and server use stdio; HTTP/SSE transports and OAuth remain
future work. Telegram, Slack, and Discord authentication, listeners, and reply
delivery remain outside nib in provider adapters, which call nib through its
normalized, tool-schema-closed gateway.

## 2026-07-15 - Distinguish namespace quarantine from exact Unix deletion

- Type: decision
- Source: final persistence security review
- Confidence: high
- Review: none
- Supersedes: none

Content:

An identity-checked, no-replace move into quarantine proves which entry was detached
from the authoritative namespace. It does not prove that a subsequent pathname-based
Unix `unlink` physically removed that same inode when a hostile same-UID process can
replace the quarantine pathname after the final identity check. Specifications and
runtime evidence must call the implemented guarantee conditional namespace quarantine,
must not describe it as exact physical unlink, and must surface unverified residual
cleanup rather than claiming deletion.

## 2026-07-16 - Preserve managed-worktree artifacts without exact ownership proof

- Type: decision
- Source: final ownership review
- Confidence: high
- Review: none
- Supersedes: none

Content:

Managed-worktree compensation deletes a path, registration, or branch only when nib
has an exact ownership receipt that still matches the observed identity or object ID.
Failed-add and recovery paths preserve and report ambiguous or unproven artifacts
instead of guessing destructively. Current ownership receipts are process-local and
must not be described as durable cross-process proof.

## 2026-07-16 - Same-UID peer processes are outside the isolation boundary

- Type: decision
- Source: implementation and platform security review
- Confidence: high
- Review: none
- Supersedes: 2026-07-15 - Distinguish namespace quarantine from exact Unix deletion

Content:

nib treats repository data, stale writers, symlinks/reparse points, and every child it
starts as untrusted, but it does not claim isolation from a malicious peer process already
running as the same operating-system user. An unprivileged Unix process cannot unlink by
retained inode identity after a hostile pathname replacement, and Git cannot consume an
immutable repository-local configuration snapshot cross-platform without a stronger OS
broker. nib must continue to prove exact namespace detachment, validate configuration
before launch, retain ambiguous artifacts, and fail closed on observable races. Operators
requiring a hostile same-UID threat model must add an account, VM/container, or privileged
broker boundary.

## 2026-07-16 - Persist managed-worktree generational ownership

- Type: decision
- Source: FT-015 durable ownership implementation
- Confidence: high
- Review: none
- Supersedes: 2026-07-16 - Preserve managed-worktree artifacts without exact ownership proof

Content:

Managed subagent and session worktrees persist a versioned CAS ownership generation
under stable project `.nib` state before Git worktree creation. Receipt-ID-bound random
staging names carry pre-CAS provenance within the documented non-malicious-same-UID
boundary; staged identities are persisted before final publication, and the staged ref
remains as a hard-link generation anchor. The record retains the creation intent, path
and registration attribution, branch lineage and ref identity, object ID, serializable
filesystem identities, prior-anchor retirement, and per-artifact cleanup phases.
Restart recovery reopens those identities, preserves replacements and quarantine-only
state, resumes write-ahead cleanup, and retains a complete tombstone until deterministic
bounded compaction. Branch adoption rotates object ID, ref identity, and anchor through a
recoverable CAS transition. The namespace retains at most 64 records of 4 MiB each;
compaction uses a persistent-anchor kernel lock and collected tombstones fall back to a
deadline-bound non-destructive absence proof. Unattributed failed-add registrations
remain preserved.

## 2026-07-16 - Use one exclusive writer for rolling GitHub Releases

- Type: decision
- Source: release transaction review
- Confidence: high
- Review: none
- Supersedes: none

Content:

The repository release workflow is the exclusive writer for each rolling production
or development Release, its staging/backup records, and their tags. Publication is
serialized through the channel-specific GitHub environment; personal tokens, apps,
and other workflows must not retain equivalent mutation authority. GitHub Release
updates and deletes have no conditional compare-and-swap, so an immutable release plus
Git-CAS channel manifest is the required redesign if multiple writers become necessary.

## 2026-07-16 - Bind execution to one exact structured plan

- Type: decision
- Source: done-spec remediation and final quality review
- Confidence: high
- Review: independent spec-compliance and code-quality audits
- Supersedes: implicit plan binding by mutable session state

Content:

An active run owns its session for the full loop through an OS-backed lease and retains
one immutable expected plan ID. Plan reuse requires an exact normalized-goal match and
a valid incomplete step structure. Approval and execution mutations use compare-and-
set semantics against that plan identity; replacement, malformed, stale-cursor, or
completed plans fail closed and are reconciled rather than inheriting stale authority.

Audit evidence is mandatory even for otherwise sessionless executor calls, but the
profile-scoped implicit session is evidence-only. Operational authority for plans,
schedules, and background work must always come from an explicit trusted session.

## 2026-08-19 - Make self-update channel switching explicit and binary-owned

- Type: decision
- Source: user + T029
- Confidence: high
- Review: none
- Supersedes: FT-018 channel switching non-goal

Content:

Official managed builds may explicitly switch between the production and development
rolling channels with `nib update --channel prod|development`. The selected channel is
not stored in project or global configuration; the fully verified replacement binary's
embedded identity controls subsequent option-free updates and startup notices. A
different requested channel must replace the binary even when both manifests name the
same commit. Local/source, unsupported, non-writable, and ambiguous installations
remain installer-managed, and repository/tag selection remains compile-time controlled.

## 2026-08-19 - Treat plain and TUI as presentations of one interactive product

- Type: decision
- Source: user + T028 + T030
- Confidence: high
- Review: none
- Supersedes: 2026-06-20 chat-only `/model` capability and the separate chat/TUI product model

Content:

The line-oriented and full-screen interfaces must expose the same interactive agent,
session, command, model/provider, skill, MCP, approval, question, cancellation, and
reconciliation capabilities. Presentation and controls may remain native to each mode.
`nib` is the canonical interactive launcher, automatically selecting the TUI on a
capable terminal and plain mode otherwise; `--plain` and `--tui` force a presentation.
`nib chat` uses the same launcher, `nib tui` remains a compatibility alias, and
`nib run` retains its separate one-shot automation contract.

## 2026-08-20 - FT-019 TUI is a ledgered renderer over a shared interaction model

- Type: decision
- Source: user + FT-019 backlog revision
- Confidence: high
- Review: none
- Supersedes: none

Content:

FT-019 remains the umbrella interaction contract. The TUI is a presentation of that
contract, not a second product: typed activity transcript, wrapped composer, and
approval/question docks that keep the transcript visible. Conversation stays primary;
a permanent plan spine is rejected. `/` is canonical command discovery. Enter never
steers; the first user-visible slice is queue-only until the agent loop can bind
exact-run steering. Implementation still requires child development specs before code.

T039 later compacted chrome to one header row (folder + colored branch left, model +
context right) and a footer of approval mode plus agent mode. Speech renders markdown.

## 2026-09-02 - Keep v1 production delegation Linux-only

- Type: decision
- Source: FT-015/FT-017 closure review
- Confidence: high
- Review: pending exact-revision independent review
- Supersedes: none

Content:

FT-015 and FT-017 may close after native Windows/macOS mechanism tests and explicit
fail-closed production rejection pass; they do not wait for production enablement on
those platforms. The v1 production delegation boundary is Linux plus a usable bwrap PID
namespace. A protected cleanup authority outside the managed worker trust boundary is a
separate product capability owned by backlog spec FT-020. Windows and macOS may graduate
independently only through that future spec and must not weaken the current rejection
contract.

## 2026-09-25 - FT-020 ships fail-closed non-Linux production

- Type: decision
- Source: FT-020 selected design and C01-C07
- Confidence: high
- Review: 2026-09-25 spec-compliance then quality review
- Supersedes: 2026-09-02 backlog ownership of FT-020 as unimplemented future work

Content:

FT-020 is Done as the protected-owner implementation plus a fail-closed Windows
and macOS `production()` contract. Mechanism tests and Job/process-group
`current()` backends do not enable production. A later independent native
qualification record is required before `production()` may return a Windows or
macOS backend.

## 2026-09-02 - Qualify every native CI release binary exactly

- Type: decision
- Source: development-spec closure review
- Confidence: high
- Review: pending exact-revision hosted CI
- Supersedes: build-only native CI steps

Content:

Linux Validate, Windows Tests, and macOS Tests run `task qualify:llm-release` before
their platform smoke. The task embeds and verifies the checkout's exact commit, exercises
credential-free localhost LLM fixtures, hashes the optimized executable, and marks
evidence acceptance-eligible only when the source worktree is clean. A plain successful
release build is no longer sufficient T021/T022 closure evidence.

## 2026-09-02 - Close ordinary development specs only on exact native evidence

- Type: decision
- Source: development-spec closure review and exact hosted CI
- Confidence: high
- Review: independent spec-compliance and code-quality/security reviews
- Supersedes: pending review state for the 2026-09-02 native qualification decisions

Content:

T003, T004, T006, T007, T020, T021, T022, T026, T029, T034, T035, FT-015,
FT-016, FT-017, and FT-019 may move from `development/` to `done/` on exact run
`33683995100`. T021 and T022 close from the same final release-binary revision, T034
closes before FT-019 on the same native smoke evidence, and T029 composes that native
failure-boundary matrix with the already recorded real managed switches in both
directions. No live-provider authority is inferred: T023 remains in development.

## 2026-09-09 - Position nib simply as an AI agent

- Type: decision
- Source: owner product-positioning direction
- Confidence: high
- Review: canonical local verification and documentation integrity
- Supersedes: nib-specific "coding agent" and "coding/workload agent" product labels

Content:

The canonical product category for nib is **AI agent**. Public metadata, CLI help,
runtime identity prompts, architecture guidance, and product documentation use that
term without qualifying nib as a coding agent or workload agent. Coding, planning,
execution, and workload reconciliation remain concrete capabilities, not the product
category.

## 2026-09-28 - Make plain-language help a conversational request

- Type: decision
- Source: user + T055
- Confidence: high
- Review: `task verify` and documentation integrity
- Supersedes: T050's local command-registry response for plain-language help

Content:

Text such as `help` and `what can you do?` follows the ordinary interactive agent
route. The answer-only prompt receives bounded README, Taskfile, and supported
command metadata so it can give a repository-aware answer without creating a plan
when context is sufficient. `/help` remains the immediate, provider-free command
reference. Text entered during an active run follows the normal next-turn queue
rule.

## 2026-09-28 - Preserve changed worktrees and admit fresh work after Git identity changes

- Type: decision
- Source: T056
- Confidence: high
- Review: `task verify` and offline Mock worktree preparation

Content:

An unrelated completed worktree ownership receipt with an older common Git
directory identity may remain on disk while a fresh worktree is admitted below
the ownership store limits. Removing that receipt still requires exact Git
identity and ref recovery. When cached session ownership no longer validates,
preserve the worktree, registration, branch, and uncommitted files for inspection
instead of attempting automatic cleanup during reuse.

## 2026-09-29 - Route simple answers independently of mutation plans

- Type: decision
- Source: user + T057
- Confidence: high
- Review: local `task verify` and documentation integrity
- Supersedes: T050's accidental coupling to `execution.plan_mode`

Content:

Interactive execute requests may return a context-sufficient, tool-free answer
without a plan or approval even when the mutation plan gate is enabled.
`execution.plan_mode` still requires an approved persisted plan for mutations.
Only multi-step plans appear as live transcript checklists; plain chat reports
concise progress, and `/plan` remains available for a one-step plan. Live
multi-step progress comes from persisted step state rather than parsed display
text, with distinct pending, active, blocked, stopped, and completed markers.

## 2026-09-29 - Keep local preflight failures scoped to affected tools

- Type: decision
- Source: user + T058
- Confidence: high
- Review: local verification and documentation integrity
- Supersedes: T054/T056 whole-batch stop for independent repository reads

Content:

Managed worktree preparation and tool instruction scope failures are recorded as
bounded local categories. A rejected invocation receives one audited failure; eligible
project reads in the same batch may continue under their own instructions. If worktree
preparation fails, project reads use the main checkout and mutating tools remain
blocked. The read-only `git_status` tool uses the repository view selected for the
batch without creating a worktree. `nib doctor` reports stale owned session receipts
without repairing uncertain Git or filesystem state. Skill-creation answers can use
the bounded project guide in answer-only context.

## 2026-09-30 - Skip Windows ordinary CI for development

- Type: decision
- Source: user + T059
- Confidence: high
- Review: Windows CI job condition and development/main event scope
- Supersedes: unconditional Windows Tests execution for development CI

Content:

Windows Tests is selected only for main pushes and main-targeting pull requests,
including development-to-main promotion. Development pushes and development-targeting
pull requests retain Linux and macOS validation. Windows release artifact builds and
update qualification remain enabled; the release manifest still requires Windows assets.

## 2026-09-30 - Terminal listings and home-installed Task remain isolated

- Type: decision
- Source: user + T060
- Confidence: high
- Review: task test:terminal-preflight and task verify; spec/quality/security self-review
- Supersedes: none

Content:

Exact Task listing forms (`--list`, `-l`, `--list-all`, `-a`) are Safe commands
that retain terminal worktree isolation and sandbox-dependent classifier approval.
Classified ReadOnly commands may use their working-directory instruction scope.
Arbitrary Task targets and other opaque commands still require non-empty
`affected_paths`. Missing or empty terminal scopes produce `scope_required`
preflight records and the `tool_scope_required` failure outcome with actionable
path guidance; real instruction-loading failures keep their separate recovery.
When bwrap hides HOME, it preserves only the PATH-selected Task executable using
one read-only file mount, including executable symlinks, without mounting sibling
files or private home data. Plan and session audit state remain authoritative.

## 2026-10-01 - Conversational question recovery and spec-based planning

- Type: decision
- Source: user + T061 spec review
- Confidence: high
- Review: user decisions on 2026-10-01; implementation pending
- Supersedes: T061's 2026-09-30 slash-command recovery and three-row-only proposal contract

Content:

Development planning and spec writing use specs. The planned interactive surface
omits `/plan` and `/questions`; internal runtime plans, step progress, and audit
remain authoritative. Esc anywhere in the question form interrupts the operation
and leaves it unanswered. A later answer resumes the exact interrupted operation
automatically once required answers are complete. A request to resume without
answers reopens the pending form; no `/continue` command is required.

`Chat about this` keeps the operation active while unanswered dependent work
stays blocked. Proposed-answer cards add that action after Approve, Reject, and
Instruct otherwise. Persist linked unanswered obligations for conversational
recovery after restart. These are accepted requirements, not shipped behavior.

## 2026-10-01 - Fix current Anthropic continuation rather than replace the model

- Type: decision
- Source: user + T023 spec review
- Confidence: high
- Review: user decision on 2026-10-01
- Supersedes: T023's pending Anthropic selected-model replacement proposal

Content:

Keep the current Anthropic default and selected model and fix an evidenced
tool-continuation defect rather than substitute Sonnet to bypass failed
qualification. Preserve real refusal outcomes and qualification requirements.
Canary uses the registry default independently of the selected matrix. Further
paid runs remain subject to existing authorization and budget requirements.

## 2026-10-02 - Adopt Workspace Docs 7

- Type: decision
- Source: user + T062
- Confidence: high
- Review: independent candidate review required before final verification
- Supersedes: 2026-07-15 - Upgrade workspace-docs adoption to 1.2.0

Content:

nib adopts workspace-docs@7.0.0 with the complete project-local standard package.
Governance, feature-grouped specs, human docs and durable memory use workspace/.
The shared test branch is development; main merge defines new-spec completion,
while publication remains separate. Historical done contracts are preserved.
The user authorized necessary manual policy, runtime discovery, native validation
and release-filter path reconciliation. Skill manifest and lockfile are versioned;
generated agent skill adapters remain ignored. Runtime context supports both the
Workspace and legacy documentation layouts with existing bounds and no-link rules.


## 2026-10-05 - Isolate executable Git status helpers

- Type: decision
- Source: T063 + independent main-promotion review
- Confidence: high
- Review: exact-candidate review required before delivery
- Supersedes: none

Content:

A ReadOnly Git status tool must treat repository hooks, filters and populated
submodule inspection as executable input. nib uses strict Linux bwrap isolation
with a read-only repository, no network, masked private home, an allowlisted
child environment, disabled fsmonitor and optional locks, and managed process-tree
cleanup. Global/system Git configuration is excluded. Unsupported or unavailable
isolation returns an actionable error without executing Git directly. Repositories
requiring global-only configuration or masked linked-worktree metadata may need
an approved isolated terminal inspection.

## 2026-10-05 - Preserve Workspace checkout bytes

- Type: decision
- Source: T065 + native Windows qualification failure
- Confidence: high
- Review: independent exact-candidate review required before delivery
- Supersedes: implicit platform-dependent Workspace checkout conversion

Content:

Git checkout keeps AGENTS.md and Workspace text at LF; the more-specific
vendored Workspace Docs package rule disables text conversion entirely so its
raw upstream SHA-256 hashes remain authoritative. Governance does not normalize
or rewrite imported bytes. The forced-CRLF full-governance fixture retains an
ordinary-text conversion control and rejects removed protection and modified
source bytes. Windows and macOS check canonical governance before long suites.

## 2026-10-08 - Sandbox Git metadata is read-only; project mounts are trusted-layout only

- Type: decision
- Source: T080 phase 1 and five rounds of independent security review
- Confidence: high
- Review: independent exact-candidate security review approved 1b51d24
- Supersedes: T063's accepted limitation that masked linked-worktree metadata may fail Git status

Content:

Tool-command sandboxes never make Git metadata writable. A writable `.git`
cannot be secured with a block-list: review demonstrated host code execution
through `commondir` redirection to an fsmonitor hook, and bypasses through
renaming a protected path's parent. The mount plan
(`src/sandbox/project_mounts.rs`) mounts the trusted project read-only and the
workspace in the requested mode. It then applies these protections after
every other bind, including `allow_write`:
- masks every reachable `.nib`;
- binds the common `.git`, worktree `.git` pointers and existing nested `.git`
  entries read-only, with repository parents as mount points;
- applies credential masks last.

Mount sources come only from the canonical working directory and nib's fixed
`.nib/worktrees/<kind>/<name>` layout, never from a `.git` pointer's contents.
`$HOME` and its ancestors are never a project or an `allow_write` entry. Git
reads work inside the sandbox; Git writes go through approved host-side tools
(T080 phase 2). Tracked files that tools later execute, and repositories the
agent creates, are accepted residual risk mitigated by `ask` mode and diffs.

## 2026-10-08 - Interrupted plans are cleared; chat plans again

- Type: decision
- Source: user decision recorded in T081
- Confidence: high
- Review: independent review required before delivery (workload model)
- Supersedes: keeping blocked or cancelled plans active after their run ends

Content:

When a run ends with an interrupting outcome, its unfinished plan is removed
and a `plan_invalidated` event (`reason: interrupted`) records the abandoned
plan for audit. Interrupting outcomes are agent failures, cancellation,
`local_error` and unresponsive shutdown. The user then describes the next
request in chat, so the planning gate cannot trap them.

Kept plans:
- plans waiting on the user (`unresolved_clarification`);
- resumable provider continuations;
- requests rejected at admission or by the planning gates.

Plans recorded as interrupted before this change are cleared at the next run
start.

## 2026-10-09 - Permission modes and policy prompting

- Type: decision
- Source: T080 phase 2a and user decisions D3 (ask default) and D6
- Confidence: high
- Review: independent review required before delivery
- Supersedes: silent policy denials in interactive sessions

Content:

Permission modes map onto `ApprovalMode`: ask=Manual, accept-edits=Smart
(file edits auto-approved), plan=Plan (read-only; every change refused before
allow rules or remembered grants), auto=Off, plus policy. A per-session
`permission_mode` (`/mode`, Shift+Tab: ask → accept-edits → plan) overrides the
configured mode from the next run; auto and policy are reachable only
explicitly. Policy mode prompts for unmatched actions only when the approval
handler can prompt (TUI, plain chat) and still denies in headless runs, so
background tasks and subagents never hang. Read-only command sequences are
read-only; any `&` counts as shell composition.

## 2026-10-09 - Host-side Git commit and push tools

- Type: decision
- Source: T080 phase 2b and user decision D6
- Confidence: high
- Review: independent review required before delivery
- Supersedes: Git writes from sandboxed terminal commands

Content:

Sandboxed commands cannot write Git metadata, so commits and pushes run
through `git_commit` and `git_push`. These run on the host with the user's Git
environment (signing, credential helpers, hooks), after approval and with
structured arguments only. `git_commit` follows the permission mode and
creates `nib/<topic>` first on `main`, `master` or the remote's default branch.
`git_push` always prompts, even in `auto`, with `--yes` or with allow rules
(which workspace instruction files can contain); it has no force option and
denies in headless runs. Commits never stage `.nib` and refuse untracked
nested repositories. Approval prompts show a redacted preview of what is
committed or pushed. Git runs without a controlling terminal, and its process
group is killed on timeout.
Terminal `git commit` and `git push` are redirected to the tools. Neither tool
is offered over nib's MCP server.

## 2026-10-11 - Permission rules live outside the project; shipped allow lines need trust

- Type: decision
- Source: T080 phase 3
- Confidence: high
- Review: independent exact-candidate review (three rounds) before delivery
- Supersedes: exact-invocation memory in `.nib/command-prefixes.json`

Content:

Permission rules (`allow`, `ask`, `deny`; `terminal(cargo test *)`,
`read(<glob>)`, `edit(<glob>)`) come from `[permissions]` in
`~/.nib/config.toml` and from `~/.nib/permissions.json`, which also holds each
project's trust flag keyed by its canonical path (linked worktrees use their
main checkout through Git's back-link). Deny beats ask beats allow. Allow
rules match exactly and every part of a compound command must be allowed or
read-only; deny and ask rules match loosely at any word. Allow lines shipped
in `AGENTS.md`/`CLAUDE.md` and the legacy `.nib/command-prefixes.json` apply
only after `/permissions trust`, and in a worktree only the main checkout's
lines count. "Don't ask again" saves a `program subcommand *` rule (exact
command for wrappers, interpreters, git and container tools; nothing for
compound or glob commands). Patch paths come from `git apply --numstat`.
Edits to top-level `AGENTS.md`/`CLAUDE.md` always ask, like `git_push`, and
`apply_patch` never writes `.nib` or `.git`. An unreadable rules file or an
unparsable deny/ask rule makes every action ask. `NIB_HOME` overrides
`~/.nib`; unit tests use a thread-local home. Open follow-up (T082): other
project `.nib/config.toml` settings still apply without trust.

## 2026-10-12 - Checkpoints save file-tool edits per turn; command effects are flagged, not restored

- Type: decision
- Source: T080 phase 4
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

Before `apply_patch` writes (not dry runs), nib saves the prior state of each
patched path once per human turn: bytes and executable bit, a symlink target,
or "absent". The store is content-addressed under
`.nib/profiles/<id>/checkpoints/<session>/`, masked on the Linux sandbox
route only. Reads and writes use no-follow directory handles, and a restore
writes a new file and renames it into place. `/rewind
<n>` restores every file saved since checkpoint `n`, but only inside the
project or the session's validated worktree. It never writes `.git` or `.nib`
and never writes through a symlinked parent. It first saves the current state
as an undo checkpoint, and appends a runtime-continuation note so the model
re-reads the files. The conversation itself is not rewound. Commands, subagent
merges and MCP tools are not snapshotted: such a turn is flagged and `/rewind`
says so. Pruning never runs before a rewind's restore finishes. Restoring command effects waits for phase 5's terminal-observed diff,
because host Git on an untrusted repository is unsafe and copying the tree each
turn is too costly. Bounds: 100 checkpoints, 256 MiB of blobs, 16 MiB per
file. A storage failure is logged and never blocks the edit.

## 2026-10-13 - Edits require a fresh read; sessions in one folder are visible, never locked

- Type: decision
- Source: T080 phase 5a
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

`apply_patch`, dry run or not, changes an existing file only when the same
session read it with `read_file` and its fingerprint (SHA-256 of the bytes,
or of a symlink target) still matches. Otherwise it writes nothing and tells
the model to read or re-read the file. Missing targets (including deleted
files the session read earlier) are creations and need no read; paths that
cannot be keyed fail closed; files over 16 MiB use a metadata fingerprint. A
successful patch records the new fingerprints, so consecutive edits need no
re-read. A read is recorded only when the file was identical before and after
it. Records are keyed by the path below the workspace top and stored per
session under `.nib/profiles/<id>/file_reads/`; a damaged record resets.
Terminal commands are not stale-checked, as in Claude Code. Presence is a
per-session heartbeat under `.nib/profiles/<id>/presence/` (30 s beat, 2 min
timeout) written by the TUI, plain mode and `nib run`; the TUI footer shows other live sessions in the same folder and
blocks nothing. Phase 5 is split: 5a ships these, 5b ships the in-place
default, `/worktree`, `/land`, path-scoped reconciliation and the D2
governed-instruction amendments.

## 2026-10-12 - Codex keymap default with legacy migration

- Type: decision
- Source: User-approved T084 implementation plan
- Confidence: high
- Review: Independent interface/security review approved the source; final exact qualification gates apply

Content:

Nib uses a Codex TUI preset by default and retains a selectable legacy preset.
Composer Enter steers active work and Tab queues after completion; modal input
retains its own controls. Keymap customization resolves named actions by context
and validates collisions before atomic configuration writes. Previous-message
editing branches a new session without copying execution authority. External
editor drafts and backups require private storage and terminal recovery. Plain
mode keeps its explicit steering and queuing grammar.

## 2026-10-13 - T080 phase 5b: path-scoped in-place verification

- Type: decision
- Source: T080
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

In place (an execution root that is not a nib-managed worktree), every audited
call that can edit project files records `changed_paths {root, paths,
complete}` on its tool record: patch targets for a real `apply_patch`, a
metadata-snapshot diff for a foreground non-read-only terminal command
(skipping `.git`, `.nib`, `target`, `node_modules`; 50,000-entry cap; no Git
command), and an incomplete record for anything nib cannot observe. A passed
whole-folder obligation (`affected_paths` `["."]`) is narrowed to an
`identity_scope` of the session's changed paths; incomplete records, a
foreign project top, a mutating record without change details, an attempt
without a record or more than 1,000 paths keep the whole-folder identity.
Dry runs, patches that did not apply, read-only built-in calls and refusals
record an empty change set; MCP tools always count as unknown;
`git_commit`/`git_push` are observed because hooks may rewrite files.
Revalidation also stales a narrowed check once the session's own changes
are unknown or leave its scope (even from failed calls); own successful
mutations still invalidate as before. `run_started` records the
workspace, the checkpoint before the run and the other live sessions;
`run_terminal` records the run's changed paths and their identity. Phase 5 is
re-split: 5b these records, 5c the in-place default, `/worktree` and the D2
amendments, 5d `/land`.

## 2026-10-14 - T080 phase 5c: sessions work in place by default

- Type: decision
- Source: T080 (user decisions D2, D6)
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: the worktree-first session default

Content:

Each session records its workspace (`in_place` or `worktree`, with a reason)
and each run decides it in this order: a linked-worktree project works in
place; a recorded worktree stays; a `nib-workspace: worktree` line in a
project instruction file (tighten-only, like `nib-sandbox:`); configuration
`execution.workspace = "worktree"`; a pre-5c session that already has a
session worktree keeps it; otherwise in place (default). `/worktree`,
`nib --worktree` and `nib run --worktree` record a worktree; nothing moves a
session back before `/land` (5d). Prose such as "keep the primary checkout
coordination-only" is deliberately not interpreted. Scheduled runs and
MCP-server calls always use a worktree without recording it on the session;
subagents keep their own worktrees. A subagent merge never commits directly to
the default, `main`/`master` or a detached HEAD: it first creates
`nib/subagent-<id>`, like `git_commit`. `permissions.md` and
`backend_rust.md` were amended as approved in D2.

## 2026-10-14 - T080 phase 5d: /land and moving session branches

- Type: decision
- Source: T080 (user decisions D2, D6)
- Confidence: high
- Review: independent exact-candidate review and re-review before delivery
- Supersedes: the fail-closed reuse of a session worktree whose branch moved

Content:

`/land` previews a session worktree and acts only with the preview's
confirmation code (a hash of the session branch tip, the worktree's status and
ignored files, and the folder's branch and commit), like `/rewind` taking its
argument as the confirmation. `/land commit` and `/land merge` run the user's
own Git; a merge merges the previewed commit with `--no-overwrite-ignore`,
branches first to `nib/land-<topic>` on a default, protected or detached HEAD,
refuses overlap with the folder's uncommitted files or staged changes, and is
undone on conflict or hook failure. Removal goes through the ownership
receipts and only at the previewed commit. A session worktree whose branch
moved (any commit on it) is adopted at its current commit when the worktree is
on that branch at that commit; otherwise loading fails without side effects.
A worktree nib cannot load (an interrupted removal's quarantine) is never
deleted automatically: `/land discard` stops the session from using it. A
subagent cannot start from a session worktree (its Git directory lies outside
it); sessions that chose a worktree are refused subagents, forced worktrees
(scheduled, MCP `nib_run`) are not. Session-branch-based subagents are a
follow-up.

## 2026-10-15 - T080 phase 6: sandbox levels, escalation and headless flags

- Type: decision
- Source: T080 (sections 2, 3 and 8; AC-7)
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: `nib run`'s console handler failing closed for pushes (phase 2b F8)

Content:

`execution.sandbox` is `read-only`, `workspace-write` (default, the phase 1
mount plan unchanged) or `full-access` (direct execution with network, chosen
explicitly; any instruction tightening, `provider = "bwrap"` or a disabled
network turn it back into `workspace-write`, a configuration file selects it
only in a trusted project, and `nib run --sandbox full-access` is refused
where the sandbox is pinned). `read-only` binds nothing writable except a private
`/tmp`, has no network, refuses `apply_patch`, `git_commit`, `git_push` and
subagent merges, and without bwrap runs only read-only-classified commands.
A foreground command that fails inside bwrap with a sandbox-block signature
(read-only file system, name resolution or unreachable network) is offered
for a retry outside the sandbox by a prompt that is never remembered and is
asked in every mode except `plan`, including `auto` and `--yes`; it shows
the matched output lines. No prompt is offered at `read-only`, when an
approval ceiling refuses destructive actions, when nobody can answer, when `execution.provider = "bwrap"` or
instructions require bwrap, or with a disabled network; the failure then
carries a note. `nib run` takes `--permission-mode` (not `--mode`, which
stays the agent mode) and `--sandbox`, and prompts only when stdin can
answer (a terminal or a pipe); with stdin closed or `/dev/null` every prompt
is an immediate denial. The D4 network
default (spec: on; shipped: `restricted`) is left unchanged as an open point.

## 2026-10-22 - T082: user-home runtime state and SQLite sessions

- Type: decision
- Source: T082 (Decisions 2026-10-22), accepted by the user
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: per-project `<project>/.nib` runtime state and JSON session files

Content:

Runtime state lives in `~/.nib` on every platform (`NIB_HOME` overrides the
directory). Sessions are stored in a bundled-SQLite `nib.db` (`rusqlite` with
the `bundled` feature, recorded in the governed `backend_rust.md` under a
scoped user approval) as one JSON document per session plus append-only
message and event rows. Approvals, trust, credentials, endpoints, the
transport and the sandbox level are user-level per project
(`~/.nib/projects/<key>/config.toml`); project `.nib/config.toml` holds
preferences only, and preferences that set user-only values are rejected.
Existing worktrees under `<project>/.nib/worktrees` stay as manageable
legacy; new ones go to the user home. Upgrading users must stop older nib
processes first, or an idle pre-T082 process can split the sessions
directory; the release note must say so.

## 2026-10-22 - FT-021: cost-controlled model escalation defaults

- Type: decision
- Source: FT-021 (Decisions 2026-10-22); the user delegated the choice to the agent
- Confidence: medium
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

Escalation is off unless the user configures an escalation model; nib picks
no model and adds no provider path. Defaults: at most 2 escalations per run
and at most 25% of a run's provider-reported model tokens on the escalation
model. Triggers are the worker's bounded advice request, 3 consecutive failed
tool calls or verifications, or `/escalate`. Each escalation is an advice
turn first; a takeover is limited to one turn. Savings and quality are not yet
measured live because paid calls were not authorized.

## 2026-10-22 - FT-022: provider prompt caching defaults

- Type: decision
- Source: FT-022 (Decisions 2026-10-22); the user delegated the choice to the agent
- Confidence: medium
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

Anthropic (explicit `cache_control` breakpoints on the stable system, tool and
instruction prefix) and OpenAI-compatible providers (stable prefix ordering
and reported cached tokens) are covered first; other providers get stable
prefix ordering only. `prompt_cache = "auto"` (default, the provider's short
retention), `"extended"` (opt-in longer retention) or `"off"`. Model usage
carries cache-read and cache-write token counts, which FT-021's budget uses.
Live savings measurement stays open because paid calls were not authorized.

## 2026-10-25 - T090 status workflow recovery specification

- Type: decision
- Source: user-requested specification and source/session-audit investigation
- Confidence: high
- Review: independent contract review required before handoff
- Supersedes: none

Content:

T090 in backlog scopes cumulative provider tool history, bounded detection of
successful repetition, repair of missing terminal scope before approval, and
task-appropriate verification. Preserve private provider state, fail-closed
permissions and implementation quality gates. The empty-queue initiating input
remains unverified, and active-run model switching is outside this fix. Runtime
implementation and a fresh release reservation remain pending; published 0.7.0
membership cannot authorize this follow-up.

## 2026-10-26 - T090 implementation and T023 qualification boundary

- Type: decision
- Source: user-authorized T090 implementation and T023 read-only readiness audit
- Confidence: high
- Review: independent implementation review and native gates required for delivery
- Supersedes: T090 specification-only backlog status on 2026-10-25

Content:

T090 is active development under fresh patch 0.7.1 (nib-status-recovery).
Provider-native history stays private and cumulative; scope repairs precede
approval, and successful repetition has its own bounded correction. Reporting
scope cannot be claimed by a model to waive implementation gates.
T023 remains a separate live qualification task. Its historical Anthropic failure
used only one tool batch, so T090's third-request history loss does not explain it.
Secret-name presence and configured budgets do not establish spend authority;
paid qualification requires the protected approvals and retained exact-revision
reports. No paid provider requests were made by this work.


## 2026-10-26 - T023 diagnostic preparation boundary

- Type: decision
- Source: user-authorized T023 fix preparation
- Confidence: high
- Review: independent exact-candidate review and offline verification required
- Supersedes: none

Content:

Live qualification reports distinguish initial tool request/validation, tool-result
construction, and continuation request/validation through a bounded enum, without
recording provider content. Hosted retention remains seven days; preserve a sanitized
source-bound evidence summary before expiry. The first proposed paid diagnostic uses
selected claude-opus-5; a later canary uses the independently configured default.
The proposed USD 2 combined ceiling is not spending approval. Protected configuration,
account hard caps and explicit user spending authority remain prerequisites. This
qualification-only slice changes no shipped adapter and establishes no live pass.

## 2026-12-27 - T094: startup permission flags and session sandbox

- Type: decision
- Source: T094
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: only the `nib run`-only scope of `--permission-mode` and `--sandbox` in 2026-10-15 - T080 phase 6

Content:

`nib`, `nib chat`, `nib tui` and `nib run` share `--permission-mode`, `--sandbox`
and `--dangerously-skip-permissions` (which means `auto` and conflicts with
`--permission-mode`). Defaults stay `ask` and `workspace-write`. Interactive
flags are saved on the session; `nib run` flags apply to that run only.
Sandbox precedence is flag, then `Session.sandbox`, then configuration.
Interactive and saved `full-access` require project trust; `nib run --sandbox
full-access` is an explicit per-run choice and does not. Project pins refuse
every `--sandbox full-access` and `/sandbox full-access` request, and hold a
saved or configured `full-access` at `workspace-write`. Deny rules win over
`auto`. Forks drop `auto` and `full-access`.
`/permissions <mode>` saves the project's default mode; `/mode` and `/sandbox`
change the session. `/permissions smart` means `accept-edits`, but an existing
`approvals.mode = "smart"` still behaves like `ask`.

## 2026-12-27 - T098: displayed posture follows the profile root

- Type: decision
- Source: T098
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: none; clarifies 2026-12-27 - T094

Content:

Displayed permission posture describes the folder the run works in, which is the
profile root. `/sandbox full-access` and the interactive startup flag need both the
launch folder and the profile root to be trusted and unpinned. A saved or configured
`full-access` is held by the pins of the profile root. Plain mode prints the posture
after every session change. `/new` and `/clear` start from configured defaults, and
subagents do not inherit the session's mode or sandbox.

## 2026-12-27 - T099: an interrupted state move finishes first

- Type: decision
- Source: T099
- Confidence: high
- Review: independent data-integrity review before delivery
- Supersedes: none; clarifies the T082 state migration

Content:

An unfinished state move finishes before anything else uses the state, and only
the roots with an unfinished move resume early. If it cannot finish, loading the
profiles fails with the reason; nib never runs on partly moved state. In a folder
nib no longer runs in, leases and process records count only while their process
lives. A destination gives way only when it holds nothing but folders, zero-length
files, nib's own maintenance schedule and audit, or an unchanged copy of the older
project memory; it is kept in `replaced-<time>`. Two copies with user content are
never merged; `nib doctor` names them and the steps. The "state moved" marker is
written first. On Windows a new move waits while its entries are open elsewhere,
and an unfinished one asks the user to close them. Project memory from before
profiles is copied only by the first profile migration of a folder, from `.nib` or
from its moved place in the state directory. It never replaces memory a profile has.

## 2026-12-27 - T100: one home folder lookup

- Type: decision
- Source: T100
- Confidence: high
- Review: independent exact-candidate review before delivery
- Supersedes: none

Content:

User-level lookups use `NibPaths::home_dir`: `HOME`, then `USERPROFILE`, ignoring
empty values.

## 2026-12-28 - T103: cleanup leases are removed under the store lock

- Type: decision
- Source: T103
- Confidence: high
- Review: independent review of locking and data integrity before delivery
- Supersedes: none

Content:

A managed process's cleanup lease is removed only while the store lock is held, because
readers of the scope folder open every lease they find. Code that already holds that lock
must not call the release functions. Once a scope is saved as complete, no cleanup error
may discard the finished output; a lease that is left is removed when the scope is retired,
only if nobody holds its file lock and it belongs to the same run.

## 2026-12-28 - T104: redacted output is for saving and showing only

- Type: decision
- Source: T104
- Confidence: high
- Review: independent review of the merge check before delivery
- Supersedes: none

Content:

The `cwd` in a tool result is redacted: it can name a folder that does not exist, and two
different folders can look the same. A check that needs the real folder takes it from
`ToolExecutor::last_terminal_cwd`, which belongs to the latest call only and is never saved
or shown. Without a real folder, the merge of a subagent's work is refused.

## 2026-12-28 - T105: a check saves the real folder unless it holds a configured secret

- Type: decision
- Source: T105
- Confidence: high
- Review: independent review of plan verification before delivery
- Supersedes: none

Content:

Plan checks take their folder from `ToolExecutor::last_worktree`, which must match the
redacted folder in the audited call. The check and the changed files record save the real
path, because both are compared with files later. A path that contains a configured secret
is not saved in the session: a passed check is refused and the changed files are unknown.
A path that only looks like a secret may be saved there and as the project root in
`run_started`; other events and displayed text show it redacted. Errors about project
instructions are saved and shown only as `InstructionContextError`, which redacts them when
it is created. Limits: nib's own state files contain the folder name, because nib finds the
project by it, and errors of timers are not redacted yet (T108).

## 2026-12-28 - T106: one subagent never fails the whole list

- Type: decision
- Source: T106
- Confidence: high
- Review: independent review of the lease check before delivery
- Supersedes: none

Content:

A running subagent whose owner lease nobody holds is a valid state: nib was killed, and
cleanup is still running or cannot be proved. Listing explains it in that subagent's entry
and never fails because of it. The explanation is shown and not saved in the subagent
record. When an MCP client cancels such a subagent, the session keeps it, redacted. The lease
check deletes a lease only while it holds that lease's lock and after it has read the records
again: a running record keeps its lease files, also one that an interrupted deletion has
renamed, and so does any record that cannot be read. The order matters, because the nib that
creates a lease holds its lock until the record is saved. A rare gap remains: a record that is
replaced while the folder is read can be missed, and its lease files can then be deleted
(T109).

The MCP server sends, saves and prints an error only as fixed text or after redaction with the
configured and profile secrets, except a configuration error at start (T111). If the profile
cannot be loaded, it uses fixed text.

## 2026-12-28 - T120: a check may stop a replacement only before the old file is moved

- Type: decision
- Source: T120
- Confidence: high
- Review: independent data-integrity review before delivery
- Supersedes: none

Content:

The caller's check (time limit, lock or folder) can stop the replacement of a state file only
while the old file is in place. After that the replacement finishes, or the old file is moved
back, and neither step asks the check. The last check still reports the failure, so an error can
mean "saved": the receipt says so, and callers read the file again instead of assuming that
nothing changed. New code that moves a state file and accepts such a check follows this rule.

A step that creates a file and fills it, or that starts a deletion nobody recovers, finishes
without asking the check. Recovery may remove a temporary file only if its content cannot have been
published. A test of an expired check must run a different operation afterwards, not only the same
one again.

Two deletions do not follow this yet. The shared deletion of state files can leave a renamed file,
which its callers finish later. The deletion of a worktree can leave a renamed folder, which every
later cleanup refuses (T123).

## 2026-12-28 - T124: a missing process scope does not prove that a subagent never ran

- Type: decision
- Source: T124
- Confidence: high
- Review: independent data-integrity review before delivery
- Supersedes: none

Content:

nib removes the process scope of a subagent also after a normal end. Code that may delete a record,
worktree or branch must not take its absence as "never ran". The ended record decides: only its
proof that the launch was stopped before it began allows the deletion. Without a proof, the work is
kept.

## 2026-12-28 - T112: a lock timeout names its phase, and long work has its own limit

- Type: decision
- Source: T112
- Confidence: high
- Review: independent review before delivery
- Supersedes: none

Content:

A timeout of a delegation lock says whether nib was preparing the lock, another process or
thread held it, or the work under the lock was too slow, and adds the error of the work.
"Held" is said only after an attempt to take the lock was refused. The start of the text
stays fixed. Only the offline migration of old subagent locks has a separate limit for its
work, 60 seconds after its lock is acquired; waiting for a lock stays at 5 seconds. When its
time runs out, its receipt stays pending and the next run continues.

## 2026-12-28 - T114: a user message after a tool result gets a boundary

- Type: decision
- Source: T114
- Confidence: high
- Review: independent review before delivery
- Supersedes: none

Content:

A stored session never has a `user` message directly after a `tool` message, and this rule
stays, because older versions check it when they load a session. nib code that adds a user
message uses `Session::push_user_message`. After a tool result it first saves the assistant
message `{"type":"turn_boundary"}`, in the same write; after any other message it adds
nothing. The history, the session preview and `/copy` skip this boundary; the model receives
it.

## 2026-12-28 - T115: a run saves its tool result also after another message

- Type: decision
- Source: T115
- Confidence: high
- Review: independent review before delivery
- Supersedes: none

Content:

Another process can save a background result or a message to a subagent between a run's tool
request and the run's own result. The run then saves the boundary of T114 before its result,
in the same write, with `Session::push_tool_message`. Only a run that saves its own tool
results may use this function; elsewhere it could hide a wrong order. Background results are
still saved at once, and no writer waits for the run. A result therefore does not always
follow its request directly; it names its call.
