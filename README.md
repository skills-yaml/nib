# nib

nib is a command-line AI agent that plans, executes, and reconciles work in local Git worktrees with explicit approval and audit records.

## Features

- **Local Sessions:** Stores profile-scoped history under `./.nib/profiles/<id>/sessions/`.
- **Pluggable LLMs:** Includes OpenAI Responses and Chat Completions transports plus configured adapters for Anthropic, Gemini, Grok, OpenRouter, Meta, and Mock.
- **Layered Execution:** Isolates mutations in Git worktrees; the default hybrid provider uses Linux `bwrap` when usable and otherwise runs directly in the worktree.
- **Human-in-the-Loop:** The default `ask` mode prompts for clarification and approval when needed. Plans print and continue. Explicit deny policies remain authoritative.
- **MCP Integration:** Can act as an MCP (Model Context Protocol) server for external IDEs or clients.
- **Durable Work:** Background commands and scheduled wakes have inspectable, cancellable, lease-fenced records.
- **Supervised Delegation:** Foreground subagents use an independent cleanup supervisor;
  production delegation requires a usable Linux bwrap PID namespace. Windows Job
  Object and macOS process-group backends remain non-production native test mechanisms
  until their cleanup authority is isolated from managed workers.
- **Persistent Memory:** Approval-gated environment and user facts carry across sessions without replacing the raw audit trail.
- **Verified Self-Updates:** Official release builds can run `nib update`; ordinary
  user-facing launches notify when their rolling channel has a different build.

## Installation

### Pre-built Binaries

**Linux / macOS**

```bash
# Install latest stable release
curl -fsSL https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.sh | \
  NIB_REPO=skills-yaml/nib sh

# Install development release
curl -fsSL https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.sh | \
  NIB_REPO=skills-yaml/nib NIB_CHANNEL=development sh
```

The script downloads the binary and installs it to `~/.local/bin`. Ensure this directory is in your `PATH`.

After the first updater-capable release is installed, update within its existing
production or development channel with:

```bash
nib update
```

An official managed installation can explicitly switch rolling channels. The verified
replacement binary remembers the new channel for later option-free updates:

```bash
nib update --channel development
nib update --channel prod
```

`production` and `dev` are accepted aliases. Local/source builds and unmanaged
installations must still use the installer for the intended channel.

**Windows (PowerShell)**

```powershell
& ([scriptblock]::Create((irm "https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.ps1"))) -Channel prod -Repo skills-yaml/nib -AddToPath
```

### Build from Source

Requirements:
- Rust toolchain (stable)
- Task (https://taskfile.dev)

```bash
git clone https://github.com/skills-yaml/nib.git
cd nib
task build
./target/release/nib --help
```

## Quick Start

1. **Authenticate:** Configure your API keys.
   ```bash
   cd /path/to/project
   nib auth
   ```

2. **Run a single task:**
   ```bash
   nib run "Refactor the authentication logic in src/auth.rs"
   ```

3. **Start an interactive session:**
   ```bash
   nib

   # Explicit presentation modes
   nib --plain
   nib --tui
   ```

   nib automatically uses the full-screen interface on a capable terminal and falls
   back to line-oriented plain mode elsewhere. Both presentation modes use the same
   slash commands:
   - `/help` - Show available commands
   - `/keymap` - Inspect shortcuts; `/keymap preset legacy` restores previous TUI bindings
   - `/model` - Switch the active LLM model
   - `/permissions [ask|accept-edits|auto|plan|policy|trust|untrust|allow <rule>|ask <rule>|deny <rule>|remove <rule>]` - Manage the configured permission mode,
     project trust, and rules
   - `/mode [ask|accept-edits|plan|auto|policy|default]` - Show or set the session permission mode
   - `/sandbox [read-only|workspace-write|full-access|default]` - Show or set the session sandbox level
   - `/session` - Preview and resume a persisted session
   - `/continue <plan-id>` - Explicitly continue that exact recovered plan
   - `/clear` - Start a fresh session
   - `/skills` - Discover, select, enable, disable, install, or remove skills
   - `/mcp` - Manage MCP servers
   - `/quit` - Exit the session

   `/permissions` accepts `manual` for `ask`, `smart` for `accept-edits`, and
   `off` for `auto`.

   To recover an interrupted question, say `resume the question`. nib reopens the
   saved question or asks which pending operation to resume. Complete its answers
   before dependent work or plan completion; question sets require a final Submit.

   `nib --session <id>` resumes a profile-scoped session, and `--auth` runs
   authentication first. `nib chat` remains an explicit spelling of the same launcher;
   `nib tui` remains a compatibility alias for `nib --tui`.

   `nib`, `nib chat`, `nib tui`, and `nib run` all accept these startup flags:

   - `--permission-mode <plan|ask|accept-edits|auto|policy>` (default `ask`)
   - `--sandbox <read-only|workspace-write|full-access>` (default `workspace-write`)
   - `--dangerously-skip-permissions`

   Plain-language `help` and `what can you do?` are normal messages. nib can answer
   with a short overview grounded in the current repository, available validation
   tasks, and supported interactive commands. `/help` prints the complete command
   reference immediately, even without a model connection. Other clear information
   requests can receive a tool-free answer without a plan; nib then waits for the
   next message. Requests needing inspection or action enter the normal planning
   path.

   The TUI centers the active session's bounded persisted timeline and offers keyboard
   completion. Plain mode provides the same command and session capabilities through
   numbered prompts. `/session` previews history and requires confirmation before
   changing the active session in either mode.

Mutating work remains on a `nib/session/*` worktree branch until you review and merge
it. Plans are informational and continue without a separate approval prompt.

`--dangerously-skip-permissions` conflicts with `--permission-mode`. It skips
eligible tool approval prompts and displays a visible warning in plain mode, the
TUI, and one-shot startup output. Explicit `deny` rules still block matching
actions, and project-pinned `nib-sandbox:` and `nib-boundary:` directives still
refuse incompatible requests.

`nib run --yes` remains available to skip eligible tool approval prompts.
`nib run --mode <execute|plan>` selects the agent execution mode.

### Skills

Nib discovers repository `.agents/skills` folders (including SKM symlinks), user
`~/.agents/skills`, configured/profile roots and existing nib skill locations.
The model sees a bounded catalog of names, descriptions and paths, then loads
relevant instructions with `load_skill` and supporting files with
`read_skill_resource`. Explicitly invoke a workflow with `$skill-name` in your
request, or select one for subsequent turns with `/skills use skill-name`.

Use `/skills list`, `/skills enable skill-name`, `/skills disable skill-name`,
and `/skills clear` in plain or TUI mode. The shell equivalents are
`nib skill list|use|enable|disable|clear`. Existing install/remove commands remain.
Duplicate names require the exact manifest path shown in the listing. Changes
apply on the next user turn. Skill restrictions, hooks and usage remain audited.


### Upgrading legacy delegation state

Repositories previously used by a nib build with per-subagent record locks require a
one-time offline migration. Stop and disable every prior nib binary that can access the
repository, then explicitly attest that condition:

```bash
nib doctor --fix --confirm-no-legacy-processes
```

The command performs bounded, retry-safe cleanup and records the exact migration epoch.
Without that confirmation, an existing unmarked records directory or any legacy lock
state fails closed and remains untouched. If a prior binary can run again or introduces
legacy state after migration, stop it and repeat the explicit doctor command.
An interrupted native staging directory is resumed only when its exact identity-bound
receipt is its sole content. Unmarked, mismatched, or extra-content staging is preserved
for inspection; verify it and remove only that exact staging directory before retrying.

## Documentation

- **[End-User Guide](workspace/docs/user/guide.md)** — Detailed instructions on configuration and features.
- **[Technical Docs](workspace/instructions/tech/)** — Architecture, CI, and project structure references.
- **[Specs](workspace/specs/)** — Feature and product specifications.
