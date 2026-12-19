# Diagnosis — why the Windows Assistant's "Add address" form sees empty fields (#243), via WebView2 DevTools

Investigation only: no product code changes, no commits. No subagents. Report facts.

## Setting
- Windows 11 test VM with the installed Intcad 0.1.4 rehearsal MSI (`C:\Program Files\Intcad\intcad.exe`), signed out
  of the Intcad account. The app is started by the harness scheduled task `IntcadE2E`
  (`wscript.exe C:\intcad-e2e\run-app.vbs` → `run-app.ps1` → `intcad.exe --control 7878 --sample`, interactive user
  `intcad`, limited). The Assistant panel is a WebView2 page (React 19) built from
  `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first/desktop/packages/assistant-web/src` (read-only).
- Harness: `E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`,
  `W=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`.
  Allowed: `"${W[@]}" status | shot <name> | click X Y | drag … | key KEY | type TEXT | ssh '<PowerShell>'`.
  Never `run`, `accept`, `build`, `clean`, `stop`. SSH for tunnels: key
  `~/.local/state/intcad-e2e/keys/intcad_e2e_ed25519`, user `intcad`, port from `status`
  (`-o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null`).
- Host Playwright: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright`
  (`chromium.connectOverCDP`).

## Symptom
In Assistant › Connections › Custom addresses › **Add address**, after typing Name/Address/API key/Models with the
harness `type` (VNC → QEMU keyboard) the fields visibly hold the text, but pressing Add gives
"Enter a name and an http or https address." (`CustomForm` in `App.tsx` ≈2009–2090: controlled inputs,
`onChange={event => setDraft({ ...draft, … })}`; `add()` checks `draft.name.trim()` and `plainAddress(draft.url.trim())`).
An extra keystroke after the text does not help. Text typed into the chat composer and into the API-key dialog does
reach the page. A headless-Chromium fixture with fast typing does **not** reproduce it. The guest keyboard is en-US, no IME.

## Do
1. Enable DevTools for the next start only: set the user environment variable
   `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=9222` (HKCU), then restart the app:
   `Get-Process intcad -ErrorAction SilentlyContinue | Stop-Process -Force; Start-Sleep 2; Start-ScheduledTask -TaskName IntcadE2E`
   and wait until `"${W[@]}" control ui.inspect '{}'` answers. (A crash-report notice may appear on the next start
   because of the forced stop; close it.)
2. Tunnel `127.0.0.1:9222` from the guest to the host with ssh `-L`, list targets (`/json`), and connect Playwright
   over CDP to the Assistant page target.
3. Open the Assistant › Connections › Add address in the window (real clicks with the harness). In the page, add
   listeners (via CDP `page.evaluate`) on the four inputs for `keydown`, `beforeinput`, `input`, `compositionstart/end`,
   `change`, logging `event.type`, `inputType`, `isTrusted`, `target.value` into `window.__log`.
4. With the harness `type`, enter harmless values only — Name `Probe`, Address `https://example.com/v1`, key `dummy`,
   Models `m1` — exactly as before (click Name, `type`, `key Tab`, …). Then read `window.__log` and each input's
   `.value`. If possible also read React's view of the state (e.g. the props of the Add button's React fiber, or add a
   temporary `page.evaluate` that finds the inputs' `__reactProps$…` `value`). Press Add (harness) and capture the posted
   message if any (wrap `window.ipc.postMessage` or `window.chrome.webview.postMessage` before pressing).
5. For comparison, clear the form (Cancel, Add address again) and type the same values via CDP
   (`page.keyboard.type`) — does Add then post `conn_custom`?
6. Clean up: Cancel the form; remove the environment variable (`[Environment]::SetEnvironmentVariable(..., $null, 'User')`);
   restart the app the same way so DevTools is off; close the tunnel. Never type or read a real API key.

## Report (≤ 30 lines) to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4diag-243-cdp.md` and in your reply
Which events arrived (types, `isTrusted`, `inputType`), whether React's state/props matched the visible values, what
Add posted in each case, your explanation with the evidence, and anything you could not do.
