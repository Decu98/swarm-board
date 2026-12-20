---
name: swarm-board-workflow
description: 'Swarm Board workflow for requests like "swarm this", "swarm status", "resume swarm", "swarm usage", or "swarm history". Coordinate HEAD/BODY agents, handoffs, quotas, worker questions, and token usage.'
---

# Swarm Board workflow

Swarm Board is the shared, project-scoped task store. Use its MCP tools for reading and the
`swarm-board` CLI for board changes. The active Git checkout or worktree normally selects
the project automatically.

- **Swarm this** — plan and delegate the requested work as HEAD.
- **Swarm status** — list the active project's task cards and waiting questions.
- **Resume swarm** — read the active project's handoffs and checkpoints, then resume the
  requested task. Ask which task to resume if more than one matches.
- **Swarm usage** — show token estimates and measured usage for the requested task. Ask for
  the task ID if the conversation and active project do not identify it.
- **Swarm history** — run `swarm-board history <project>` for assignments, outcomes, and token
  totals across the project. Use `--json` when the user requests an export.

## Choose HEAD and BODY

- **HEAD** is the service that starts the swarm. HEAD keeps the user conversation, decides scope,
  asks questions, and integrates results. **BODY** is a delegated agent or session. Give each BODY
  the task, confirmed decisions, paths, and acceptance checks. Ask for a short report with evidence
  and keep bulk file contents, logs, and transcripts out of HEAD's context.
- Check the candidate service's sign-in, permissions, model availability, subscription quota, and
  session context before dispatch. Use Claude `/usage` and `/context`, Codex `/status`, and Antigravity
  `agy usage --json` and `/context` where available. Check both five-hour and weekly windows when
  offered. Treat unavailable measurements as unknown. Do not equate context headroom with quota.
- With three usable services, spread independent work when that helps. With two, skip the missing
  service and split work across the available capacity. HEAD can also use its own service for BODY
  when it fits the task. For Claude HEAD, use the native Agent tool with a fresh, scoped prompt.
  Avoid forks that inherit the full conversation when isolation is the goal. Same-service BODY
  agents share the account allowance, so reserve quota for HEAD and reduce parallelism when it is low.
  With one usable service, use an isolated BODY if quota permits, or work serially.
- If a service blocks, runs out of quota, or is missing, checkpoint what is usable, record the
  reason, and reassign only the remaining work. If HEAD must switch, checkpoint the user's agreed
  decisions and pending work, then have the replacement session take over as HEAD. If no service
  can do the work, keep the checkpoint and report the blocker.
- Keep any independent cross-model review requirement. If no eligible reviewer is available,
  leave that check pending.

## Find the current task

- Call `list_tasks` for current task cards, `search_tasks` for related work, and `show_task`
  for the selected handoff, report, and checkout. Read the report for the task you need.
- If MCP cannot detect the project, pass the active checkout's absolute path as `workspace`
  on the first board call. If the repository is unregistered, use
  `swarm-board register <agreed-project-id> <repo-root>` before creating tasks. Reuse an existing ID.
- For CLI reads, use `swarm-board list <project>` and `swarm-board show <project> <task>`.

## Clarify before and during delegation

- Before dispatch, read the goal, repo rules, and acceptance checks. Identify gaps that change
  implementation, scope, or verification. Answer what the repository already establishes.
  Ask the user about the remaining decisions via the lead session's interactive question tool.
  Give options with concrete effects. Dispatch independent work while answers are pending.
- Preserve existing behavior during redesigns. Resolve conflicting requirements in the
  handoff before relaunching. If a worker cannot run a check, HEAD runs that check. Use
  `SWARM_BLOCKED` as the first report line when the environment prevents implementation.
- Split large panel rewrites into reviewable slices. Identify the existing helpers to
  reuse and inspect the first diff before assigning the rest.
- Workers report blockers as a final response with `SWARM_NEEDS_INPUT` on its first nonblank
  line, followed by numbered questions, progress, and the next step. The runner or HEAD saves
  the report and pauses the task in `needs_input`.
- Use `list_questions` or `swarm-board questions <project>` to find paused tasks. Read their
  full reports with `show_task`, deduplicate overlapping questions, and track which tasks
  need each answer. Ask in one interactive batch when possible. If the host has no
  interactive question tool, ask the same numbered questions in the main chat reply.
- After all blocking questions for a task are resolved, write a Markdown answer file with
  the question and confirmed answer, then run
  `swarm-board answer <project> <task> --answers <path>` for each affected task.
  This appends decisions to the handoff and returns the task to `ready`. Resume with the
  recorded checkout so the worker receives both the answers and prior progress.

## Register, launch, and hand over work

1. Reuse an existing task when it covers the work. For a new substantial task, write a
   Markdown handoff with the goal, base commit, file scope, and acceptance checks. Register it:
   `swarm-board add <project> <task> --title "<title>" --provider <claude|codex|antigravity> --model <model-id> --handoff <path>`.
   Before dispatch, run `swarm-board estimate <project> <task> --expected-turns <count>`.
   Count expected model requests, including tool round trips, and pass the same value to
   `run` or `body-report`. Use the rough estimate alongside provider checks. Cumulative
   job usage can exceed the session context size across many requests.
2. Register substantial lead work too. At milestones, save the worktree and branch, completed
   changes, verification, blockers, and next step with
   `swarm-board checkpoint <project> <task> --report <path>`. A direct lead task stays `ready`
   even when it has a checkpoint.
3. For a CLI BODY use `swarm-board run <project> <task> --checkout <path>`. The default is
   read-only. Add `--write` only for authorized edits in a separate linked worktree.
   The runner checks it can write to the checkout before launching a write task. A
   provider's own sandbox may still impose stricter restrictions.
   For a required Antigravity shell step, pass `--allow-agy-command "<exact command>"` only
   after the caller approves that exact command. Prefer native tools for ordinary file reads.
   For a native BODY, HEAD registers the task and tracks the native handle. Keep native BODY
   tasks ready and do not dispatch a second run for the same task while the handle is active.
   Give any writing BODY an isolated linked worktree. After it returns,
   save its short report with `swarm-board body-report <project> <task> --checkout <path> --report <path>`.
   Use the BODY's actual checkout. Reports can carry `SWARM_NEEDS_INPUT` just like CLI runs.
   CLI BODY usage is collected automatically. For native BODY, include only host-measured
   `--input-tokens` (including cache), `--output-tokens`, `--actual-model`, and `--actual-effort`
   when available. Add `--final-request-usage` for last-request counters. Use
   `swarm-board usage <project> <task>` to inspect estimate and actuals for each attempt.
4. For takeover, read the handoff and checkpoint, confirm the prior worker stopped, then inspect
   its checkout. For an interrupted runner still marked running, use
   `swarm-board recover <project> <task>` after confirming it stopped. To hand a ready or blocked
   task to another worker, use
   `swarm-board assign <project> <task> --provider <provider> --model <model-id>`.
5. A completed report puts work in `review`. After checking the actual changes and required
   verification, the lead uses `swarm-board review <project> <task>` to mark it done.

Keep secrets, private builds, and raw transcripts out of handoffs and checkpoints. Follow
project rules for file ownership, reviews, commits, and permissions.
