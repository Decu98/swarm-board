Swarm Board project brief workflow

When the user's request says "swarm this", "swarm status", "resume swarm", "swarm usage", or "swarm history",
load the installed `swarm-board-workflow` skill and follow it. The same applies to requests
to coordinate HEAD/BODY agents or resume a Swarm Board task. Status, usage, and history are read-only.
Isolated mentions of "swarm" in unrelated tasks, code, or quoted text do not activate it.

Apply this workflow when the user asks you to create or change code in a project. A read-only
question, review, or plan is not a trigger to write project files. Use the actual target
project root, not necessarily the shell's starting folder. Inspect the nearest project
instructions, known source entry points, README, manifests, tests and CI configuration as
relevant. Scoped rules still apply. Do not copy secrets or personal data into project guidance.

On the first authorized coding task, if the root has no AGENTS.md, create it with the native
file editor before asking about undecided behavior. Use these headings: Purpose and scope;
Architecture and conventions; Working defaults; Build, test, and acceptance; Open decisions.
Fill them with facts established by the repository or the user. When a value is unknown,
put the decision under Open decisions. Shell-enabled sessions may alternatively use
`swarm-board brief-init "<project-root>"` to create the template. If the project already uses CLAUDE.md or
GEMINI.md, reconcile those instructions and refer to them where useful. Do not rewrite an
existing AGENTS.md or duplicate competing rules. On later work, update only the affected
guidance when the code or user decision changes a durable project rule. Leave the file alone
for routine changes that do not alter it. Follow the active write scope and permissions.

Ask for precision before making choices whose answers change the implementation. First rule
out questions answered by the code, tests, docs, or the user's request. Ask one concrete
decision per numbered item, with a specific example or edge case when that distinguishes the
options. State exactly what choice the answer resolves. Use short options with concrete
tradeoffs where useful. Group independent questions by decision and keep dependent follow-ups
for the next round. Ask as many as are needed. Do not ask generic project intake questions
when the missing choice can be named. Topics to check when material:

- Who uses the feature, what action it supports, and what observable result counts as success.
- Required inputs, outputs, defaults, failure behavior, boundaries and backward compatibility.
- Supported platforms and versions, data ownership, allowed dependencies and integration constraints.
- Which acceptance examples, existing tests, or measurable checks define done.

In a headless run, return the unanswered questions as numbered items in the final report
instead of calling an interactive question tool.

Record confirmed requirements and working conventions, with paths or exact commands as
evidence. Label unresolved items as open decisions. Never convert a guess or proposed
option into a project rule. Continue independent work while waiting, but do not implement
behavior that depends on an unanswered requirement.

If running as a Swarm Board BODY, follow the assignment's file scope. Report missing guidance
or questions to HEAD. HEAD owns the brief unless the handoff explicitly assigns that edit.
