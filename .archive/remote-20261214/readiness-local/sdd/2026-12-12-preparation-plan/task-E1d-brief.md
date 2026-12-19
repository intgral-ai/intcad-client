### Task E1d: Release notes, distribution record, and Work Items follow-up (Docs only)

This is the documentation part of Task E1 in `release-prep/v0.1.4/2026-12-12-preparation-plan.md`. Read the approved design `release-prep/v0.1.4/2026-12-12-readiness-design.md` ("Release and documentation boundaries") and the evidence ledger `progress.md` beside this brief. Before writing, read `docs/system/repository-workflow.md#documentation-navigability-standard` and the Google writing references listed in `/tmp/opencode/intcad-014-preflight-1212.md`. Record the sections and URLs you read.

Constraints: no Client changes, no Rust or desktop builds (the host is loaded by a VM build), no push, no PR, no Wiki publication. Keep raw evidence, home-directory paths, screenshots, credentials and personal data out of every file. Cite evidence by commit, run ID, artifact ID, or SHA-256.

#### Part 1: `docs-014-readiness`, branch `prep/v014-readiness` at `857017d` (unpushed)

- [ ] Add `release-prep/v0.1.4/release-notes.md`: English draft of the public release notes. Open with a status line saying it is a draft and must not be published until the distribution record shows every gate passed. Describe only approved scope in user terms:
  - Desktop account (on `develop` `0c62231`): one title-bar account button and panel (#139, #149), browser sign-in in one press (#140, #152), signed-in email and available credits (#147). Read-only explanation when a configured build cannot use secure storage (#164 local fix `9661689`, review open).
  - Work Items: #101 foundation `76ad7a9`, #145 desktop actions `298e46a`, assistant flow interim input `f405cce` (not complete: #154, #158, #172 and new panel UX acceptance outstanding). Git for Windows guidance and setup errors (#163, #170, pending). Entry shown by default on fresh installs and when no preference is saved; an explicit choice, including off, is kept (pending). Visibility never grants write access.
  - Do not present #165 (test-only, Client PR #173) as user-facing. Do not claim packages, signing, updater compatibility, macOS, or real sign-in results.
  - Add a reviewer table after the proposed text: claim → source (PR, issue, commit) → evidence still required → current status (`PASS`, `FAIL`, `BLOCKED`, `NOT_RUN`). A claim without passing evidence must be removed or reworded before publication.
- [ ] Add `release-prep/v0.1.4/distribution-record.md`, modeled on `docs/releases/v0.1.3-distribution.md`. Fill in only verified facts from `progress.md` and the design, for example: protected policy on Client `main` `e74d528` still pins `int1501/desktop-test-0.1.4@acfca17` (tree `25a3fef`, lock `a9e9ef08…`), Engine `e8c576e`, while `develop` uses Engine `bf8988d`; Platform artifacts `16444314125` and `16469545983` were unexpired on 12 December and expire 2026-12-17T19:22:43Z and 2026-12-17T23:40:36Z and qualify only the old candidate; packaging policy `enabled: false`; environment `intcad-linux-tarball-approval` absent (only `production`, `staging`); 0 of 8 packages built; account build inputs not injected in protected builds; latest public release `v0.1.3`. List local Linux and Windows smoke results as non-qualifying evidence with their SHA-256 values and `BLOCKED`/`NOT_RUN` steps. Leave tag, asset names and checksums as "not yet produced".
- [ ] Self-check both files against the claims table and the design. Commit only these two files with a scoped message.

#### Part 2: `docs-014-work-items`, branch `docs/v014-work-items-scope` at `cc6b558` (= Docs PR #69 head)

- [ ] Run `git ls-remote origin refs/pull/69/head`. If it is no longer `cc6b5583e9a0403de261fc9730c82905ef599da6`, stop and report; do not rebase over concurrent edits.
- [ ] In `docs/future/work-items.md`, make the smallest edits that keep requirements, candidates and verified results distinct:
  - Git versions: 2.26 baseline, 2.34 required for the definition transaction, and Git for Windows 2.56.1.2 as a previously tested version recorded separately from new results.
  - Default: at `298e46a` the stored `part_tickets` default is off, so the entry is hidden; the approved v0.1.4 behavior shows it on fresh installs and when no preference is saved, keeps an explicit choice (including off), does not force the panel open or override a hidden rail, and keeps the third-result editor's forced-off behavior. An older stored `false` that cannot be distinguished from a user choice is kept; state this limitation.
  - Link #163, #170, #165 and Client PR #173 where they belong. Keep the page's existing structure and wording elsewhere.
- [ ] Commit the Markdown. Then follow `README.md` "Update the publication manifest" and commit `candidate/publication-manifest.json` separately.
- [ ] Follow the README "Local build" from a clean checkout of that commit, with `PATH=/nix/store/b71pp6v8i9v6cjv6d3qnhbsb29p73bcz-nodejs-24.22.3/bin:/nix/store/p1wbfmn34mww6vad5wghzjbay5msflv1-python3-3.12.16/bin:$PATH`. Use a fresh `mktemp -d` under `/tmp/opencode`. Inspect the rendered page and the Pagefind records for the changed text and for anything readers should not receive. Report exact command results.

Write `task-E1d-report.md` beside this brief: commits (SHA), files, sections and URLs read, claims removed or held, build and manifest results, open gaps.
