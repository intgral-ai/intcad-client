# Brief R5: rehearsal packages (Linux .deb + tar.gz, Windows MSI) from develop <R5_SHA> — repeat of R4

English in code, comments, commits. Commit nothing to any repository. No push, PR, merge, workflow dispatch, GitHub
workflow runs, or subagents. Read `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (local build/E2E rules) first.

## What this is
R4 (`/home/hyjing/Code/intgral/.dev/release-builtin-agent/brief-R4-rehearsal.md`, read it fully — purpose, authority,
recipe, order, hand-off and report rules all apply unchanged) built rehearsal packages from develop 95ec4065. Two
fixes have since merged into develop (Work Items readiness id stays stable; chat sending held during a hand-off). R5
repeats R4 for the new source. **Reuse R4's working scripts**, do not re-derive them from R1/R3:
copy `~/.cache/opencode-r4/scripts-linux/` → `~/.cache/opencode-r5/scripts-linux/` and
`~/.cache/opencode-r4/scripts-win/` → `~/.cache/opencode-r5/scripts-win/` (file names may stay; the constants live in
`r4common.py` lines 17–32 of each copy, and `grep -rn 'opencode-r4\|95ec4065\|288df223' ~/.cache/opencode-r5/scripts-*`
finds the rest), and change **only** the constants:

| Constant | R4 | R5 |
|---|---|---|
| Source commit | `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82` | `<R5_SHA>` (verify) |
| Source tree | `5552a618f15e40dce85e92f875084864f65e2365` | `<R5_TREE>` (verify with `git rev-parse <sha>^{tree}`) |
| `SOURCE_DATE_EPOCH` | 1797347099 | `git show -s --format=%ct <R5_SHA>` |
| Control (Client `origin/main`) | `288df223…` | **`288df2232939936a395aede9cedec58273bc52c8` (same as R4)** — controller ruling 2026-12-15: `origin/main` moved to `3529386f` (#264, #267, #271, #275, #280 change the release recipe and its tests, not the app); R5 only rehearses the app from `develop` for acceptance, so it keeps R4's proven recipe; record that `origin/main` was `3529386f` |
| Roots / scratch | `~/.cache/opencode-r4/` | `~/.cache/opencode-r5/` |
| Rehearsal IDs | `9900000000 4x` (`…41/42/43/45`) | `9900000000 5x` (`…51/52/53/55`) |
| `SOLIDCRAFT_GIT_REVISION_OVERRIDE` | 95ec4065… | `<R5_SHA>` |

R5 needs its own release state/binding (the exported tree must equal the binding's tree); make one R5 state both lanes
use, with the real R5 Linux payload facts for the MSI cross-check (as R4 did). Never modify `~/.cache/opencode-r1..r4`.

## Worktrees and VM (yours only)
- `git -C /home/hyjing/Code/intgral/intcad-client worktree add --detach /home/hyjing/Code/intgral/.worktrees/client-204-r5-control <control sha>`
- `git -C /home/hyjing/Code/intgral/intcad-client worktree add --detach /home/hyjing/Code/intgral/.worktrees/client-204-r5-src <R5_SHA>`
- Windows build VM: `"$E" --source /home/hyjing/Code/intgral/.worktrees/client-204-r5-src --platform windows --task r5-build up`
  (harness verbs `up/status/ssh/copy/stop/clean` for task `r5-build` **only**). Resources as R4 (8 cores; 16 GiB if free
  memory ≥ 30 GiB, else 12 GiB; 32 GiB pagefile). Provision with R4's `provision-build.ps1` / `vs-install.ps1`. Other VMs
  (`p4-*`, `b4*`) are acceptance machines in use: never touch them.

## Order, hand-off, cleanup
Exactly R4's steps 1–6 (Linux lane first; Windows desktop compile only after the Linux desktop compile finished; never
two desktop compiles at once). This time **run the Windows agent smoke** if the build VM can (R4 recorded it NOT_RUN);
otherwise record why again. Hand-off directory
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/<R5_SHA>/` with `.deb`, `.tar.gz`, `.msi`, one
`SHA256SUMS` (`sha256sum -c` passes), `README.md` (R4 format), `WINDOWS.md`, `evidence/`. Record per package: bytes,
SHA-256, source/control commits, tool lock digest, installed-binary hashes (`intcad`, `intcad.exe`), agent summary, and
every difference from the protected recipe and from R4. After the MSI is copied out and checked:
`"$E" … --task r5-build clean`; keep `~/.cache/opencode-r5/`; leave both worktrees clean.

## Report (≤ 25 lines)
Packages table (name, bytes, SHA-256), installed-binary hashes, check results, differences from the recipe and from R4,
time per step, disk used, anything not run or failed, and `Simpler alternatives:`.

## Two phases (controller, 2026-12-15)
- **Phase A — now, before `<R5_SHA>` exists:** create the control worktree at `288df223`; create
  `client-204-r5-src` detached at the current `origin/develop` (it is moved to `<R5_SHA>` in phase B with
  `git -C … checkout --detach <R5_SHA>` on a clean tree; the harness VM identity is the worktree path, not the commit);
  copy the R4 scripts to `~/.cache/opencode-r5/scripts-{linux,win}/` and change every constant **except** the source
  commit/tree/epoch (leave clearly marked `R5_SOURCE_*` placeholders); create the Windows build VM `r5-build` and fully
  provision it (R4 resources rule: free memory is ~26 GiB now → 12 GiB; 8 cores; 32 GiB pagefile; R4's
  `provision-build.ps1` / `vs-install.ps1`). Then **stop and report** (no source export, no compile).
- **Phase B — after the controller sends `<R5_SHA>`:** fill the source constants, move the source worktree, and do R4's
  steps 1 (export/state), 3, 4, 5, 6.
