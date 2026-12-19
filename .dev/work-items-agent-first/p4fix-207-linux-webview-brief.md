# Fix batch — Linux: orphaned web-view windows leave a grey area over the app (#207, P2 on Linux)

ONE small, test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-207-linux-webview`, branch `fix/linux-web-view-orphans`, base
  `develop` `af51f0dbac020d84b859613f4807af64eabcee07` (clean). Read the repo `AGENTS.md` (root, `desktop/`).
- Rust tests from `desktop/` with `direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no
  native `--target`). Before returning run `python3 -B tests/test_product_attribution.py` at the worktree root (must pass);
  update `desktop/SOURCES.tsv` rows for listed files you change. Never hand-edit `dist/`.
- **Logs:** first line the full commit SHA, then `--- dirty: 0`, the test output, and the **last line exactly `EXIT=<n>`**.
  RED on the `test:` commit, GREEN on the `fix:` commit, both from a clean tree:
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-207-{red,green}-<short sha>.log`. Never amend a commit a
  log names.

## Problem (real windows, Linux XFCE/X11, installed 0.1.4 from `develop` `9d647860`)
A grey, unpainted rectangle (the right-rail page size, 396 px wide) covers egui content: the account pop-up, and after New
Project the right-rail **Files** pane (solid grey, no controls) until restart. `xdotool` showed several 396×839 child
windows of the app at the same place, some still mapped. Windows is not affected.

## Root cause (read-only trace; verify before changing)
- Two native views per process (`apps/solidcraft/src/main.rs` ≈130–136, 1595–1615); each `AssistantWeb` owns at most one
  `wry::WebView` (`apps/solidcraft/src/assistant_web.rs` ≈337–340). On Linux `build_embedded_gtk` (≈1116–1194) makes a
  `gtk::Window`, reparents it into the app's X11 window, `show_all()`s it (≈1180) and keeps it in `self.gtk_window`.
- `show(shown)` (≈1030–1063) returns early when `self.shown == shown` and hides with `window.hide()` only for the tracked
  window. wry's `set_visible` does not unmap this app-made GtkWindow (wry 0.57.2 `webkitgtk/mod.rs` ≈1001–1046: `x11: None`).
- `close()` (≈418–437) only **drops** `view` and `gtk_window` — no `hide()`/`destroy()`. Called on a Tickets reload
  (`main.rs` ≈345–347) **after** the views were ticked/created/shown in the same frame (`main.rs` ≈341–342). `take_retry`
  (≈541–552) drops `view` but keeps `gtk_window`; if the next create fails, `keep_place` returns (≈634–645) before
  `show(false)`. GLib timeouts in `build_embedded_gtk` hold strong `gtk::Window` clones (≈1160–1168, 1186–1191), so a dropped
  window can stay alive and mapped.

## Do (smallest change)
1. `close()` and every recreate/retry path explicitly hide **and destroy** the Linux `gtk_window` (unsafe `destroy()` on the
   GtkWindow, or `hide()` + let the timeouts see a destroyed flag) before dropping it; `take_retry` hides/destroys the old
   window too. The GLib timeout closures must not re-map or keep alive a window that was closed (check a weak ref or a
   closed flag).
2. Consume `take_page_reload` (close) **before** the views are ticked/created in `main.rs`'s frame, so a reload never creates
   and shows a view that is dropped in the same frame. When placement is `None`, re-assert the hidden state even if
   `self.shown` already says hidden (cheap, idempotent).

Tests first: Linux-only tests where a real GTK window can be made (there is a `start_gtk` test in `assistant_web.rs` ≈1303–1400
— reuse its setup; if a display is needed, use the same guard it uses and make the test skip cleanly without one, and say so):
(a) after `close()`, the GtkWindow is not visible / is destroyed; (b) a retry that fails leaves no visible old window;
(c) the frame order: a pending reload is consumed before creation (unit-level, no GTK needed if you can test the order
through a small seam). If GTK cannot be tested here at all, test the seams you add and state the gap. Windows/macOS behaviour
unchanged.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); what the tests could not cover; `Simpler alternatives:`.
