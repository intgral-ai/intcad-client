# IntCAD v0.1.4 release readiness — 2026-12-12

Read-only investigation. Refs: origin/main e74d528, origin/develop 0c62231, candidate origin/int1501/desktop-test-0.1.4 acfca17; #101 head 76ad7a9. Only this report was written.

## 1. Documented develop → release path
- Fact: product PRs target develop; Mergify `client-develop` gates on `Client change L1` + `Client develop batch` (vendor notices, `cargo check` both bins, `cargo test -p solidcraft-ui-egui --test locale_ids`; 28 min). `.github/workflows/develop-batch.yml:5,33,50,60`; `.mergify.yml:40-54`.
- Fact: there is no automatic develop→main path. `integration/desktop-ci` is a separate, stale queue at d65524c (only #24/#25/#27; no product commits). `integration-batch.yml` checks notices + `cargo metadata` (5 min); `integration-l1.yml` checks attribution + workflow tests (3 min). Main is root diagnostic/release control and has no `desktop/` workspace (`AGENTS.md:52-53,88-94,128-138`; `git cat-file -e origin/main:desktop/Cargo.toml` → absent).
- Fact: the release line is a pinned candidate branch. `desktop-release.yml` (manual dispatch only; exact main/repo/actor/first-attempt gates) calls `desktop-build.yml`, which admits candidate acfca17 from `int1501/desktop-test-0.1.4`, verifies tree/lock and the Platform e8c576e record, builds Linux/Windows/macOS release binaries, runs CLI save/reopen, and uploads private evidence. A direct `desktop-build` dispatch runs the same three lanes without release admission or packaging. `desktop-release.yml:18-32`; `desktop-build.yml:321`; `.github/scripts/desktop_build_policy.py:22-37`.
- Fact: no automation was found that creates or advances the candidate pin; `main` AGENTS requires separate authorization to change it and to publish artifacts (`AGENTS.md:137-138`). Recent merges: #146 (cache), #130 (Platform pin/evidence), #83 (eight-package wiring), #127 (develop batch), #24–#27 (integration CI), #48 (release-fix bootstrap).
- Fact: `release-fix-batch.yml` exists only on `release-fix/0.1.4` (c0e1688), not main/develop; it does three native debug builds + `--version` smoke and an aggregate, 25 min per lane.
- Fact: packaging is off. The eight package jobs (Linux deb/rpm/AppImage/tar/Arch/Flatpak, Windows MSI, macOS DMG) are gated by `.github/release-drafts/linux_tarball_policy.json:4` `enabled:false`; run 48718769342 skipped all eight. `release_readiness` only reads back accepted bytes and "never signs, promotes or publishes" (`desktop-build.yml:2055-2059`).
- Fact: the GitHub release is manual and separately authorized. `intcad-releases` has no workflows; v0.1.3's tag points at release-repo commit 3251fad and its 51 assets were uploaded 2026-11-28. Client workflows forbid `gh release` (`test_desktop_release_caller.py:262-267`).

## 2. Why the 2026-12-11 runs failed; third pass
- Fact: run 48691526262 (ea94b68) failed in `build` job 149668436781 at 01:39:19, step "Build and verify the exact staged Desktop and CLI": `verify_platform` called GET `/repos/intgral-ai/intcad-platform/actions/artifacts/16469545983` and got HTTP 403 → `PolicyError`. Platform is public; the same endpoint returns 200 now; the build job has only `contents:read` and calls it unauthenticated. Consistent with a transient GitHub API/rate-limit failure, not source or cache.
- Fact: run 48710564193 (ea94b68) built successfully (04:06:30–04:38:54), then job 149752696123 "Save the private Windows sccache snapshot" failed at 04:54:00 after 3 s with zero steps and no log: job-start/runner infrastructure, not source. The known Windows-save defect is the 600 s upload cap: in run 48691526262 the save step fell back after 606 s (02:28:51–02:38:57); #146 later moved save work to Ubuntu (`e74d528`).
- Fact: run 48718769342 (same ea94b68, same pin, no source change) passed: build 5m11, Windows 57m14, Windows save 11m27, total 70m24. The pass is a retry, not a fix.
- Fact/Guess: e74d528 (merged 06:23, after run 3 ended 06:21:42) does not invalidate acfca17 evidence, but no hosted release run exists on it; a fresh dispatch uses the new Linux-hosted Windows save path (unproven in a release run), and any new candidate needs a new qualification. Run 3 produced no packages, so it cannot support installer publication.

## 3. Develop risks not about Work Items, ranked
1. Fact: develop is 15 commits ahead of acfca17; the current pin omits account entry #147/#149/#152, message ids, RTL and GTK work. Advancing the pin requires new policy constants + approvals (source revision/tree/lock) or release admission fails (`desktop_build_policy.py:22-37`; approvals `:5-12`; `release_admission.py:266-270`).
2. Fact: develop's own `desktop/SOURCES.md:3-5` says "partial candidate … no desktop acceptance"; no release evidence exists for develop's desktop at all.
3. Fact: develop pins Platform bf8988db (`desktop/Cargo.toml:48-53`); candidate pins e8c576e. `git merge-tree --write-tree acfca17 origin/develop` is clean (ec5bf75, exit 0) and the merged lock contains only e8c576e (11 entries, 0 bf8988db), but any resolution toward develop's pin breaks the approved Platform record.
4. Fact: `git merge-tree --write-tree acfca17 76ad7a9` conflicts only in `desktop/SOURCES.tsv`; candidate records the Cargo.toml sha e47515…, develop 510c49…, #101 b0bbc5…. Recompute after merge; `tests/test_product_attribution.py:178` checks the recorded digest. #101 also edits this ledger.
5. Fact/Guess: new develop assets `account.svg`, five `assets/locales/pending/*.json`, `account_credits.rs` and tests; L1 attribution is the only notice gate, `verify_vendor_notices.py --check` runs only in develop/release-fix batches, not release, and packaging staging may omit the new assets.
6. Fact: no workflow runs `cargo test -p solidcraft` or clippy. The three host tests (`nav_bridge.rs:433`, `main.rs:2427` msaa, `main.rs:2307` viewport) will not fail qualification, but are never exercised; release build only does `cargo build --release` + CLI smoke (`desktop_build_run.py:396-397,311-345`).
7. Fact: 6295d68 binds the 0.1.4 Cargo.toml hash to SOURCES.tsv; any Cargo.toml change (Platform pin or #101's `windows-history-process` member) invalidates it. Both branches are 0.1.4, so no version-bump gate yet.
8. Fact: the current graph produces at most 8 packages; v0.1.3 shipped 51 (aarch64, Windows x86/arm64/portable, snap, FreeBSD, universal DMG, web). If v0.1.4 needs parity, it is not covered.

## 4. Open PRs touching the release line
- Fact: #106 (base develop, not draft, head 8ae0989, +6919/19 files, L1 pass 7 s) restores Assistant/Tickets source from IntCAD 70e6855. All 19 files are in #101's 111-file diff; 17/19 blobs are identical, only `host.ts` and `tickets/View.tsx` differ. #101 already contains the restored source plus WorkItems views. Merging either second is expected to add/add conflict on those two files (or #106 is redundant); #106 is also 10 develop commits behind (parent e985ab2).
- Fact: #101 (draft, 76ad7a9, L1 pass) must be un-drafted/merged; #145 (base #101, head 298e46a) is CONFLICTING and must be resolved first. #101+candidate conflicts in SOURCES.tsv (3.4).
- Fact: #78 and #23 are draft, CONFLICTING, dormant release-fast-path work on main (#78 release-draft/cache wiring; #23 desktop-build release path); neither is active and both predate e74d528. #31/#32–#39 are dormant release-draft/cache rehearsals.

## 5. Minimal checklist to v0.1.4
1. Owner: decide scope (publish existing acfca17 vs new candidate with develop+#101) and #106 order. Agent can prepare the file-level comparison (done here). Duration: decision only.
2. Owner: resolve #145, un-draft/queue #101, merge #106 or close it as superseded. Automation: Mergify queue; ~7 min develop batch + L1 7 s. Agent can prepare conflict resolution/PR text but cannot merge.
3. Owner (separate authorization): advance `int1501/desktop-test-0.1.4` to the chosen commit, keep Platform e8c576e, update policy constants, approvals, SOURCES.tsv/SOURCES.md. With #101 the merged lock becomes 070424…; without #101 it stays a9e9…. Agent can prepare the exact patch and ledger hashes locally. Guess: 1–2 h.
4. Owner: land the pin/approval/ledger change on main via PR (0 approvals required). Agent prepare.
5. Owner (actor 61653609): dispatch `Protected Client release qualification`. Automation: 70 min warm (run 3), ~64 min observed cold; package time unmeasured. If installers are required, first land `enabled:true`, approve `intcad-linux-tarball-approval`, supply exact-run acceptance records; then a new run is mandatory.
6. Owner/Release approver: authorize publication; create tag/release v0.1.4 in intcad-releases and upload verified assets + SHA256SUMS + minisig. v0.1.3 upload took ~3m41s; approval/review is the long pole. Agent can prepare notes, checksums, verification commands.
7. Agent/owner: verify downloads/checksums/update feed and write the v0.1.4 distribution record.
- Parallel today (no shared-branch change): #106 vs #101 decision memo; candidate merge simulation (only SOURCES.tsv conflict); policy/approval/ledger diff; release-notes draft; packaging-enablement proposal; list of owner approvals needed.

## Could not verify
- No v0.1.4 runbook or automated candidate-advance/develop→main workflow exists in the client repo or intcad-doc search.
- Exact cause of the 403 (primary vs secondary rate limit) — no response headers in the log.
- Cause of run 2's 3 s zero-step job failure — no log.
- Package build/install/acceptance timings and records — all package jobs skipped; no v0.1.4 package evidence.
- Whether the owner requires v0.1.3 asset parity or accepts the 8-package graph.
- Whether the clean Cargo.lock merge is valid under `cargo --locked` — no build/test was run.
- Wiki revision (private); used intcad-doc GitHub main 1b9ba09, not the served Wiki.
