---
name: swarm-board-workflow
description: Use Swarm Board to find active work, preflight a delegation, gather worker questions, record confirmed answers, save checkpoints, or resume handoffs across Claude Code, Codex, and Antigravity.
---

# Swarm Board workflow

Swarm Board is the shared, project-scoped task store. Use its MCP tools for reading and the
`swarm-board` CLI for board changes. The active Git checkout or worktree normally selects
the project automatically.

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
- Workers report blockers as a final response with `SWARM_NEEDS_INPUT` on its first nonblank
  line, followed by numbered questions, progress, and the next step. The runner saves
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
2. Register substantial lead work too. At milestones, save the worktree and branch, completed
   changes, verification, blockers, and next step with
   `swarm-board checkpoint <project> <task> --report <path>`. A direct lead task stays `ready`
   even when it has a checkpoint.
3. If delegating, use `swarm-board run <project> <task> --checkout <path>`. The default is
   read-only. Add `--write` only for authorized edits in a separate linked worktree.
   For a required Antigravity shell step, pass `--allow-agy-command "<exact command>"` only
   after the caller approves that exact command. Prefer native tools for ordinary file reads.
4. For takeover, read the handoff and checkpoint, confirm the prior worker stopped, then inspect
   its checkout. For an interrupted runner still marked running, use
   `swarm-board recover <project> <task>` after confirming it stopped. To hand a ready or blocked
   task to another worker, use
   `swarm-board assign <project> <task> --provider <provider> --model <model-id>`.
5. A completed runner report puts work in `review`. After checking the actual changes and required
   verification, the lead uses `swarm-board review <project> <task>` to mark it done.

Keep secrets, private builds, and raw transcripts out of handoffs and checkpoints. Follow
project rules for file ownership, reviews, commits, and permissions.
