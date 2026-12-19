### Task E1g: Final real-window acceptance of the joint snapshot (Windows staging, then Linux synthetic)

**Scope.** GUI acceptance only. No code, tool or source changes. Record environment changes inside your own VMs explicitly.

**Source.** `/home/hyjing/Code/intgral/client-014-joint`, branch `local/v014-joint-rehearsal`, at the E1f HEAD given in the dispatch. It must be clean. It contains:
- #101 `76ad7a9`, #145 `298e46a`, agent-first `f35365d`;
- #165 `e468b85` with the joint ownership adaptation;
- A1 `f54e4c2` (#175), A2 `0f1ff57` (#181), C1 `035fddc` (#177), D1 `4eb6e64` (#176).

**Tool.** `/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, global options before the subcommand.

**Billing note.** While signed in, every non-free control method costs 1 staging credit. The Windows `run` sends `ui.help about`, and `accept` sends `ui.documents` and more. The user allows a small spend. Use free methods (`ui.inspect`, `ui.rects`, `ui.resize`, `ui.screenshot`) where you can, and record the credits before and after.

#### Windows `j014w` (staging values; reuse your VM)

The VM currently has the `ca0f2b1` staging build installed and signed in, with the clock corrected. Build values:

```
INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01M8205E95ZKPY42WNT66T30D9
INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://poetic-pencil-17-staging.authkit.app
INTCAD_PRODUCT_HTTPS_ORIGIN=https://api-staging-aa070348.up.railway.app
```

1. **W1, the original #164 upgrade with a skewed clock.**
   - Record the starting state.
   - Close the old app normally and set the guest clock back 6 h (−21,600 s).
   - Wait until at least 6 min have passed since the last refresh.
   - Build the new staging MSI from the joint HEAD and install it over the old one with the tool's `run`. Relaunch.
   - **Expected:** the restore reaches signed-in within about 30 s (watch for a connection to `api.workos.com`), or it shows `RecoveryFailed` and one **Try again** press then recovers. It never sits in "Restoring…" indefinitely.
   - Record the MSI and exe SHA-256, the times, the connections, the log lines, and the panel text with screenshots.
2. **W2, staying on the skewed clock.** Close normally, wait at least 6 min, relaunch. **Expected:** a refresh, then signed in.
3. **W3, blocked network.**
   - Add a Windows Firewall outbound block rule for the app's exe, or for the two staging hosts plus `api.workos.com`, and record exactly what you added.
   - Close, wait at least 6 min, relaunch.
   - **Expected:** within about 30 s, the title-bar account entry shows attention and the panel says the saved sign-in couldn't be confirmed, with **Try again** and **Sign out**. Nothing is granted; a free method such as `ui.inspect` should show no authority. Record the time from launch to that state.
   - Remove the rule and press **Try again** once. **Expected:** signed in within seconds.
4. **W4, normal clock.** Resync the clock (offset 0). Close, wait at least 6 min, relaunch. **Expected:** a quick restore.
5. **W5, light smoke test of the other fixes on Windows.**
   - **Tickets:** with a fresh profile (or the existing one, if fresh isn't possible), record whether Tickets shows by default. The current profile has it turned on.
   - **New Project, nested folder:** in Chinese, the refusal shows a Chinese explanation with collapsed **Technical details** and Copy.
   - Git is absent in this VM, so the baseline step shows the install guidance.
6. If any step leaves you signed out, stop and return a fresh code-carrying URL from the app, with the time it appeared. Don't sign out yourself.

#### Linux `j014l` (synthetic offline values, as in E1c)

```
INTCAD_WORKOS_PUBLIC_CLIENT_ID=client_01J00000000000000000000000
INTCAD_AUTHKIT_VERIFICATION_ORIGIN=https://verify.example.invalid
INTCAD_PRODUCT_HTTPS_ORIGIN=https://product.example.invalid
```

Git 2.43.0 is present in this VM.

1. **Account (A1):** check that the read-only storage explanation still shows and opens and closes.
2. **Tickets (D1):** check the default on a fresh profile, plus the English and Chinese label and note.
3. **C1 rounds 2 and 3**, in English and Chinese at 1024×720:
   - **Refusals:** New Project refused for a folder inside another Intcad project and for a folder inside another Git repository. The localized explanation and next action show, raw text stays only under collapsed **Technical details**, Copy gives the exact text, and the name and folder are kept.
   - **After a successful baseline:** the step shows "Version history is ready", the repository, the branch and the commit at the top without scrolling, and no future-tense plan.
   - **Scroll position:** the next version-history step opens scrolled to the top.
   - **Known English text:** the three exclusion lines are still English (an owner follow-up). Record them, but don't count them as a failure.

#### Report

Stop only your own VMs at the end. Keep the Windows VM's last state if it's useful.

Append "Final acceptance" to `task-E1c-report.md`. For every case, record:
- `PASS` / `FAIL` / `BLOCKED` / `NOT_RUN`;
- the platform, package, commit and dirty state;
- the artifact hashes;
- the credits before and after;
- the evidence paths.

Keep screenshots private, since some show the account email.
