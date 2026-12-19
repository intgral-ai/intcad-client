# Resume after host reboot (2026-12-15, owner rebooting for updates)

Ledger: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/review-followups.md` (latest entries at the end).

## State at shutdown
- Client `develop` = `2a16c393` (#268 merged). Owner decision A: 0.1.4 released only after #268, #266, #273 merge and
  R5 passes real-window acceptance on Linux + Windows (posted on #204).
- **#266** `fix/work-items-ready-pin` head `5b4a7d4a` (pushed, clean; worktree `.worktrees/client-154-ready-pin`). Final
  branch review done (changes addressed by 4a/4b). Pending: **scoped L3 re-check of 4a+4b** — was interrupted by the
  reboot; re-dispatch with `openai/gpt-6.3-astra#medium` (owner, after reboot) on the brief's last section
  (`p4fix-ready-pin-l3-3a-brief.md`, "Scoped L3 re-check — batches 4a + 4b"; old session `ses_d83f0d856ffeizoM10JL1tU8sO`
  can be continued). If it approves: check CI/bot threads, queue #266 (Mergify).
- **#273** `fix/work-items-goal-status-while-working` head `9a4d8a29` (pushed, clean; worktree
  `.worktrees/client-154-goal-status`). Final review: Approve. After #266 merges: merge develop again (regenerate
  `dist/`/inventory with `build.mjs --write --mastra …`, recompute `SOURCES.tsv`), full checks log, push, queue.
- **#268** merged; its worktree was reclaimed after the reboot (18.8 GiB).
- **Docs #69 sync 5** interrupted before any edit (worktree `.worktrees/doc-69-work-items` clean at `3170ba3`):
  re-dispatch with brief `doc69-sync5-brief.md` (DeepSeek `opendesign/deepseek-v4.1-flash-1214`; session
  `ses_d834a9932ffe18xk3HGFKR3GHx` can be continued).
- DeepSeek models: `opendesign/deepseek-v4.1-flash-1214` (no variants) → `opencode-go/deepseek-v4.1-flash#max` (1214) →
  `commandcode/deepseek/deepseek-v4.1-flash#max`; check `plan_usage` first (local rule: exclude ≥95 %, prefer the plan
  whose most-used limit resets soonest).
- Issues filed this round: #269, #272, #274 (closed by #273 on merge), #276, #277.

## Acceptance VMs (mine only)
`p4-lnx-eng`, `p4-win-eng` (`--platform windows`), `b4lnx-blind`, `b4win-blind` — saved with
`virsh -c qemu:///session managedsave <domain>` before the reboot (state incl. signed-in app kept on disk). After the
reboot: `virsh -c qemu:///session start <domain>` restores each; then `intcad-e2e … status`/`shot` to confirm. All four
use CommandCode (`deepseek/deepseek-v4.1-flash`) for the built-in Assistant. If sign-in dropped, regenerate sign-in
codes when R5 is installed (one batch for the owner).
Other running VMs (int1501-*, int1527-*) belong to other tasks — not touched.

## Next after the three PRs merge
Build R5 with `/home/hyjing/Code/intgral/.dev/release-builtin-agent/brief-R5-rehearsal.md` (fill `<R5_SHA>`/tree/epoch;
control = current `origin/main`), install via `p4-prep/provision-v2-brief.md`, rerun R2v2 on both platforms, then
R3v2/A02–A06/sign-out round, blind run, auditor pack (INT-1549).

## Models (owner, 2026-12-15 after the reboot)
- **Every seat that used Sol now uses `openai/gpt-6.3-astra#medium`:** task reviews, scoped re-reviews, final reviews,
  L3 checks, real-window engineering runners, blind runners and screenshot judgement in acceptance.
- DeepSeek work: `opendesign/deepseek-v4.1-flash-1214` → `opencode-go/deepseek-v4.1-flash#max` →
  `commandcode/deepseek/deepseek-v4.1-flash#max`, chosen with `plan_usage` (exclude any plan with a limit ≥ 95 %).
- The Assistant inside the VMs uses the CommandCode connection ("Using CommandCode", DeepSeek V4.1 Flash); the v2 briefs
  were updated from the old "Using OpenDesign GO Plus" label.

## Update (after the reboot, later the same night)
- #266 head `1f32099d` (batch 4c: exact post-save stamp, one verified `CopyTransition`, explicit-precondition advance;
  GREEN EXIT=0, pushed; both Codex threads resolved). Scoped L3 re-check 2 running (Astra 6.3,
  `ses_d83f0d856ffeizoM10JL1tU8sO`, brief `p4fix-ready-pin-l3-3a-brief.md` last section). If Approve: check new bot
- L3 re-check 2 → Request changes (blocked open_tab) → batch 4d running (brief `p4fix-ready-pin-fix4d-brief.md`).
  threads at 1f32099d, update the PR body verification table (rounds 4a `d9c3fb22→d20bc00b`, 4b `e34fbcf7→5b4a7d4a`,
  4c `cc0bc6d9→1f32099d`), queue.
- Worktrees reclaimed: client-154-handoff-hold, client-204-r4-control, client-204-r4-src.

## Update (2026-12-16 ~00:15 local)
- #268, #266 (`a71171ef`), #273 (`a79f3725`) all merged into develop. **R5_SHA = `a79f3725c69fa431e2faf90219a0fc9770993797`**.
- R5 phase B running (build agent `ses_d82ad2262ffeX6e1p7UTpyp26N`) → hand-off dir
  `.dev/release-builtin-agent/rehearsal/a79f3725c69fa431e2faf90219a0fc9770993797/`.
- Docs #69 sync 6 running (`ses_d834a9932ffe18xk3HGFKR3GHx`).
- Worktrees ready-pin and goal-status reclaimed. Next: install R5 per `p4-prep/provision-v2-brief.md` (incl. R5 notes) →
  one batch of sign-in links → R2v2 on both platforms (Astra 6.3 runners).

## Update (2026-12-16 ~12:35 CST)
- R5 installed on all four VMs (`provision-r5-{linux,windows}.md`); CommandCode connection restored on the two Linux VMs
  (p4-lnx-eng keyring rebuilt); all four signed in by the owner (credits 979).
- R2v2 running on both platforms (Astra 6.3): Linux `ses_d7fdf0adbffeKgTBRLXJKfsGrS`, Windows
  `ses_d7fdeeee7ffe2P32MraWxI7q3t` → evidence `evidence/p4/a79f3725…/{linux,windows}/r2v2-a01.md`.
- Next: gate (segments-v2-index.md "Gate before spending turns") → R3v2 → A02–A06 → sign-out round; blind run.
