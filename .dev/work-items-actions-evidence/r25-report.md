# R25 report — inventory document, full inventory test, two leaking helpers

- Checkout: `/home/hyjing/Code/intgral/intcad-client-wi-r17c`
- Branch: `feat/work-items-r25` at `8675306d` (main line)
- Head: `90064b81`
- Status: **DONE**

Tests and documentation only. The `project/mod.rs` edit is inside its `tests` module; no
file in the brief's fence outside the named helper was touched. No assertion removed.

## Commits

```
06a3e8cc Record the current ui-egui inventory counts in SOURCES.md
abd5b4b4 Check every provenance row in the product attribution tests
61e2a563 Own the name-test and path-within scratch folders
90064b81 Recompute the project module working hash for the test-only guard
```

`90064b81` is inventory-only and last.

## 1. `desktop/SOURCES.md` counts

Computed from `desktop/SOURCES.tsv` at `8675306d`:

- 355 rows under `crates/ui-egui/`
- 350 of them carry a frozen `source_sha256_70e6855`
- 291 `verbatim` and 59 `derived` among those 350
- the remaining 5 are `locally-authored` and have no frozen source hash

The section now shows “Byte-faithful to `70e6855` (at `8675306d`) | 291” and
“Derived changes (at `8675306d`) | 59”, keeps the original 19-file description as
import history (“The 19 import-time derived files are:”), and adds one short paragraph:
the other 40 were changed after import by Work Items and account work; per-file truth is the
`disposition` column of `SOURCES.tsv`. No list of 59 names is maintained.

Other counts checked in `SOURCES.md`: the frozen agent-task crates still say eight Rust sources
byte-identical plus two `Cargo.toml` files; the render row still says 216 frozen binaries plus
2 catalogs (the inventory has 218 rows under `assets/render`, consistent); the vendor table
counts are import facts not derived from the current disposition counts. Nothing else was
contradicted by the inventory, so nothing else was changed.

## 2. Full inventory check in `tests/test_product_attribution.py`

`ProvenanceTests.test_every_row_matches_its_file_and_disposition` walks every row and checks:
the header, five columns, no duplicate path, a non-blank row, the file exists (the three
root notice rows resolve under `desktop/assets/render/notices/`), the working hash equals
the file's SHA-256, and a `verbatim` row with a present source hash does not differ from
that source. It reuses the file's existing `read`/`sha256` helpers and `SOURCES_TSV`
constant. All 15 tests run in about 0.27 s.

RED evidence: `r25-red-broken-row.log` first line says the working tree row
`desktop/SOURCES.tsv` was deliberately broken (working hash of `Cargo.toml` replaced with
zeros), committed tree `abd5b4b4…`, and the run fails with “working hash differs: Cargo.toml”,
`EXIT=1`. The row was restored with `git checkout -- desktop/SOURCES.tsv` and never committed.
Green evidence: `r25-attribution-green.log` at `abd5b4b4…`, `EXIT=0`.

## 3. Two test helpers own their folder

`61e2a563`.

- `project/mod.rs` `tests::name_test_parent` returns the shared
  `crate::work_items::test_support::Temp` (`Temp::new("project-name-{label}")`); both callers
  bind it as the named `parent` and no longer call `fs::remove_dir_all`.
- `path.rs` `tests::relative_within_resolves_symlinks_and_relative_spellings` uses
  `Temp::new("path-within")` bound as the named `root`; the final `remove_dir_all` is gone.

Both folders are now removed on success and on panic. The guard was reachable as
`pub(crate) mod test_support` under `#[cfg(test)]`, so no visibility was widened and no
second implementation was needed.

## Checks at the final commit

Every recorded log starts with the full SHA of a clean committed tree
(`90064b813d2f440394c3f8a09f4e0d70a89eed9d`), except the deliberately broken-row RED log,
which names the broken working row and the committed tree instead; every log ends with
`EXIT=<n>`. Private `TMPDIR=/tmp/opencode/r25-tmp-*` per cargo run; zero entries afterwards.

| Log | Result |
|---|---|
| `r25-project-default.log` | `-p intcad-project`, `EXIT=0`; lib 287 passed/23 ignored, integration 14/19/80(3 ignored)/68/17/1; leftovers 0 |
| `r25-project-support.log` | `--features test-support`, `EXIT=0`; lib 287 passed/23 ignored, integration 14/19/80(3 ignored)/69/17/1; leftovers 0 |
| `r25-project-default.log` (named tests) | `create_refuses_a_design_name_windows_cannot_commit`, `relative_within_resolves_symlinks_and_relative_spellings`, `create_accepts_a_folder_name_that_is_only_a_windows_problem` all `ok` |
| `r25-clippy.log` | `-p intcad-project --tests -- -D warnings`, `EXIT=0` |
| `r25-attribution.log` | 15 tests `OK`, `EXIT=0` |
| `r25-sources-check.log` | `python3 -I sources_check.py desktop`: `rows=1323 problems=0`, `EXIT=0` |
| `r25-diff-check.log` | `git diff --check 8675306d..HEAD`, `EXIT=0` |
| `r25-inventory-audit` (run during hashing) | `rows=1323 checked=1320 stale=0 verbatim_changed=0`, `EXIT=0` |

`90064b81` updates only the working hash of `crates/project/src/project/mod.rs`; `path.rs`
is not an indexed row and `SOURCES.md` is not indexed.

## Concerns

None. The only intentional red state is the temporary working-tree row used for
`r25-red-broken-row.log`; it was restored before the green run and never committed.
- Fix 1 (`8d912557`): the ui-egui counts are stated as of 2026-12-13 instead of an unpushed commit id, and the paragraph names `test_every_row_matches_its_file_and_disposition`; SOURCES.md is not an indexed row, so SOURCES.tsv needed no hash change.
- Fix 1 checks: `r25-fix1-attribution.log` (15 tests OK, `EXIT=0`) and `r25-fix1-diff-check.log` (`EXIT=0`), both starting with full SHA `8d912557275bc01b421d25445079bfd63bbe344b`.
- Fix 2 (`928d7eb4`): the row test now requires exactly five non-empty columns and a known disposition, and holds every `verbatim*` row to its source hash; `r25-fix2-red.log` (deliberately broken working rows on tree `8d912557…`) fails each of the four break kinds (missing column, empty rights basis, unknown disposition, verbatim-family source mismatch), and the real ledger passes 15 tests in 0.098 s.
- Fix 2 packaging counts: 16 `packaging/` rows at head, 10 `verbatim` and 6 `derived`; `SOURCES.md` now keeps the import-time 14-byte-exact/2-adapted history and states the current counts as of 2026-12-13. Other count statements checked against the ledger and left unchanged: ui-egui 350 frozen rows (291/59), render 216 private assets + 2 catalogs + 3 notices, agent-task 8 Rust sources verbatim + 2 `modified-manifest` Cargo.toml, `suspend-clock`/`threedx-client` Cargo.toml verbatim; the six import-time Assistant frontend inputs are now described as history, since `assistant.js` and `style.css` are `derived` at head.
- Fix 2 checks: `r25-fix2-attribution.log` (15 tests OK, `EXIT=0`), `r25-fix2-sources-check.log` (`rows=1323 problems=0`, `EXIT=0`) and `r25-fix2-diff-check.log` (`EXIT=0`), all headed by full SHA `928d7eb4a3ada1e510b84a7afbdadb0bf8f932de`; SOURCES.md and the tests are not indexed rows, so no SOURCES.tsv hash change was needed.
