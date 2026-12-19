# Scoped review — Work Items changes made after the reviewed candidate (L3)

You are an independent code reviewer. Read-only: use `git show`, `git diff`, `git log` on commits in
`/home/hyjing/Code/intgral/intcad-client` (or the worktree `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`,
which is at `9d647860`); do not read uncommitted files, edit, build or run tests. No subagents.

## Context
IntCAD desktop (Rust, egui; web panel in TypeScript). The agent-first Work Items line (person hands a goal to
the in-app built-in Assistant; the Assistant works through Work Items tools; humans confirm, decide and accept)
was reviewed task-by-task and in final reviews up to candidate `bdcdd835`. PR #209 brought it into `develop`
(squash `658cb7e6`). After the reviewed candidate, the PR head gained commits that were **not** part of those
reviews — mostly answers to automated review comments on #209 — and one engine-pin change landed later.
Design references (read only what you need):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-11-agent-first-work-items-design.md` (§3.2
assistant delivery rule), `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`
(Task 11: in-app route, readiness, binding), `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/controller-rulings.md`.

## Review exactly these commits
1. `42d331b5` Evaluate a contribution's design when its session opens
2. `d035c322` Record the new dispatch.rs digest in SOURCES.tsv
3. `32829e37` Give the assistant an inspected item's instructions
4. `08ce724c` Keep window work and an opened contribution within the agent's folders
5. `c8707415` Scope window work by the request's own folders
6. `17d69128` (only `desktop/crates/project/src/work_items/check.rs`): volume method engine pin `bf8988db…` → `e8c576e…`

Also read the automated review comments on PR #209 (`gh pr view 209 -R intgral-ai/intcad-client --comments`
and `gh api repos/intgral-ai/intcad-client/pulls/209/comments`) and say whether each was answered correctly by
these commits or is still open.

## Floor (any breach is Blocking)
- The Assistant never weakens/removes requirements or chooses for the person; no close/deliver without
  app-measured passes or a person's waiver for the exact tree.
- Signed out, neither the Assistant nor the CLI writes tickets, goals or Work Items.
- Generic record-write hold and external-MCP hold stay on; Work Items tools only for the built-in agent bound
  to a goal (S1, #194). Assistant work is recorded only on the bound goal's copy; window work must not reach
  folders/projects outside what the request is entitled to.
- No Git terms, ids, paths or raw errors in normal UI text (details only collapsed/copyable).
- Changing the volume engine pin must not let old measured evidence silently count as current, nor make a
  pass unreachable; say what a goal measured under the old pin shows now.

## Output (≤ 50 lines)
Three lists: **Blocking** (floor breach, data loss, false statement, dead end — reachable without Git tools),
**Checklist** (P3), **Simpler** (clearly simpler alternatives). Each item: commit, file:line, the reachable
scenario, and why. Then one line per automated comment (answered / open). End with a one-line verdict.
