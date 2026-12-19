# Cleanup inventory — Work Items agent-first delivery (issues #154/#204, PRs #266/#268/#273, docs #69)

> **Controller note (2026-12-15):** `~/.cache/opencode-r1` … `opencode-r3` were made by the release agent (R1/R3); they are **not ours** — do not reclaim them here. Only `opencode-r4`/`opencode-r5` are this task's caches.

Read-only inventory as of 2026-12-16 05:4x UTC (local Dec 15 ~23:4x). Nothing was deleted, stopped or moved.
Scope: only this task's resources. **Not ours** (not judged): 51 other worktrees, 2 other build targets (`3814f67e23497c6ab1a9ecf0` 20G, `c9553952c7585de46ad9f91d` 21G), other VMs/targets/caches.

## Worktrees

| Path | Size | State | Branch / SHA | On origin? | Needed until |
|---|---|---|---|---|---|
| `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first` | 186M | clean (0 changed; 2 ignored), detached | detached `9d647860` | yes (`origin/develop` + many branches) | `--source` identity of the 4 acceptance VMs (`3404b11b3e72`); until blind run + INT-1549 verdict; VM harness meta pins this source_root and `dirty_count:0` |
| `/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin` | 64M | clean, 0 ignored | `fix/work-items-ready-pin` `e9c55f28` | yes (`origin/fix/work-items-ready-pin`, also on mergify queue) | until PR #266 merges (currently OPEN) |
| `/home/hyjing/Code/intgral/.worktrees/client-154-goal-status` | 64M | clean, 0 ignored | `fix/work-items-goal-status-while-working` `9a4d8a29` | yes (`origin/fix/work-items-goal-status-while-working`) | until PR #273 merges (currently OPEN) |
| `/home/hyjing/Code/intgral/.worktrees/client-204-r5-src` | 64M | clean, 0 ignored, detached | detached `2a16c393` (PR #268 merge commit) | yes (`origin/develop`; PR #268 MERGED 2026-12-15T23:55Z) | source of R5 build VM `f3ad25d65058-r5-build`; until R5 is built |
| `/home/hyjing/Code/intgral/.worktrees/client-204-r5-control` | 3.5M | clean, 0 ignored, detached, no `desktop/` | detached `288df223` | yes (`origin/main`, etc.) | R5 control checkout; until R5 build/handoff complete |
| `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items` | 1.8M | clean (1 ignored, no `desktop/`) | `docs/work-items-implementation` `041ba7cf` | yes in intcad-doc (`origin/docs/work-items-implementation`) | until docs PR #69 merges (currently OPEN) |

## VMs (libvirt / harness state)

All are **running** (qemu processes live), libvirt domains exist, no `autostart` checked; VM disk actual size via `qemu-img info -U` (backing chain golden images not counted below).

| VM | State | dir `du -sh` | disk actual (virtual) | source_root / commit | Needed until |
|---|---|---|---|---|---|
| `intcad-e2e-client-154-agent-first-3404b11b3e72-b4lnx-blind` | running | 1.4G | 1.38 GiB (24 GiB) | client-154-agent-first `9d647860` | blind run + INT-1549 verdict |
| `intcad-win-client-154-agent-first-3404b11b3e72-b4win-blind` | running | 25G | 24.50 GiB (64 GiB) | client-154-agent-first `9d647860` | blind run + INT-1549 verdict |
| `intcad-e2e-client-154-agent-first-3404b11b3e72-p4-lnx-eng` | running | 1.5G | 1.47 GiB (24 GiB) | client-154-agent-first `9d647860` | until acceptance evidence frozen / p4 done |
| `intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng` | running | 22G | 21.62 GiB (64 GiB) | client-154-agent-first `9d647860` | until acceptance evidence frozen / p4 done |
| `intcad-win-client-204-r5-src-f3ad25d65058-r5-build` | running (active R5 build) | 15G | disk 13.77 GiB + build.qcow2 0.31 GiB | client-204-r5-src `2a16c393` | until R5 is built |

Harness state under `~/.local/state/intcad-e2e/`:
- `vms/` dirs (2 Linux above) counted in VM dir sizes; `windows/vms/` dirs (3 above) counted in VM dir sizes. `ports/` holds locks for the 2 Linux VMs.
- `runs/`: `intcad-e2e-client-154-agent-first-...-b4lnx-blind` 14M; `...-p4-lnx-eng` 82M; `windows/runs/intcad-win-client-154-...-b4win-blind` 12M; `...-p4-win-eng` 93M (total ~201M, plus 4 `.latest` files 4K each). No `runs` dir exists for the R5 build VM. Run outputs are acceptance/blind evidence: keep until copied/frozen.
- Harness task tokens for `clean` (own task only): `b4lnx-blind`, `b4win-blind`, `p4-lnx-eng`, `p4-win-eng` (source `client-154-agent-first`), `r5-build` (source `client-204-r5-src`).

## Scratch caches (`~/.cache/opencode-r*`)

| Cache | Size | State / contents | Needed until |
|---|---|---|---|
| `~/.cache/opencode-r1` | 17G | old R1 scratch (pkg 6.2G, build-tmp 5.6G, flatpak-home 3.2G, agent 838M, payload 580M, source 64M, logs/scripts/state) | free — superseded by R4/R5; no writer seen |
| `~/.cache/opencode-r2` | 2.2G | old R2 scratch (agent 906M, msi 759M, transfer 242M, out 150M, payload 129M, evidence 56M) | free — superseded |
| `~/.cache/opencode-r3` | 4.1G | old R3 scratch (evidence 1.2G, agent 906M, msi 759M, payload 512M, transfer 326M, out 299M, v013 156M, source 64M) | free — superseded (evidence here may duplicate `.dev` evidence; check before deleting) |
| `~/.cache/opencode-r4` | 6.6G | R4 build scratch (pkg 2.4G, agent 1.8G, payload 1.1G, msi 759M, transfer 235M, dl 232M, out 150M, source 64M, state 4.3M, scripts-linux 76K, scripts-win 72K, empty `scripts/`) | `scripts-linux` / `scripts-win` until R5 is built (R5 has newer copies under r5/scripts-*); rest free after R4 artifacts/evidence accepted |
| `~/.cache/opencode-r5` | 232M | active R5 scratch (dl 232M, logs/state 40K, scripts-linux/scripts-win 72K each, empty evidence/transfer) | until R5 is built/handed off |

Total caches ≈ 30.1G.

## Build targets (`/home/hyjing/Code/intgral/.cache/targets/`)

| Target dir | Size | Belongs to | Needed until |
|---|---|---|---|
| `5ba5eafec8b26122e63f9492` | 23G | `client-154-ready-pin` (from `build-env printenv CARGO_TARGET_DIR`) | until #266 merges / no more review fixes |
| `e7f375d258e1cb14a1716a00` | 16G | `client-154-goal-status` | until #273 merges / no more review fixes |
| `fcb1c60cde44b6fdc0ed9444` | absent | `client-154-agent-first` (computed path, dir does not exist) | n/a — already gone |
| `76233477f512cd7489803c8c` | absent | `client-204-r5-src` (computed path, dir does not exist) | n/a — already gone |

Ours present: 2 targets, 39G. (`client-204-r5-control` and `doc-69-work-items` have no `desktop/` / no target.)

## Evidence (must be kept — not reclaimable)

| Path | Size | Notes |
|---|---|---|
| `/home/hyjing/Code/intgral/.dev/work-items-agent-first` | 211M | briefs, plans, `evidence/` 210M (logs, tarballs, p4 etc.), `p4-prep` 376K |
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence` | 137M | actions evidence, diffs, downloads 72M |
| `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal` | 2.2G | three commit dirs: `9d647860` 1.4G (Docker/Linux+Windows packages), `95ec4065` 608M (Linux+Windows), `8d701baa` 224M (Windows R3) |

Evidence total ≈ 2.55G. Keep all; never counted as reclaimable.

## Reclaim when (order per AGENTS.md)

1. **Immediately free (low risk):** old caches `opencode-r1`, `opencode-r2`, `opencode-r3` (~23.3G) after a quick check that `r3/evidence` is duplicated in `.dev/work-items-agent-first/evidence`.
2. **After R4/R5 artifacts accepted:** remainder of `opencode-r4` (~6.5G; keep `scripts-linux`/`scripts-win` until R5 build finishes — they are 148K, negligible), then after R5 build/handoff `opencode-r5` (~232M) and the R5 build VM:
   - harness `clean` for own task `r5-build` with source `client-204-r5-src`, then remove `client-204-r5-src` worktree (`git worktree remove`, branch kept), and `client-204-r5-control` once no R5 control process needs it. Order: VM clean → worktree remove (no build target exists).
3. **After PR #266 merges:** `client-154-ready-pin`: run `direnv exec . build-env cargo clean` in `<worktree>/desktop` (frees target `5ba5eafe…`, 23G) **before** `git -C <repo> worktree remove /home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`; keep branch.
4. **After PR #273 merges:** `client-154-goal-status`: same order — `build-env cargo clean` (target `e7f375d2…`, 16G) then `git worktree remove`; keep branch.
5. **After PR #69 (docs) merges:** `git -C intcad-doc worktree remove /home/hyjing/Code/intgral/.worktrees/doc-69-work-items`; keep branch.
6. **After blind run + INT-1549 verdict (and acceptance evidence copied/frozen):** harness `clean` each own task (`b4lnx-blind`, `b4win-blind`, `p4-lnx-eng`, `p4-win-eng`) with source `client-154-agent-first`, which tears down the 4 VMs and their disks; archive/keep `runs/` output or remove it after evidence is in `.dev`; only then remove `client-154-agent-first` worktree (`git worktree remove`; note its gitdir name in the main repo is `intcad-client-work-items-t2fix`, detached HEAD, no target dir). Do not remove that worktree while any VM or rerun still uses it as `--source`/source_root.
7. Never delete or edit the three evidence directories.

## Totals

- Reclaimable when all conditions are met: **≈ 134.7G** (VMs ~65G dir du / ~63G qcow actual; worktrees 0.38G; targets 39G; caches 30.1G; harness runs 0.2G).
- Free right now without any dependency: ~23.3G (r1–r3 caches). Conditional on PR/R5 merge/build: ~30G worktrees+targets; conditional on R5 built: ~15G VM + r4/r5 caches ~6.8G; conditional on blind run/verdict: ~50G VMs+worktree+harness runs.
- Kept evidence: ~2.55G.
- Ambiguous: `opencode-r4/scripts` is an empty leftover dir; exact task-token strings for harness `clean` inferred from VM names (`b4lnx-blind`, `b4win-blind`, `p4-lnx-eng`, `p4-win-eng`, `r5-build`) — verify with harness status before `clean`. `client-204-r4-*` worktrees do not exist.
