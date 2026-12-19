# IntCAD local desktop E2E (Linux + Windows 11)

Machine-local, Git-ignored environment that puts the IntCAD checkout you are
working on into an isolated full desktop VM, drives its real UI, and keeps
screenshots and logs on this workstation. The host niri desktop is never
captured or driven.

Everything here lives under `~/Code/intgral/intcad/.dev/e2e/` and is ignored by
Git (`/.dev/` is in this checkout's `.git/info/exclude`). The source tree is
always the worktree you invoke the driver from, not this configuration folder.

## Entry points

```sh
E2E=~/Code/intgral/intcad/.dev/e2e/bin/intcad-e2e
# Linux (default)
$E2E up
$E2E run
$E2E accept   # eight-step PASS/FAIL/BLOCKED report; exit 0 only if all pass
# Windows 11
$E2E --platform windows up
$E2E --platform windows run
$E2E --platform windows accept
```

`--task NAME` / `INTCAD_E2E_TASK=NAME` gives parallel tasks their own VM and
diff disk. The VM name contains the worktree path hash and the task. Running
`up` again for the same worktree+task starts/reuses that one VM; it does not
create a second copy.

## Verified host setup

- `virsh -c qemu:///system list --all` and
  `virsh -c qemu:///system domcapabilities --virttype kvm` work as `hyjing`.
- The VMs run under per-user libvirt (`qemu:///session`) with QEMU user
  networking and one explicit `127.0.0.1` SSH forward per VM. System libvirt's
  QEMU user cannot read a `0700` home without a root/ACL change, and session
  libvirt keeps each task's disks under the user's state directory. The system
  connection was verified, not replaced.
- Build container: `intcad-e2e-builder:24.04` (Ubuntu 24.04, Rust 1.98.1,
  GTK3/WebKitGTK 4.1/Mesa). The same Ubuntu release is the Linux guest, so the
  binary is not a host-NixOS-only build.

## Linux guest

- Ubuntu 24.04 cloud image -> provisioned golden qcow2 (XFCE, LightDM
  autologin, X11, WebKitGTK, Mesa/QXL-free VGA).
- Desktop: 1440x900, scale 1.0. Rendering seen with the tested build:
  `Vulkan · llvmpipe (LLVM 20.1.2, 256 bits)`; the app reports
  `SolidCraft graphics: Vulkan, MSAA 4x`.
- Control: Cua Driver 0.52.1 in `intcad`'s graphical session
  (`/home/intcad/cua-driver-serve.log`, socket
  `~/.cache/cua-driver/cua-driver.sock`) over SSH; VNC on the VM's own
  virtual display is the verified fallback for screenshots and input.
- Probe window: `xterm -title intcad-e2e-probe` starts at login.

## Windows 11 guest

- Official Microsoft Windows 11 24H2 Enterprise Evaluation ISO
  (`https://go.microsoft.com/fwlink/?linkid=2289031`, SHA-256 recorded).
- Unattended BIOS/legacy install with the LabConfig TPM/SecureBoot/RAM checks
  bypassed (local disposable test VM), auto-logon as `intcad`, OpenSSH server,
  Cua Driver autostart, WebView2 Evergreen check/install, sleep and lock
  screen disabled.
- Control: OpenSSH on the VM's forwarded port plus Cua Driver in the
  interactive session; VNC fallback on the VM display. 1024x768 default VGA
  desktop (no Windows QXL/virtio display driver is installed).
- The app-only MSI is built in the guest with the repository's WiX v5 source
  (`assets/platforms/windows/solidcraft.wxs`, trimmed only to drop the CLI
  components that do not compile at the tested commit).

## Build and source identity

`artifact.json` records the absolute source root, branch, commit, number of
dirty files and a hash of tracked diffs plus untracked contents, the builder
identity, and the SHA-256 of the binary. Windows also records the MSI hash.
The host mtime is never used as proof of freshness; a changed fingerprint
forces a rebuild.

This checkout's main worktree was at `202f8acda` (integration WIP) and did not
compile (`crates/mcp` signature mismatches, then a private `Effect` type). The
tested state is its descendant `f45d97748161` in
`worktrees/e2e` (the same `sync/upstream-v0.41.0` line, clean). The local main
checkout was not modified. The headless `solidcraft-cli` still does not
compile at that state (`solidcraft_engine::render::png` is gone), so both
platforms build the GUI package `-p solidcraft` only. That is a product defect,
not an E2E workaround; it is recorded in the run STATUS files.

## Daily commands

```sh
# build/start/reuse
$E2E up
$E2E build
$E2E run
$E2E accept

# evidence: accept writes REPORT.md and report.json in the run directory
$E2E status
$E2E shot step-name
$E2E control ui.inspect '{}'
$E2E logs
$E2E ssh uname -a
$E2E view --connect       # opens the viewer only when you ask

# stop and clean just this task
$E2E stop
$E2E up                   # reconnects to the same VM
$E2E clean                # keeps golden image and evidence
$E2E clean --evidence
```

Windows uses the same verbs after `--platform windows`.

## OpenCode rules for desktop E2E

The machine-local rule is `/home/hyjing/Code/intgral/intcad/.opencode/AGENTS.md`.
It is loaded by `/home/hyjing/Code/intgral/intcad/.opencode/opencode.jsonc`, which
uses an absolute `instructions` path. OpenCode finds that loader from the main
checkout and from linked worktrees under `worktrees/`, so a new worktree needs no
copy. For a worktree outside the main directory, run once (idempotent):

```sh
/home/hyjing/Code/intgral/intcad/.dev/e2e/bin/intcad-e2e-worktree-rules <worktree>
```

The helper writes only the worktree-local loader; the rule stays in one file.

## MCP for a local agent

- Linux: `bin/intcad-e2e-mcp` is a stable stdio server; run it from the
  worktree (or set `INTCAD_E2E_SOURCE` / `INTCAD_E2E_TASK`). It SSHes to that
  VM only, with the guest display environment. If the VM stops, the proxy stays
  connected and every tool call returns `isError` with the VM name and a
  `intcad-e2e up` recovery hint; it never falls back to the host or another VM.
- Windows: `bin/intcad-e2e-mcp-win` is the same proxy for the Windows guest;
  `$E2E --platform windows mcp` and `$E2E mcp` print the wrapper path.
- The proxy caches the last `tools/list` result under
  `~/.local/state/intcad-e2e/mcp/tools/<vm>.json`, so a client that starts its
  MCP process after the VM stopped still gets a connected server whose tool
  calls report the target as unavailable.
- Merge the snippet into your own local agent configuration. Do not replace
  the repository's existing `.opencode/opencode.jsonc` entries.

## Evidence and state

```text
~/.local/state/intcad-e2e/
  downloads/                 Linux cloud image and checksums
  images/                    Linux golden qcow2
  windows/images/            Windows ISO, checksums, Windows golden qcow2
  vms/<vm>/                  per-task domain XML, disk, seed ISO, meta.json
  windows/vms/<vm>/          same for Windows
  runs/<vm>/<run>/STATUS.md  per-run checks, screenshots, logs
  builds/<worktree>/<id>/    artifact.json, binary, Windows MSI
  cache/                     Cargo, xwin; outside every worktree
  keys/                      local SSH key for the guests
```

`clean` removes only the named VM's domain, disk, seed and metadata; the golden
images, build caches and evidence remain unless `--evidence` is passed.

## Acceptance reports

`accept` runs the same eight checks on both platforms: build, deploy/start from
the expected path, sample/model, real drag rotation, face selection, Assistant
and one responsive panel control, window resize and attachment, and a panel
control after resize. Every step is `PASS`, `FAIL`, `BLOCKED` or `NOT_RUN`;
only all-PASS exits 0. The run directory contains `REPORT.md` (human),
`report.json` (machine), `STATUS.md` (incremental), `screenshots/` and `logs/`.

The Linux page is a child window; its expected place is the app's own place for the host's view,
read over the control channel (`ui.rects` → `agent_chat:web`, in window points times
`pixelsPerPoint`). The Assistant stands beside the right rail and below the ribbon, so
`window.width - chat.width` is not its place (INT-1487: the old check assumed the window edge
and failed a correctly placed page). Step 7 resizes to the acceptance size, to the target, to a
smaller size, back to the acceptance size and to the target again, and requires the page to
follow each change and match the app's rect at every one (`logs/18-resize-rounds.json`). Step 8
reports the observed page rect, the expected rect, and the click point, recording `inside_page`,
`inside_expected_panel` and `page_at_expected_panel` in
`logs/17-control-after-before-regions.json` plus an annotated screenshot; it passes only when
the click is inside the page *and* that page sits exactly at the app's rect. A response from a
displaced/stale page is recorded as hittable but step 8 fails. Windows f45 on the GUI-only MSI
passes all eight steps. A source that does not compile reports step 1 FAIL and blocks steps 2-8.
Product defects are reported separately from environment/control failures.

## Limits

Linux and Windows only. No cloud machine, relay, or upload. The Linux and
Windows guests are disposable local test machines; the Windows install bypasses
Windows 11's TPM/SecureBoot requirements, so it is not a supported-production
configuration.

## Verified in this round

Tested source (both platforms): `/home/hyjing/Code/intgral/intcad/worktrees/e2e`
at `f45d977481614fad850c7f9ca67e48e6e7956e5f`, clean. The main checkout's
`202f8acda` does not compile; this worktree is its buildable descendant on the
same integration line. No product source was changed. Linux About still says
`commit unknown`; identity comes from `artifact.json`, the built binary hash and
the deployed guest binary hash.

| Check | Linux | Windows 11 |
| --- | --- | --- |
| VM start / reuse one domain | pass | pass |
| Agent desktop control | pass: Cua 0.52.1 probe, VNC input | pass: Cua 0.52.1 probe, VNC input |
| Current source deployed | pass: app `fa17a94c…` (stripped debug) | pass: MSI, exe `51e537c5…` |
| CAD interaction | rotate, face select pass | rotate, face select pass |
| Assistant | opens; **drifts off the window before and after resize** (XFCE/X11) | opens in panel; stays attached after resize |
| Panel control | responds, but the page is at x=0 not the panel x=720; step 8 FAILs | responds inside the expected panel; step 8 PASSes |
| Stop -> same OpenCode session call | proxy stays connected; explicit target-unavailable `isError` | proxy stays connected; explicit target-unavailable `isError` |
| Second round from new shell | pass | pass |

Evidence:

```text
~/.local/state/intcad-e2e/runs/intcad-e2e-e2e-6f4d97bfc46c-accept/
  20261116T064828Z-855356/          A: steps 1-6 PASS, 7-8 FAIL (page vs panel)
~/.local/state/intcad-e2e/windows/runs/intcad-win-e2e-6f4d97bfc46c-accept/
  20261116T065036Z-865116/          B: all 8 PASS (GUI-only MSI)
~/.local/state/intcad-e2e/mcp/stopped-target/20261116T064726Z/
  oc-stopped-before.jsonl, oc-stopped-after.jsonl, result.json,
  oc-before-linux.png, oc-before-windows.png
```

The Linux panel finding is XFCE/X11 at 1440x900 then 1100x700, scale 1.0,
Vulkan llvmpipe; niri was not used, so it does not claim to cover a niri-only
compositor path. Windows was 1024x768 at 100%, D3D12 Microsoft Basic Render
Driver; no drift reproduced there.
