# Cleanup inventory — 2026-12-14 ~00:25 UTC (read-only, DeepSeek ses_d8e14fd67ffe3mznozS3IK9mkF)

All six Work Items worktrees are linked worktrees of `/home/hyjing/Code/intgral/intcad-client/.git`;
0 tracked changes, 0 untracked files. Removing a worktree keeps its branches (shared `.git`).

| Worktree | Size | HEAD | Plan |
|---|---|---|---|
| intcad-client-wi-botfix | 61M | feat/work-items-w11-fix @294f4c5b | remove after #101 is in develop |
| intcad-client-wi-p2t3 | 179M (target/ 119M) | feat/work-items-f6 @43c57e2e | remove after #101 is in develop |
| intcad-client-wi-r17c | 58M | sync/… @da21c3d6 | remove after #101 is in develop |
| intcad-client-work-items | 58M (.superpowers/ 92K) | feat/work-items-91 @76ad7a91 | check .superpowers notes, then remove |
| intcad-client-work-items-actions | 61M | @294f4c5b | e2e source of l99 / w99 — remove after those VMs are stopped/cleaned |
| intcad-client-work-items-t2fix | 184M | @ec5e660a | KEEP (Plan 3 in progress) |

Build caches: `.dev/work-items-actions-target` 122G (#145 suite; reclaim after #101 is in develop
and no #145 rerun is needed); `.dev/work-items-client-target` 99G (IN USE by t2fix — keep until Plan 3/4 done).
E2E builds: work-items-actions Linux 2.4G / Windows 3.2G (current candidates); stale: work-items-6da8
1.1G+456M, wi-verify 265M, desktop-cc3763 260M+226M, int1527-accept 922M, client-014-joint 532M+462M
(client-014-* and int1527 belong to other work — owner check). Runs: l99 399M, w99 1.3G (keep evidence).
VMs: only l99 and w99 running for Work Items.

Unique local branches (not in 294f4c5b nor a known remote ref) — kept in `.git`, not deleted by
worktree removal: botfix (botfix, f3, h176, r19, r20, r21, r24, integration/trial-1/5/6/7), p2t3
(f2, r22, r23, rehearsal/p2t3-foundation, integration/trial-4), r17c (f4, r17b, r17c, r25,
integration/trial-2), t2fix (wip/work-items-t2-fix). Branch deletion is a separate decision.

## Done 2026-12-14 ~00:45 UTC (after #101 → develop `4d7eeb3`, tree = tested `294f4c5`)

- Worktrees removed with `git worktree remove` (all clean; branches kept in `.git`):
  wi-botfix (61M), wi-p2t3 (179M), wi-r17c (58M), work-items (58M; its `.superpowers/sdd`
  notes copied first to `archived-worktree-notes/intcad-client-work-items/`), work-items-actions
  (61M).
- E2E VMs l99 (1.2G disk) and w99 (28G disk): `stop` then `clean` (VM + diff disk removed;
  golden images and evidence kept: `runs/…-l99/`, `windows/runs/…-w99/`).
- `.dev/work-items-actions-target` (122G cargo build cache; referenced only by #145 evidence
  scripts; `cargo clean` refused for lack of CACHEDIR.TAG; contents checked = cargo output) and
  its `/tmp/opencode` symlink removed.
- Reclaimed ≈ 151.6G. Kept: t2fix worktree + `.dev/work-items-client-target` (99G, in use);
  e2e artifacts for 294f4c5 (Linux 2.4G, Windows 3.2G — candidate evidence, remove at close-out);
  evidence run dirs; unique local branches (list above).

## Added 2026-12-14 (Plan 3 parallel line) — remove at close-out
- Worktree `intcad-client-work-items-t11pre` (branch `feat/work-items-p3-enablement-pre`) and its
  target `.dev/work-items-t11pre-target` (reflink copy of the client target; shares extents).


## Removed 2026-12-14 — t11pre cleanup (subagent report)
- Removed worktree `intcad-client-work-items-t11pre` HEAD `f4e9b9b9` via
  `git -C ...intcad-client-work-items-t2fix worktree remove` (clean status, ancestor of
  `bdcdd835`, stash count 0, no untracked/ignored paths, no `.opencode`).
- Removed `.dev/work-items-t11pre-target` (verified exact path, not a symlink, no proc holders).
- Kept: branch `feat/work-items-p3-enablement-pre`; no files needed copying to
  `.dev/work-items-agent-first/evidence/t11pre-kept/` (empty).
- Bytes: apparent `du -sb` 60,467,201 (worktree) + 105,814,523,495 (target) = 105,874,990,696;
  actual disk freed per `df` ~15 GiB because the target was a reflink copy sharing extents
  with the client target. `git worktree prune --dry-run` reports nothing to prune.

## Worktree move (12-14, evening)
- Moved: `intcad-client-work-items-t2fix` → `.worktrees/client-154-agent-first` (branch kept, clean).
- Removed: VMs `intcad-e2e-…t2fix-4e60146697e6-p4-ln` (~0.9G) and `intcad-win-…-p4-wi` (~22G), evidence kept;
  e2e Cargo caches `cache/cargo/…t2fix-4e60146697e6` (Linux 5.1 GB, Windows 5.1 GB apparent; reflinked).
- Kept until final cleanup: `builds/…t2fix-4e60146697e6` (Linux 1.4G, Windows 1.2G, tested bytes),
  runs evidence (65M + 103M), `extras/` (568M), `.dev/work-items-client-target`.
