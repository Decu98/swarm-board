# Swarm Board

Swarm Board is a standalone Rust tool for handoffs across Claude Code, Codex, and
Antigravity CLI. The lead can delegate work, collect worker questions, and send confirmed
answers back to the right tasks. A local SQLite database keeps project task lists, run
history, and checkpoints. Swarm Board works across separate Git repositories and worktrees.

## Install

Install Git, Rust with Cargo, and a C compiler for the bundled SQLite dependency. From
a Swarm Board source checkout, install the executable and the plugin entries for the
clients you use. Those clients must be able to find `swarm-board` on their `PATH`.

### macOS and Linux

On macOS, use the Xcode Command Line Tools. On Linux, use your distribution's C toolchain.
If Cargo's bin directory is missing from `PATH`, add it in your shell startup file.

```sh
cargo install --locked --path .
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
marketplace="$(pwd -P)/marketplace"
claude plugin marketplace add "$marketplace"
claude plugin install swarm-board@local-swarm-board
codex plugin marketplace add "$marketplace"
codex plugin add swarm-board@local-swarm-board
agy plugin install "$marketplace/antigravity"
```

### Windows

Run these commands from an MSVC developer shell.

```powershell
cargo install --locked --path .
$marketplace = (Resolve-Path marketplace).Path
claude plugin marketplace add $marketplace
claude plugin install swarm-board@local-swarm-board
codex plugin marketplace add $marketplace
codex plugin add swarm-board@local-swarm-board
agy plugin install (Join-Path $marketplace 'antigravity')
```

Restart active CLI sessions after installing. Codex requires reviewing this plugin's
command hook in `/hooks` before it runs. The Claude and Codex plugin definitions are
published to local marketplaces, and Antigravity installs the local bundle directly.
[Claude hooks](https://code.claude.com/docs/en/hooks)
· [Codex plugin hooks](https://learn.chatgpt.com/docs/hooks)
· [Antigravity plugin hooks](https://antigravity.google/docs/build-plugins/)

## Start the workflow with plain language

Use these phrases in a normal prompt. The installed skill and startup hook tell the
client when to load the Swarm Board workflow.

| Say | What the agent does |
|---|---|
| "Swarm this: review the import changes" | Plans and delegates the request as HEAD. |
| "Swarm status" | Lists the active project's tasks and waiting questions. |
| "Resume swarm on export-review" | Reads the handoff and checkpoint, then continues the task. |
| "Swarm usage for export-review" | Shows token estimates and measured usage for the task. |
| "Swarm history" | Shows project assignments, outcomes, and token totals. |

These are skill-selection cues. Clients select the skill based on the request. If a
client misses the cue, select `swarm-board-workflow` from its skill picker.

## Project instructions on coding tasks

The installed plugin provides the brief workflow on session start. Opening a session or
asking a read-only question does not write anything. On the first authorized coding task,
the lead agent inspects the target project and uses the native file editor to create its
`AGENTS.md` if missing. The equivalent shell command is `swarm-board brief-init "<project-root>"`.
The command creates only a template and preserves any existing file. The agent fills the
brief using repository facts and confirmed decisions. Later changes
update the brief when they change a durable rule, such as a minimum supported version,
data format, or acceptance check.

The agent groups concrete questions and asks as many as needed to resolve implementation
choices. For example, instead of asking for general import requirements, it can ask
“If slot 3 contains an unknown item, should the import reject the whole build or keep the
other slots and show a warning?” Answers become specific rules or acceptance examples.
Unresolved choices stay open. Delegated workers send their questions to the lead.

## Open one project at a time

| Platform | Default database path |
|---|---|
| Windows | `%LOCALAPPDATA%/SwarmBoard/board.sqlite3` |
| macOS | `~/Library/Application Support/SwarmBoard/board.sqlite3` |
| Linux | `$XDG_DATA_HOME/swarm-board/board.sqlite3`, or `~/.local/share/swarm-board/board.sqlite3` |

Set `SWARM_BOARD_DB` to an absolute path to use a different local database. Use the same
path for each client.

On macOS or Linux:

```sh
checkout="$HOME/projects/example"
handoff="$HOME/notes/review-export.md"
swarm-board register example "$checkout"
swarm-board add example export-review --title 'Review export behavior' --provider codex --model gpt-6.2-sol --effort medium --handoff "$handoff"
swarm-board run example export-review --checkout "$checkout"
swarm-board list example
```

On Windows (PowerShell):

```powershell
$checkout = 'D:/projects/example'
$handoffPath = 'D:/notes/review-export.md'
swarm-board register example $checkout
swarm-board add example export-review --title 'Review export behavior' --provider codex --model gpt-6.2-sol --effort medium --handoff $handoffPath
swarm-board run example export-review --checkout $checkout
swarm-board list example
swarm-board search example 'export'
swarm-board show example export-review
swarm-board review example export-review
```

`$handoffPath` points to the existing Markdown scope and acceptance criteria. Register each
other repository with its own project ID. The same task ID can appear in different projects.
By default the worker runs in review or plan mode. For implementation, prepare a linked
worktree in the registered repository and pass its path to `run --write --checkout`.
Codex board runs reject interactive approval requests and retain their read-only or
workspace-write sandbox. Antigravity board runs use native file tools for repository
inspection. To approve a specific sandboxed command for one Antigravity run, pass it
verbatim, for example:

```powershell
swarm-board run example <task> --checkout $checkout --allow-agy-command 'git status --short'
```

Replace `<task>` with the task ID. Supply this option only for command lines the caller
has approved. It can be repeated for separate commands. The hook matches the whole line,
respects existing deny rules, and provides no approval for sandbox bypass. The grant
expires with the run. The hook denies other shell calls with a message telling the worker
to use native file tools or leave the check to HEAD. Interactive Antigravity sessions use
their own permission settings.

Open the registered checkout or worktree in your agent. Its read-only MCP tools detect
the project from the shared Git directory. If a host starts the MCP server outside the
checkout, the agent can pass the absolute checkout path as `workspace` on its first board
call. A bound server rejects a different workspace. The runner supplies project scope to
its workers automatically. Use `list_tasks` for up to 20
compact cards, `search_tasks` to rank exact ID and title matches before other text matches,
and `show_task` to retrieve one handoff or report. Cards copy a bounded summary from the
saved report, so listing tasks does not spend model tokens on a second summarization call.

## Status and handover

- The runner sets `running`. The provider hook records the `Stop` event for that run ID without
  saving the transcript. A successful structured CLI result with a final report moves the
  task to `review`. A failed invocation moves it to `blocked`. The lead marks it `done`
  using `review` after checking the result.
- To preserve partial progress, save a short Markdown report with `checkpoint <project> <task>
  --report <path>`. If a runner was killed, confirm the provider process and its workers have
  stopped, then use `recover <project> <task>` to mark it blocked. Inspect the worktree.
  Use `assign <project> <task> --provider <name> --model <id>` to reassign it. The next run
  receives the original handoff and the saved checkpoint.
- Register substantial lead work at the start and checkpoint it after each milestone.
  A directly run lead task stays `ready` in the board until a provider is launched through
  the runner. Its checkpoint holds the latest progress for takeover.
- Existing `scripts/swarm-memory.ps1` records stay in place. To bring an active task over,
  add it using its existing `task.md` and attach its latest report as a checkpoint.

Only run the launcher against sources trusted for normal agent work. Keep database and
plugin settings local. Record short reports and keep credentials, player builds, and full
transcripts out of the board.

## HEAD, BODY, and service availability

The service that starts the swarm is **HEAD**. It owns the conversation, user decisions,
and integration. Delegated **BODY** sessions receive scoped handoffs and return concise
reports so HEAD does not need to load their tool traffic or full transcripts.

Check model availability, permissions, quota, and usable context before dispatch. Route work
to the services available now. With two services, use those two. With one, HEAD can launch a
fresh native BODY on its own service if its account has quota, or work serially. A Claude HEAD
can use Claude's native Agent tool for a Claude BODY. The BODY has separate context, but shares
the account's quota. If a service becomes unavailable, save a checkpoint and reassign only work
that still needs doing. If HEAD has to switch services, its checkpoint is the handover.

For a native BODY, register its task and keep its active run handle in the HEAD session. When
it returns, save its report from HEAD with:

```sh
swarm-board body-report example export-review --checkout "$checkout" --report "$report_file"
```

Use the BODY's actual checkout. Swarm Board records the finished report as `review`, or
`needs_input` if the report begins with `SWARM_NEEDS_INPUT`.

### Estimate and measure job tokens

After adding a task, run `swarm-board estimate <project> <task> --expected-turns 5`
before dispatch. A turn here means a model request, including requests after tool calls.
Pick the number of requests based on scope. The estimate uses the handoff and checkpoint
size, plus allowances for instructions, tool results, and output. It estimates cumulative
input and output across the job. Context windows and subscription quota are separate checks.
Use the same `--expected-turns` value on `run` or `body-report` to record the estimate.

Read attempt history with `swarm-board usage <project> <task>`. Each row shows the
dispatched provider, model and effort, the estimate, and available actual counts. The
runner reads terminal usage from Claude Code, Codex, and Antigravity, including failed
runs when the provider emitted counts. Claude input includes cache reads and writes.
Known cache counters are also shown separately. Unknown measurements are JSON `null`.

For native BODY runs, pass measured `--input-tokens` and `--output-tokens` to
`body-report` when the host exposes them. Include cached tokens in the input total.
Add `--final-request-usage` if the counters cover only the last model request, as with
Claude's foreground Agent hook. Pass `--actual-model` and `--actual-effort` when observed.
Leave unavailable counts and observed settings unset.

### View or export project history

`swarm-board history <project>` shows task states, current assignments and summaries,
token totals by provider, and the 20 most recent attempts. The attempt list includes the
provider, model, effort, recorded outcome, and token counts. Use `--limit <count>` to
change the number shown. The totals always cover the full project history.

Use `swarm-board history <project> --json` to export the task summaries and all attempts
for import into other tools. Redirect the output to a file if needed. The report keeps
final-request-only counts separate. Each token total includes a count of the attempts
that reported that field. Missing counts appear as `null` in JSON or a dash in the
terminal. Current assignments count tasks once. Attempts and tokens follow the provider
that ran each attempt, including retries.

## Worker questions and user decisions

The lead checks for unresolved choices before dispatch and asks the user through the main
session's interactive question tool. Questions that apply to several tasks should be asked once.
The lead can dispatch work that does not depend on those answers.

If a headless worker is blocked by a decision, it starts its report with the standalone line
`SWARM_NEEDS_INPUT`, then includes numbered questions and its checkpoint. The runner saves
the report and marks the task `needs_input`. The lead can find these cards through MCP
`list_questions` or `swarm-board questions <project>`, then read the full report with
`show_task` or the equivalent CLI command.

When all blocking decisions for one task are resolved, run
`swarm-board answer <project> <task> --answers <markdown-file>`. This preserves the prior
report, appends the confirmed decisions to the handoff, and returns the task to `ready`.
Launch it again in the recorded checkout. Repeat for each affected task using the answers
that apply to it. An answer does not start a worker by itself.

An environment blocker uses `SWARM_BLOCKED` as the first report line. If only build or test
commands are unavailable, the worker finishes the edits and reports which checks HEAD
must run. Before a write launch, the runner probes the linked checkout under its own
permissions. The provider can still apply a stricter sandbox.
