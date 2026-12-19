# Diagnosis A (read-only): the sign-in becomes invalid ~10 minutes after signing in, on Linux and Windows

You investigate; you change nothing (no edits, commits, sign-in/out, account menu, app restarts, VM state changes, no
subagents). You have no earlier context. Read `/home/hyjing/Code/intgral/.opencode/AGENTS.md` (E2E section) and, before
anything else, the account guide `docs/system/desktop-sign-in.md` in `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items`
(same text as the published guide).

## Observed (real windows, rehearsal package R5 = Client `develop` a79f3725, 2026-12-16 UTC)
- The owner signed three installed apps into the same account by device code at ≈18:32 (p4-lnx-eng, p4-win-eng,
  b4win-blind); b4lnx-blind was already signed in. All four showed credits 979.
- Two apps then ran an Assistant turn with Work Items tools (billing admissions every few seconds). Windows p4-win-eng:
  account chip "Checking…" by 18:41:20. Linux p4-lnx-eng: 18:42:5x. Tickets turned read-only ("Sign in to make changes")
  and the turn's later writes were refused. The two idle blind VMs still showed 979 at 18:44.
- Linux `~/intcad-e2e/run/app.log` (p4-lnx-eng), in order: many `billing: admitted/settled … mcp`, then
  `account: saved sign-in no longer active after verification`, `billing: deferred op_… mcp AuthRequired`, then repeated
  `account: saved sign-in check failed (identity storage could not be used)`. `journalctl --user -u gnome-keyring-daemon`
  shows a second daemon start at 18:42:49 logging "keyring was in an invalid or unrecognized format:
  ~/.local/share/keyrings/login.keyring" and "The Secret Service was already initialized".
- Earlier the same day, after a host reboot and an in-place package upgrade, both Windows apps showed "Checking…" forever
  with `saved sign-in check failed (identity session changed)`; b4lnx-blind logged the same line yet showed credits.
- On R4 (develop 95ec4065) the previous day the same four-app sign-in lasted for hours of similar use.
- Windows has no app log (`C:\intcad-e2e\run` is absent on p4-win-eng).

## Access (read-only)
`E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`; `"$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --task p4-lnx-eng ssh '<cmd>'`
(also `--task b4lnx-blind`; Windows: add `--platform windows`, tasks `p4-win-eng`, `b4win-blind`, PowerShell). Only reads:
logs, `journalctl`, `busctl` property reads, file listings/hashes, Windows event logs / `cmdkey /list` names (never print a
secret value, token or key). Source at the tested commit: `/home/hyjing/Code/intgral/.worktrees/client-204-r5-src`
(`desktop/crates/account-native/` — `identity.rs` ≈222–226 has the two failure texts; find
"no longer active after verification"). Server: `/home/hyjing/Code/intgral/intcad-server` if present (read only; use
`git log`/`git show origin/main:<path>`), for `/v1/status`, session verification and refresh rules. `git diff
95ec4065..a79f3725 -- desktop/crates/account-native desktop/crates/entitlement desktop/crates/ui-egui/src/account` shows
whether the client's account code changed between R4 and R5.

## Answer (evidence first, no guessing)
1. What exactly makes the client decide "no longer active after verification" (file:line), what server answer or local
   check triggers it, and what lifetime/refresh rule is involved (token TTL, refresh rotation, one-session-per-account,
   device binding, verification interval)?
2. Why both apps at ≈9–10 minutes; why the idle apps did not (yet); whether several installs signed into one account
   invalidate each other (and whether that is by design per the guide).
3. Linux: who started the second gnome-keyring-daemon and why the keyring file the daemon itself wrote is unreadable to
   a new daemon (file format/first lines **without secrets**, daemon version); is it a test-VM artefact or would a
   normal desktop hit it?
4. Windows: what "identity session changed" compares (file:line) and why an in-place upgrade or a reboot triggers it.
5. Is this a product defect (which repo: Client or Server), an expected rule the acceptance must respect (e.g. one
   device at a time), or a test-environment artefact? What is the smallest fix or the acceptance procedure that avoids
   it, and what should the person see instead of an endless "Checking…" (issue #262)?

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-signin.md` (≤ 60 lines, file:line and log
lines, each claim marked VERIFIED or HYPOTHESIS) and return ≤ 12 lines ending with `Simpler alternatives:`.
