# #172 — follow-up check: non-install operations and deliberate close

Base: clean `536362c0c7aaddeaa064a543cf825c676de7687a` in
`/home/hyjing/Code/intgral/intcad-client-work-items-actions`. Read AGENTS.md.
Only this checkout, local commits, no switching branches, rewriting, subagents,
GUI, CI, push, merge, release, defaults, permissions or write-hold changes.
Preserve the reviewed late-A result and retry fixes; see `r16-report.md` R16g
section only. This addresses separate risks noted on the unchanged R16f code.

## Observations from independent review (verify before fixing)

- `tickets.rs:586-589,1935-1978` only retires stale marks for paths in `entry.paths`; a busy non-installed path (e.g. an export inside the checkout, or a load that never opens a session) is captured in `stale` and never removed, and `reload_settled_for_root:2012` then pins the guard forever, blocking saves. Smallest remedy: restrict stale capture to actual design loads that can reload, or retire stale entries once they are no longer busy and had no admitted session.
- `file_tree.rs:1805-1811` clears `reload_closed` for the root on admission while `tickets.rs:580-585` carries previous sessions; an explicitly closed tab can therefore be auto-reopened by the second loop (`1962-1981`). Smallest remedy: keep explicit closes distinct from install-superseded automatic closes and skip carrying/reopening explicitly closed paths.

## Bounded scope and tests

- [ ] In `apps/solidcraft/src/assistant_web/goal_tests.rs`, with an open A/Box.sc,
  exercise an unrelated real file operation inside A (e.g. open invalid Other.sc
  with the R16g after-compute test gate, before the result is applied).
  Install changed Box.sc, relative paths from injected `PublicationCompleted` OK.
  After everyone settles, A/Box.sc must be current and saves usable. RED should
  show a stable pending guard on idle frames, not an arbitrary timeout. Also check
  the unrelated **successful** open survives, and the previously reviewed held A
  + queued B test still guards the old result. No cancellation of unrelated loads
  or admitted writes/exports (`file_load.rs` busy_paths includes all kinds;
  `file_tree.rs:1823` currently calls a global cancel). No blind clearing stale
  when the panel is hidden, and do not let a stale new UID count as success.
- [ ] With a sibling's dirty decision keeping the first installation pending,
  deliberately close another design then admit a **second** installation in
  the same root using the real queue (`test_apply_recovery_for_root`, not
  `test_reload_after_delivery` which coalesces as the same install).
  Show the closed tab stays closed (not even queued), the remaining prompt
  survives/is renewed and saves unblock after the decision. Keep automatically
  closed sessions and protections for failed loads. A later explicit reopen
  must work normally. Preserve existing Keep, removal, loader and retry cases.
- [ ] Test-only commit first, including any test support. Show behavioral failures
  on the unmodified product. Only fix confirmed problems, no speculative redesign.
  If no defect is reproducible, document precise evidence; don't force a fix.
  Avoid changing any existing test except where a precise reason is documented.
  Process: Bash, CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target,
  CARGO_BUILD_JOBS=4, cargo test --manifest-path desktop/Cargo.toml --locked
  --offline -p solidcraft --bin intcad -- <filters>. Logs
  `../.dev/work-items-actions-evidence/r16h-*.log`: actual full clean SHA first,
  exact command, output and `EXIT=<actual>` last. No timeout/compile-only RED.
- [ ] Run all goal_tests and work_items_record_tests, locale_ids + web_text_order,
  UI wasm check; controller runs full suite. If modifying indexed files update only
  desktop/SOURCES.tsv working hashes, preserving frozen columns. Verify
  `python3 ../.dev/work-items-actions-evidence/r16c-fix1b-hash-audit.py`,
  `git diff --check 536362c..HEAD`. Only new EN/ZH overlay keys if needed.
  Hand off clean SHA. Write `../.dev/work-items-actions-evidence/r16h-report.md`
  with commits, commands, output, what was real/injected and remaining concerns.
  No window claims. Return concise status, commits, results and gaps.
