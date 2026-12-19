# R1 — Windows Add address diagnosis

Target: Windows 11, `p4-win-eng`, rehearsal Intcad 0.1.4 MSI, signed out.

- Intcad was already maximized. The Assistant's **Expand** restored the expanded panel; it had the same dimensions as at entry (`r1-conn-panel-expand.png`). At the top of Connections, the header read “Not connected” and the page said “Nothing is connected yet. Sign in or add a key below.” The outer banner said “Sign in to use Chat.” No error was visible at the top or near the form (`r1-conn-wheel-top.png`, `r1-conn-bottom-before.png`).
- Clicked **Add** once and waited 10 seconds. The form stayed open, no new message or busy indicator was visible, and Add returned to its normal black appearance with the pointer off it (`r1-conn-after-add.png`, `r1-conn-before-cancel.png`).
- Under the desktop user, Credential Manager → Windows Credentials contained no entry naming `SolidCraft agent chat` or `Intcad`. No credential was expanded (`r1-conn-windows-credentials.png`).
- SSH confirmed `%APPDATA%\Intcad\data\app.ron` has an empty `mastra_custom` list. Newest files under `%LOCALAPPDATA%\Intcad` (guest local times, 2026-12-15): `settings_diagnostic.log`, `Local State`, and `Preferences` at 06:22:49; `watson_metadata` at 06:11:35; `History-journal` at 06:08:06.
- Clicked **Cancel**. Custom addresses showed only **Add address**; the app was left running and signed out (`r1-conn-after-cancel.png`).

Screenshots: `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-client-154-agent-first-3404b11b3e72-p4-win-eng/20261215T052639Z-3530132/screenshots/`
