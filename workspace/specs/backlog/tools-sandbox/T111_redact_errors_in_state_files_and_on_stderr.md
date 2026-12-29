# T111: Redact Errors in State Files and on Standard Error

State: backlog
Primary Feature: tools-sandbox

## Problem and Outcome

nib redacts tool results, the errors that a run saves in its session, and the errors of its
MCP server. Some other errors are saved or printed as they are. Such an error can contain a
path, and with it a configured secret that is part of the project folder's name.

**From reading at `c1b18de`, not observed:**

- **State files:** the error in a subagent record and in a task record, and errors in the
  cron and daemon logs. A subagent record can also hold the error output of a worker that
  returned an invalid response, and the result of a merge check that ended before its command
  ran. nib redacts a subagent record when a tool shows it.
- **Standard error:** errors printed by the command-line commands and by the workers,
  including a configuration error when the MCP server starts. At that point nib does not know
  the configured secrets.
- **Profile secrets:** advice notes (`src/agent/loop/escalation.rs`) and the validation errors
  of the MCP server are redacted with the secrets of the configuration, but not with those of
  the profile environment. No way was found in which nib itself puts such a secret there.

**Cost of redaction:** `ToolExecutor` redacts the result of a normal tool call three times. In
the review at `cfcb80f`, one pass took 86 ms for 5,000 strings and 8 ms for 60 KB of text in
an optimized build.

The errors of timers are covered by [T108](T108_redact_timer_errors_in_sessions.md).

**Target outcome:** these errors contain no configured secret that nib knows at that point,
and still say what failed.

## Scope

- Redact the listed errors before they are saved or printed.
- Redact advice notes and MCP validation errors with the profile secrets too.
- Assess whether one of the inner passes in `ToolExecutor` can be removed.
- Assess one check for configured secrets where `SessionStore` writes a session. A store of a
  project already holds the secrets of the configuration, but not those of the profile
  environment. A store opened with `SessionStore::at_dir` holds none.

### Non-Goals

- Changing the secret pattern.
- Cleaning files that were saved before.
- The name of the project folder in nib's own state files, which nib needs to find the
  project.

## Acceptance Criteria

| ID | Observable criterion | Planned evidence |
| --- | --- | --- |
| AC-1 | The listed state files contain no configured secret from an error. | One test for each kind of file; it fails before the change. |
| AC-2 | Errors on standard error contain no configured secret that nib knows at that point. | Tests of a command and of a worker. |
| AC-3 | The errors still name the failed step and the reason. | The same tests. |
| AC-4 | Advice notes and MCP validation errors contain no secret of the profile environment. | Tests with such a secret; they fail before the change. |
| AC-5 | If a redaction pass is removed, saved and returned results stay redacted. | The existing redaction tests, with every assertion kept. |
| AC-6 | The decision about a check in `SessionStore` is recorded with its reasons. | Review of the record. |

## Affected Areas

`src/tools/delegation/`, `src/daemons/`, `src/session/`, `src/main.rs`,
`src/tools/executor/split_01.rs` (merge check, redaction passes),
`src/agent/loop/escalation.rs`, `src/integrations/mcp_server/`, and their tests.

## Implementation Plan

1. List every writer of these errors, and confirm which of them can contain a path.
2. Decide between redaction at each writer and one check where the session is written.
3. Reserve and apply a patch version, then implement the change with its tests.
4. Obtain independent security review and run the final gates.

## Validation Gates

- Backlog record: `task docs:check`.
- During development: the delegation, daemon, session and executor tests, and `task check`.
- Frozen candidate: `task verify`.
- Independent review, because this changes what is redacted before it is saved.

## Risks

- **Lost detail:** a redacted path cannot be copied from the message.
- **Values that nib reads again:** a path that nib needs later must not be redacted in its
  state files; only error texts are in scope.
- **Rollback:** revert the change; no saved format changes.

## Version Impact

| Component | Impact | Release | Rationale |
| --- | --- | --- | --- |
| nib | none | none | Backlog proposal; no code change. A compatible patch is expected and must be reserved before implementation. |

## Memory Impact

Status: none
Rationale: This proposal records no durable decision. Reset to pending when development starts and resolve before done.

## Evidence and Lifecycle Events

- **2026-12-28:** Created in backlog from the combined review of T105 and T106. No code
  change or version reservation.
- **2026-12-28:** Extended after the security review of `cfcb80f` with the profile secrets and
  the cost of redaction.
