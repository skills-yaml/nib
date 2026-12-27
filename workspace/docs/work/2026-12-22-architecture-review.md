# nib architecture review

22 December 2026, refreshed 27 December 2026 · nib 0.8.0 · revision `a7157c7`

**First priorities** are to correct the promise of worktree isolation and test
whether users can inspect a full command before approving it in a small terminal.
Both affect what users believe they are authorizing. The strongest cleanup
opportunities are narrower than removing entire features.

This snapshot covers static inspection of source, tests, specs and documentation.
It records recommendations for future work. No runtime changes or feature
retirements were approved by this review.

## Where the documentation and implementation disagree

### High priority — editing the current checkout

The [README](../../../README.md#L145) says mutations stay on a session branch
until merge. The [configuration default](../../../src/config/split_00.rs#L191)
is `in_place`. For a new ordinary session without a worktree requirement,
[workspace selection](../../../src/tools/workspace.rs#L33) chooses the current
checkout. Users following the quick start can therefore find edits alongside
their own uncommitted changes.

Update the quick start to show `nib run --worktree` for users who want isolation.
Explain that the worktree starts from the last commit. Point to the
[user guide](../user/guide.md#where-nib-works) for project requirements, existing sessions
and landing changes. Keep workspace selection distinct from operating-system
sandboxing. Check both the default and explicit worktree examples in a temporary
repository with an uncommitted edit.

### Medium priority — locating and backing up sessions

The [architecture overview](../architecture/architecture.md#L3) and its
[storage section](../architecture/architecture.md#L371) describe project-local
JSON and explicitly rule out SQLite. The [README](../../../README.md#L7)
also directs users to project-local history.

For projects using user-home state, the [session database](../../../src/session/database.rs#L1)
stores sessions, messages and events in `nib.db` under `NIB_HOME` or the default
`~/.nib`. Project and profile scopes distinguish records within that database.
Copying only the project's old sessions folder can miss current history.

Document the [state selection rules](../../../src/paths.rs#L258) alongside the
database. Managed worktrees, unmigrated legacy projects and environments without
a resolvable home or project can still use project-local state. Retain the
[JSON import path](../../../src/state_migration_sessions.rs) while supporting
those installations.

## Runtime risk to reproduce — terminal command approval

**High priority, static finding.** The [command card](../../../src/interaction_card.rs#L245)
places the command above the choices. The [renderer](../../../src/tui/overlay.rs#L657)
keeps the last rows when height runs out and renders lines without wrapping.
A summary above the card repeats the command, but
[limits it to 120 bytes](../../../src/tools/executor/split_02.rs#L66).
The [command key handler](../../../src/tui/input.rs#L668) handles selection
and confirmation separately from the generic approval details view. The
[initial command selection](../../../src/tui/state.rs#L895) is the first choice,
which grants approval.

A small terminal, or a command wider than the card, could leave confirmation
available while hiding part of the command. The review did not reproduce this
interactively. The existing
[details scrolling test](../../../src/tui/tests/session.rs#L612) uses
`apply_patch`, so it does not settle the command-specific case.

Test a long, harmless command with a distinct final argument at 40 × 12 and
80 × 24 cells. Resize while approval is pending. Verify that users can inspect
the entire display-safe command and working directory, that navigation never
grants approval, and that Escape still denies. If clipping is confirmed, add
wrapping and scrolling or require expansion before confirmation.

## Dead code and compatibility decisions

| Candidate | Evidence at the reviewed revision | Recommended disposition |
| --- | --- | --- |
| Protected owner generation checks | [Generation and stale-owner helpers](../../../src/sandbox/protected_owner.rs#L30) have only test callers. [Production selection](../../../src/sandbox/process/split_00.rs#L113) still refuses Windows and macOS delegation. | Move the helpers under test configuration if they remain prototypes. Require a production caller and native tests before relying on them. |
| TUI dead-code suppression | [render_choice_band](../../../src/tui/overlay.rs#L585) has a [live caller](../../../src/tui/overlay.rs#L693). | Remove the suppression and check compilation. Keep the renderer. |
| Policy hook | [with_policy_hook](../../../src/tools/executor/split_01.rs#L256) has no in-repository caller. [T087](../../specs/done/build-quality/T087_dead_code_and_test_cleanup.md#L126) deliberately retained the public extension point. | Check external consumers and compatibility commitments before deprecation. |
| Reconciliation setting | [Validation](../../../src/config/split_00.rs#L1133) rejects false. Users have only one valid value. | Explain reconciliation as mandatory. Consider omitting the key from examples while preserving validation of existing configuration. |
| Legacy plan approval | [Normal flow tests](../../../src/agent/loop/part_c.rs#L473) expect no plan approval prompt. [T047](../../specs/done/interactive/T047_user_interaction_harmonization.md#L306) preserves legacy prompts. | Inventory adapter callers and consolidate handling only if compatibility tests still pass. |

Two [production dependencies](../../../Cargo.toml#L25) also need checking.
No Rust import of `colored` was found. The `futures` crate appears in
[live test support](../../../tests/llm_live_support/scenario.rs#L10), while
[runtime code](../../../src/llm/mod.rs#L4) imports `futures_util`. Check removal
of `colored` and moving `futures` to development dependencies across all targets.

No repository-wide usage data was available for the MCP server, scheduled work,
native supervision or self-updates. Keep these capabilities pending evidence
about adoption, maintenance cost and support commitments.

## Module boundaries and cleanup sequence

The reviewed Rust source tree totals about 217,000 lines including embedded
tests. File size alone does not establish unnecessary complexity. The practical
problem is finding which code owns a decision. For example, the 2,386-line
[executor split](../../../src/tools/executor/split_01.rs) spans policy hooks,
workspace selection, approvals and execution. Numbered files in
[configuration](../../../src/config/mod.rs) and [session storage](../../../src/session/mod.rs)
also give readers little guidance about where to start.

1. Correct the workspace and persistence documentation. Reproduce the approval
   risk and add a command-specific regression test before refactoring the TUI.
2. Remove redundant lint exceptions independently of changes to public APIs.
   Verify each candidate against platform-specific builds and existing tests.
3. Start with one executor responsibility, such as approval display formatting.
   Move it behind a descriptive module name while preserving the public facade.
   Check equivalent decisions, audit records and session outcomes.
4. Evaluate further separation of policy, workspace resolution and reconciliation
   after that first extraction. Keep a single Rust crate unless dependency
   boundaries justify a split.
5. Review feature retirement separately using consumer evidence and migration
   costs. Preserve the authoritative workload record and audit trail throughout.

The source review used Git inventory, symbol searches and manual call tracing.
It cannot establish downstream API usage or native platform behavior. The
[spec catalog](../../specs/README.md) tracks implementation work separately.
