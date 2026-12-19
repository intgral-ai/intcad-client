# Task A — build `intcad-cli` at the candidate for Linux and Windows and put it in both guests

First read `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/agent-setup-common.md` fully.

## Steps
1. Check the worktree is at `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818` and clean.
2. **Linux build** — the same way the harness builds the app, but for the CLI. Read
   `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e` around `BUILD_TARGET=` (≈ line 67) and the
   `podman run` build (≈ lines 470–490) to get the exact builder image, mounts, `guest_cargo_root` and
   the build target dir for this source (`~/.local/state/intcad-e2e/cache/cargo/intcad-client-work-items-t2fix-4e60146697e6`).
   Run the same `podman run` with `cargo build --locked --release -p solidcraft-cli --bin intcad-cli`
   (package `solidcraft-cli`, binary `intcad-cli`) and the three build env vars. Reuse that target dir
   (it already holds this commit's dependencies); do not create another target.
3. **Windows build** — read `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e-win` (≈ lines 60–90 for
   `STATE`/`BUILD_TARGET`/`CARGO_ROOT`, ≈ 517–556 for the `cargo xwin build`). Run the same command with
   the same env (`XWIN_CACHE_DIR`, `CARGO_TARGET_DIR`, `CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS`,
   the three build env vars) but `-p solidcraft-cli --bin intcad-cli`, from the same `CARGO_ROOT`,
   reusing the harness's Windows target dir for this source.
   Builds can take many minutes; run each with a generous timeout (or in the background and wait for it).
4. Copy the two binaries to `/home/hyjing/.local/state/intcad-e2e/extras/bdcdd835/linux/intcad-cli` and
   `/home/hyjing/.local/state/intcad-e2e/extras/bdcdd835/windows/intcad-cli.exe`, and write `SHA256SUMS`
   there.
5. **Deploy**:
   - Linux guest: `~/.local/bin/intcad-cli` (mode 755; create the folder if missing).
   - Windows guest: `C:\Users\intcad\.local\bin\intcad-cli.exe` (create the folder if missing).
6. **Verify in each guest**: the guest-side SHA-256 equals the host file's; `intcad-cli --version` (and
   `intcad-cli --help | head`) runs. On Windows use `Get-FileHash -Algorithm SHA256` and
   `& "$env:USERPROFILE\.local\bin\intcad-cli.exe" --version`. Do not run any other `intcad-cli`
   subcommand (in particular nothing that writes, signs in, or connects to the app).
7. Log everything to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4-intcad-cli-bdcdd835.log`
   (first line SHA, last line `EXIT=<n>`), and confirm the worktree is still clean at the end.

Return: the two host hashes, the guest hash match per platform, the `--version` output per platform,
the log path, and `Simpler alternatives:`.
