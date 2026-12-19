# Fix batch 2 — #207: failed-build window ownership; pin the frame order in the real frame

ONE small, test-first batch (two items). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.
Same "Where" and log rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4fix-207-linux-webview-brief.md`
(worktree `/home/hyjing/Code/intgral/.worktrees/client-207-linux-webview`, branch `fix/linux-web-view-orphans`, head
`332e4e43`, clean). Logs: first line the full SHA, `--- dirty: 0`, output, **last line exactly `EXIT=<n>`**, to
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-207b-{red,green}-<short sha>.log`. Never amend a commit a
log names.

## Review findings (independent review of `332e4e43`)
1. **Failed-build cleanup is a no-op (Blocking).** `desktop/apps/solidcraft/src/assistant_web.rs` ≈1043–1047, 1188–1248: the
   GTK window is put in `self.gtk_window` only on success, so `create`'s `Err` path has nothing to retire; an ordinary error
   leaves the GTK-owned toplevel undestroyed, and a caught panic after `show_all()` can strand a mapped window. Put the window
   in the cleanup slot **at construction** (before anything can fail), so on any failure the local WebView drops first and
   then the window is hidden and destroyed (child first, then parent).
2. **Frame order is not pinned (Blocking).** The seam test only checks flag consumption and already passed on `59794d2b`
   (`assistant_web.rs` ≈1741). `desktop/apps/solidcraft/src/main.rs` ≈345–347 has the right order but nothing tests it.
   Extract the small frame step `App::ui` uses (take the reload, then tick the Tickets view, then the Assistant view) into
   one helper that `ui()` calls, and test that helper: a pending reload is taken before **both** ticks (e.g. record the
   order through the views' state). The test must fail on the old order.

Checklist to fold in: in the GTK test, do not call `get_visible()` after `destroy()` — observe the `hide`/`unmap` and
`destroy` signals instead (≈1719, 1733); on macOS, reset `focused` together with `clip` on retry
(≈421–447, 483–485) so a stale focus cannot reach same-frame menu routing. Keep the direct destroy with child-first
teardown (do not switch to `GtkWindow::close`, which is vetoable).

## Return (≤ 8 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
