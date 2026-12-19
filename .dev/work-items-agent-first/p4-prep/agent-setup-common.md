# Plan 4 — in-guest assistant setup: shared facts and rules (read fully)

You are an operations helper on a Linux host (NixOS, zsh). You have no earlier context; everything you
need is here and in your task file. Work only on what your task file names, then return.

## Why
IntCAD (a desktop CAD app, internal binary name `solidcraft`) is under acceptance in two local test VMs.
Its in-app Assistant talks to an external ACP agent (here: OpenCode, started by the app as
`opencode acp`) and gives that agent the CAD tools through `intcad-cli mcp --connect` (the app finds
`intcad-cli` next to its own exe, else in the search dirs below). The VMs currently have neither, so the
Assistant shows "No agent found". Your job makes both available **without touching the running app**.

## Fixed facts
- Candidate commit: `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818` (short `bdcdd835`).
- Source worktree (read-only for you): `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
  (Cargo workspace root is its `desktop/` folder). It must stay clean: `git status --porcelain` empty
  before and after. Never commit, checkout, stash or edit anything in it.
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e` (Linux) — scripts under
  `/home/hyjing/Code/intgral/.dev/e2e/` (`bin/intcad-e2e`, `bin/intcad-e2e-win`). **Read them, never
  edit them.** Global options go before the subcommand:
  - Linux VM: `L=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --task p4-lnx-eng)`
  - Windows VM: `W=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --platform windows --task p4-win-eng)`
  - Run a guest command: `"${L[@]}" ssh '<bash cmd>'` (guest user `intcad`, Ubuntu 24.04, XFCE);
    `"${W[@]}" ssh '<PowerShell cmd>'` (guest user `intcad`, Windows 11, default shell PowerShell).
    The first stdout line may be a harness banner (`intcad-e2e: qemu-img version …`); ignore it.
  - For copying files you may use plain `scp`/`ssh` with the SSH port and key the harness uses (read
    `ssh_guest`/`scp_to_guest`/`meta_get` in the scripts and the VM meta files under
    `~/.local/state/intcad-e2e/…`). Linux VM SSH port 23028, Windows VM SSH port 25164 (verify from meta).
- Where the app looks for programs (from its source, `agent_chat/discover.rs`): the process PATH, then
  `$HOME/.local/bin`, `$HOME/.opencode/bin`, `$HOME/bin`, … (Windows: `%USERPROFILE%\.local\bin`,
  `%USERPROFILE%\.opencode\bin`, `%APPDATA%\npm`, …). OpenCode is looked for as `opencode`
  (`opencode.exe` on Windows) and started with the single argument `acp`. `intcad-cli` is looked for as
  `intcad-cli` (`intcad-cli.exe`).
- Build env that every IntCAD build of this candidate used (export exactly these three):
  `INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01M8205E95ZKPY42WNT66T30D9`,
  `INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://poetic-pencil-17-staging.authkit.app`,
  `INTCAD_PRODUCT_HTTPS_ORIGIN=https://api-staging-aa070348.up.railway.app`.

## Hard rules
- The app is running in both VMs and the owner may be signing in right now. Do **not** stop, restart,
  redeploy or click/type in the app; do not run `run`, `accept`, `up`, `stop`, `clean`, `click`, `key`,
  `type`, `drag`, `control` harness subcommands. Only `ssh` (and `status` for reading paths).
- Do not touch any other VM, worktree, Cargo target or build directory than the ones named in your
  task file. Do not delete anything outside the files you create. No global installs on the host.
- Secrets: a plan API key is in `/home/hyjing/.local/state/intcad-e2e/secrets/opendesign.key` (mode
  600). Never print it, echo it, pass it on a command line, or write it into any log, evidence file or
  your reply. Copy it only by file transfer (stdin redirection or scp) and keep it owner-only in the guest.
- One inference request at most per VM for the smoke test; if it fails with a quota/billing/auth error,
  stop and report — never switch to another provider and never retry in a loop.
- Logs: each log's first line is the candidate SHA (`git -C <worktree> rev-parse HEAD`), last line
  `EXIT=<n>` of the overall step. Put logs in
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/`.
- No subagents. Keep your reply under 15 lines: what was done, hashes/versions, log paths, anything
  unexpected, then `Simpler alternatives:` (one line, or "none").
