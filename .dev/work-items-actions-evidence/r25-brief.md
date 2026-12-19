# R25 — inventory document, a full inventory check in the repository, two leaking test helpers

Small housekeeping task from the v0.1.4 preparation team's handoff (items 4c and §五).
Owner's standing instruction: keep the engineering simple.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only. Create branch
`feat/work-items-r25` at `8675306d286c7c13b8e3e1a3bc62fab69c87a9e4` (the main line:
`git switch -c feat/work-items-r25 8675306d`; the checkout is clean on
`integration/trial-8` now). Private target
`CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target` (cold — build only what the
checks below need: the `intcad-project` crate; do NOT build the desktop host),
`CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`.

Fence: other tasks are finishing in other checkouts and touch `new_project*.rs`,
`project/mod.rs` (the create/attach refusals near the top half of the file),
`work_items/action.rs`, `tickets.rs` and locale overlays. Stay out of those except for
the one test helper named below, and keep that edit inside the `tests` module.

## 1. `desktop/SOURCES.md` counts are stale

The section "Frozen `solidcraft-ui-egui` production source" says 331 byte-faithful and
19 deliberately derived files out of 350, and lists "the 19 derived files". The
inventory `desktop/SOURCES.tsv` at this commit has, for the 350 `crates/ui-egui` paths
that carry a frozen source hash, 291 `verbatim` and 59 `derived` (compute it; do not
trust my numbers). The original 19 are the import-time adaptations the section
describes; the other derived files were changed later by Work Items and account work.

Update the section truthfully and briefly: keep the description of the original
intake as history (it describes what was imported), add the current counts with the
commit they were computed at, and say in one short paragraph what the additional
derived files are (changed after import by product work; the per-file truth is the
`disposition` column of `SOURCES.tsv`) — do not hand-maintain a list of 59 names.
Check the rest of `SOURCES.md` for other counts that the inventory contradicts and fix
only those. English, as the file is.

## 2. A full inventory check in the repository's own tests

`tests/test_product_attribution.py` checks a fixed handful of files, so a wrong
conflict resolution in `SOURCES.tsv` passes. Add one test there that walks every row:
no duplicate path; the file exists (the three root notice rows `LICENSE-APACHE`,
`LICENSE-MIT`, `NOTICE` resolve under `desktop/assets/render/notices/`); the working
hash column equals the SHA-256 of the file's bytes; a `verbatim` row whose source hash
is present and differs from its working hash fails. Reference implementation of the
same rules (read it, do not import it):
`/home/hyjing/Code/intgral/docs-014-readiness/.superpowers/sdd/2026-12-12-preparation-plan/handoff-attachments/sources_check.py`
(run with `python3 -I`). Show the test failing first (temporarily break one row in the
working tree for the RED log — never commit that) and passing after; it must run in a
second or two. If the file's existing style has a helper for reading the TSV, reuse it.

## 3. Two test helpers leave folders behind on a failed assertion

- `desktop/crates/project/src/project/mod.rs`, test helper `name_test_parent` (near
  the end of the file, in the `tests` module): creates a folder under the temp dir and
  the callers remove it only after their assertions.
- `desktop/crates/project/src/path.rs`, the test that creates `intcad-path-within-…`
  and ends with `remove_dir_all(root).unwrap()`.

Make both own their folder through the same scratch guard the crate's tests already
use (find it: the `Temp` guard used across `work_items` tests / `tests/common`), bound
to a named variable that outlives the folder's last use (never `_`), so the folder is
removed on success and on panic. No behaviour change, no assertion removed. If the
guard is not reachable from these modules without widening product visibility, use
the smallest test-only equivalent and say so.

## Checks and handoff

`cargo test -p intcad-project` (default features) and with `--features test-support`;
`cargo clippy -p intcad-project --tests -- -D warnings`; `python3
tests/test_product_attribution.py`; `python3 -I <sources_check.py> desktop`;
`git diff --check`. `desktop/SOURCES.tsv`: recompute the working hash of every indexed
file you changed, in a last commit of its own. First line of every recorded log = SHA
of a clean committed tree (except the deliberately broken-row RED log, which says so),
last line `EXIT=<n>`; logs `r25-*.log` and a short report `r25-report.md` in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`.

No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e. Return: status,
commits, one-line test summary, the counts you computed, concerns.
