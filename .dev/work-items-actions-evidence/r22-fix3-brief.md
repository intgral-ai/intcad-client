# R22 fix round 3/5 — the last ways around the hold, and release at exit

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only, branch
`feat/work-items-r22`, clean at `a6fa339b`. Same implementer; fence, private target and
process as in `r22-fix1-brief.md` / `r22-fix2-brief.md`. Logs `r22-fix3-*.log`; append
"Fix round 3" to `r22-report.md`.

## Security re-review at a6fa339 — what stands

Addressed: test quality (per-request snapshots, exact outcomes, exact MCP read
requests/replies); account transition flags for observable transitions; ordinary
disposal (pop, overflow, early `admit_once`, preview refusal, ahead-job refusal/cancel,
cursor cancellation) releases once through the captured original authority, never a
replacement; the log line carries only the opaque operation id. #180 confirmed accurate
for post-sign-out recovery ("no reliable post-sign-out fix within scope").

## Open findings (verbatim)

- **P2 · Reachable today — normal exit can strand a hold.** Close a clean window while a paid Direct Control command is still computing ahead. `main.rs:373–388` clears live authority without draining the held queue/job/cursor; `lib.rs:899–905,1185–1189` provides no disposal or log. Stop intake and consume unstarted admissions with the existing release helper before clearing authority, with bounded shutdown handling.
- **P2 · Latent — `ui.start` bypasses the hold.** A permitted raw-control `ui.start` naming `work_item.recover` can pass billing and fall through to the generic runner (`control.rs:2997–3004`, `lib.rs:2486–2490`). It cannot write today; a future generic executor there could recover a pending publication and alter project files or refs. Classify `ui.start`’s `command` before admission, and require window authority in the future executor.
- **P3 · Latent for non-bridge loader callers — guard refusal drops admission.** `file_load.rs:415–420` returns without release if its recheck fails. The current native queue prechecks it, and bridge disconnect still has a worker settlement owner. Call `release_unstarted_with` on that error and cover it separately from the paid-copy/loader refusal.
- **P3 · Reachable classification mismatch — named MCP writes remain “free.”** `ticket_comment` and the other named write tools still pass `mcp/src/account.rs:264–268` and `server.rs:309,364–380` as free helpers. They write nothing: downstream holds reject them. Refuse named writes before helper/billing routing and keep only read tools classified free.
- Re-review check 1 (not rated): batch/script and preview Accept do **not** recheck each step at execution; they consume the ids that were preflighted.

## Rulings

1. **The hold is a property of the runner, not of the routes that reach it.** Today
   each route (queue, `handle`, `hand_over`, now `ui.start`) has to remember to call
   the hold; `ui.start` did not. Put the record-write refusal at the single place
   every request-supplied command id must pass to be executed in the desktop process
   (the generic runner `SolveApp::run`/`run_resolved` in `lib.rs`, or the narrowest
   function all request-driven executions share), keyed on the same classification
   table, so that a route added later is held without knowing about it. Trusted
   in-process callers (menus, the panel's own handlers, tests) that legitimately run a
   command must be distinguishable by type, not by a boolean a request could
   influence; today none of them runs a record write through this runner (verify and
   list them). Keep the earlier, pre-billing checks at the routes (they give the right
   refusal before any admission); the runner check is the backstop and must give the
   same refusal. Enumerate **every** method in `control.rs` that takes a command id or
   a nested command from request parameters and reaches the runner (`ui.start`, and
   look for others: palette/shortcut/menu activation by id, `ui.palette`, `ui.shortcut`,
   `ui.menu`, repeat-last, macros, anything that resolves a string to a command) and
   table them in the report: method → where the id comes from → pre-billing check →
   runner backstop → test.
   Steps of a batch/script and preview Accept: prove that the ids executed are exactly
   the ids that were preflighted (no re-parse of request data between preflight and
   execution that could yield a different id); with the runner backstop in place each
   step is checked at execution anyway — add the test that a step whose id differs
   from the preflighted one (constructed through the test hook) is refused at the
   runner.
2. **Exit releases what it still can.** On normal exit, before the live authority is
   cleared: stop intake, then dispose of every admitted, unstarted request (held
   queue, ahead job, cursor-owned, loader-owned) through the existing release helper,
   once, within a bounded time (state the bound and what happens when it is exceeded:
   the remaining operation ids are logged, nothing blocks exit indefinitely). Started
   work keeps its existing settlement owner. Do not change the sign-out flow or its
   ordering (that is #180). Test through the real exit path as far as the host test
   harness allows; say exactly what is simulated.
3. `file_load.rs` recheck refusal releases through the helper (own test).
4. MCP: a named tool that performs a record write is refused before helper/billing
   routing and is not classified free; only read tools stay free. One table (reuse
   the classification), test per named tool.

## Tests first, checks, handoff

Tests-only commit, RED on that clean commit (first line of every log = SHA of a clean
committed tree), then the fix; SOURCES hashes last and alone. Final check list as in
round 1, plus host `control`-related groups the runner change can affect: run the whole
host binary once (`cargo test -p solidcraft`) and list its failures by name — exactly
`nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`
are known and unrelated; any other failure is yours to explain. Clean committed
handoff; return status, commits, one-line test summary, concerns. If a ruling cannot
be met inside this scope, stop that item, report the exact obstacle, and finish the
others.
