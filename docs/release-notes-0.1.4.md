# Intcad 0.1.4

This release adds Work Items, a preview for planning, checking and
delivering design work with the Assistant. It also makes the Assistant
resizable and simplifies account sign-in. Packages cover Linux x86_64,
Windows x64 and Apple silicon Macs only; read
[Installing over 0.1.3](#installing-over-013) before you update.

## Work Items (preview)

Work Items is a preview: its workflow and wording may change in later releases.

- Open **Tickets** in the right rail to plan work in a project folder: set a
  goal, confirm its requirements, and track its tickets.
- The Assistant's built-in agent can work on a goal, and asks you to confirm
  requirements and make decisions.
- The app measures volume and size limits; you check other requirements.
  Review the result, then click **Accept and deliver** to update the main
  design. You can undo a delivery.
- Changes are recorded in the project's Git version history. Signed out, Work
  Items is read-only.

## The Assistant

- Drag the Assistant box along the bottom of the window, or drag its top edge
  or sides to resize it. Intcad remembers the size; double-click an edge to
  restore it.
- The built-in agent reads pictures and PDF files attached to a message, and
  says so when the selected model can't.
- Optional autocomplete: when you pause after an edit, the agent draws a
  suggested next step over the design. Press `Tab` to apply it as one undo
  step, or `Esc` to dismiss it. Turn it on with **Suggest the next step after
  a pause** in Preferences; suggestions use your agent's plan or credits.
- Slash commands picked from the `/` menu work in every mode. Tool calls that
  the agent sends together run in turn instead of being refused.
- A failed ChatGPT plan sign-in says which step failed, and an unfinished one
  stops after 15 minutes.

## Accounts

- One title-bar button shows your initial and available credits, and opens
  the account panel to sign out, switch accounts, or learn how to delete your
  account.
- **Sign in with browser** opens a page that already shows your code. Check
  that it matches Intcad, then confirm in the browser.
- Intcad renews your sign-in automatically. If it can't restore a saved
  sign-in, the panel says so and offers to try again.
- If your version is too old for billed tools, the panel shows **Get the
  latest version**.

## Packages and updates

- Packages: Linux x86_64 (`.tar.gz`, `.deb`, `.rpm`, AppImage, Arch
  `.pkg.tar.zst` and Flatpak), Windows x64 MSI, and macOS Apple silicon
  (ARM64) DMG. Every package includes the built-in agent.
- Not in this release: Linux aarch64 packages, Snap, FreeBSD, Windows x86 and
  ARM64, the Windows portable zip and standalone `.exe` installer, the macOS
  universal (Intel) DMG, and the separate macOS CLI zip.
- The Flatpak gains network access for the built-in agent's model service
  and now includes Git for Work Items; its other permissions are unchanged.
- The Windows package includes the Microsoft Visual C++ runtime file that the
  built-in agent needs; to install, accept its terms on the installer's
  license page.
- As in 0.1.3, an in-app update verifies the signed checksum list before it
  applies.

## Known limits in this release

- Windows packages aren't Authenticode-signed. If SmartScreen shows **Windows
  protected your PC**, click **More info**, then **Run anyway**.
- The macOS app is ad-hoc signed only: no Apple Developer ID, no
  notarization. If macOS won't open it, try to open Intcad once, then in
  System Settings click **Privacy & Security**, click **Open Anyway**, and
  confirm.
- The app measures volume and size limits only for a design that is a single
  box. For any other design, you check those requirements yourself.
- Work Items needs Git 2.34 or later on your computer. The Flatpak includes
  its own Git; that Git's source code is attached to this release.

## Installing over 0.1.3

Updating keeps your designs and preferences. If Intcad can't restore your
0.1.3 sign-in, sign in again.

- **Apple silicon Mac:** 0.1.3 looks for the universal DMG, so download the
  0.1.4 DMG from the release page and install it by hand.
- **Windows x64 MSI:** the in-app update from 0.1.3 doesn't install. Download
  the 0.1.4 MSI from the release page, open it, and accept the license terms.
  To deploy silently, first remove 0.1.3 with
  `msiexec /x <0.1.3 MSI> INTCAD_RUNTIME_TERMS=1`, then install 0.1.4 with
  `INTCAD_RUNTIME_TERMS=1`.
- **Flatpak:** Intcad doesn't check for updates in the app. Update through
  Flatpak, or install the 0.1.4 bundle.
- **Platforms not in this release:** 0.1.3 offers the update, but can't
  install it and opens the release page. Intel Macs, Linux aarch64, FreeBSD,
  and Windows x86 and ARM64 stay on 0.1.3. With a Windows x64 portable zip or
  `.exe`, install the x64 MSI instead; with the x86_64 Snap, install another
  Linux x86_64 package.
- **Other installs:** use the update offer in Intcad, or install the 0.1.4
  package over the old copy.
