# Task E1d report: release notes, distribution record, Work Items follow-up

Status: DONE_WITH_CONCERNS (local commits only; nothing pushed, no PR, no Wiki publication)

## Commits

| Repository / branch | Commit | Files |
| --- | --- | --- |
| docs-014-readiness `prep/v014-readiness` (parent `857017d`) | `d9c601e0fd75221bc0d55283fa8af2936e7fa7b7` Draft v0.1.4 release notes and distribution record with claim status | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |
| docs-014-work-items `docs/v014-work-items-scope` (parent `cc6b558`) | `3c6cbe508f055a4ae7de30f4b492def12ec845b6` Separate Work Items Git versions and entry default requirements from results | `docs/future/work-items.md` (4 lines changed) |
| same | `337306725fc156adf2552fa7713d0d803dbceabd` Update Wiki publication manifest | `candidate/publication-manifest.json` (only `future/work-items.md` hash: `c21f6a65…` → `b8f30542…`) |

Both working trees clean after commit; `git diff HEAD --check` exit 0 in both. `git ls-remote origin refs/pull/69/head` = `cc6b5583e9a0403de261fc9730c82905ef599da6` before editing and again at handoff (no concurrent edits). This report is untracked (ignored by `.superpowers/sdd/.gitignore`).

## Sections and URLs read

- Brief, `progress.md`, `task-E1-brief.md`, `2026-12-12-readiness-design.md` (all sections, esp. Release and documentation boundaries, Joint acceptance, Expected behavior 3–5), `2026-12-12-preparation-plan.md` (Task E1), `/tmp/opencode/intcad-014-preflight-1212.md`.
- `docs/system/repository-workflow.md`: Documentation lifecycle and publication; Repository map; Documentation navigability standard (incl. Place a page where readers look for it, Writing references); Change flow → Documentation and Wiki content; Handoff evidence. `docs/releases/v0.1.3-distribution.md` (model). Both repos' `AGENTS.md`; work-items `README.md` (Update the publication manifest, Local build); `docs/future/work-items.md` in full.
- Google (all fetched HTTP 200, read in full): https://developers.google.com/tech-writing/one/audience, https://developers.google.com/tech-writing/one/documents, https://developers.google.com/tech-writing/two/large-docs, https://developers.google.com/style/highlights, https://developers.google.com/style/headings, https://developers.google.com/style/tables, https://developers.google.com/style/dates-times, https://developers.google.com/style/future, https://developers.google.com/style/timeless-documentation. Linked style topics beyond these (voice, person, lists, link text, UI elements) were not opened individually.
- Team Wiki `/revision.txt`: not retrieved (no credential used); not cited.

## Facts verified independently (read-only GitHub API, no Client checkout touched)

- Client `develop` head `0c62231b…`; `main` head `e74d5282…`; `0c62231` `desktop/Cargo.toml` pins Platform crates at `bf8988db…`.
- `e74d528` `.github/scripts/desktop_build_policy.py` L22–27: source `int1501/desktop-test-0.1.4` @ `acfca171…`, tree `25a3fefd…`, lock `a9e9ef08…`, Engine `e8c576e1…`; qualification run `48622176063`, artifact `16444314125`. `platform_eligibility_approvals.json`: artifact `16469545983`, run `48664651911`. `linux_tarball_policy.json`: `"enabled": false`, environment `intcad-linux-tarball-approval`; `desktop-build.yml` L926–973 gates tarball and payload uploads on it.
- Platform artifacts API (public, unauthenticated GET): `16444314125` expired=false, expires 2026-12-17T19:22:43Z; `16469545983` expired=false, expires 2026-12-17T23:40:36Z; digests recorded in the distribution record.
- `intcad-releases` latest and only listed release: `v0.1.3` (published 2026-11-28).
- PRs #147, #149, #152 merged to `develop`; #101 (`76ad7a9`) and #145 (`298e46a`) open drafts; #173 open draft, head `e468b85`, base `feat/work-items-91`. Issues #163, #164, #165, #170, #154, #158, #172 open. `9661689` not on GitHub (local only).
- At `298e46a`: `git.rs` L79–97 `WORK_ITEMS_GIT = 2.26` and refusal text; L42 "install Git to use versioned Work Items"; `panel_definition.rs` L16–19 `MIN_TRANSACTION_GIT = 2.34`, used by `available()` L383–391; `prefs.rs` L1333–1336 `part_tickets: bool = false`. Git for Windows 2.56.1.2 source: issue #163 body (#99 Windows run).

Taken from ledger/preflight without recheck (labelled as such in the record): repository environments only `production`/`staging`; account build inputs not injected; 0 of 8 packages; policy rejects `0c62231`; all local smoke results and SHA-256 values.

## Claims removed or held

- Every release-note claim RN-01…RN-13 is non-PASS: RN-01, RN-04, RN-05, RN-06 `FAIL`; RN-02, RN-03, RN-07, RN-08 `BLOCKED`; RN-09–RN-13 `NOT_RUN`.
- Held out of the proposed text: Windows upgrade restore (#164) `BLOCKED`; #165/#173 test-only; packages, signing, updater compatibility, macOS, real sign-in results.
- Removed during self-check: "changes stay on your computer until you share them" (no evidence of a sharing UI); "protected builds can't show sign-in" (inference); "packaging skips every job" narrowed to the jobs inspected; 2.34 wording narrowed to "some actions, such as creating items".
- Unconfigured Linux build showing no account entry is recorded neutrally; whether that is a FAIL against #136 is for the account owner to classify.

## Build and manifest results (docs-014-work-items at `3373067`)

PATH prefix per brief. Tools: git 2.55.0, Python 3.12.16, Node v24.22.3, npm 11.19.1. Clean tree check passed.

- `python3 candidate/publication.py <sha> --print` → diff only `future/work-items.md`; committed separately.
- README Local build in fresh `mktemp -d /tmp/opencode/e1d-wiki.XXXXXX`: `publication.py <sha>` exit 0; `pip install -r requirements-docs.txt` exit 0; `unittest … test_site.py` 19 tests OK; `npm ci` exit 0 (npm warned that the esbuild install script needs approval; build unaffected); `npm run build` exit 0, 24 pages; `release.py candidate/dist --stamp` exit 0, "Verified Starlight release 337306725fc1…"; `revision.txt` = `337306725fc156adf2552fa7713d0d803dbceabd`.
- Rendered `/future/work-items/`: all seven changed phrases present once; new anchor link `#connect-the-desktop-views-to-project-operations` resolves to an existing heading id. Pagefind fragments (decompressed): changed phrases indexed only for `/future/work-items/`; no matches for home paths, user name, `/tmp/`, email, `.local/state`, or private keys. The only `password[:=]` match is the pre-existing interactive prompt in `system/wiki-operations.md`.
- Build directory (297 MB) removed after inspection; reproducible from `3373067`. No container smoke test (no image or serving change). No preview server started.

## Open gaps

1. Docs PR #69 is not updated: the follow-up commits `3c6cbe5`/`3373067` exist only locally on `docs/v014-work-items-scope`. Pushing or opening a follow-up PR needs controller approval.
2. Release notes RN-04, RN-09–RN-13 depend on A1 fix review, C1 and D1, which are not complete; update statuses after their reviewed revisions and window results exist.
3. Environment list, account build input injection, and "0 of 8" were not independently rechecked (no tool access to repository environments).
4. Platform artifacts expire 2026-12-17; after that even `acfca17` can't be admitted without new Platform evidence.
5. Exact UI label of the Work Items preference under Preferences > Layout not verified; release notes say only **Preferences** > **Layout**.
6. Team Wiki `/revision.txt` not retrieved.

## Fix round 1

Status: DONE. New commits only, no amend, no push. PR #69 head was `cc6b5583e9a0403de261fc9730c82905ef599da6` before editing, before committing, and at handoff.

| Repository / branch | Commit | Files |
| --- | --- | --- |
| docs-014-readiness `prep/v014-readiness` (parent `d9c601e`) | `ca0523371b4907eb882ebf423241217acdc86fa6` Correct v0.1.4 claim statuses, UI names and evidence citations after review | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |
| docs-014-work-items `docs/v014-work-items-scope` (parent `3373067`) | `9a5da983e6d4799595b414ea20f748897553ed98` Limit Work Items Git and default requirements to approved behavior after review | `docs/future/work-items.md` |
| same | `f1ada569b41dee5d750e6f18276ab336522f026d` Update Wiki publication manifest | `candidate/publication-manifest.json` (only `future/work-items.md`: `b8f30542…` → `739041c2…`) |

Both trees clean; `git diff HEAD --check` exit 0 in both.

Findings addressed:

1. RN-04 `FAIL` → `BLOCKED`, original text kept; the "no window result" sentence replaced by the `9661689` Linux window result (1600/1440/1100/960 px read-only panel, no sign-in control; 800/700 px blocked by the 960×600 minimum; SHA-256 `4c0f9996…81fd`; review round open). RN-01 stays `FAIL` with this as context, not a pass. Also added the run as a fourth row in the distribution record's local smoke table (not explicitly requested; keeps the non-qualifying evidence list complete; no run ID was supplied, so none is cited).
2. `work-items.md`: removed "refuse an older Git and name the installed version"; the stored-`false` sentence now says to state the limitation in the release documentation, not an in-app hint.
3. UI names verified read-only with `git show 298e46a:` in the Client object store: `prefs.part_tickets.label` = "Show Tickets in the right rail" (`desktop/assets/locales/pending/work-items-preferences.json`); `rail.tickets` = "Tickets" (`issue115-account-and-right-rail.json`). RN-11, RN-12, RN-13 proposed text uses them; RN-11 and RN-13 evidence now include "UI label confirmed at the D1 revision". Closes open gap 5.
4. RN-08 source now links "Work from the goal panel" at `cc6b558`, marked "Approved 12 December 2026".
5. RN-09…RN-13 → `BLOCKED` (fix not implemented). Distribution record: private package checks and updater compatibility → `BLOCKED` while packaging is disabled.
6. Environments rechecked: `gh api repos/intgral-ai/intcad-client/environments` → `production`, `staging`. Account inputs: `account.rs` at `0c62231` L366–368 reads `INTCAD_WORKOS_PUBLIC_CLIENT_ID`, `INTCAD_AUTHKIT_VERIFICATION_ORIGIN`, `INTCAD_PRODUCT_HTTPS_ORIGIN`; `git show e74d528:` shows zero matches in `desktop-build.yml` (2083 lines) and `desktop-release.yml`, and `git grep` finds no reference under `.github/`. Both cited with permalinks; "preflight; not rechecked" removed. Closes open gap 3 except "0 of 8", which follows from the disabled switch.
7. "No joint candidate" replaced by "unreviewed local integration snapshots exist, but no snapshot built from reviewed inputs exists yet" (release-notes table intro, Candidate source and Joint acceptance gate rows).
8. Links added: RN-05 `b591a09` → PR #145 comment 7638839686; RN-06 Windows `298e46a` → PR #145 comment 7648828170; RN-07 → #154 comment 7651428171. Distribution record: permalinks for `linux_tarball_policy.json`, `desktop-build.yml` L926–L975 (switch and tarball jobs) and L586–L604 (Windows native payload upload, same condition; line ranges checked with `git show e74d528:`). Optional RN-05 narrowing not applied: the evidence column already requires narrowing "each finished action" while #159 is deferred.
9. Proposed-text item renamed to **Git requirements**.
10. Git-prerequisite status moved into its own paragraph ("**Git prerequisite.** Client #163 tracks the installation guidance…"); the link moved out of the bold lead-in.

Build (README Local build from clean checkout at `f1ada56`, fresh `mktemp -d /tmp/opencode/e1d-wiki-r1.XXXXXX`; git 2.55.0, Python 3.12.16, Node v24.22.3, npm 11.19.1): `publication.py <sha>` exit 0; pip exit 0; `test_site.py` 19 tests OK; `npm ci` exit 0; build exit 0, 24 pages; `release.py --stamp` exit 0, "Verified Starlight release f1ada569…"; `revision.txt` = `f1ada569b41dee5d750e6f18276ab336522f026d`.

Inspection: the rendered `/future/work-items/` contains the new sentences once each, with `Git prerequisite` as its own `<p>`. Removed phrases have 0 matches in HTML and Pagefind. Pagefind: changed text indexed only for `/future/work-items/`; no home paths, user name, `/tmp/`, email, `.local/state` or private keys. The only `password[:=]` match is still the pre-existing prompt in `system/wiki-operations.md`. Build directory (297 MB) removed.

Remaining gaps: 1, 2, 4 and 6 above still apply; all claims remain non-PASS.

## Refresh round 2

Status: DONE. New commits only, no amend, no push, no Rust builds, no subagents. Remote refs before editing, before committing and at handoff: `refs/pull/69/head` = `cc6b5583e9a0403de261fc9730c82905ef599da6`, `refs/heads/docs/v014-work-items-scope` = `f1ada569b41dee5d750e6f18276ab336522f026d` (local branch is now 2 commits ahead, unpushed).

| Repository / branch | Commit | Files |
| --- | --- | --- |
| docs-014-readiness `prep/v014-readiness` (parent `ca05233`) | `10966b85f03808552e0a7c4e0db5a03c0b1d3f73` Refresh v0.1.4 claims for reviewed account, setup and Tickets fixes | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |
| docs-014-work-items `docs/v014-work-items-scope` (parent `f1ada56`) | `8be00470adbbafaf6513e5af3061fba5a495764c` Record the Assistant sign-in rule and the unmerged Tickets and setup candidates | `docs/future/work-items.md` (3 lines) |
| same | `d134d0daf0201fb634206ddeb2ec6df027e9e4b4` Update Wiki publication manifest | `candidate/publication-manifest.json` (only `future/work-items.md`: `739041c2…` → `ef002ae7…`) |

Both trees clean; `git diff HEAD --check` exit 0 in both.

Independent read-only checks of the supplied facts:
- GitHub API: Client PR #175 draft → `develop`, head `f54e4c2c7f97329825a863b0f2291cb811e552c8`; #176 draft → `feat/work-items-desktop-actions`, head `12eef8e1c3f9d895718cd6da77e9bba7762ffb73`; #177 draft → same base, head `8ab9e38bdea73f0bafddad18a592c6a9a6684717`; Docs PR #77 draft → `docs/work-items-implementation`, head `f1ada56`. PR bodies match the stated behavior. The "Client change L1" check result was taken from the controller, not rechecked.
- `git show 12eef8e:desktop/assets/locales/pending/work-items-preferences.json`: EN label/note and ZH label/note match the supplied final text.
- `git show 298e46a:…/work_items/store.rs`: `git init` at L440–443 precedes `Git::open` at L456; `git.rs` L200–202 shows `Git::open` calls `require_version`. Unchanged at `8ab9e38`.
- `git show e74d528:.github/workflows/desktop-build.yml` L627–671: the `macos` job uses `*native-payload-upload` at L671.

Part 1 changes:
- Proposed text: RN-04 matches #175 (entry stays; credential-store/other-windows advice, restart; no sign-in or account actions). **Git requirements** now covers missing Git (steps, PATH, restart, Windows link opened only on selection, no automatic install) and Git older than 2.26 (installed version, upgrade steps, confirmation unavailable, nothing written). RN-10 uses name/email, collapsed copyable **Technical details**, and the user-initiated **Read the project again**. RN-11 states the setting is on by default. RN-12 replaced by the Assistant sign-in rule (writes need sign-in, reads don't; signed-out Assistant can read ticket state). RN-13 states that earlier versions saved the setting off in every preference file and how to turn **Show Tickets in the right rail** on.
- Reviewer table: RN-04, RN-09–RN-13 sources now cite #175/#176/#177 with heads; evidence requires a reviewed snapshot, real Linux/Windows windows (RN-12: refused signed-out write unchanged on disk, signed-in write recorded), and the `store.rs` ordering follow-up for RN-09. All remain `BLOCKED`; RN-01 remains `FAIL` with #175 as context only. No claim is `PASS`. Stale "unreviewed / not pushed / review round open / task C1/D1 / UI label confirmed" wording removed (grep: 0 matches). Table intro and gate rows say a reviewed-input snapshot is being built locally.
- Distribution record: 4th smoke row has run `20261212T214456Z` and steps 1–2 `PASS`, 3–8 `BLOCKED` (`AuthUnavailable`); intro names `9661689` as an ancestor of #175 `f54e4c2`; macOS reuse cited at `desktop-build.yml#L671`.

Part 2 changes (minimal, 3 lines): Assistant sign-in requirement added beside the visibility requirement; status paragraph links #176 at `12eef8e` as an unmerged candidate (guard decision tested, no refused write on disk because `298e46a` has no desktop route); Git prerequisite paragraph links #177 at `8ab9e38` as an unmerged candidate (dialog only, not tested in real windows) and the owner follow-up with permalinks to `store.rs` L440–L443 and L456.

Build (README Local build from clean checkout at `d134d0d`, fresh `mktemp -d /tmp/opencode/e1d-wiki-r2.XXXXXX`; git 2.55.0, Python 3.12.16, Node v24.22.3, npm 11.19.1): `publication.py <sha>` exit 0; pip exit 0; `test_site.py` 19 tests OK; `npm ci` exit 0; build exit 0, 24 pages; `release.py --stamp` exit 0, "Verified Starlight release d134d0da…"; `revision.txt` = `d134d0daf0201fb634206ddeb2ec6df027e9e4b4`.

Inspection: each new sentence and both `store.rs` permalinks appear once in the rendered `/future/work-items/`. Pagefind indexes the new text only for `/future/work-items/`; no home paths, user name, `/tmp/`, email, `.local/state` or private keys; the only `password[:=]` match is the pre-existing prompt in `system/wiki-operations.md`. Build directory (297 MB) removed.

Remaining gaps: Docs PR #77 does not yet include `8be0047`/`d134d0d` (push needs approval); no snapshot built from reviewed inputs; Windows upgrade restore not reproduced; Platform artifacts expire 2026-12-17; team Wiki `/revision.txt` not read.

## Round 3

Status: DONE. New commits only, no amend, no push, no Rust builds, no subagents. Remote refs unchanged before editing and before committing: `refs/pull/69/head` = `cc6b558…`, `refs/heads/docs/v014-work-items-scope` = `f1ada56…` (local branch now 4 commits ahead, unpushed).

| Repository / branch | Commit | Files |
| --- | --- | --- |
| docs-014-readiness `prep/v014-readiness` (parent `10966b8`) | `c7d741f368bcedaae29c0fcf674634a89cc3be24` Limit the saved Tickets preference limitation to internal builds | `release-prep/v0.1.4/release-notes.md` |
| docs-014-work-items `docs/v014-work-items-scope` (parent `d134d0d`) | `4bf786e063eb71e4847572815dc339b2da28ddaa` Link the Tickets and setup candidate commits | `docs/future/work-items.md` (2 lines) |
| same | `428a86c2c1f52702050c0a1e4f06025d615cac98` Update Wiki publication manifest | `candidate/publication-manifest.json` (only `future/work-items.md`: `ef002ae7…` → `c00dde08…`) |

Both trees clean; `git diff HEAD --check` exit 0 in both.

Source check (read-only): in `intcad`, `v0.1.3^{commit}` = `48e51e0ecc75b6761b1d7a95e2b8ed75dfde33bf` (2026-11-26); `prefs.rs` there has 0 `part_tickets` matches (also confirmed through the GitHub API). `5330999892` = `53309998921ef7d8ae540b76130d8326492c3b53` (2026-11-28, "Keep part tickets behind a preference that is off…"); branches containing it: `experiment/part-tickets`, `pr/266*`, `audit/pr266-*`; the only tag containing it is `audit/pr266-pre-rebase` (not a release tag). Client `acfca17` `prefs.rs` L1337 `part_tickets: bool = false`; no `prefs.part_tickets` locale key at `acfca17` (no Preferences control). Both intcad commits exist on GitHub, so permalinks are used instead of bare SHAs.

Changes:
1. RN-13 public text: an upgrade from 0.1.3 shows **Tickets** (0.1.3 has no saved value); only internal test builds made after 28 November 2026 may have saved it off, and those stay hidden until **Preferences** > **Layout** > **Show Tickets in the right rail** is turned on. The text no longer says earlier versions showed the control or saved `false` in every file.
2. RN-13 row: the claim restated; the source cites the v0.1.3 source tag in intgral-ai/intcad (`48e51e0`, `prefs.rs` permalink), commit `5330999` (permalink), and Client `acfca17` `prefs.rs#L1337`, with the caveat (linked to the v0.1.3 distribution page) that the release tag doesn't identify the installer's source commit. The evidence still required: an upgrade from the published v0.1.3 with saved preferences, plus an upgrade from an internal build that saved `false`. Still `BLOCKED`.
3. Minor: the Git link is described as the Git for Windows "home page". The Assistant item now says "Viewing tickets and Work Items doesn't need sign-in"; the RN-12 claim cell notes that #176 counts `work_item.fetch` as a write. `work-items.md` links `12eef8e` and, for consistency, `8ab9e38`.
4. The `work-items.md` stored-`false` sentence ("A stored `false` from an earlier build cannot be distinguished…") is conditional and doesn't claim that v0.1.3 or every earlier build stored it, so it is unchanged.

Build (README Local build from clean checkout at `428a86c`, fresh `mktemp -d /tmp/opencode/e1d-wiki-r3.XXXXXX`; git 2.55.0, Python 3.12.16, Node v24.22.3, npm 11.19.1): `publication.py <sha>` exit 0; pip exit 0; `test_site.py` 19 tests OK; `npm ci` exit 0; build exit 0, 24 pages; `release.py --stamp` exit 0, "Verified Starlight release 428a86c2…"; `revision.txt` = `428a86c2c1f52702050c0a1e4f06025d615cac98`. The rendered page has both new commit links once. Pagefind indexes the changed text only for `/future/work-items/`; no home paths, user name, `/tmp/`, email, `.local/state` or private keys; the only `password[:=]` match is the pre-existing prompt in `system/wiki-operations.md`. Build directory (297 MB) removed.

Remaining gaps: Docs PR #77 lacks `8be0047`…`428a86c` (push needs approval); no snapshot built from reviewed inputs; Windows upgrade restore not reproduced; Platform artifacts expire 2026-12-17; team Wiki `/revision.txt` not read.

## Round 4

Status: DONE_WITH_CONCERNS (two supplied facts corrected after verification). `docs-014-readiness` only; no push. `docs-014-work-items` untouched at `428a86c2c1f52702050c0a1e4f06025d615cac98`, in sync with `origin/docs/v014-work-items-scope` (already pushed to Docs PR #77 by the controller).

| Commit | Files | Content |
| --- | --- | --- |
| `52f3e2a28a1b7fc134e32a2955939b1ec4e8ef7c` Clarify the Tickets cut-off date and record existing v0.1.x tags for the release owner | `release-notes.md`, `distribution-record.md` | Requested changes |
| `07d664d7da54cd6f9c4f166a4401fb25035bb7ac` Cite the GitHub v0.1.3 tag commit for the Tickets preference check | `release-notes.md` (1 line) | Correction outside the requested scope; drop it if you prefer |

`git diff HEAD --check` exit 0 before each commit; tree clean afterwards. No build needed (the files are outside `docs/`).

Requested changes:
1. "made after 28 November 2026" → "made on or after 28 November 2026" in the RN-13 public text (L101–102) and, for consistency, in the RN-13 claim cell.
2. Distribution record, after the Release identity list: a **Release-owner note on the tag**. The owner should choose where the v0.1.4 source tag lives before creating it, must not reuse or move the existing SolveCraft tags, should compare tags with GitHub rather than a local checkout, and shouldn't push all tags from a checkout that holds the upstream ones.

Verification found two of the supplied facts wrong:
- `v0.1.4`/`v0.1.5`/`v0.1.6` are **not** on GitHub `intgral-ai/intcad`. `git ls-remote origin` and the GitHub tags API list only `v0.1.0`, `v0.1.0-beta.1`, `v0.1.1`, `v0.1.2` and `v0.1.3` (8 tags in total). The three tags come from the local checkout's `upstream` remote, `https://github.com/tangency-labs/solidcraft.git`, where they are lightweight: `4ac803ab…` "Release SolveCraft 0.1.4", `683d45c2…` "Release SolveCraft 0.1.5", `74fed469…`, all on commits dated 2026-10-10. Upstream also has a different `v0.1.3` at `c90070c4…`. The note says the tags live in local checkouts that fetch that upstream, not in `intgral-ai/intcad`.
- GitHub `intgral-ai/intcad` `refs/tags/v0.1.3` is a lightweight tag at `0c85bcec498dcf5b0a89e1bef0e814057eaf675a` (2026-11-27, "Windows Assistant: restore the clock used to check paid edits (INT-1481) (#264)"). It is not `48e51e0`: that is the local checkout's `v0.1.3` tag, an ancestor of `0c85bce`. `prefs.rs` at `0c85bce` exists and has 0 `part_tickets` matches (both `git show` and the GitHub contents API), so the RN-13 conclusion holds. Commit `07d664d` switches the RN-13 citation and permalink to `0c85bce` and notes `48e51e0` as the local tag's ancestor commit.
- Confirmed as supplied: `intcad-releases` tags = `v0.1.3` only; `intcad-client` has 0 tags.

Remaining gaps: unchanged from round 3, except that Docs PR #77 is now at `428a86c`.

## Round 5

Status: DONE_WITH_CONCERNS. `docs-014-readiness` only; new commit, no push, no Rust builds, no subagents. `docs-014-work-items` untouched.

| Commit | Files |
| --- | --- |
| `b1eb92871853a8103a343bf3f111826c98669137` Record local joint acceptance results and the bounded restore in the v0.1.4 drafts (parent `07d664d`) | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |

`git diff HEAD --check` exit 0; tree clean after commit. No Wiki build needed (files outside `docs/`).

Sources read: `progress.md` (lines 40–120), `task-E1c-report.md` sections "Build and evidence identity", "Results", "Staging phase 2", "#164 evidence", "Credit drop evidence", "Final acceptance".

Independent read-only checks (13 December 2026):
- GitHub PR heads: #173 `e468b85` → `feat/work-items-91`; #175 `f54e4c2` → `develop`; #177 `035fddc`; #101 `76ad7a9`; #145 `298e46a`; Docs #77 `428a86c`; `develop` `0c62231`; `feat/work-items-agent-first` `f35365d`; `main` `e74d528`. All match the brief.
- **Discrepancy:** on GitHub, #181 is still at `0f1ff57` and #176 at `4eb6e64` (`git ls-remote` of the branches and `refs/pull/{181,176}/head`). `4e5b617` and `d61e420` exist only as local branch commits on `fix/v014-restore-164` and `fix/v014-work-items-entry`, one commit ahead of each pushed head. I confirmed that `4e5b617` changes only `SOURCES.tsv` text (2 rows) and that `d61e420`'s changes to `prefs.rs` and `prefs_tickets_tests.rs` are comment lines only (plus 1 `SOURCES.tsv` row). The documents cite the brief's heads and state that GitHub still showed `0f1ff57`/`4eb6e64` when written. Push those two commits or adjust the record.
- `512081f` tree = `078b2ec9249e5c88505b6a99671988241e3bbc93`; it contains `76ad7a9`, `298e46a`, `f35365d`, `e468b85`, `f54e4c2`, `0f1ff57`, `035fddc`, `4eb6e64`, not `4e5b617`/`d61e420`; not on any remote.
- Releases: `v0.1.3` only. Platform artifacts still `expired: false`, expiring 2026-12-17T19:22:43Z and 23:40:36Z. Environments: `production`, `staging`.

Release notes changes:
- New public item **Saved sign-in restore** (RN-14): confirms a saved sign-in even with a slow clock; after about 30 s without confirmation, "We couldn't confirm your saved sign-in." with **Try again** and **Sign out**; no access granted, saved sign-in kept.
- RN-01 public text narrowed: **Switch account** was shown but never pressed, so it is no longer claimed (also listed under held-out items).
- Status line and table intro explain "`PASS` (local joint …; rerun on the release candidate)" and the local joint.
- `PASS` (local joint `512081f`; rerun on the release candidate): RN-01, RN-03, RN-04, RN-09, RN-10, RN-11 (fresh profile and label/note; hidden rail, layout reset and forced-off editor tests only), RN-14. RN-02 is `PASS (local joint ca0f2b1; …)` because the only real sign-in ran on `ca0f2b1`; `512081f` changed token-lifetime handling and wasn't used for a new sign-in. Linux sign-in rows `NOT_RUN` (no secret service).
- Still `FAIL`: RN-05, RN-06 (earlier evidence; not rerun on the joint; #172 open). Still `BLOCKED`: RN-07 (#154 route absent; source now `f35365d`), RN-08, RN-12 (#154 route; probe on `ca0f2b1`), RN-13 (neither upgrade path run; same-build saved `false` behavior on `ca0f2b1` recorded as context).
- Sources updated to #175 `f54e4c2`, #181 `4e5b617`, #176 `d61e420`, #177 `035fddc`. The Windows-upgrade held-out item was removed (now RN-14).

Distribution record changes:
- Gate table dated 13 December; Candidate source names `512081f`; Joint acceptance `NOT_RUN` → `BLOCKED` with links to the evidence and open gates; Release notes row reworded.
- New **Candidate inputs** table (PR links, bases, heads, the commit included in `512081f`) with the local-commit caveat.
- Evidence section renamed **Local smoke and acceptance evidence (non-qualifying)**: final joint rows (Windows MSI `bf970127…`, exe `8f08ca56…`, run `20261213T044922Z`; Linux `735148f3…`, run `20261213T053211Z`), earlier joint `ca0f2b1` rows (Linux `2cd92f81…`; Windows synthetic MSI `53cab5df…`/exe `76662235…`; Windows staging MSI `438a596e…`/exe `35c098f0…`), and the 12 December develop/`9661689` rows kept.
- New **Findings for the record**: #164 cause and #181 behavior; control-channel billing (3 staging credits) handed to the account and billing owners together with the pending-settlement drain gap.
- New **Open gates** list, as supplied, plus Work Items cases 1–11 and the merge-then-rerun requirement.
- Private-data check: no paths, emails, account or operation IDs, staging client ID, or staging hostnames (grep clean). Run IDs and hashes only.

Remaining gaps: `4e5b617`/`d61e420` unpushed (see above); `prep/v014-readiness` unpushed (10 commits ahead of `origin/main`); all release gates closed.

## Round 6

Status: DONE. `docs-014-readiness` only; new commit, no push.

| Commit | Files |
| --- | --- |
| `daa0e33a770775f30d062264c9a42e1c284bd057` Name the final local snapshot and drop the unpushed-head note (parent `b1eb928`) | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |

`git diff HEAD --check` exit 0; tree clean; branch 11 commits ahead of `origin/main`, unpushed.

Verification (read-only):
- `gh pr view 176` and `gh pr view 181`: #176 `fix/v014-work-items-entry@d61e420` → `feat/work-items-desktop-actions`; #181 `fix/v014-restore-164@4e5b617` → `fix/v014-account-164`; both OPEN, draft. The round 5 discrepancy is resolved.
- `06b457955b910db4cb45616b421fc42d56532ce9`: tree `5e45acbd1046d3419cfc072c74952fd51f3ec01b`; parents `1f6805f` and `4e5b617`; contains `512081f`, `4e5b617` and `d61e420`; on no remote. `git diff 512081f 06b4579` touches only `desktop/SOURCES.tsv` (3 rows), `prefs.rs` and `prefs_tickets_tests.rs`; the non-comment +/- lines in the two Rust files: none. The SOURCES, attribution, notices and scripts rechecks on `06b4579` are taken from the controller and were not rerun here.

Changes:
- Distribution record: the "GitHub still showed `0f1ff57`/`4eb6e64`" note is removed. The Candidate source gate names `512081f` as the accepted build and `06b4579` (tree `5e45acb`) as the final local snapshot, which adds only comment and `SOURCES.tsv` text. The candidate-inputs table has separate "In `512081f` (accepted)" and "In `06b4579` (final)" columns (#181 `0f1ff57` → `4e5b617`, #176 `4eb6e64` → `d61e420`). A paragraph explains the text-only difference, the rechecks, and that the GUI acceptance on `512081f` still applies. The evidence heading is now "Accepted joint snapshot `512081f`", with a note that no GUI run used `06b4579`.
- Release notes: the status line and the terms list name `06b4579` as the final local snapshot, with the same text-only explanation. Statuses are unchanged.
- Private-data grep: the only hit is `op_` inside `desktop_build_policy` (false positive); a strict check for operation or session IDs, home paths and emails finds nothing.

Remaining gaps: `prep/v014-readiness` unpushed; all release gates closed (see the distribution record's open gates).

## Round 7

Status: DONE. `docs-014-readiness` only; new commit, no push.

| Commit | Files |
| --- | --- |
| `923934003a2c439bca70e50586d727fdd37121ca` Limit the sign-in claim to recorded evidence and qualify the restore-hang cause (parent `daa0e33`) | `release-prep/v0.1.4/release-notes.md`, `release-prep/v0.1.4/distribution-record.md` |

`git diff HEAD --check` exit 0; tree clean; branch 12 commits ahead of `origin/main`, unpushed. Strict private-data check (operation/session IDs, home paths, emails, staging client ID and hosts, `/tmp/`): no matches.

Important findings:
1. **RN-02.** The public text no longer says that the browser page shows the code or asks people to compare codes. It now reads: select **Sign in with browser**; IntCAD opens the sign-in page in your browser and shows a code in the account panel; finish signing in in your browser. The status is limited to "Sign-in completed through the browser device flow: `PASS` (local joint `ca0f2b1`; rerun on the release candidate)". The recorded facts are: one press opened a URL that carried the code (`device?user_code=…`); the panel text "Your browser shows this code. Check that it matches, then confirm there."; the VM browser stopped on the AuthKit email page with nothing entered; the requester finished in their own browser from that URL. Code shown on the page and code comparison are `NOT_RUN` (not recorded). The evidence still required now includes recording both before the public text asks people to compare codes. The distribution record's `ca0f2b1` staging row is worded the same way (and now lists **Sign out** `PASS`).
2. **#164 cause.** Retitled "Cause of the reproduced restore hang" and tied to the Windows `ca0f2b1` staging reproduction. It now says that the missing `expires_in` on WorkOS staging is inferred from the code path and the clock experiment, not observed directly, and that whether the original #164 report involved a slow clock is unverified.

Minor findings:
- RN-01 is split: sign-in and **Sign out** are `PASS` (local joint `ca0f2b1`; rerun on the release candidate), and **Sign out** returned the panel to **Sign in with browser** on the Windows staging build. The entry and the Linux storage panel are `PASS` (local joint `512081f`; rerun on the release candidate), with the Windows signed-in panel's **Sign out** marked "not pressed" there. Width checks are labeled `ca0f2b1` (synthetic).
- The terms list now says which Windows builds used which values. On `512081f`, Windows used staging. On `ca0f2b1`, a synthetic build covered the account-entry widths, the Git for Windows link and the Tickets default and explicit off; a staging build covered sign-in, **Sign out**, email and credits, and restore.
- `ca0f2b1` is described as lacking #181 and having earlier rounds of #176/#177 and the assistant branch at `f405cce`. RN-13 now says "a build of the same source", because the explicit off was saved by the synthetic build and turned back on in the staging build.
- RN-14 public text: "Until then" → "Until the sign-in is confirmed".
