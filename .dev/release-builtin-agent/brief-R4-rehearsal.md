# Brief R4: rehearsal packages (Linux .deb + tar.gz, Windows MSI) from develop 95ec4065 for Work Items acceptance

English in code, comments, commits. Commit nothing to any repository unless a script fix is unavoidable (then
commit locally in your own control worktree only). No push, PR, merge, workflow dispatch, GitHub workflow runs, or
subagents. Read `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (local build/E2E rules) first.

## Purpose and authority
The owner approved (2026-12-15) locally built rehearsal packages for the Work Items real-window acceptance
(`/home/hyjing/Code/intgral/.dev/work-items-agent-first/handoff-release-package-builtin-agent.md` §1, §2, §7). They
must follow the **release recipe**: same source commit, packaging code from Client `origin/main`, pinned tools from the
lock, the built-in agent built and checked by `build_agent`, desktop binaries built as release builds with the
production account configuration. Not signed, not published, not a release. The earlier rehearsals were made by
another agent: **R1** (Linux, develop 9d647860) and **R3** (Windows MSI, develop 8d701baa). You repeat them for the
new source, reusing their scripts.

## Inputs
- **Source:** Client `develop` `95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82`, tree
  `5552a618f15e40dce85e92f875084864f65e2365` (verify both). Commit time = `SOURCE_DATE_EPOCH` (read it with
  `git show -s --format=%ct`).
- **Control plane:** Client `origin/main` `288df2232939936a395aede9cedec58273bc52c8` (same as R3; verify it is still
  `origin/main`, else use the current head and record it). Create **your own** worktree from the main repo
  `/home/hyjing/Code/intgral/intcad-client`:
  `git -C /home/hyjing/Code/intgral/intcad-client worktree add --detach /home/hyjing/Code/intgral/.worktrees/client-204-r4-control 288df223…`
  and a source worktree for the harness identity / export:
  `git -C … worktree add --detach /home/hyjing/Code/intgral/.worktrees/client-204-r4-src 95ec4065…`.
- **Reference (read only, never modify or delete):** R1 scripts `~/.cache/opencode-r1/scripts/` (`r1common.py`, `prep.py`,
  `build_desktop.py/.sh`, `build_agent.py`, `payload.py`, `package.py`, `install_check.sh`, `handoff.py`) and logs; R1
  hand-off `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/9d647860361da0f3bded69f4e073897f864d9446/README.md`,
  `WINDOWS.md`; R3 drivers
  `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/8d701baa23adb15c493980ba419121341726355a/evidence/drivers/`
  and `WINDOWS-R3.md`; briefs `brief-R1-rehearsal-linux.md`, `brief-B4b-msi-dmg.md`, `design-release-run.md` in
  `/home/hyjing/Code/intgral/.dev/release-builtin-agent/`. Do not touch any `client-204-*` worktree other than your two,
  `~/.cache/opencode-r1|r2|r3`, or any VM other than the one you create.
- **Scratch:** `~/.cache/opencode-r4/` (the agent smoke refuses `/tmp`). Copy the R1 scripts to
  `~/.cache/opencode-r4/scripts-linux/` and the R3 drivers to `~/.cache/opencode-r4/scripts-win/`, then change only the
  constants: source commit/tree/epoch, control SHA, roots (`R4`), and the rehearsal IDs in **R4's own range**
  `9900000000 4x` (run `990000000041`, Linux artifact `…42`, admission/approval `…43`/`…45`). R4 needs its own rehearsal
  binding/release state (as R3 explains: `read_candidate` requires the exported tree to equal the binding's tree);
  make one R4 state that both lanes use, and this time use the **real R4 Linux payload facts** for the MSI cross-check
  (R3 had to use a placeholder).
- Production account values (public): `INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01M8205FBR6WS6BV934T7V0SSD`,
  `INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://cuddly-globe-52.authkit.app`,
  `INTCAD_PRODUCT_HTTPS_ORIGIN=https://api-production-02512b4a.up.railway.app`; `SOLIDCRAFT_RELEASE=1`,
  `SOLIDCRAFT_VERSION=0.1.4`, `SOLIDCRAFT_GIT_REVISION_OVERRIDE=95ec4065…`.

## Order (memory: the host has ~25 GiB free and many VMs; never run two desktop compiles at once)
1. **Prep:** worktrees, export the source (Git-object export, as R1/R3), R4 release state/binding.
2. **Windows build VM, in the background while step 3 runs:** create it with the E2E harness, your own task only:
   `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e; "$E" --source /home/hyjing/Code/intgral/.worktrees/client-204-r4-src --platform windows --task r4-build up`,
   then give it the resources R3 gave its build VM if the host allows (R3: 8 cores, 16 GiB, 32 GiB pagefile; see
   `~/.cache/opencode-r3/state/build-domain.xml`; use 12 GiB if free memory is below 30 GiB) and provision it with R3's
   `provision-build.ps1` / `vs-install.ps1` (same tool versions: VS Build Tools 2026 18.13.1, MSVC 14.52.37025, SDK
   10.0.26100, MinGit 2.56.1.2, PowerShell 7.7.1, Python 3.12.10, .NET 8.0.34, rustup). You may use the harness verbs
   `up`, `status`, `ssh`, copy, `stop`, `clean` **for task `r4-build` only**.
3. **Linux lane (R1 recipe):** desktop binaries in the Jammy container with the pinned toolchain, isolated target under
   scratch; agent (`build_agent`, check PASS, smoke 28/28); payload + facts; packages **tar.gz and DEB only** (record
   that RPM, AppImage, Arch and Flatpak were not produced — the acceptance installs the DEB); each lane's readback;
   headless install check in a fresh `ubuntu:22.04` container (`apt-get install ./…deb`, versions, agent location, agent
   check).
4. **Windows lane (R3 recipe), after step 3's desktop compile has finished:** `build_windows.py` in the build VM
   (`desktop_build_native` functions in `main()` order, `+crt-static` from the recipe, receipt incl. `windows-static-crt`),
   binary checks (no VC runtime imports, one build-info record with commit 95ec4065 and the account digest, no LNK4098),
   agent for Windows (check PASS), MSI via `assemble("msi")` + the lane's `select_approval`/`stage`/`produce_msi` and
   readback (with R2's corrected ZIP64 readback step), WiX 5.0.2 from the lock. The R3 clean-VM installer scenarios are
   **not** repeated (installer behaviour did not change since R3); record that.
5. **Hand-off:** put the `.deb`, `.tar.gz` and `.msi` in
   `/home/hyjing/Code/intgral/.dev/release-builtin-agent/rehearsal/95ec4065cdbfca23d41259d4b9c2a8ed9ffadd82/` with one
   `SHA256SUMS` (`sha256sum -c` must pass), `README.md` (Linux, in R1's format), `WINDOWS.md` (install command and notes as
   R1/R3's `WINDOWS.md`, incl. `INTCAD_RUNTIME_TERMS=1`), and `evidence/` (logs gzip-compressed if large, drivers, state,
   checks). Record for every package: size, SHA-256, source/control commits, tool lock digest, installed-binary hashes
   (`intcad`, `intcad.exe`), agent summary, every difference from the protected recipe and from R1/R3.
6. **Cleanup of your own resources:** after the MSI is copied out and checked, `"$E" … --task r4-build clean` (your build
   VM only); keep `~/.cache/opencode-r4/` (the controller decides); leave both your worktrees clean.

## Report (≤ 25 lines)
Packages table (name, bytes, SHA-256), installed-binary hashes, check results, differences from the protected recipe and
from R1/R3, time per step, disk used, anything not run or failed, and `Simpler alternatives:`.
