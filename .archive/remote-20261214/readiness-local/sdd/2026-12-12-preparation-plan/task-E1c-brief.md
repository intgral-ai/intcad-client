### Task E1c: Real-window acceptance of the local joint snapshot (Linux, then Windows)

Scope: GUI acceptance only, with no code, tool or configuration changes.

**Source.** `/home/hyjing/Code/intgral/client-014-joint`, branch `local/v014-joint-rehearsal`, HEAD `ca0f2b19d978b1ffc0a06a22bbe4337e0bef0016`, tree `afb8acdd75e49b97da6904bcb0570b9d9fca600f`, clean. It contains #101 `76ad7a9`, #145 `298e46a`, the assistant branch `f405cce`, #165 `e468b85` (PR #173), A1 `f54e4c2` (#175), C1 `8ab9e38` (#177) and D1 `12eef8e` (#176). It is not a release candidate.

**Tool.** `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, with global options before the subcommand: `intcad-e2e --source <abs path> --platform linux|windows --task <name> <subcommand>`.
- Tasks: `j014l` (Linux) and `j014w` (Windows, GUI-only MSI). Keep the same source, platform and task for up, accept, control, shot, logs and stop.
- Never touch other tasks' VMs. Never use host input or screenshots.
- If the target is unavailable, follow the tool's own recovery command and retry.

**Build environment** (synthetic offline values, the same as earlier runs):
- `INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01J00000000000000000000000`
- `INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://verify.example.invalid`
- `INTCAD_PRODUCT_HTTPS_ORIGIN=https://product.example.invalid`

Don't attempt a real sign-in or network sign-in.

Run Linux first, then Windows, never at the same time. For each platform:

- [ ] Run `accept`, read `report.json` and `REPORT.md`, and record every step status. Steps 3–8 were `BLOCKED` before (`AuthUnavailable`); report what actually happens.
- [ ] **Account entry (A1).** Record the actual window widths at 1600, 1100, 800 and 700 requested. Earlier runs had a 960×600 minimum.
  - Linux: unreadable storage is expected. Check that **Account** shows the read-only explanation ("can't access secure account storage") with no sign-in control, and that it opens and closes.
  - Windows: record whatever the entry shows, for example **Sign in**. Open and close the panel, but don't press sign-in.
- [ ] **Tickets default (D1).** On a fresh profile, check that the right-rail **Tickets** item is visible without changing any preference. Check Preferences › Layout: label "Show Tickets in the right rail", note "Adds the project's part tickets to the right rail. On by default.". Switch the app language to Chinese and check 在右侧栏显示工单 / 在右侧栏加入项目的零件工单。默认开启。. Turn the setting off and confirm the rail item disappears, then restart and confirm it stays off.
- [ ] **Project setup (C1)**, in English and in Chinese, at 1024×720 where the tool allows it:
  - Create a new project and open its version-history / baseline step.
  - Record whether Git is present in the VM, and which version.
  - If Git is missing, which is likely on Windows: the dialog shows install guidance with the 2.26/2.34 note and, on Windows, the Git for Windows link. Confirm stays disabled. Don't install Git. Clicking the link should only launch the system browser; record what happens, and don't download anything.
  - If Git is present: check that the name and email form, **Technical details** (collapsed, expands, Copy) and confirm all work, and that the baseline is created once.
  - Mark cases you cannot create in a real window as `NOT_RUN`, with the reason: old Git, interrupted confirmation, readback.
- [ ] **Assistant writes.** No desktop route runs ticket commands in this snapshot. Don't try to fake one. Record as `BLOCKED (#154 route absent)`.
- [ ] Stop only your own VM. Keep the evidence.

**Report.** Write `task-E1c-report.md` beside this brief. For every case, give `PASS` / `FAIL` / `BLOCKED` / `NOT_RUN`, together with:
- the platform, package type, commit and dirty state;
- the artifact SHA-256 values;
- the evidence directory, screenshots and log names;
- the actual widths.

Keep screenshots and logs private; don't copy them into any repository.
