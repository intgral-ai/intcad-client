# Plan 4 R1 — Windows: why "Add address" in the Assistant's Connections does nothing — short diagnosis

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface" and "Input rules learned earlier" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
`R=("$E" --source /home/hyjing/Code/intgral/.worktrees/client-154-agent-first --platform windows --task p4-win-eng)`,
`E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`. Installed rehearsal Intcad 0.1.4 (MSI), signed out of
the Intcad account, started by the harness scheduled task `IntcadE2E`. Never use `run`, `accept`, `build`,
`clean`, `stop`.

## Situation
The controller filled the built-in Assistant's Connections › Custom addresses › Add address form (Name
"OpenDesign GO Plus", Address `https://amr-link.open-design.ai/v1`, an API key — shown masked —, Models
`deepseek-v4.1-flash`) and pressed **Add** several times: nothing visible happened; the form stayed, the header
stayed "Not connected". The same input works on Linux. A code read says Add first saves the key in the Windows
credential store (target like `mastra/custom/OpenDesign GO Plus.SolidCraft agent chat`); if that fails the app
only keeps the sentence "The key could not be saved to or read from the system keychain." and may not show it
until the page refreshes. The app's settings file `%APPDATA%\Intcad\data\app.ron` had no custom address after
the attempts.

**You must never read, copy, reveal, retype or change the API key.** Do not remove the form's content except by
the app's own Cancel at the very end if the add still fails. Do not sign in. Do not touch the Linux VM.

## Steps (facts + screenshot names; no fixes)
1. Make the Assistant panel as large as the window allows (its Expand control; maximise the app window if not
   maximised). Screenshot. Scroll the Connections page to its very top (keyboard Home/Page Up inside the page,
   or drag its scrollbar) and screenshot any message there or near the form (quote it exactly).
2. Press **Add** once more with the mouse. Wait 10 s. Screenshot. Note whether Add is greyed/busy, whether any
   message appears, whether the address appears under Custom addresses.
3. As the desktop user, open Windows **Credential Manager** (Start → "Credential Manager" → Windows Credentials).
   Screenshot the list; note whether any entry contains "SolidCraft agent chat" or "Intcad" (names only — do not
   open/show a password).
4. Read-only over ssh: `Select-String -Path "$env:APPDATA\Intcad\data\app.ron" -Pattern "mastra_custom" -Context 0,3`
   (do not print other settings) and the newest files under `$env:LOCALAPPDATA\Intcad` (names and times only).
5. If the address still did not appear: press the form's **Cancel** so the masked key is discarded, screenshot.
   Leave the app running, signed out.

Write `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/windows/r1-conn-diagnosis.md`.
Return in under 12 lines: what the window says, whether a credential exists, the app.ron fact.
