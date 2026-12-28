# nib End-User Guide

This guide covers installing, configuring, operating, updating, and removing `nib`.

## Install

The release pipeline publishes pre-built archives for Linux x86_64, macOS x86_64 and
Apple Silicon, and Windows x86_64. Runtime platform gates outside Linux were not
executed in this reconciliation. Git is required for worktrees and delegation.
On Linux, the default
`hybrid` execution provider uses `bwrap` when the host permits it and otherwise runs
in the session's workspace without OS-level isolation. Set `execution.provider = "bwrap"`
to fail closed when `bwrap` is unavailable.

### Linux and macOS

```bash
# Stable channel
curl -fsSL https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.sh | \
  NIB_REPO=skills-yaml/nib sh

# Development channel
curl -fsSL https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.sh | \
  NIB_REPO=skills-yaml/nib NIB_CHANNEL=development sh
```

The default destination is `~/.local/bin/nib`. Set `NIB_INSTALL_DIR` to choose a
different destination. The installer downloads the matching `.sha256` asset and
verifies it before extraction.

### Windows

```powershell
& ([scriptblock]::Create((irm "https://raw.githubusercontent.com/skills-yaml/nib/main/scripts/install.ps1"))) -Channel prod -Repo skills-yaml/nib -AddToPath
```

Use `-Channel development` for development builds. The default destination is
`%USERPROFILE%\.local\bin\nib.exe`.

Terminal tools and skill hooks use POSIX shell syntax on every platform. On Windows,
install Git for Windows; `nib` finds `sh.exe` on `PATH` or inside the Git installation.
Set `NIB_POSIX_SHELL` to an alternate POSIX shell executable when Git is installed in a
nonstandard layout. `nib doctor` verifies the resolved shell before reporting success.

The `prod-latest` and `development-latest` tags are mutable rolling channels, not
version pins. The repository release workflow is their exclusive writer: no PAT,
GitHub App, reusable workflow, or manual operator may retag, edit, or delete a rolling,
staging, or backup Release while that writer is enabled. A channel moves only after the
expected archives and checksum assets have been staged and verified; interrupted
publication is reconciled by the next channel run. Emergency manual intervention must
first disable the channel workflow and reconcile its retained transaction state.

### Build From Source

Install stable Rust and [Task](https://taskfile.dev), then run:

```bash
task check
task build
./target/release/nib --help
```

Release maintainers can exercise the optimized binary's complete credential-free LLM
smoke with `task qualify:llm-release`. It binds only a localhost fixture, verifies the
binary's embedded commit against the checkout HEAD, and records the executable SHA-256
under `target/release-qualification/`. A dirty-worktree run is useful harness evidence
but is explicitly ineligible as proof of a published exact-revision artifact.

### Upgrading from 0.3.x

Versions from 0.6.0 on move a project's configuration and state when they first open it. A
test on Linux with the published 0.3.1 and 0.8.3 found no lost data, but a few things
stop working or change. macOS and Windows were not tested.

Do these steps in every project, and in every worktree that you created yourself with
`git worktree add`: each has its own `.nib` folder. Use the old version until step 4.

1. **Close every nib session of the project.** An old session that stays open fails at its
   next message.
2. **Save the text of your timers, then let all jobs end.** Jobs do not survive the upgrade:
   any command of the new version that opens the project, even `nib doctor`, ends them
   without a message. Cancelling a timer removes its text from the job, and `nib task list`
   does not show the text, so save it first:

   ```bash
   mkdir -m 700 ~/nib-backup-myproject
   grep -HE '"(prompt|interval_secs|repeat_count)"' \
     .nib/profiles/*/daemons/tasks/timer-*.json > ~/nib-backup-myproject/timers.txt
   nib task list
   ```

   Use another folder name for each project. "No such file" (or "no matches found") means
   that there are no timers in the usual place. If a profile has its own `state_dir`, look in
   `<state_dir>/daemons/tasks/` too. Let background commands finish. Let timers that are due
   soon finish as well, and stop the others with `nib task cancel <id>`. After the upgrade,
   ask nib to create them again.

   The session that created a timer in 0.3.x keeps the text too. If you cancelled a timer too
   early, this prints the text of every timer, also after the upgrade:

   ```bash
   grep -rhA 8 --include='*.json' '"timer_scheduled"' .nib
   ```
3. **Copy the project's `.nib` folder** when `nib task list` shows no waiting or running job:

   ```bash
   cp -a .nib ~/nib-backup-myproject/
   ```

   The copy can contain API keys and your conversations: keep it private, and delete it when
   you no longer need it. Use it only to look up or restore single files. Do not run nib or
   Git inside it, and do not put it back as a whole after the upgrade.
4. **Check whether Git tracks the configuration:** run `git ls-files .nib/config.toml`. If it
   prints nothing, install the new version, run `nib doctor` and let it finish. If it prints
   the file, follow the next section instead.

#### If `.nib/config.toml` is in Git

The new version refuses a tracked file that holds an API key, an endpoint (`base_url`), an
API mode (`api`), approvals, or the permission to work in the folder (`[workspace]`).
Version 0.3.x saved that permission in this file. Let nib move these values to your user
home, then put the cleaned file back into Git:

1. Tell your teammates first. The cleaned file no longer gives them a shared key, endpoint,
   API mode or approval mode. Before pulling, each of them does steps 1 to 3 above, so that
   they have a copy of their old file. If Git refuses the pull because that file was changed,
   they run `git restore .nib/config.toml` and pull again. Then they install the new version
   and enter the key with `nib auth`. For a shared endpoint they also set `base_url` for that
   provider in `~/.nib/config.toml`, with the value from their copy, before they use nib. For
   OpenAI, Grok, OpenRouter and Meta they set `api` there too: if the copy has no `api`, the
   value was `chat_completions`, but `nib auth` sets `responses` for a new OpenAI entry. Other
   providers do not accept `api`. These settings apply to all their projects.
2. Run `git rm --cached .nib/config.toml`. The file stays on your disk. **Do not commit yet:**
   that commit would delete the file for everyone who pulls it. Do not switch branches or
   pull before step 4 either.
3. Install the new version, run `nib doctor` and let it finish. If it reports a problem with
   the configuration, solve that before step 4.
4. Run `git add -f .nib/config.toml`, then `git show :.nib/config.toml`. Check that it
   has no `api_key`, `api_keys`, `base_url`, `api`, `[approvals]` or `[workspace]`, and no
   other secret, for example under `[mcp.servers.<name>.env]`. Then commit.
5. Never commit the `.nib/legacy-<time>/` folders: they hold the old file with its keys. Add
   `.nib/legacy-*/` to `.gitignore` if Git does not ignore them yet.

A key that was committed is still in the Git history, so replace it. On a branch or in a
worktree that still has the old file, nib stops and names the settings; merge the commit
there.

What changes:

- **Edits happen in your project folder.** 0.3.x worked in a separate Git worktree. To keep
  that, set `execution.workspace = "worktree"` or start nib with `--worktree`; see
  [Where nib works](#where-nib-works). Old worktrees stay where they are.
- **Permission modes have new names.** `manual` and `smart` now mean `ask`, and `off` means
  `auto`. `manual` was the default, so the migration leaves it out of the project's settings:
  if you set `mode = "auto"` in `~/.nib/config.toml`, it applies to that project too.
  `nib doctor` shows the mode in effect.
- **Remembered commands ask again** until you run `/permissions trust` in the project. This
  also accepts the allow lines in its `AGENTS.md` and `CLAUDE.md`.
- **Jobs that were still running** stay listed as `running`, and `nib doctor` does not report
  them. nib does not run them again. `nib task reconcile` marks them as `failed` once their
  worker has been gone for about half a minute, and removes the text of a timer from the
  job. Copy the text first, from the timer's file in
  `~/.nib/projects/<project-key>/profiles/<id>/daemons/tasks/`, or use the last command of
  step 2 above.

#### If nib stops with "atomic state target"

If nib is killed while it replaces `.nib/config.toml`, neither version starts, and the
message names that file. Nothing is lost: the old file is still there under a longer name.
Close nib in the project, then look for it:

```bash
ls -A .nib | grep 'previous-config.toml'
```

It is called `.config.toml.tmp-<characters>.previous-config.toml`.

- **"target is missing while an unproven prior artifact exists":** rename that file to
  `.nib/config.toml`. nib migrates it at the next start.
- **"target and an ambiguous prior artifact both exist":** `.nib/config.toml` is already the
  new file. Move the old one out of `.nib`.

Run `nib doctor` to check. The old file can contain API keys: keep it private, and delete it
when you no longer need it.

To return to 0.3.x, follow the steps for going back under
[Runtime state from older versions](#runtime-state-from-older-versions).

#### If subagents fail with "requiring exact physical recovery"

This can also happen without an upgrade. When the start of a subagent fails or nib is killed
during it, mostly in a large repository, nib may not finish deleting the worktree it had
created. nib has then already renamed the folder and no longer accepts it, so listing and
starting subagents fails in this project. These messages belong to it:

- "partial worktree cleanup deadline exceeded" or "failed to validate managed worktree path:
  No such file or directory". They name no path and appear while the same nib is still open.
- "persisted cleanup quarantine requiring exact physical recovery" with a path, after nib was
  started again. The path no longer exists, because nib renamed that folder.

These steps were tried on Linux with 0.8.3, not on macOS or Windows.

1. Close every nib that runs in this project, start nib again and list the subagents. If the
   list works, nothing more is needed. Otherwise note the path in the error. If the error
   still names no path, do this step once more.
2. Close every nib in this project again.
3. Open the folder that contains the path from the error. It is either a
   `worktrees/subagents` folder in nib's state folder or `.git/worktrees` in your project.
   Look for a folder whose name is `.nib-cleanup-` followed by 64 characters. It is hidden;
   `ls -A` shows it. If the error says "requiring exact physical recovery" but names no path,
   look in both places.
4. Move the folder to a new, empty folder outside your project, outside nib's state folder and
   outside `.git`. Do not delete it yet, and do not rename it back.
5. Start nib and list the subagents. If this fails with "no longer has its exact durable
   ownership receipt", list them once more: nib has then finished its cleanup. If the list
   fails with one of the messages above again, repeat from step 1. In a large repository this
   can happen once more. Use a different place for each folder you move, because two of them
   can have the same name.
6. When the list works, check that the moved folders hold nothing you need. Parts of them may
   already be missing. Then delete them.

If there are several such folders in one place, this command prints the 64 characters of the
right one on Linux. Replace `NAME` with the last part of the path in the error:

```bash
printf 'nib-cleanup-quarantine-v1\0%s' 'NAME' | sha256sum
```

If the error is a different one, or you cannot tell which folder is the right one, move
nothing. Do not delete nib's own files to repair this.

#### If subagents fail after an interrupted start

This can also happen without an upgrade. When nib is killed at the end of a subagent's start,
or stands still there for more than 5 seconds, for example because the disk is very slow, the
computer is overloaded or the nib process was stopped for a while, listing and starting
subagents can fail in this project from then on. These messages belong to it:

- "subagent record does not exactly match preparation intent", followed by the subagent's id
- "terminal subagent handoff has no exact persisted process authority"

These steps were tried on Linux with 0.8.3, not on macOS or Windows.

1. Close every nib that runs in this project, start nib again and list the subagents. Go on
   only if one of these two messages appears again.
2. Close every nib in this project again.
3. Open `~/.nib/projects/<project-key>/subagents/.preparations/`. It is hidden; `ls -A` shows
   it. It usually holds one file, `<id>.json`. If the message names an id, take the file with
   that id. If it names none and there are several files, move nothing. There is no tried
   repair for this case yet, so do not delete any of the files either. Subagents stay blocked
   in this project for now.
4. Move this file to a place outside nib's state folder. Do not change it, and do not move it
   back.
5. Start nib and list the subagents.

The interrupted subagent stays in the list, usually as `failed`. nib keeps its record, its
worktree and its branch, so check them for work you need. When the list works, you can delete
the moved file.

## Project Setup

Run `nib` from the configured profile root, normally the Git top-level directory.
Running from a nested directory can select a different config root. nib keeps
configuration only you may set, a project's runtime state and its sessions in its
user home; the project's own `.nib` holds only its preferences:

- `~/.nib/config.toml`: your user configuration for every project: provider
  credentials, endpoints and transports, default provider and model, and your
  permission rules. `nib auth` writes it. Set `NIB_HOME` to use a folder other than
  `~/.nib`; nib passes it on to the commands and MCP servers it starts, so a nib
  they run uses the same folder.
- `~/.nib/projects/<project-key>/config.toml`: your settings for one project:
  approvals preset, sandbox level, the startup directory grant, and any
  credentials or endpoints moved there from the project's old configuration. The
  key is the project folder's name plus a hash of its full path; session and
  subagent worktrees use their project's key.
- `~/.nib/nib.db`: the sessions of every project (messages, plans, approvals, tool
  calls and audit records) in one SQLite database, owner-only. nib bundles SQLite;
  nothing needs to be installed. Each session is one row, with its messages and
  events as rows of their own; a write that would overwrite a newer version of a
  session is rejected.
- `~/.nib/projects/<project-key>/`: the project's runtime state:
  - `profiles/default/sessions/`: the locks and run leases of the project's sessions,
    and beside it `checkpoints/`, `file_reads/` and `presence/`, each session's
    checkpoints, read records and running-session heartbeats;
  - `profiles/default/memory.json`: durable environment and user memory;
  - `profiles/default/daemons/`: cron state, pins, and maintenance audit;
  - `profiles/default/managed-skills/` and `context.json`: curated skills and
    context;
  - `subagents/`, `subagent-owner-leases/` and `process-scopes/`: delegation
    records and the processes nib supervises;
  - `worktree-ownership/`: receipts of the worktrees nib manages;
  - `plans/` and `command-prefixes.json`: written plans and remembered command
    prefixes;
  - `worktrees/sessions/` and `worktrees/subagents/`: Git worktrees for sessions that
    use one, and for subagents. A worktree keeps its own state inside itself.

  A Git worktree you create yourself (`git worktree add`) is its own working folder
  and gets its own state directory; its settings are its main project's.
- `.nib/config.toml`: the project's preferences: provider and model selection,
  skills, and agent and runtime behavior. It cannot hold secrets or safety settings.
- `.nib/skills/`: project-local skills.

Configured profiles replace `default` with their profile ID. A profile with a custom
`state_dir` keeps all its state in that folder, its sessions as JSON files in its
`sessions/` (as do the worktrees nib manages, which keep their state inside
themselves).

`nib doctor` prints these locations under "Checking nib layout".

#### Runtime state from older versions

Older versions kept the runtime state and the sessions in the project's `.nib`.
When this version loads a project that still has them, nib moves the state to
`~/.nib/projects/<project-key>/` and the sessions into `~/.nib/nib.db`:

- each file and folder is renamed, never copied, so nothing is rewritten and
  nothing is lost; where both places already hold the same file, the project's
  copy is kept in `<project>/.nib/legacy-<time>/state/`;
- if your user home already holds a different version of an entry, nothing is
  moved and nib stops with a message naming both paths;
- while the old state is in use (a running nib session, running subagents or
  supervised processes, or, on Windows, any program that has one of its files or
  folders open), it stays in the project and nib keeps using it there; a later
  start moves it;
- if your user home is on another file system than the project, the state stays in
  the project and nib says so;
- the move is recorded in `~/.nib/projects/<project-key>/state.toml` before each
  step, and an interrupted move finishes on the next start. While another nib still
  uses the old folder, or a new folder that nib has to replace, nib does not start in
  that project and says what to close; a session that crashed counts as running for two
  minutes. `nib doctor` keeps working. On Windows, also close any program that still has
  the old files open;
- before you upgrade from an older version, let its background tasks and timers end, and save
  the text of timers that you cancel. nib cannot detect a background worker or waiting timer
  that keeps running after its session has ended, and the move ends it without a message;
  see [Upgrading from 0.3.x](#upgrading-from-03x);
- do not run nib in the same project from several containers, or from a container and
  the host, during the upgrade: they may not see each other's processes;
- project memory from before profiles is copied into the default profile the first time
  you open the project itself. nib never combines it with memory the profile already
  has. If no profile took it, `nib doctor` names the file and the steps to use it,
  unless the folder was another project's default profile root and that project's own
  older memory was copied into the profile;
- versions 0.6.0 to 0.8.1 could leave background tasks, timers, managed skills or
  profile memory in `.nib/profiles/<id>/` after an interrupted move. nib moves them
  now if the new copy holds nothing of yours, and keeps that copy in
  `replaced-<time>/` beside `state.toml`. A recovered timer that is overdue may run
  once. If you have used the new copy since, nib changes neither; `nib doctor` shows a
  warning and the exact steps to use the old one;
- each session file (`.nib/profiles/<id>/sessions/<session-id>.json`) is imported
  with its full content; nib checks every file before it changes anything, and a
  session the database already holds differently stops the migration with a message
  naming the file. Once every session of a profile is in the database, the whole
  original `sessions/` folder (session files, locks, and any file nib could not read
  as a session, which it names in a warning) is kept byte for byte in
  `<project>/.nib/legacy-<time>/sessions/`. The import is recorded per session, so
  an interrupted import resumes without duplicates, and running it again changes
  nothing. A session that is running (its run lease is held) postpones the move.
  If a nib that was already running saves a session after its import, nib keeps
  that save in the legacy copy and reports the file. A session folder with more
  than 100,000 entries is not imported; nib stops with a message instead;
- sessions from before profiles (`.nib/sessions/`) are imported into the default
  profile the same way, and the folder is then kept in
  `<project>/.nib/legacy-<time>/sessions/sessions/`;
- worktrees older versions created under `.nib/worktrees/` stay where they are and
  remain manageable (`/land`, subagent cleanup, `nib doctor`); new ones go to the
  user home;
- nib leaves a marker in `.nib/profiles/<id>/` that older versions refuse to start
  with, so they cannot begin a second copy of the state in the project. State an
  older version writes there anyway is left in place and reported, never merged
  over the moved state.

nib shows no notice when it moves state; `nib doctor` reports the result and what is
left. It lists what is left of older versions in `.nib`: runtime state that could not move
yet, the `legacy-<time>` folders with the originals, the older worktrees, and each
session file that is in a legacy copy but not in `~/.nib/nib.db` ("Not
imported": a file nib could not read, or one saved after its import). Remove a
`legacy-<time>` folder once you no longer need it.

To go back to an older nib, stop every nib process of the project, then:

1. Delete the "state moved" markers `.nib/profiles/<id>/.legacy-state-migration-v1.json`
   (they hold `"version": 2`); older versions refuse to load a profile while
   they are there.
2. Move new copies out of the way. Every start of the older nib since the upgrade, even one
   that it refused, created folders such as `daemons`, `managed-skills` and `sessions` in
   `.nib/profiles/<id>/`. If `.nib` already has an entry that you move back in step 3 or 4,
   move that entry out of `.nib` first, and with `sessions` also the `.nib-lock-*.anchor`
   files beside it. Otherwise the saved folders end up inside the new ones, and the older nib
   stops with "session directory identity marker is missing". Keep what you moved: it can
   hold work that you did in between. Do not start the older nib again before the last step.
3. Move each entry listed under `moved` in
   `~/.nib/projects/<project-key>/state.toml` from that folder back to the same
   path below `<project>/.nib/`. The state was moved, not copied, so the legacy
   copies do not hold it.
4. Move `<project>/.nib/legacy-<time>/sessions/profiles/<id>/sessions/` back to
   `.nib/profiles/<id>/sessions/`, the `.nib-lock-*.anchor` files next to it back to
   `.nib/profiles/<id>/`, and `legacy-<time>/sessions/sessions/` (if present) back
   to `.nib/sessions/`.
5. Copy the original configuration, `<project>/.nib/legacy-<time>/config.toml`, back to
   `<project>/.nib/config.toml`. There can be several `legacy-<time>` folders; use the one
   that holds this file, or the newest if several do. Without it, the older nib finds no
   credentials and no custom endpoint, because the migrated file does not contain them.
   This file can hold API keys. If Git tracks `.nib/config.toml`, do not commit it. Before you
   upgrade again, run `git restore .nib/config.toml` to get the cleaned file back, if you
   committed it. This discards changes you made to the file since, so save those first.

Sessions created or changed after the migration exist only in `~/.nib/nib.db`,
which is kept; an older nib does not see them.

#### Moving or copying a project

nib keys a project's state by its folder. A copied project starts with its own
empty state and leaves the original's untouched. A moved or renamed project also
starts fresh, and its earlier state stays under the old key; `nib doctor` reports
it ("Moved? ... no longer exists") with the command that brings it along:

```bash
nib doctor --fix --relink /old/path/to/project
```

Naming the old folder confirms the re-link. nib refuses while the old state is in
use, and when the old folder still exists (a copy keeps its own state). It moves the
state folder and its sessions to the new key, keeps any state the new folder already
had (and its sessions) aside in `~/.nib/projects/.relinked-<key>-<time>/`, keeps
worktree receipts that name the old folder in the state's `relinked-<time>/`, and
asks Git to repair the links of the worktrees nib manages. An interrupted re-link
finishes on the next start or the next `--relink`.

The repository `.gitignore` should exclude `.nib/`; API keys and session data must not
be committed.

### Authentication

```bash
cd /path/to/project
nib auth
```

The wizard writes the selected provider, model, and API key to your user
configuration, `~/.nib/config.toml`, so every project can use them and no project
folder holds them. The user home is created owner-only (`0700`) and its files are
written owner-only (`0600`) on Unix, but credentials remain plaintext. A project
whose preferences still select the placeholder `mock` provider switches to the
provider you just configured; any other project selection is kept.
The configured adapters are OpenAI, Anthropic, Google Gemini, xAI Grok, OpenRouter,
Meta, and the deterministic Mock provider used for tests. Meta has no verified public
default inference endpoint in this adapter and therefore requires an explicit
OpenAI-compatible `base_url`; readiness fails before network I/O when it is absent.
Credentials can instead
come from `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GOOGLE_API_KEY`, `XAI_API_KEY`,
`OPENROUTER_API_KEY`, or `META_API_KEY`.

### Configuration layers

nib builds a project's configuration from, in rising precedence:

1. your user configuration, `~/.nib/config.toml`;
2. the project's preferences, `<project>/.nib/config.toml`, so a project can choose
   its own provider, model, skills and agent settings over your defaults;
3. your settings for this project, `~/.nib/projects/<project-key>/config.toml`.

Credentials in the environment keep their precedence where providers read them.
The project's preferences cannot set `api_key`, `api_keys`, `base_url` or `api`
for a provider, `[approvals]`, `execution.sandbox` or `[workspace]`: otherwise a
cloned repository could send your credentials to its own endpoint or relax safety.
A project file that sets them is rejected with a diagnostic that names the keys;
remove them, then set credentials with `nib auth` and approvals or trust with
`/permissions` and the startup grant.

Configuration written by older versions kept these values in the project. The first
time this version loads such a file, and Git does not track it, nib migrates it:

- the original is kept byte for byte in `<project>/.nib/legacy-<time>/config.toml`;
- its credentials, endpoints, transports, approvals preset, sandbox level and
  directory grant move to your settings for the project; an existing different
  setting is never replaced (the migration then stops with a diagnostic and changes
  nothing);
- the project file is rewritten as preferences only, without values that equal the
  defaults.

An interrupted migration loses nothing, and the next load usually reuses the kept original
and finishes. If nib is killed at the moment it replaces `.nib/config.toml`, it stops at the
next start until you put one file in its place; see
[If nib stops with "atomic state target"](#if-nib-stops-with-atomic-state-target).

A file that the repository ships (tracked by Git) is never migrated: user-only values in it
are refused, and default-valued ones are ignored. To move the values out and keep the file in
Git, see [If `.nib/config.toml` is in Git](#if-nibconfigtoml-is-in-git). After the migration,
user-only values added to the project file again are refused.

### Configuration

```bash
nib config show
nib config show --show-secrets
nib config validate
nib config edit
```

`config show` redacts stored credentials by default. Treat `--show-secrets` output as
sensitive. `config edit` uses `$VISUAL`, then `$EDITOR`; if editing or validation
fails, nib restores the previous valid configuration.

The supported schema is shown below. Runtime defaults are shown for operational
sections; the OpenAI provider and named workspace profile are examples:

```toml
[llm]
active_provider = "openai"
context_length = 128000

[llm.providers.openai]
model = "gpt-6.1-sol"
# Optional replacement for nib's bundled /model suggestions. Model selection is not
# restricted to this list, and the selected model is always shown in the picker.
models = ["gpt-6.1-sol", "gpt-6-astra", "my-gateway/model"]
api_key = "replace-or-use-OPENAI_API_KEY"  # user configuration only
api_keys = []                  # user configuration only
api = "responses"              # responses | chat_completions; user configuration only
reasoning_effort = "medium"    # optional: none|minimal|low|medium|high|xhigh|max
prompt_cache = "auto"          # optional: auto (default) | extended | off
# base_url = "https://api.openai.com/v1"   # user configuration only

[agent]
max_turns = 90
tool_use_enforcement = true
answer_only = true

[terminal]
backend = "local"
timeout = 180

[execution]
provider = "hybrid"       # internal | hybrid | bwrap
default_profile = "restricted" # restricted | internal
plan_mode = true

[execution.boundaries]
allow_write = []
network = "restricted"    # restricted | enabled | disabled

[execution.boundary_profiles.offline]
allow_write = []
network = "disabled"

[approvals]               # user configuration or project settings only
mode = "ask"              # ask | accept-edits | auto | plan | policy

[workspace]               # user configuration or project settings only
allowed = false           # set true after the startup directory grant

[compression]
enabled = true
threshold = 0.50
target_ratio = 0.20

[memory]
enabled = true
provider = "built-in"     # built-in | json

[workload]
enabled = true
store = "sessions"        # sessions | json
require_reconciliation = true

[skills]
enabled = true
paths = [".nib/skills"]

[mcp]
client_enabled = true
server_enabled = true

[daemons]
cron_enabled = true
curator_enabled = true
retention_days = 30
interval_seconds = 86400
allow_destructive_cleanup = false

[profiles]
default = "workspace"

[[profiles.active]]
id = "workspace"
root = "."
env_file = ".env.nib"
active_skills = []
skill_paths = [".nib/skills"]
state_dir = ".nib/profiles/workspace"

[mcp.servers.example]
command = "path/to/pinned-mcp-server"
args = ["--stdio"]
cwd = "."
request_timeout_secs = 30

[mcp.servers.example.env]
MODE = "production"
```

The bundled provider catalog is maintained in `src/llm/default_models.toml`.
Selections follow provider-specific rules: general OpenAI 5.6 and newer, the latest three
general Grok releases, and Gemini Flash 3.8/3.7/3.6/3.5. Other families retain
their latest major generation. Defaults and retained ordering are preserved.

| Provider | Default | Suggestions | Selection |
| --- | --- | --- | --- |
| OpenAI | `gpt-6.1-sol` | 7 | General GPT 5.6 and newer |
| Anthropic | `claude-opus-5-5` | 6 | Claude 5 |
| Google Gemini | `gemini-3.8-flash` | 4 | Flash 3.8, 3.7, 3.6, 3.5 |
| xAI Grok | `grok-4.7` | 3 | Grok 4.7, 4.6, 4.5 |
| OpenRouter | `openai/gpt-6.1-sol` | 33 | The same vendor selections; DeepSeek V4 and Mistral below |
| Meta | `muse-spark-1.1` | 3 | Muse Spark 1 (1.3, 1.2, 1.1) |
| Mock | `mock-model` | 1 | Local deterministic adapter |

The [complete exact-ID catalog](../../../src/llm/default_models.toml) contains
57 suggestions. OpenAI, Gemini, Grok and all retained OpenRouter routes were
rechecked on **2026-10-08**; direct Anthropic and Meta retain their **2026-10-07**
source dates. Public catalog presence does not establish account access or live
qualification.

The [official OpenAI catalog](https://developers.openai.com/api/docs/models.md)
lists the seven general GPT 5.6+ models retained here: GPT 5.6 Sol/Terra/Luna,
GPT 6 Astra/Sol/Luna and GPT 6.1 Sol. OpenRouter uses the corresponding seven
verified base routes. OpenAI Cyber and Pro variants are excluded from these suggestions
under the general-models-only selection.

Use Responses for direct GPT-6.1 Sol tool calling. Direct GPT-6 Sol and GPT-6
Luna support Chat Completions tool calling only with `reasoning_effort = "none"`;
Responses supports their normal tool use. See the official
[6.1 Sol](https://developers.openai.com/api/docs/models/gpt-6.1-sol),
[6 Sol](https://developers.openai.com/api/docs/models/gpt-6-sol) and
[6 Luna](https://developers.openai.com/api/docs/models/gpt-6-luna) pages.

The latest-model check found no newer ordinary Gemini Flash than 3.8 in the
[model catalog](https://ai.google.dev/gemini-api/docs/models) or
[release notes](https://ai.google.dev/gemini-api/docs/changelog). The four listed
Flash releases remain the complete selection. Grok 4.7, 4.6 and 4.5 are the
newest three general releases; Build predates 4.5 and is omitted.

Meta's hosted Muse Spark catalog has one major generation; Llama models are not
direct Meta API suggestions. Router availability is verified independently from
first-party APIs.

OpenRouter includes 10 Mistral suggestions: Large 4, Small 4, Medium 3,
Ministral 3, Devstral 2, and Codestral 2508. Medium 3.5/3.1/3 are point releases
within one major generation; Codestral 2508 is a dated release. Exact IDs were
checked against [OpenRouter's public catalog](https://openrouter.ai/api/v1/models)
and [Mistral's model overview](https://docs.mistral.ai/models). Some Mistral routes
remain listed after direct Mistral API deprecation or retirement; these suggestions
use the existing OpenRouter provider and do not expand its paid qualification
allowlist.

Older OpenAI models, unselected Gemini variants and Grok Build remain usable when
explicitly configured. A configured replacement list also remains authoritative.

`/model` lists suggestions from all configured providers, with the provider shown
beside each model. Selecting a choice switches the active provider and its selected
model together; the next run uses that provider’s existing credentials and transport
settings. Identical model IDs on different providers remain distinct. Typing an exact
model ID continues to select a model for the active provider. Suggestions remain
offline and advisory.

The list is advisory rather than an allowlist. Omit `models` to inherit the bundled
suggestions, set it to an ordered list to replace them for that provider, or set it to
`[]` to show only the selected `model`. nib never rewrites an existing selected model
when its bundled catalog changes.

The OpenRouter list includes `deepseek/deepseek-v4.1-flash`, a widely used coding
model in OpenRouter's [coding usage collection](https://openrouter.ai/collections/programming/).
Its inclusion is a picker suggestion, not a live qualification result or an entry in
the separately reviewed OpenRouter test allowlist.

The live qualification selected-model matrix and protected OpenRouter allowlist
retain their separately approved exact IDs. A picker refresh does not change them
or qualify the new defaults.

Anthropic requests leave thinking to the provider, including Opus 5.5, which requires
thinking. nib does not force thinking off on bounded text requests. An explicit
`max_output_tokens` limit remains the total output ceiling, including provider
thinking; a small limit can end the response before usable text is produced.
Truncated or refused responses fail instead of authorizing tools or silently
increasing that limit. Across successive tool batches, nib privately retains
earlier native assistant and tool-result turns, preserving signed thinking
prefixes. Accumulated continuation history is bounded to 256 items and 4 MiB;
exceeding either limit stops the request.

`terminal.backend` is `local` in this release. `profiles.default` selects a workspace
profile; `execution.default_profile` selects the shell sandbox profile. Boundary
network settings apply only to sandboxed terminal processes, not LLM HTTP, web tools,
skill installation, or MCP child-process startup.

#### Prompt caching

nib orders each model request so reusable content comes first: fixed instructions,
project agent guidelines, project references, the skill catalog, and profile
memory precede the current task, plan step, attachments, workload snapshot, and
compressed summary. Changing only the task or step keeps that prefix identical, so
a provider can reuse its processing; changed guidelines, references, skills,
memory, or tools change the prefix immediately. Cached input still counts toward
`llm.context_length`, and compaction rules are unchanged.

`llm.providers.<name>.prompt_cache` controls optional cache fields:

- `auto` (default when omitted): direct Anthropic requests to the official
  endpoint carry `cache_control` breakpoints on the last tool definition, the
  stable system prefix, and the newest user turn, with the provider's 5-minute
  retention. OpenAI-compatible providers and Gemini receive no extra fields and
  rely on the provider's automatic caching. A custom Anthropic `base_url` receives
  no cache fields.
- `extended`: Anthropic only, official endpoint only; uses 1-hour retention, which
  has a higher cache-write charge. Other providers reject it during configuration
  validation.
- `off`: nib sends no optional cache fields. This cannot disable a provider's own
  implicit caching.

Provider diagnostics in `nib doctor` show the effective `Prompt cache:` mapping.
Reported cache reads and writes are usage evidence, not proof of savings.

#### Model escalation

nib can run most work on a cheaper model (the worker: the run's selected
provider and model) and call a costlier model only when the work is stuck.
Escalation is off unless you name an escalation model from your configured
providers:

```toml
[agent.escalation]
model = "gpt-5"          # exact model ID; omit to keep escalation off
# provider = "openai"    # a configured llm.providers entry; defaults to the run's provider
# max_per_run = 2        # escalations per run (0-16); 0 turns escalation off
```

An escalation starts in one of three ways:

- the worker calls its bounded `ask_advice` step with one specific question;
- three consecutive failed tool batches or rejected completions (open required
  verification) in a run. Approval denials and local preflight failures (such as
  worktree setup) do not count;
- you run `/escalate [question]`, which also works while a run is active. The
  request applies at the run's next safe point, or at the first worker turn of
  your next request.

The first escalation in a run is advice: the escalation model receives a bounded
request (the goal, applicable instructions, the current plan step and its open
verification obligations, recent observations, and the question), no tools, and
at most 1,024 output tokens. The worker continues with that advice. Advice is not
verification evidence and authorizes nothing. If failures or `/escalate` continue
after advice, the next escalation is a takeover: the escalation model handles
exactly one turn, through the same plan, tool approvals, sandbox, and
verification gates, and then the worker continues. Each model change starts a
fresh provider request rather than reusing the other model's continuation.

Limits apply per run: at most `max_per_run` escalations (2 by default), and no
further escalation once the escalation model has used 25% or more of the run's
provider-reported model tokens (cache reads and writes included). A call without
reported usage is counted as a call and makes the token share unknown rather than
zero; the count limit still applies. Each escalation is reserved in the session
before the call, so cancelling or resuming a run does not restore its allowance.
Delegated subagents and runs with an explicit `--model` never escalate.

The session records `escalation_dispatched`, `escalation_completed` (outcome,
reported usage, and budget), and `escalation_skipped` (reason) events. Plain and
full-screen output show the same `[escalation]` lines, `/status` shows the
configuration and this session's escalations, and `nib doctor` shows whether
escalation is on. nib does not choose models for you or estimate savings.

#### OpenAI API mode

New official OpenAI entries created by `nib auth` select `api = "responses"`.
The bundled GPT-6.1 Sol and GPT-6 alternatives require Responses for reasoning
with function tools.
Existing entries without `api` continue to use `chat_completions`; nib does not rewrite
them automatically. Grok, OpenRouter, Meta, and custom OpenAI-compatible gateways retain
the T021 Chat Completions compatibility default unless their entry explicitly selects
Responses. xAI now documents Chat Completions as a legacy endpoint and recommends
Responses for new features; nib reports its selected transport explicitly and does not
rewrite existing operator configuration. The selected mode is never inferred from a
model name, and a rejected request is not retried through a different API or with a
different reasoning effort.

`base_url` may be a provider root or the full endpoint matching `api`. nib appends
exactly one `/responses` or `/chat/completions` suffix and rejects conflicting or
doubled suffixes, embedded credentials, query strings, and fragments before network
I/O. Check the effective source, provider, model, API mode, endpoint path, and reasoning
setting locally with:

```bash
nib config show
nib config validate
nib doctor
```

Provider diagnostics also report the registered implementation, selected wire
transport, and the adapter's structural support for completion, streaming, function
tools, typed tool continuation, parallel-tool transport, and configurable reasoning
effort. These are local implementation facts, not a claim that the configured model
or gateway accepts every combination. `nib doctor` does not make a provider request
or probe live model compatibility.

For an active provider named exactly `openai`, doctor treats canonical OpenAI
Chat Completions with provider-default or enabled reasoning as not ready for nib's
required function-tool loops. The ordinary check explains the conflict without
changing configuration. Repair it explicitly with:

```bash
nib doctor --fix
```

The repair changes only that provider's API mode to Responses and normalizes an exact
canonical `/v1/chat/completions` URL to the `/v1` root. It preserves the model, model
list, credentials, reasoning effort, provider selection, and unrelated settings, then
reruns the complete doctor suite. It does not issue a provider request, retry the
failed turn, or modify custom gateways or any non-OpenAI provider. Explicit
`chat_completions` with `reasoning_effort = "none"` remains an acknowledged operator
choice and is not rewritten. Repeating `nib doctor --fix` is a no-op.

Responses requests use `store: false`. This keeps opaque response continuation data in
memory for only the active nib run and out of session audit records; it is not a claim
that the API provider offers Zero Data Retention. Provider continuation data is not
persisted; existing provider-neutral session records still include ordinary user and
assistant messages, plans, normalized tool intent, approvals, results, errors, and
reconciliation evidence. If a run stops after a tool result, the opaque continuation is
discarded and the old run is reconciled without automatically executing that tool again.

Run the credential-free transport fixtures and the rest of the canonical suite locally
with `task test`, then run `task check` before shipping a configuration or code change.

Named boundary profiles are optional tighten-only overlays. An instruction line such
as `nib-boundary: profile offline` selects the matching
`execution.boundary_profiles.offline` entry for agent-selected execution. Its network
policy must be equal or stricter than `execution.boundaries`, and its writable paths
must be a subset. Invalid, unknown, conflicting, or weaker selections fail closed
before approval and worktree creation. A named profile upgrades direct `internal`
execution to at least `hybrid`; a disabled-network profile requires `bwrap`.

The main sections are:

- `llm` and `llm.providers`: active provider, model, context length, and credentials.
- `agent`: turn bound and tool-use enforcement.
- `terminal`: backend and default command timeout.
- `execution`: sandbox level, provider, profile, plan gate, and writable boundaries.
- `approvals`: the permission mode, `ask`, `accept-edits`, `auto`, `plan`, or `policy`.
  In existing configuration files, `manual` and `smart` still behave like `ask`,
  and `off` behaves like `auto`. `nib doctor` reports the canonical name.
- `compression` and `memory`: long-session context and durable facts.
- `daemons`: scheduler and curator policy.
- `skills`, `mcp`, `profiles`, and `workload`: ecosystem and persistence settings.

Run `nib doctor` after manual configuration changes. It validates local readiness and
credential presence, not live provider connectivity. `--fix` by itself only applies
the bounded local OpenAI transport repair described above; it is not a live capability
probe.

#### Offline migration from legacy subagent locks

Older nib builds used a per-subagent record-lock namespace. Live coexistence between
that protocol and the current fixed stripe set is not supported. Before migrating,
stop and disable every prior nib binary that can access the repository. Then make the
required external quiescence attestation explicitly:

```bash
nib doctor --fix --confirm-no-legacy-processes
```

The confirmation flag requires `--fix`. It writes a versioned receipt bound to the
exact delegation-record directory, reconciles only the exact legacy artifact manifest,
and marks the epoch complete after bounded cleanup. A crash can resume the pending
epoch, but pending state never authorizes ordinary delegation. Existing clean but
unmarked state, live or ambiguous legacy locks, and legacy artifacts introduced after a
completed epoch all fail closed and remain available for inspection. Stop the prior
binary and repeat the explicit command; there is no environment-variable bypass.
Native namespace staging resumes only when its exact identity-bound receipt is its sole
content. Doctor preserves unmarked, mismatched, or extra-content staging byte-for-byte
and reports its path; inspect it and remove only that exact directory before retrying.

The command waits up to 5 seconds for its lock and then works for up to 60 seconds. If
another process or thread holds the lock, the error says so. If the work itself takes
longer, for example on a slow disk, the error asks you to run the same command again; it
then continues where it stopped.

## Use

### One-Shot Task

```bash
nib run "Refactor the parser and run the canonical checks"
```

Useful options include `--session <id>` to resume, `--provider <name>`,
`--model <name>`, and `--max-steps <count>`. Omitting `--max-steps` uses
`agent.max_turns`. `--mode <execute|plan>` selects the agent execution mode.
Normal execution creates and persists a structured plan, prints it, and continues.

`--permission-mode <plan|ask|accept-edits|auto|policy>` sets the permission mode,
and `--sandbox <read-only|workspace-write|full-access>` sets the
[sandbox level](#sandbox-levels). The defaults are `ask` and `workspace-write`.
The first lines show both settings. In `ask` mode, nib prompts for clarification
and for tool calls that require approval.

`--dangerously-skip-permissions` conflicts with `--permission-mode`. It skips
eligible tool approval prompts and displays a visible warning in plain mode, the
TUI, and one-shot startup output. Explicit `deny` rules still block matching
actions, and project-pinned `nib-sandbox:` and `nib-boundary:` directives still
refuse incompatible requests. `nib run --yes` also skips eligible tool approval
prompts.

`nib run` asks for approval on a terminal or piped input. With stdin closed or
connected to `/dev/null` (as under cron or CI), nib immediately denies any action
that requires a prompt and prints the reason.

Interactive execute requests use a bounded tool-free answer before planning by
default, independently of `execution.plan_mode`. A clear information question can receive
one answer with no plan, then nib waits for the next message. Requests needing
inspection, clarification, or action select the non-executable `request_plan` control;
partial answer text is discarded before normal planning begins. An incomplete plan
stays intact when nib answers an unrelated information question; if that request
needs new planning, nib explains the existing-plan conflict. An active run still
owns its input. Set `agent.answer_only = false` to require the plan-first path.
Invalid control output and provider failures do not invoke the planner.
When the agent calls `ask_question`, nib displays one question or a related set of
up to eight questions. Choices have short labels and optional descriptions; choosing
one returns its label. A proposed answer offers Approve proposed answer, Reject and
leave unanswered, and Instruct otherwise. Approve accepts only the displayed answer.
Ordinary questions also have Type something.; proposed answers retain Instruct
otherwise. Every call has a separate Chat about this row.

In the TUI, console, and one-shot mode, a single answer returns immediately. Plain
chat retains modal input until the separate blank-line delimiter described below.
Sets keep answer drafts until you choose Submit. In plain, console, and one-shot
mode, Enter at the final answer summary submits all
answers, and a question number reopens its draft. Chat about this asks for a message,
discards the call's drafts after successful submission, and lets nib discuss the
question while its dependent work stays blocked. Question answers and discussion
never approve tools or waive required
verification. Esc interrupts the whole question operation without an answer. Closed
input also saves the unresolved questions and stops dependent work. Empty editor input
retries locally.

After reopening the same session, reply with an exact option label or `text: your
answer`, or say `resume` to reopen the saved form. For a set, `Title: answer` opens
that answer as a draft for review and Submit. A recognized single answer resumes the
interrupted approved plan when all its questions are answered. Ambiguous answers ask
which operation you mean; unrelated conversation leaves questions unanswered. Known
completed, stopped, or superseded operations are not restarted, and an uncertain
provider continuation is not replayed.
Goals larger than 20,000 UTF-8 bytes are rejected before session persistence. Startup
and final one-shot status lines are bounded and control-safe and do not echo the full
goal.

nib edits the folder it was started in, directly: changes show up in your editor and
in `git status` right away, uncommitted, on your current branch. `nib run --worktree`
works in a separate worktree instead (see [Where nib works](#where-nib-works)). The
first lines of `nib run` say which, and why.

nib is instructed to inspect available information before asking questions, clarify
missing details that affect the result, and keep plans and tool use proportional to
the task. It stops repeated unchanged tool failures and keeps unresolved failed steps
blocked. Required approvals and the configured turn limit still apply.

Plans can carry required verification separately from their step state. `/status`
shows every requirement's ID, state, and authority together with the saved plan
and step detail. A required command receives credit only when its
exact persisted tool call succeeds on the same workspace content; an unrelated
successful command cannot clear it. Later relevant changes make prior evidence stale.
Absence checks use the typed `grep` result and pass only when the result is empty and
untruncated.

If the model tries to finish while required verification remains unresolved, nib
rejects that completion and supplies the exact outstanding IDs for another corrective
turn while the configured run bounds allow it. The rejected text is not shown as the
final answer. If the bound is exhausted, the step remains blocked with the unresolved
verification outcome.

To remove an unrun human or approved-plan requirement that became inapplicable, enter
`waive verification <id>: <reason>`. nib binds the waiver to that human message and
active plan. Project gates and requirements with running, failed, or passed evidence
cannot be waived. A waiver remains visible as `waived`; it is never reported as a
passing check.

To ask nib to develop its own source, run it from a nib checkout with a concrete
change and acceptance criteria, for example:

```bash
nib run "Fix the reported parser bug. Follow AGENTS.md and the development spec, add a regression test, run task verify, and review the diff."
```

The same tools and workspace rules apply to nib's repository. Source changes need
review and a new build before they affect the executable you are running. A successful
tool call alone does not establish that the whole requested change is correct; review
the reported checks and remaining limitations.
Full verification can take several minutes. The terminal tool accepts a `timeout`
in seconds, up to 3,600; give long checks an appropriate bounded timeout and track
an existing background check to completion before starting another.

### Interactive Session

```bash
nib                              # automatic TUI/plain selection
nib --session <id>
nib --auth
nib --run "Inspect the failing tests"
nib --plain                      # force line-oriented presentation
nib --tui                        # force the full-screen presentation
nib chat --permission-mode accept-edits --sandbox workspace-write
```

`nib` is the canonical interactive launcher. It selects the full-screen TUI when input
and output are terminals with supported capabilities and otherwise uses plain mode.
`--plain` and `--tui` are mutually exclusive explicit overrides. `nib chat` accepts
the same options and launches the same product; `nib tui` remains a compatibility
alias for `nib --tui`. All three accept `--permission-mode`, `--sandbox`, and
`--dangerously-skip-permissions`, with `ask` and `workspace-write` as the defaults.
`nib run "<goal>"` accepts the same [startup flags](#one-shot-task).

Both presentation modes expose these commands:

Plain-language `help` and `what can you do?` are normal messages. When the model can
answer from supplied context, nib gives a conversational overview of the current
repository, relevant validation tasks, and a few supported commands without
starting a plan. `/help` prints the complete command reference immediately without
a model connection. While a run is active, plain-language help follows the normal
next-turn queue rule; `/help` remains available for immediate command discovery.

- `/status` shows session, resolved provider/model/transport, approximate persisted
  context usage and limit, permission mode, effective sandbox and execution posture,
  plan, and queued follow-up count. When a run stops, the transcript
  shows a heading, a reason, and a next action (usually inspect `/status`) instead
  of an internal token such as `local_error`.
  If a worktree session's Git worktree cannot be prepared, nib records a bounded
  failure category and rejects tools that require the worktree. Independent project reads may still
  run from the main checkout. If every tool needs the worktree, the run stops and
  advises running `nib doctor`. Doctor checks owned session receipt paths, Git
  registrations, and branches without repairing uncertain state.
  The `git_status` tool uses strict Linux bwrap isolation with a read-only repository,
  private home masking, no network, and no inherited global/system Git configuration.
  Repository filters and submodules run within that boundary; fsmonitor hooks are
  disabled. If strict isolation is unavailable (including macOS and Windows), it
  returns an explicit error advising file inspection or an approved isolated terminal
  command. Global-only Git filters/autocrlf and linked worktrees with masked metadata
  may require that alternative inspection.
  A tool path outside the active worktree receives a path-scope failure rather
  than context-length advice; eligible project reads in the same batch may run.
- `/context` shows the compact occupancy indicator (`ctx ~18k/64k`). `/context details`
  adds a bounded breakdown of the last prepared/sent request snapshot, response
  reserve and headroom, contributions, occupancy versus cumulative provider usage,
  message and summary coverage, retained human intent, unresolved clarifications,
  selected skills, and the latest run's generation, tool, compression, and
  repeated-question counters. Usage lines show reported cache reads and cache
  writes, a read ratio (cache reads divided by reported input; `n/a` when input is
  zero or a count is unknown), and how many requests the cumulative totals cover.
  Counts a provider did not report appear as `unknown`, never as zero. Inspection is local and read-only, including while a
  run is active or an approval/question owns the prompt (TUI: F2 then `/context`).
- `/model` or `/model <name>` lists or selects a model.
- `/mode [ask|accept-edits|plan|auto|policy|default]` shows or sets this session's
  permission mode, and Shift+Tab in the TUI composer cycles ask → accept-edits → plan.
  `ask` prompts before file edits and commands no rule allows; `accept-edits` applies
  file edits automatically while commands still ask; `plan` allows only read-only
  exploration and refuses changes; `auto` runs everything the sandbox and rules allow
  without prompts and is never reached by Shift+Tab. The footer shows the active mode,
  which applies from the next request (during a run it shows `(next request)`).
  `/mode default` restores the configured permission mode. Plan mode still lets nib
  ask you questions.
  In `policy` mode, actions no rule allows now ask in chat and the TUI instead of being
  silently denied; headless runs still deny them. Read-only command sequences such as
  `git status; git log` run without approval.
- Commits and pushes go through two approved tools instead of the terminal, which
  keeps Git metadata read-only. `git_commit` stages the given paths (or all changes)
  and commits with your own Git setup: your signing, credential helpers and hooks.
  On `main`, `master` or the remote's default branch it first creates
  `nib/<topic>` and reports the branch. It follows the permission mode: it asks in
  `ask` and `accept-edits`, is refused in `plan`, and runs in `auto`. `git_push` pushes
  the current branch and sets its upstream. It **always asks**, even in `auto`, with
  `--yes` or with allow rules, and there is no force option. Both prompts show what
  you approve: the files and diff stat of a commit, or the remote, branch and commits
  of a push. Commits never include `.nib` (nib's state) and refuse untracked nested
  repositories. nib commits or pushes only when you ask it to.
- `/permissions [ask|accept-edits|auto|plan|policy|trust|untrust|allow <rule>|ask <rule>|deny <rule>|remove <rule>]`
  shows the configured permission mode, effective posture, applicable rules, and
  project trust when used without arguments. Give a mode to save it in your
  settings for the project. Project instructions, skill and tool policies, plan
  and worktree restrictions, and sandbox and platform limits still apply.
  `/permissions` accepts `manual` for `ask`, `smart`
  for `accept-edits`, and `off` for `auto`.
  `/permissions ask` sets the mode, while `/permissions ask <rule>` adds a rule
  that requires approval for matching actions. `allow <rule>` and `deny <rule>`
  add rules, `remove <rule>` removes one, and `trust` and `untrust` control whether
  allow rules shipped with the project apply. Changes take effect on the next
  request. See [Permission rules](#permission-rules).
- `/sandbox [read-only|workspace-write|full-access|default]` shows the effective
  sandbox or sets the level for the session. `/sandbox default` restores the
  configured sandbox level. See [Sandbox levels](#sandbox-levels).
- `/review` and `/diff` show the git workspace diff (`Show changes (diff)`).
- `/rewind` lists this session's file checkpoints, and `/rewind <n>` restores files
  to their state before checkpoint `n`. See [Checkpoints and rewind](#checkpoints-and-rewind).
- `/continue <plan-id>` optionally continues that exact plan without retyping its goal.
  Answering saved questions or saying `resume` in ordinary conversation also recovers
  the interrupted operation; sets still require Submit.
- When an interactive chat run is interrupted (a tool, model or approval failure, a
  run or turn limit, or cancellation), the plan that run was executing is cleared; describe the next
  request in the chat to plan again. Long plans stopped by a turn limit are cleared
  too. Plans waiting for your answer, plans whose model connection was interrupted
  mid-response, and plans of other runs (for example a side question that failed) are
  kept. `/continue` on a cleared plan explains that it was cleared.
- `/new` and `/clear` start a fresh session; `/resume` and `/session` open
  preview-and-confirm resume. Fresh sessions use the configured permission mode and
  sandbox level, not the flags nib was started with. Plain mode shows the active
  permissions after every session change. If it cannot read them, it says so and
  asks you to run `/status` before continuing.
- `/fork` copies the current transcript into a new session; `/rename <name>` sets a
  display name. The first user message also names an unnamed session; `/rename`
  is not overwritten.
- `/copy` copies the latest completed assistant output through a native clipboard
  backend when available. Otherwise an interactive terminal may receive an OSC52
  request labeled as unconfirmed; unsupported and failed attempts are reported
  explicitly with the transcript or selection retained for manual copying, and
  redirected output never receives clipboard escapes.
- `/compact` requests bounded compression for the active session through the configured
  provider. It may bypass the automatic usage threshold, but still respects the
  compression enabled switch, preserves every raw message, and reports the resulting
  budget or a truthful no-op/failure outcome.
- `/escalate [question]` asks the configured escalation model for advice at the
  next safe point (see [Model escalation](#model-escalation)); without an
  escalation model it explains how to enable one and records nothing.
- `/ps` lists a bounded projection of durable background work owned by the active
  session. `/stop` lists stoppable work and exact-ID guidance; `/stop <task-id>` requests
  cancellation of exactly one task only when that durable record belongs to the active
  session. Command text, prompts, results, errors, and work from other sessions are not
  exposed.
- `/providers` lists configured providers.
- `/skills list|use|clear|enable|disable|install|remove` manages skills.
- `/mcp list|add|remove` manages MCP servers.
- `/help` prints commands; `/quit`, `/exit`, or `/q` exits.
- `queue: <text>` stores a follow-up for the next turn. While a turn is running,
  `steer: <text>` in plain mode and `Enter` (or `Ctrl+S`) in the default Codex TUI preset submit the current draft to
  the exact active run at its next safe model boundary. Steering is persisted before
  acknowledgement; the TUI clears the draft only after that persistence succeeds.
  `Tab` queues the draft for the next turn after completion has closed. In the legacy
  preset, Enter queues and Ctrl+S steers. Approval and question prompts retain input precedence.

### Keymap presets and customization

The default TUI preset is `codex`, displayed as `Default` in startup and footer
hints. Use `/keymap` to inspect effective bindings,
`/keymap preset legacy` to restore the previous nib controls, or
`/keymap preset codex` to return. Legacy Enter queues, Tab switches transcript focus,
Ctrl+A selects chat, Ctrl+C never quits, and double Esc only clears a nonempty draft.
Preset changes retain overrides; `/keymap reset` restores Codex defaults and removes
all overrides. Invalid settings fail without changing the configuration or active map.

Bindings are stored under `[tui]` with `preset = "codex"` or `"legacy"`, and nested
`[tui.keymap.<context>]` action lists. Contexts are `composer`, `running`, `transcript`
and `global`; context bindings override global bindings. Each action list replaces
its preset defaults, and an empty list unbinds that action. Unsupported context/action
pairs and collisions are rejected; bare Escape is reserved for completion, draft
and form controls. For example:

```text
/keymap set composer history alt-r
/keymap unbind composer history
/keymap reset
```

Use modifier names `ctrl`, `shift`, `alt` and keys such as `enter`, `tab`, `home`,
`end`, or an ASCII letter/digit. Printable shortcuts require a modifier. Completion
owns its navigation, Tab acceptance and Escape dismissal; configured submission and
newline bindings retain their meaning while suggestions are open. Approval and
question forms retain their own controls. Preset and custom bindings appear in help;
run `/keymap` for the complete list. Configuration commands require an idle worker.

`Ctrl+O` copies the latest persisted assistant output; selection copying remains
separate. `Ctrl+L` clears the idle transcript view without changing session history.
`Ctrl+G` opens `VISUAL`, falling back to `EDITOR`, while idle. Save and close the editor
to replace the draft; launch failure, invalid UTF-8 or oversized output preserves it.
Drafts and editor backups stay inside an owner-private temporary directory. On Windows,
inbox PowerShell applies a protected owner-only ACL before any draft is written; an
unavailable ACL facility fails safely. nib shows the reason when this fails.
Terminal restoration failure closes the TUI through its cleanup boundary. Editor
output is bounded by the composer limit and uses the same control-character
filtering as paste. Vim editing is not included.

Parity matrix (same command/session effect in both renderers):

| Action | TUI | Plain |
| --- | --- | --- |
| Idle submit | `Enter` | `Enter` |
| Newline | `Shift+Enter` / `Alt+Enter` / `Ctrl+J` | continuation / editor |
| Queue next | `Tab` while running (completion consumes Tab first), or `queue: text` | `queue: text` |
| Steer | `Enter` or `Ctrl+S` while running; accepted at the next safe boundary | `steer: text` while running |
| Cancel run | `Ctrl+C` | `Ctrl+C` / end of turn |
| Clear draft | double `Esc`, or idle `Ctrl+C` | line editor |
| Quit | idle empty-draft `Ctrl+C`, `Ctrl+Q` twice, or `/quit` | `/quit` (`/exit`, `/q`) |
| Transcript | `Alt+T`, then arrows / fold / `Ctrl+Y` or `Ctrl+Shift+C` | ordered printed transcript |
| Command discovery | `/` completion | `/` plus numbered choices |
| Session switch | `/session` or `/resume` overlay | numbered or exact ID + `y` |
| Approvals | dock on the current tool; Deny is the default | `y`/`yes` or `n`/`no`; `details` |
| Draft history | `Up`/`Down`; `Ctrl+R` or `/history [query]` search | `/history [query]` numbered search |
| Transcript navigation | `PageUp`/`PageDown`; `Ctrl+End` follows tail | ordered printed transcript; no inferred viewport |
| Path attachment | `@` completion, structured context | same `@path` mentions |
| Compact context | `/compact`, streamed compression/reconciliation | same command and outcomes |
| Model escalation | `/escalate [question]`, escalation activity rows | same command, `[escalation]` lines |
| Background work | `/ps`; `/stop [task-id]` | same bounded list and exact-ID cancellation |

Interaction state is shared by both renderers and is derived from the authoritative
session and exact active run rather than from terminal chrome:

| State | Meaning and next action |
| --- | --- |
| `idle` | A submitted goal starts one foreground turn; slash commands use the shared registry. |
| `planning` / `running` | Progress remains bound to the exact run. The Codex preset uses Enter to steer and Tab to durably queue after completion. Legacy Enter and ordinary plain text queue; plain `steer:` uses the explicit steer path. Commands marked idle-only report an error instead of becoming goals. |
| `waiting_approval` | Approval owns input before every lower layer. Accepting grants only the displayed bounded action; denial resumes reconciliation. |
| `waiting_question` | The displayed numbered option or free-form answer owns input before commands and the composer. Empty or out-of-range answers remain local errors. |
| `reconciling` | Cancellation, completion, or failure is not terminal until workload/session evidence is persisted and the worker is joined. |
| `completed` | A successfully joined run may claim the FIFO queue head only after the next worker is prepared; each retained item starts at most once. |
| `cancelled` | Queued work remains retained and its disposition is printed; cancellation never silently launches it. |
| `failed` | The bounded redaction-safe failure report and session reference are shown; queued work remains retained when startup or execution cannot continue safely. |

At any state, approval, question, destructive confirmation, selector/detail, command
completion, and composer input are consumed in that order. Reconciliation events are
accepted only for the active session and exact run. The header reports the profile
captured at startup and the currently validated session worktree; historical tool-call
paths cannot relabel either value.

#### Plain mode

Plain mode presents the interactive session as a line-oriented prompt. Agent questions
share its input stream: answer with the displayed option number or typed text, then
press Enter once on a separate empty line when the modal asks to return input
ownership. Any non-empty type-ahead before that delimiter is rejected instead of
becoming a command or queued goal. Continue entering commands after the agent turn
completes. Tool lifecycle, approval, question, compression, and reconciliation events
remain live while a turn is running. Provider data is still consumed incrementally,
but model text and tool proposals are shown only after the completed provider response
passes terminal validation.

During an active plain-mode run, use `steer: <text>` to affect that exact run or
`queue: <text>` to retain a later turn. A plain line without either prefix is also a
queued follow-up while the run is active. A persisted steer that loses a terminal or
channel race remains visible as an explicit delivery failure and is never converted to
queued work.

An incomplete slash-command prefix opens a bounded numbered completion prompt sourced
from the shared command registry. Select a command or fixed subcommand by number; plain
mode asks separately for any required free-form argument. `/session` accepts a
displayed number or exact session ID, shows the shared bounded preview, and requires
`y` confirmation before the active session changes. Cancelling either prompt leaves
the active session unchanged, and incomplete slash commands never become agent goals.

#### Full-screen TUI

```bash
nib --tui
nib --tui --run "Inspect the failing tests and fix them"
nib --tui --session <id>
nib tui                            # compatibility alias
```

The TUI opens as a conversation-first ledger: one header row, a typed activity
transcript (you, nib, plan, tool, approval, question, compression, reconcile,
failure), and a wrapped multi-line composer. nib presents itself as the AI agent for
the current project; it does not split the interface into separate coding and workload
personas. Historical sessions are not a permanent pane. The first row shows the
working directory and git branch on the left and the current model plus context
usage on the right. The last row shows the command approval mode and the agent
mode (`idle`, `execute`, `plan`, or `compact`). While an approval is open the
footer still keeps those fields and reads `WAITING APPROVAL`. A command approval
uses Enter to confirm the highlighted row and Esc to cancel.
`/status` retains the full session, transport, worktree path, context, and
effective-permission diagnostics. If a requested session is missing, the
ledger shows a shortened recovery notice instead of silently presenting its replacement.
`--run` submits an initial goal; `--session` hydrates an existing session before input
is accepted, and `--auth` runs authentication before raw mode starts.

Streamed model output and meaningful tool lifecycle events update typed activity
entries. Routine run-start and state-transition events update the waiting meter and
footer without adding transcript noise; their exact records remain in the persisted
session audit.
Failures remain visible after reopening a session, while matching successful terminal
and reconciliation records appear as one outcome.
For work with two or more plan steps, the TUI transcript shows a live checklist
(`◐` in progress, `○` pending, `!` blocked, `×` stopped, and `✓` done).
Plain chat prints short progress updates. Both follow saved plan state as steps
change. A one-step plan does not add a checklist to the transcript; `/status`
can still show it. Clear questions that nib can answer
from its current context receive an answer without a plan. Execution continues
without waiting for you to approve a generated plan. nib asks when the request
is unclear or an action needs approval.
Calls that still require interactive approval use the same under-composer list as `/`
options. A command approval asks whether to run the exact command. Yes is highlighted.
The next row, "Yes, and don't ask again for `cargo test *` in this project", saves
an allow rule for the command and its subcommand (or for the exact command when
the program runs other programs, such as `sudo`, `env`, a shell or an interpreter).
Compound commands do not offer it. No asks what to do differently. Enter confirms the highlighted row. `y` and `p` confirm only when that
row is already highlighted. Esc cancels and does not run the command. Other tool
approvals still start on Deny, with `Approve once`, `Deny`, and `View details`.
The details view shows the bounded redacted command, patch, or validated arguments;
scroll with Up/Down and press Escape to return without deciding. Type
`y`/`yes` or `n`/`no` and press Enter, or move the selection and press Enter.
Escape denies. While approval is open the footer reads `WAITING APPROVAL`. When nib
asks an open question, the first row is selected with `› `. Up/Down select and
Enter chooses the visible row; a digit moves selection without submitting. Typing
text opens a visible editor, where digits and `Y` are literal text. Type something.
always opens that editor. For a proposed answer, the question and proposal remain
visible above Approve proposed answer, Reject and leave unanswered, and Instruct
otherwise. Reject or Esc interrupts the operation without answering.

For a set, question tabs show `☐` until drafted and `✔` afterward. Left/Right move
between tabs and Submit, wrapping at the ends. Choosing an answer moves to the next
missing question or Submit. Incomplete Submit focuses a missing question. A completed
set returns answers only when you confirm Submit. Chat about this appears below a
rule and opens a message editor for the whole call; it discards drafts and leaves
all question obligations unresolved while nib continues discussing them.
PageUp/PageDown scroll long question or proposal text and choice descriptions.
If a recovered answer or discussion cannot be saved, its drafts remain visible
for retry. Esc closes a stale recovered form with guidance to inspect `/status`.

In plain, console, and one-shot mode, a choice number answers that question. The
last numbered question row opens text entry, and the following row starts discussion.
Exact `chat` starts discussion and exact `esc` interrupts. `text: 42` forces literal
numeric text; `text: chat` and `text: esc` force those words as answers. Inside text
or discussion editors, bare `chat` is ordinary text. Reopen the same session and
answer conversationally, or say `resume`; a completed set still needs Submit.
While a question or approval owns the TUI input, F2 opens a prompt-local command
editor for read-only inspection or an exact live control; Escape returns to the
unchanged prompt and draft. F2 is a no-op without a pending prompt. In plain mode,
`:command /status` provides the corresponding prompt-local command entry, while
`text: :command /status` submits that text literally as a question answer.
The question list footer reads `Up/Down select · Enter choose · Esc interrupt
operation`; the editor footer reads `Enter submit · Esc interrupt operation`.
`Shift+Enter` or `Alt+Enter` inserts a newline (`Ctrl+J` still works); `Enter` sends
when idle and steers an active turn in the Codex preset (legacy Enter queues).

The composer has focus initially, a top border, and a `> ` prompt. An empty session
shows a Codex-style startup screen: when a newer build is available on your channel,
a box reading `✨ Update available! <current> -> <latest>` with `Run nib update to
update.` and a link to the channel's release notes; then `>_ nib (v<version>)` with
the working directory under it; then `/new` to start a fresh session and worktree,
`/session` to switch sessions, and the most-used keys, plus the prompt. The first interactive start in a project asks permission to work in
that directory before any goal runs. The composer shows the path and Allow/Decline
choices sit under the input with Decline focused first. Select Allow and press Enter
to persist `workspace.allowed` in your settings for the project (never in the
project's own files); Enter on the default, or Escape, quits. Later starts
skip the prompt. A
slash-command prefix opens bounded completion immediately under the composer from the
same command registry used by parsing and help. The option list does not cover the
conversation. Command signatures start on the same column as the `/` in the
composer and are not prefixed with a caret. Each row shows one command signature
and one description. Use `Up`/`Down` to select, `Tab` to insert, `Enter` to run a
complete command, and `Esc` to close completion without clearing the draft. When completion is closed, `Up`/`Down` restore
bounded in-process draft history. Typing `@` offers
project-scoped path completion in the same reserved band under the composer; submitted `@path` mentions become structured
attachments (bounded file context) rather than expanding the file into the prompt
string. Unknown and incomplete slash commands remain in the composer and show an error
instead of becoming agent goals.
While a turn is running or the TUI is waiting, a one-row meter sits between the
transcript and the composer, for example `✽ Flowing… (12s · ↓ ~743 tokens)`.
The animated star and short activity phrase accompany elapsed run time and an
approximate generated-output count (`~`), derived from received model text and
tool-call chunks for the current run. It excludes conversation history and terminal
output and is not billed provider usage. Approval, question and workspace-permission
waits use explicit labels. Narrow terminals retain the activity before dropping
details; monochrome output uses the existing ASCII spinner.

Draft history is process-local, retains at most 50 submitted entries, and is never
persisted or added to model context before a restored draft is submitted again. Press
`Ctrl+R` or run `/history [query]` to open a bounded keyboard-only search overlay;
type a Unicode query, use `Up`/`Down`, press `Enter` to restore without submitting, or
`Esc` to keep the current draft. Plain mode renders the same bounded safe matches as
numbers and requires explicit confirmation before submitting the selection.

The colored transcript uses Grok-style structure instead of repeating role labels.
User and assistant speech are markdown with a muted colored `●` on the first line
(dusty teal vs sage). In `NO_COLOR` or monochrome presentation, textual `you`, `nib`,
and lifecycle/tool labels replace color-only identity. Tool
calls show the tool name and path or command (`● read_file  src/lib.rs`) without
`running` or `ok` on the quiet row. Failed tools still include `failed`. A running
`run_terminal` nests a spinner line (`Running command…`); the full command stays
in the expanded body. Expanded results use a slate `·`. Thinking is a folded
chevron header (`▸ Thought for 14s`, plus `, ~N tokens` when a generated-output estimate
is available) without a `thought` label. Left/Right expands it. Speech follows Codex communication
style: a short preamble before tools that says what it is about to do and why,
then a concise final answer. Speech renders markdown, including headings, lists,
emphasis, inline code, and fenced code with lightweight syntax coloring.
`Left`/`Right` expand or fold the selected block. Selecting a block scrolls
only far enough to bring it on screen. A block taller than the page stays put
when any of it is already visible, and otherwise opens at its first row, so the
view does not jump between the two ends. `Tab` moves focus between the
composer and the transcript. Click in the chat to focus it; drag to select text.
Releasing the drag copies the selection and clears the highlight. `Esc` or
`Enter` also clears a leftover selection and returns to the composer; a click
in the prompt or typing does the same. `Ctrl+A` selects
the whole chat only in transcript focus; in the Codex composer it moves to the
start (`Ctrl+E` moves to the end). `Ctrl+C` cancels an active run or clears a
nonempty idle draft; it exits when the idle composer is empty. It never copies. `Ctrl+Y` or `Ctrl+Shift+C` copy the selection, the selected
block, or the last reply. Printable keys return to the composer and insert.

The transcript follows new activity by default. Scroll the conversation with the
mouse/touch wheel, `PageUp`/`PageDown`, or `Shift+Up`/`Shift+Down` (`Ctrl+Up`/`Ctrl+Down`
also work). `Ctrl+Home` jumps to the top and `Ctrl+End` follows the tail. Those keys
still scroll while an approval list is open. Unmodified Up/Down
select approval or question choices. Manual
upward movement pauses follow-tail so streaming output does not move the viewport;
the footer labels that state. Submitting input or pressing `Ctrl+End` resumes
follow-tail. The footer otherwise keeps approval mode and agent mode visible.
Resizes and narrow terminals clamp the row viewport safely.

`/session`, `/model`, `/history`, and question options use the same under-composer
list as `/` and `@` completion: no covering overlay, no caret, emphasized selection.
Run `/session` to list sessions under the prompt. `Up`/`Down` changes the selection,
and typing an exact session ID can preview an older session omitted from the bounded
list. `Enter` first loads that exact preview when present, then opens a separate
confirmation naming the current and target sessions; `Esc` cancels without changing
the session. A confirmed resume re-reads persisted state
and replaces the complete visible timeline; it cannot mix the previous session's live
events into the resumed one. A missing or corrupt target leaves the current session
active. Switching is rejected while an agent worker is running. `/clear` uses the same
full-view replacement boundary for its new session.

Approval, question, model, and session overlays take input before command completion.
Switcher and selector errors render on the overlay that caused them. `Esc` never
cancels a run; press it twice within 800ms to clear a non-empty draft. `Ctrl+C`
cancels an active run, clears a nonempty idle draft, or exits when idle and empty
in the Codex preset. With an empty idle composer, double Esc forks before the latest
user message and restores it for editing. The source session is preserved, and the
fork does not inherit plans, verification credits or queued work.
`Ctrl+Q` twice within 1000ms quits. `/quit`, `/exit`, and `/q` still exit.
Presentation differs between plain mode and the TUI, but their agent, session,
completion, and management capabilities are shared.

### Skills

A skill is a directory containing `SKILL.md` with YAML frontmatter. Create a
repository workflow at `.agents/skills/my-skill/SKILL.md`:

```markdown
---
name: my-skill
description: Explain precisely when this workflow is relevant
---
Give the agent clear steps and project-specific checks here.
```

Discovery scans `.agents/skills` from the working directory to the Git root,
`~/.agents/skills`, `/etc/nib/skills`, configured `skills.paths`, profile
`skill_paths`, and managed profile skills. Legacy `.nib/skills`, `.skills`,
`skills`, user nib/Grok and registry roots remain supported. SKM-linked skill
folders are resolved and canonical targets deduplicated. Manifest and resource
files must be regular files; resource links and traversal outside a skill root
are rejected. Changed manifests, invocation policies or link targets require a
fresh user turn before activation. Discovery is bounded and reports errors
rather than silently returning an incomplete inventory.

Nib initially advertises names, descriptions and manifest paths within an approximate 2% token budget (using four bytes per token) of the
configured context window. Descriptions are shortened and omissions produce a
warning. Nearby repository roots take precedence over user roots when the
catalog budget is limited, including when repository folders are linked.
The model chooses relevant workflows and calls `load_skill` before
following their instructions. Full bodies are not injected by keyword matching.
Read supporting files with `read_skill_resource`; each UTF-8 read is limited to
32 KiB beneath an activated skill folder. General `read_file` scope is unchanged.

Explicitly invoke a skill with `$my-skill` in your request. Profile `active_skills`
and selections made with `/skills use` load at turn start. Duplicate names require
an exact manifest path from the listing; `/skills use <path>` supports that case.
Selection persists in project config until replaced or cleared. `/skills clear`
clears selections made by `/skills use`, while profile selections remain explicit.

```bash
nib skill list
nib skill use my-skill
nib skill clear
nib skill disable my-skill
nib skill enable my-skill
nib skill install ./path/to/skill
nib skill install ./path/to/SKILL.md
nib skill install https://github.com/example/skill.git
nib skill remove skill-name
```

Plain and TUI modes share `/skills list`, `/skills use <name-or-path>`,
`/skills clear`, `/skills enable <name-or-path>`, `/skills disable <name-or-path>`,
`/skills install <source>` and `/skills remove <name>`. Listing includes disabled
entries and implicit invocation status. Enable/disable writes per-manifest
controls without deleting files:

```toml
[[skills.config]]
path = ".agents/skills/my-skill/SKILL.md"
enabled = false
```

Optional `agents/openai.yaml` can set `policy.allow_implicit_invocation: false`.
That skill requires `$name`, profile selection or `/skills use`; the model cannot
activate it implicitly. Discovery refreshes between user turns, including after
installation or configuration changes. Disabling suppresses configured and profile
activation; explicitly requesting a disabled skill with `$name` reports an error.
Activated instruction bodies remain complete; a turn fails if they cannot fit the
context window. Legacy frontmatter-declared references still load on activation;
other supporting files are read on demand.

Activation persists usage and installs structured restrictions and after-tool
hooks before succeeding. Hooks retain ordinary terminal approval and audit.
Skill instructions never override user scope, runtime permissions or explicit
policy denies. Install/remove operate on `~/.config/nib/skills`, overridden by
`NIB_SKILLS_DIR`. `~` is `HOME` when set, otherwise the Windows user folder
(`%USERPROFILE%`). Installation preserves optional `agents/openai.yaml`, the
manifest and declared references and assets within existing count, depth and byte
bounds. Remote installation remains an explicit CLI action; review skill
instructions, constraints and hooks.
Local creation is ordinary authoring; `/skills create` is not a command.

### MCP

Configure outbound MCP servers with:

```bash
nib mcp add example /path/to/pinned-mcp-server -- --stdio
nib mcp list
nib mcp remove example
```

Discovered tools are namespaced as `server::tool` and still pass through nib's
approval and audit path. To expose nib to another MCP client:

```bash
nib mcp-server
```

The stdio server advertises the agent entrypoints and gated core tools. Configure the
client to launch `nib mcp-server` with its working directory set to the target project.
Outbound MCP currently supports stdio child processes. Starting a configured server
command is not sandboxed, so review and pin the executable and package; only its
advertised tool invocations enter nib's approval and audit path. Configure `env`,
`cwd`, and `request_timeout_secs` directly in TOML when required.

Timeout, cancellation, manager drop, fatal transport, and direct-server-exit cleanup
are bounded, terminate descendants that remain in the managed process group, and reap
the direct child. During a supervised subagent run, MCP children also remain inside the
bwrap PID namespace rooted at the validated namespace PID 1 on Linux. Native Job Object
and process-group mechanism tests exist for Windows and macOS. Windows Job Objects used
for those tests carry a non-inheritable protected-owner handle whose DACL denies
WRITE_DAC and WRITE_OWNER to Everyone. Production subagent delegation still fails
closed on Windows and macOS until that owner is natively qualified. Linux
locally proves cleanup of a descendant that calls `setsid`.

HTTP/SSE MCP transports and OAuth are not implemented in this release. Both outbound
and inbound v1 MCP support use stdio.

Inbound stdio cannot safely reuse stdin for an approval prompt. Calls that require an
interactive decision therefore fail closed unless an explicit allow policy or
configuration already covers them.

Inbound cancellation, stdin disconnect, fatal input, and blocked-stdout shutdown join
active local requests and reconcile their audit state. Cancellation audit lock waits have
an absolute deadline; a stuck live holder produces a surfaced internal error or nonzero
server exit after active process groups have been stopped. Windows terminal and agent
descendant containment remains pending runtime validation.

### External Messaging Gateways

nib does not host Telegram, Slack, or Discord authentication, webhook/socket
listeners, or reply delivery. An external adapter owns those provider-specific
concerns and sends a normalized payload to nib's gateway. The gateway selects a
profile-scoped session from stable source identifiers; callers cannot inject tools or
bypass `ToolExecutor` policy.

### Other Commands

```bash
nib --version
nib version
nib context . --task "inspect the parser"
nib context --session <session-id>
nib context --session <session-id> --json
nib task list
nib task get <task-id>
nib task cancel <task-id>
nib task reconcile
```

`nib context` prints assembled AGENTS and skill context (a project preview, not a
live request). `nib context --session <id>` inspects that session's latest prepared
or sent request snapshot; `--json` emits a bounded document with
`kind=live_request` or `kind=project_preview`. `demo-tool` is a developer
diagnostic rather than a normal agent workflow. Background terminal calls and
scheduled wakes create profile-scoped durable task records. The task commands emit
JSON for inspecting them, requesting cancellation, and failing workers whose leases
have expired. Reconciliation never replays a command with unknown side effects.

The agent can use `manage_memory` to list, read, persist, or remove profile-scoped
`environment` and `user` facts. Reads are non-mutating. Writes require interactive
approval or an explicit allow policy, and deletes are classified as destructive.
Memory is stored in the selected profile's `memory.json` and is included in bounded
runtime context on later sessions.

### Permission rules

Rules decide, before the permission mode does, whether an action runs, asks or is
refused. A matching **deny** always wins, then **ask**, then **allow**:

```toml
# ~/.nib/config.toml (your rules for every project)
[permissions]
allow = ["terminal(cargo test *)", "terminal(task check)", "edit(src/**)"]
ask   = ["terminal(cargo publish *)"]
deny  = ["read(.env)", "terminal(rm -rf *)"]
```

- `terminal(cargo test *)` matches `cargo test` with any arguments.
  `terminal(cargo test)` matches only that exact command. `cargo test:*` is also
  accepted. `terminal` alone matches every command.
- `read(<glob>)` covers `read_file`, `list_directory` and `grep`; `edit(<glob>)`
  covers `apply_patch`. Globs match workspace paths, ignoring case. A glob without
  `/` matches a file name at any depth (`.env`, `*.pem`), and `**` spans directories
  (`src/**`). A deny or ask for a folder (`read(secrets/**)`) also covers a `grep`
  of any folder above it, and one for a file name (`read(*.pem)`) covers every
  `grep` except for hidden files, which `grep` skips. Paths are checked after
  following symbolic links.
  Paths in a patch are read by Git itself.
- Compound commands are judged part by part. `cargo test && git status` is allowed
  by `terminal(cargo test *)` because `git status` is read-only. `cargo test && rm x`
  is not, and a deny for `rm *` refuses it. Commands with quotes, `$`, redirection or
  a lone `&` are never matched by an allow rule.
- Deny and ask rules for commands are deliberately loose: they match the rule's
  words anywhere in a command, so `sudo rm`, `sh -c rm`, `FOO=1 rm`, `/bin/rm`,
  `RM` and `r''m` all match `rm *`. They are still a guardrail, not a sandbox: a
  program can always be renamed or run from a script.
- A command rule ignores the other `run_terminal` settings (working directory,
  timeout, background).

Rules come from three places:

| Layer | Where | Applies |
| --- | --- | --- |
| User | `[permissions]` in `~/.nib/config.toml` | always |
| Project | `~/.nib/permissions.json`, written by "don't ask again" and `/permissions` | always |
| Shipped with the project | `nib-policy:` lines in `AGENTS.md` and `CLAUDE.md`, and the older `.nib/command-prefixes.json` | deny and require-approval lines always; allow lines only after `/permissions trust` |

nib keeps your rules and the trust flag outside the project, so a cloned
repository or an agent's file edits cannot grant themselves permissions. On Linux
the sandbox also hides your home folder from commands; where commands run without
the sandbox (macOS, Windows), a command you allow could still change them. Session
and subagent worktrees use their project's rules and trust. File edits cannot
change `.nib` or `.git`, and edits to `AGENTS.md` or `CLAUDE.md` always ask (and
are refused when nobody can answer), because those files can carry allow lines.
If a rules file cannot be read, every action asks until it is fixed;
`/permissions` shows the problem. `git_push` asks even when a rule
allows it. Set `NIB_HOME` to keep nib's user files somewhere other than `~/.nib`.

### Sandbox levels

Set `execution.sandbox` in your configuration, pass
`--sandbox <read-only|workspace-write|full-access>` to `nib`, `nib chat`, `nib tui`,
or `nib run`, or use `/sandbox` in an interactive session.

- `workspace-write` (default): commands run in the Linux `bwrap` sandbox and can
  write the workspace; Git metadata stays read-only, and `.nib`, nib's user home
  (`~/.nib` or `NIB_HOME`, wherever it is) and your home folder are hidden. A
  worktree nib created in its user home stays visible to the commands working in
  it.
- `read-only`: commands can read the project but write only a private `/tmp`,
  without network. File edits, commits and pushes are refused. Without `bwrap`
  (macOS, Windows), only commands classified read-only run.
- `full-access`: commands run directly on your machine with network. Choose it
  only when you trust the task; the footer shows `FULL ACCESS`.
  Set it in `~/.nib/config.toml` or your settings for the project (a project's
  own `.nib/config.toml` cannot set the sandbox level). Trust checks still apply.
  Interactive `--sandbox full-access` and `/sandbox full-access` also require a
  trusted project. If the profile root is a different folder from the one nib was
  started in, both must be trusted: run `/permissions trust` from nib started in
  each. `nib run --sandbox full-access` is an explicit choice for that one run and
  does not require trust.
  Configured `full-access` and allow rules shipped with the project take effect
  only after you trust the project with `/permissions trust`. If project-pinned
  `nib-sandbox:` or `nib-boundary:` directives, `execution.provider = "bwrap"`,
  or a disabled network require the sandbox, both `--sandbox full-access` and
  `/sandbox full-access` refuse the request. A directive in either folder is
  enough to refuse it.

`/status`, `/permissions`, and `nib doctor` show the level and whether this
machine can enforce it. The footer shows it next to the mode when you choose
`read-only` or `full-access`. When `full-access` is in effect, `/status` and
`/permissions` also warn that commands run on this machine without a sandbox.

If the profile root is a different folder from the one nib was started in, the
sandbox level and execution posture in `/status`, `/permissions`, `/sandbox` and
the footer are those of the profile root, where runs work.

Subagents use the configured sandbox level and permission mode, not the ones chosen
for the session.

If a version of nib older than 0.8.0 saves a session, the sandbox level chosen for that
session is lost and the configured level applies again; choose it again with `/sandbox`.

When the sandbox blocks a command (a read-only file system, or no network),
nib asks whether to retry it outside the sandbox, showing the output line that
matched. The retry runs the command, and any project scripts it starts, again on
your machine, so say yes only if you would run it yourself. Any permitted retry
requires explicit approval, including in `auto` and with `--yes` or
`--dangerously-skip-permissions`. That approval is never remembered. The retry is
not offered in `plan` mode, at the `read-only` level, when `execution.provider =
"bwrap"`, project instructions require the sandbox or the network is disabled, or
when nobody can answer (`nib run` without input, MCP, subagents); then the
failure says the sandbox blocked it.

### Checkpoints and rewind

Before the first file edit of each request, nib saves a checkpoint of every file
the agent's edits touch. `/rewind` lists them, newest first, with the request text
and file count. `/rewind <n>` puts every file edited since checkpoint `n` back as
it was before that request: changes are undone, files the agent created are
removed and files it deleted come back. Restored files keep their saved
permissions.

- A rewind first saves the current files as a new checkpoint, so `/rewind <undo>`
  reverses it.
- The conversation is not rewound. nib tells the model which files changed so it
  re-reads them.
- Files changed by terminal commands, subagent merges or MCP tools are not
  restored. When a request ran one of those, `/rewind` says so; check `/diff`.
- A rewind overwrites later edits to the same files, including your own; its
  undo checkpoint keeps them. Files whose worktree was landed or removed are
  listed, not restored.
- Checkpoints never touch `.git` or `.nib` and are not Git commits. They are
  stored under `~/.nib/projects/<project-key>/profiles/<id>/checkpoints/`, which the Linux sandbox hides
  from tool commands. Commands allowed to run outside the sandbox (macOS,
  Windows, `full-access`) could change them, but a rewind still writes only
  inside the session's workspace.
  A session keeps its last 100 checkpoints and up to 256 MiB of saved files.
  Files over 16 MiB are not saved.

### Sharing a folder with other sessions

Several nib sessions, and you, may work in the same folder at once. nib does
not lock the folder; it protects each file instead.

- The agent can edit an existing file only after reading it in the same
  session, and only while the file is unchanged since that read. Otherwise the
  edit fails with `file changed since you read it` (or asks for a read) and
  writes nothing; the agent re-reads the file and tries again. New files need
  no read, and the agent's own consecutive edits need no re-read.
- This matters because sessions edit the folder directly by default. A
  session in its own worktree (`/worktree`) is not affected by edits in the
  folder.
- Terminal commands are not checked this way. A command that rewrites files
  (a formatter, code generation) can overwrite concurrent edits.
- The footer shows `1 other session in this folder` (or `N other sessions`)
  while other nib sessions, including plain mode and `nib run`, are active
  there. A session that crashed disappears after two minutes. Subagents work
  in their own worktrees and are not counted.
- In place, nib records which files each edit and each terminal command
  changed. A passing whole-folder check (such as a required `task verify`)
  then depends only on the files this session changed: another session's
  edit to a different file does not undo it, while any change to one of this
  session's files does. If nib could not see everything the session changed
  (a background command, an MCP tool), the check covers the whole folder.
  The check can still have passed against another session's unfinished edits
  elsewhere; each run's record lists the other sessions active at its start.
  Use a worktree when you need full isolation.

### Where nib works

By default a session edits the folder nib was started in, directly, like Claude
Code: edits appear in your editor and `git status` at once, on your current branch,
and stay uncommitted until you ask nib to commit. Checkpoints (`/rewind`), the
stale-write check and the permission mode protect that folder. Where the Linux
`bwrap` sandbox applies, a command can write inside its working directory
(the folder itself by default), but Git metadata and the existing `AGENTS.md`,
`AGENTS.local.md`, `CLAUDE.md` and `CLAUDE.local.md` stay read-only and `.nib`
stays hidden; without it (macOS,
Windows, `full-access`, or `hybrid` without usable `bwrap`) commands are not
confined this way.

A session works in its own Git worktree, on a `nib/session/...` branch under
`~/.nib/projects/<project-key>/worktrees/sessions/`, when:

- you run `/worktree` (from the session's next request) or start nib with
  `nib --worktree` or `nib run --worktree`;
- `.nib/config.toml` sets `execution.workspace = "worktree"`;
- the project's `AGENTS.md` (or `CLAUDE.md`, their `.local.md` variants or a project
  skill) has the line `nib-workspace: worktree`. nib does not read prose such as
  "keep the main checkout clean" as this requirement; add the line instead;
- the session already had a worktree before nib worked in place.

A worktree starts from the last commit, so uncommitted changes in the folder,
including the session's own earlier edits, stay in the folder. Once a session works
in a worktree it stays there until you land or discard it with `/land`; its work is
never moved back on its own. The status line shows `worktree` instead of your
branch, and `/status` shows the worktree and the reason.

`/land` shows the worktree's branch, the commits your folder does not have, its
uncommitted changes, its ignored files (removed with it) and a summary of the
changes, with a short confirmation code. Then:

- `/land commit <message>` commits the worktree's uncommitted changes to its
  branch, with your own Git (hooks and signing apply);
- `/land merge <code>` merges the branch into your folder's current branch with
  your own Git, then removes the worktree and its branch. The worktree's changes
  must be committed first. Your folder may have uncommitted changes, as long as
  the merge does not touch those files and nothing is staged. On the default
  branch, `main`, `master` or a detached HEAD, nib first creates and switches to a
  `nib/land-...` branch. Ignored files in your folder, such as a local `.env`, are
  never overwritten. A conflict or a failing hook undoes the merge and keeps
  everything;
- `/land discard <code>` deletes the worktree and its branch, dropping their
  work.

The code makes sure nib acts on what you saw: if the worktree or your folder's
branch changed since the preview, nib shows the new preview instead (your folder's
uncommitted changes are checked when merging). Afterwards the session works in
your folder again, unless the configuration or an instruction line still requires
a worktree; then its next request gets a new one. If removing the worktree stops
partway (for example on files nib may not delete), or nib cannot load the worktree,
`/land` says why. When nib can still load what remains, `/land discard` finishes
the removal. Otherwise it stops the session from using the worktree without
deleting anything: switch a worktree that is off its branch back to it, or remove
what remains under `~/.nib/projects/<project-key>/worktrees/sessions/` (or, for a
worktree an older version created, `.nib/worktrees/sessions/`) by hand.

Subagents, scheduled tasks and calls through `nib mcp-server` always use their own
worktrees. When nib merges a subagent's work into the folder, the folder must have
no uncommitted changes; on the default branch, `main`, `master` or a detached HEAD,
nib first creates and switches to a `nib/subagent-...` branch, as it does for
commits. A session that works in its own worktree because you or the project
asked for one cannot start subagents yet; land or discard the worktree first. When the folder is itself a linked Git worktree, nib
always works in it directly.

## Safety and Persistence

Agent-selected tool calls use `ToolExecutor`. It applies scope checks, tool and shell
classification, active AGENTS.md and skill policy, approval, worktree isolation,
optional `bwrap`, redaction, and a session audit record. User-invoked skill installers
and configured MCP child-process startup are separate trust boundaries described
above.

Mutating tools run in the session's workspace: the folder by default, or its own
worktree. For shell commands, `internal` runs directly there, `hybrid` uses Linux
`bwrap` when usable and otherwise runs directly, and `bwrap` fails closed when
unavailable. Only usable `bwrap` provides
OS-level filesystem and network isolation. `nib doctor` reports the effective
capability.

Managed Git commands disable hooks and major ambient configuration sources and reject
detected executable helpers. Git still reads mutable repository and per-worktree config
after nib's helper preflight. A malicious peer already running as the same OS user is
outside nib's isolation boundary; deployments requiring that threat model need a
separate account, VM/container, or privileged broker.

Cleanup removes only paths, registrations, and refs backed by exact ownership evidence.
Ambiguous or substituted artifacts are preserved and reported for inspection. In
particular, a failed `git worktree add` can leave an unproven registration that nib will
not delete. Versioned worktree ownership receipts persist intent, generation, staged
path/ref provenance, registration and filesystem identities, and cleanup phases so
restart can resume only exact owned work; completed receipts are compacted under a
bounded store policy.

A completed receipt with an old Git directory filesystem identity does not block a
new session while the ownership store has room. Nib still requires exact identity
before compacting that receipt or resuming an older active worktree. If a filesystem
remount changes that identity, preserve the older worktree for inspection and start
a new session for new work. Nib will not automatically delete a session worktree
whose branch receipt has changed.

Foreground subagents run in a hidden worker owned by an independent supervisor. The
interactive owner holds a lifetime pipe; EOF, explicit cancellation, and normal worker
completion all drive bounded scope cleanup. The launcher records the exact supervisor
identity before writing request bytes. A terminal subagent record is published only
after generation-fenced authority proves either that a Running descendant scope is
empty or that a Prepared launch never released its workload gate. The latter is a
distinct launch-abort proof with `workload_never_launched=true`; it does not claim
descendant cleanup.

Linux requires a usable bwrap PID namespace for subagents and fails closed without it.
The supervisor first runs the exact bwrap gate and pidfd cleanup capability probe. Each
launch then waits for an EOF-sensitive PID-1 command gate, validates and durably records
that namespace identity, and only then publishes Running and releases the worker. A
supervisor crash before bwrap, after bwrap but before PID-1 discovery, or after PID-1
readiness but before Running leaves the gate closed. Recovery waits for the recorded
supervisor to disappear and exact-signals a recorded namespace PID 1 through pidfd when
needed before publishing launch-abort authority. Normal or restart cleanup after
Running signals only the recorded namespace generation through pidfd. Unix child
launchers retain process-group authority only for groups they created and observe the
leader with `waitid(..., WNOWAIT)` before signalling lingering members and reaping it.
Windows and macOS production delegation also fail closed before worktree or ownership
state is created. Their native Job Object and group-contained tests are backend evidence,
not an enabled production contract. `nib doctor` reports production supervised-subagent
availability separately from direct terminal fallback. Durable background terminal
jobs, schedules, and nested subagents are rejected inside a foreground scope; top-level
durable tasks retain their separate persisted worker ownership.

If nib ends while a subagent runs, the subagent can stay `running` for a moment while its
processes are stopped; the list then says that no running nib manages it. When nib cannot
prove that the processes have ended, the subagent stays `running` with the outcome
`recovery_required`, and its entry names its worktree and branch. nib removes neither, so
you can take over the work with Git. Such a subagent cannot be cancelled. All other
subagents are listed as usual.

Session compression summarizes old context for the model without deleting the raw
message audit trail. At agent-run startup, durable cron state determines whether
profile maintenance is due. The curator can conditionally detach stale sessions,
memory entries, and profile-managed skill caches from the authoritative namespace only
when destructive cleanup is enabled; it respects pins and records every maintenance
decision. Ambiguous or raced physical cleanup is preserved and reported rather than
claimed as exact deletion. Detached task workers use persisted, revocable leases; a
reconciler fences an expired worker before recording failure so a late process cannot
overwrite the authoritative terminal state.

## Diagnose and Maintain

```bash
nib doctor
```

Doctor validates configuration, credential presence, Git/worktrees, MCP commands,
skills, profile paths, persistence, daemons, the command shell, and sandbox capability.
It reports the permission mode (with the new name to use for an old
`approvals.mode` value such as `manual`), the sandbox level, and whether this
machine can enforce it.
It creates missing profile directories and temporary write probes, but does not call
provider APIs or run destructive cleanup. It exits nonzero for required checks that
fail.

### LLM Failure Reports

When a provider request fails, nib reports one local incident instead of the provider's
free-form message. The report includes the safe provider/transport/model context,
failure class and phase, HTTP status when available, retry disposition, one recovery
action, and the session ID. For example:

```text
LLM request failed [LLM-AUTH]
Cause: authentication during HTTP response
Provider: openai (responses), model: gpt-5
HTTP: 401; retry: not retryable
Action: Refresh this provider's credential with `nib auth`, then retry.
Session: <id>
```

Incident codes and default recovery actions are:

| Code | Meaning | First action |
| --- | --- | --- |
| `LLM-CONFIG` | Invalid or incomplete local configuration | Run `nib config validate` or `nib auth`. |
| `LLM-AUTH` | Credential rejected | Refresh that provider with `nib auth`. |
| `LLM-RATE` | Provider rate limit | Respect the bounded delay when shown, otherwise retry later. |
| `LLM-QUOTA` | Exact quota or billing rejection | Check provider account quota and billing controls. |
| `LLM-MODEL` | Configured model unavailable | Verify `/model` and provider configuration. |
| `LLM-REQUEST` | Unsupported request combination | Run `nib doctor` and inspect transport, reasoning, and tool settings. |
| `LLM-UNAVAILABLE` | Transient provider retries exhausted | Retry later. |
| `LLM-TRANSPORT` | Connection or response transport failed | Check endpoint and network reachability. |
| `LLM-PROTOCOL` | Unsafe, malformed, or incomplete provider envelope | Run `nib doctor` before retrying. |
| `LLM-REJECTED` | Valid but unclassified provider rejection | Run `nib doctor`; nib does not guess from remote prose. |
| `LLM-CANCELLED` | Request cancelled locally | Start a new turn when ready. |

Provider response bodies, remote messages, prompt echoes, credentials, continuations,
and arbitrary metadata are intentionally omitted. The stable outcome and safe typed
fields are available in the session's reconciliation event, stored with the session
in `~/.nib/nib.db`; the rendered sentence is not
persisted. `nib doctor` shows the resolved local provider and transport without making
a paid provider request. The interactive session remains available for another command
after a safely reconciled failure; `nib run` exits nonzero.

Provider deltas remain private until the terminal response is validated. If a streamed
request later fails, is refused, or is structurally incomplete, nib discards all of its
partial model text and tool proposals instead of rendering or persisting them.

Official release builds update within their embedded rolling channel:

```bash
nib update
```

To explicitly switch an already managed installation between rolling channels, select
the target channel once:

```bash
# Follow the development prerelease channel
nib update --channel development

# Return to the stable production channel
nib update --channel prod
```

`production` and `dev` are accepted aliases. A switch validates the target channel's
manifest, checksum, archive, and staged binary through the same replacement protocol as
an ordinary update. The installed replacement embeds the selected channel, so later
startup checks and option-free `nib update` calls follow it without a project or global
configuration setting. Because rolling channels have no semantic ordering, an explicit
switch may install a different or historically older exact commit.

When the installed commit is current, the command exits successfully and reports that
nib is already up to date. Otherwise it downloads the platform archive and checksum,
requires both to agree with the bounded `nib-release.json` manifest, verifies the staged
binary's channel/version/commit identity, and replaces the executable. It never switches
channels unless `--channel` is present, invokes `sudo`, changes `PATH`, or updates a
local/source build. If the current installation is unmanaged or not writable, rerun the
installer for the intended channel.

Ordinary user-facing launches perform a one-second best-effort manifest check and print
one stderr notice when a different channel commit is available. Checks never install an
update, do not alter command exit status, stay silent offline, and are excluded from MCP
stdio and hidden worker processes. Set `NIB_NO_UPDATE_CHECK=1` to disable the startup
request in offline or privacy-sensitive environments.

`prod-latest` is the stable rolling release; `development-latest` is the prerelease
channel. Existing installers remain the bootstrap and recovery path and verify the
matching `.sha256` asset before extraction. Do not manually retag or edit a rolling
GitHub Release while its publication workflow is active.

## Uninstall

Remove the installed binary from the configured install directory:

```bash
rm ~/.local/bin/nib
```

```powershell
Remove-Item "$env:USERPROFILE\.local\bin\nib.exe" -Force
```

Project `.nib/` directories contain preferences, sessions and, from older versions,
worktrees and runtime state. `~/.nib` contains your configuration, credentials,
each project's runtime state and the worktrees nib created. Do not delete either
while Git still registers nib worktrees.
Failed creation or cleanup may intentionally preserve an unproven registration, path,
or ref. Inspect the porcelain listing and remove only entries you have verified, then
review the associated branches:

```bash
git worktree list --porcelain
git worktree remove /path/from/the/list
git branch --list 'nib/session/*' 'nib/subagent/*'
git worktree prune
rm -rf /path/to/project/.nib
rm -rf ~/.nib  # every project's state, and your credentials
```

Delete branches only after reviewing or merging their changes. Global skills are
stored in `NIB_SKILLS_DIR` or `~/.config/nib/skills/` and can be removed separately.
On Windows, remove the user `PATH` entry if installation used `-AddToPath`.
