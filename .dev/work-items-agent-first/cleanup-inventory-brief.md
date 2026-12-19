# Cleanup inventory (read-only) — Work Items delivery, completion condition 6

You list resources; you **delete, stop, move or edit nothing** (no `rm`, `cargo clean`, `git worktree remove`,
`virsh destroy/undefine`, harness `stop/clean/down`, no commits). No subagents, no push. You have no earlier context.
Read `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (sections on worktrees, build targets and the end-of-task cleanup
rules) first.

## Scope — only resources of this task (Work Items agent-first delivery, issues #154/#204, PRs #266/#268/#273, docs #69)
Name patterns that belong to it: worktrees under `/home/hyjing/Code/intgral/.worktrees/` named `client-154-*`,
`client-204-r4-*`/`client-204-r5-*`, `doc-69-*`; VMs whose libvirt name contains `client-154-agent-first` or
`client-204-r5-src`; scratch caches `~/.cache/opencode-r1` … `~/.cache/opencode-r5`; build targets under
`/home/hyjing/Code/intgral/.cache/targets/` that belong to those worktrees (`cd <worktree>/desktop && direnv exec .
build-env printenv CARGO_TARGET_DIR`); evidence under `/home/hyjing/Code/intgral/.dev/work-items-agent-first/`,
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`, `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/`;
harness state under `~/.local/state/intcad-e2e/{vms,runs,windows/vms,windows/runs}/` for those VMs. **Do not list or
judge** anything else (other `client-204-*` release worktrees, `int1501-*`, `int1527-*`, `client-014-*` VMs, other
targets): those belong to other tasks — at most count them in one line as "not ours".

## For each resource
Path/name, size (`du -sh`; VM disk via `qemu-img info --backing-chain` actual size), state (running / clean / dirty /
branch + SHA + whether that SHA is on `origin`), what still needs it (e.g. `client-154-agent-first` is the harness
`--source` identity of the four acceptance VMs; `client-154-ready-pin` until #266 merges; `client-154-goal-status` until
#273 merges; `client-204-r5-*` and `~/.cache/opencode-r4/scripts-*` until R5 is built; acceptance VMs until the blind run
and INT-1549 verdict; evidence must be kept), and the exact safe reclaim order when it is free (per AGENTS.md:
`build-env cargo clean` before `git worktree remove`; harness `clean` only for our own task names).

## Output
Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/cleanup-inventory.md` (a table + a short "reclaim when"
list + total reclaimable size) and return ≤ 10 lines: totals, anything ambiguous you could not attribute, and
`Simpler alternatives:`.
