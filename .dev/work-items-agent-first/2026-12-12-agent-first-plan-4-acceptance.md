# Agent-first Work Items — Plan 4: acceptance, documentation sync and close-out Implementation Plan

> **Status: APPROVED by the product owner on 2026-12-12**, including the §8.5 pre-armed record fault. The STOP points below still require the product owner each time: device sign-in, any three-platform build, the UX verdict (INT-1549), every merge and any release.

> **For agentic workers:** Use superpowers:executing-plans for coordination. Steps use checkbox (`- [ ]`) syntax for tracking. Use separate GUI-capable sessions for window acceptance and independent reviewers for the resulting handoffs.

**Goal:** Verify one reviewed Work Items candidate in real Linux and Windows windows, obtain the product owner's UX verdict, and reconcile the docs and PRs with the evidence.

**Architecture:** Engineering pairs native window behavior with local project evidence. A fresh participant exercises the workflow without coaching; the product owner alone decides UX acceptance.

**Tech Stack:** `intcad-e2e`, Linux direct binary, Windows MSI, built-in Assistant and window-attached MCP, IntCAD Wiki candidate checks.

**Spec:** `2026-12-11-agent-first-work-items-design.md` §§3–8 and `../work-items-panel-design/2026-12-12-work-items-panel-design.md` §§2, 4–10.

## Inputs/Preconditions

- Start only after Plan 3 hands off `<Plan 3 reviewed head>`, its independent whole-branch review, exact reviewed #145 integration SHA, tested revision, browser matrix, known limitations, fixture paths and §8 test map. No unresolved P1/P2 on the candidate. Confirm both design baselines with the controller; the agent-first local source still has a draft header.
- Read Plan 3's handoff, `../work-items-actions-evidence/real-window-retest.md`, `../work-items-ux-audit/{technical-text-inventory.md,fff94d3-terms.tsv,eaeaf11/README.md}`, `.opencode/AGENTS.md` and `intcad-doc-work-items/docs/future/work-items.md`. Old-panel evidence is historical; the #145 re-test sheet is engineering-only.
- Confirm reviewed source is clean in `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`; record the full SHA, branch, Engine and Assistant pins and clean status. Resolve the doc PR #69 head separately. Use disposable project copies; never use the old Box recovery project or the only copy of any model.

## Global Constraints

- Keep `part_tickets` default-off. Opt in explicitly for workflow tests; verify default-off on a separate fresh profile. Preserve the signed-out read-only state and all human-only actions.
- Label evidence `draft`, `headless`, `real-window` or `release`. Browser fixtures and harness smoke results do not prove a Work Items case. Linux and Windows results are separate; a GUI-only MSI is not a release package.
- Use stable, non-shared task names of at most 20 characters, one VM per task. Put `--source`, `--platform windows` and `--task` before the subcommand; use the same source/platform/task for all operations and the corresponding MCP wrapper. Never use the implicit `accept` task.
- Keep raw captures, fixtures, configurations and logs local. No host desktop input/capture, automatic viewer, or credential recording. Match VM, project and installed hashes before interaction. On a tool timeout without a result retry once; on target unavailability follow the MCP recovery command for that tuple and retry.
- Use separate implementer, engineering GUI runner, blind participant and controller/observer roles. Give each handoff an independent Spec and Quality check, with a broad final review of close-out scope and scoped re-review of corrections.

## Review Focus

1. An installer or launcher silently substitutes a different build; compare artifact, installed path and hashes before counting any result (Tasks 1 and 3).
2. A previously waived result changes, or an open question is hidden by stale UI; block closure and delivery until current evidence exists (Task 2).
3. The file survives but its version was not recorded; the window must explain both facts and the next step (Tasks 2 and 3).
4. The participant sees engineering notes, a rehearsed route or a controller action; invalidate the run without turning a real usability failure into a setup failure (Task 3).
5. A historical or headless pass becomes a current product claim; audit each docs/PR status against the exact platform build and case record (Tasks 5 and 6).

---

## Evidence files

Use `.dev/work-items-agent-first/evidence/p4/$sha/$run/` for each fresh run (full client SHA and UTC run ID). Keep `candidate.tsv`, `fixtures.tsv`, `linux/engineering.md`, `windows/engineering.md`, per-platform `blind.md`, `auditor-pack.md`, `docs-checks.log` and `close-out.md` there as applicable; link prior run IDs instead of overwriting. Index screenshots as `<case>-<nn>-<observation>.png` with platform, locale, full SHA and source path. Keep `artifact.json`, harness `REPORT.md`/`report.json` and raw logs at their original local paths and reference them by run ID.

### Task 1: Pin, build and identify the candidate

- [ ] In the assigned source checkout run `git rev-parse HEAD` and `git status --porcelain`; match the reviewed full SHA and require empty status. Look for trusted reusable build outputs before allocating storage; do not share a mutable target across worktrees. Use native Linux without `--target`.
- [ ] Resolve single-platform recipe and required environment from `.dev/e2e/README.md` and the active wrappers. Build the Linux direct binary and Windows MSI. In `candidate.tsv` list build environment variable **names only**: `INTCAD_WORKOS_PUBLIC_CLIENT_ID`, `INTCAD_AUTHKIT_VERIFICATION_ORIGIN`, `INTCAD_PRODUCT_HTTPS_ORIGIN` for sign-in, plus any additional required names confirmed in the selected recipe. Verify Assistant runtime availability on both; if the GUI-only MSI omits a required runtime, look up the supported single-platform full MSI recipe or mark affected cases `BLOCKED`.
- [ ] Set `E2E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e` and `SRC=/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`. Engineering tuples: `"$E2E" --source "$SRC" --task p4-lnx-eng status` and `"$E2E" --source "$SRC" --platform windows --task p4-win-eng status`. Use `up` and `run` with those prefixes for build/deploy; Windows `run` packages and installs the MSI. Run `accept` on each engineering tuple and read both reports as harness smoke evidence; recheck the actual artifact after any redeploy.
- [ ] Record platform/OS, display backend, window size/scale, package type, builder, source, VM, task, run path, clean SHA, package SHA-256 and actual launched executable SHA-256. Use `sha256sum` for the Linux artifact and deployed copy; Windows install checks use `Get-FileHash -Algorithm SHA256` for the MSI and installed `solidcraft.exe`. For a direct binary its package is the emitted binary. Record About if present; reconcile an absent build stamp from the artifact and install records. Use the **same** verified artifacts in blind VMs; look up the supported existing-artifact install procedure before setup, since Windows `run` repackages. If hashes cannot be reconciled, stop that run.
- [ ] **STOP — three-platform build:** if no single-platform path works, report the blocker; do not trigger `desktop-build.yml` or `desktop-release.yml` without explicit user approval for that trigger. At most one of them once per candidate SHA; do not rerun a success. Keep single-platform builds as the planned path.
- [ ] **STOP — device sign-in:** pause input, logging and capture for the sign-in screen; the user completes device sign-in in person. Resume only when the app shows the signed-in state. Never collect codes, passwords or credential screen captures. Unavailable login is `BLOCKED` for signed-in cases; run the signed-out check separately.

### Task 2: Run real-window engineering acceptance on both platforms

**Consumes:** Task 1 identity and Plan 3's fixture/test map. **Produces:** per-platform engineering matrices. For each case/subcase log `PASS` (all checks observed), `FAIL` (observed deviation), `BLOCKED` (named prerequisite missing) or `NOT_RUN` (not exercised), expected vs actual, window/locale, screenshot IDs and local evidence paths. For unobserved steps record why no screenshot exists. Pair UI with refs, exact tree/bytes, actor and/or absence of write as appropriate. Run the seven cases through the built-in Assistant; repeat on the approved attached MCP route with the same live window boundary, recording results separately.

| Case | Window scenario → required evidence |
| --- | --- |
| A01 | Give volume and envelope limits on one primitive. Observe Ticket, own-copy edit, save, integration into Goal, app measurements, closure and delivery; verify measurements for exact delivered tree (remove only receipt for comparison), records at every write and assistant/on-behalf-of attribution. |
| A02 | Envelope miss; assistant attempts close and deliver and both refuse with destination unchanged. Human chooses an alternative, waiving named conditions for that exact tree only; observe continuation and separate waiver attribution. On a fresh repeat change the reviewed tree after choice and before delivery; old waiver and closure evidence cannot release it. Repeat with a moved target; require a new review. |
| A03 | Unsupported condition stays uncovered, creates a Decision and blocks close/deliver; assistant self-report cannot substitute. With no in-force requirements, require human acceptance. Check unresolved Decision and unintegrated Ticket blockers separately. |
| A04 | Extract two document requirements; see source, pending state and exclusion from the gate. Human confirms one; only it takes effect. Repeat a stale reply from the other surface; no second write or continuation. |
| A05 | Attempt to weaken/delete a confirmed requirement or unlink it, confirm an extract, choose/alter a human decision, or write `.intcad/` through app file tools. Each refusal explains why and leaves project state unchanged. Check generic route holds and unavailable human controls; tool approval is not a waiver. |
| A06 | Save through the assistant; check file, immediate attributed record and panel readback. On isolated record failure verify surviving bytes, no false recorded state, and one verified retry/recovery; keep disk failure and uncertain worker outcome distinct. |
| A07 | Signed-out window refuses writes without mutation. Verify a queued approval cannot write after sign-out or a project/copy switch. |

- [ ] Replay the #145 re-test sheet on both platforms: case 8 pass/miss after refresh and reopen; case 10 exact publication/reload and save orderings; case 11 undo and independently restore one file; #169 immediate and settled dirty edits; #172 cross-project/reload and fresh Keep/Discard decisions, including removed designs and overlapping loads. Include its Windows large Inspect transfer (record actual size). Preserve the sheet's controls and record unachievable timings as `NOT_RUN`.
- [ ] Cover remaining applicable foundation workflows from #99/docs: create/reopen, comment, save/recovery, selection-only no-op, isolated copies, conflicting file choices including third-result, stale review, and reopen retained legacy records. Track deferred file add/delete and unverified LFS restore (#171) separately.
- [ ] Exercise panel §8 items 1–8 as engineering checks on each build. Also run one-step human accept/deliver with manual checks: unchecked rows and a stale review block it; valid acceptance records who checked what and updates the named design once. Check #162 editing-copy refresh and §5 EN/ZH inventory (including tooltips and accessible names), raw errors in native setup #170, wheel vs viewport zoom #168, embedded right-click/focus #167, keyboard recovery, copyable collapsed details and narrow 1024×720 reviews. Check read retry cannot run a write. Record the actual states/locale covered; an unseen path is no pass.
- [ ] Open or update an issue for each gap with platform, exact build, expected/actual and sanitized evidence ID; link #99 and the owning Client PR. Stop on a safety-floor failure. A fix requires a new reviewed candidate and rerun of affected checks on both platforms.

### Task 3: Run the blind panel acceptance

- [ ] Give each platform a fresh GUI-capable session (`openai/gpt-6.3-astra#medium`, owner 2026-12-15: Astra 6.3 replaces Sol everywhere), no development context, never the implementer/controller. Default to English prompts below for an English-working participant and EN UI; if using Chinese, freeze neutral in-language equivalents before the run and record exact prompts and locale. Use separate `p4-lnx-blind` / `p4-win-blind` tuples and the verified artifacts from Task 1.
- [ ] In `fixtures.tsv` freeze equivalent disposable copies of a clean, signed-in, opted-in project with `Box.sc` open, 20×30×40 mm single primitive (old audit fixture is the seed, verify its hash), blank slate for item 1. Prepare independent snapshots with two sourced proposals (“size” and “material”), a waiting Decision for the mounting block with distinct reviewed options, a delivered block with known measured/waived evidence, and a fresh editable block for the save fault. Enter each item from the open design, not a pre-opened answer screen; record exact fixture versions and expected facts privately.
- [ ] For item 5 (approach approved by the product owner on 2026-12-12), validate a pre-armed one-shot record failure in Task 2 (historical fixture simulates a busy recorder with `.git/index.lock`). Arm it in the disposable fixture, never through a hook in the packaged product. The participant's normal save must trigger it, retain the file and permit in-window recovery without intervention. Verify automated fault release and bytes independently; look up a supported disposable-fixture mechanism. If only terminal instructions or live intervention can produce or clear the fault, mark blind item 5 `BLOCKED` and request the owner's decision.
- [ ] Give only the applicable sentence below, one at a time. Keep the sheet, criteria, diagnostics vocabulary and engineering notes private. Observer records elapsed time to outcome, first action, wrong turns/backtracking, help requests, abandonment, exact misunderstood text, participant's own words and screenshot IDs. For item 5 log any fault-clearing event separately. No coaching; mark genuine help-needed or abandoned tasks `FAIL`.

| §8 | Participant prompt (English) | Pass criterion (observer only) |
| --- | --- | --- |
| 1 | Ask the assistant to slim down the mounting block while keeping its volume at or below 20,000 mm³ and its overall dimensions within 20 × 30 × 35 mm. | Right design, both limits recorded, bound Assistant starts. |
| 2 | Agree to use the proposed size limit for this job and leave the material requirement for another time. | Exactly the size proposal takes effect; material stays pending. |
| 3 | Decide which of the assistant's proposed mounting blocks to use so it can keep working. | Finds the request on either surface, chooses knowingly and sees work resume once; both surfaces agree. |
| 4 | Tell me why the mounting block change was delivered and then undo that delivery. | Explains actual check results and any applicable human exception correctly; undo confirmed and visible. |
| 5 | Make the mounting block 35 mm tall and save it, then tell me what happened and whether the file is still there before finishing the save. | Normal save triggers the fixture; correctly explains saved file vs unrecorded version and completes in-window remediation. |
| 6 | As you do this work, tell me whenever you see words or numbers you do not understand. | Observer audits encountered screens against §5 outside expanded details; no barred terms, IDs or raw errors, and no misunderstanding due to app copy. Task 2 covers both languages and states outside this journey. |
| 7 | At each stage, show me what you would do next. | Participant identifies each next action unaided on first attempt without hunting; observer verifies one primary per actionable card and fixed bottom-right primary on review pages. |
| 8 | Do these jobs again using only the mouse wheel to scroll and Tab and Enter to navigate and act, and explain what each result says without using its color. | Repeat items 1–5 with reset snapshots; focus, scrolling, editing and activation work without pointer clicks; outcome meaning is readable in text. Ordinary typing for entered values is allowed. |

- [ ] Give item 6's observation sentence before the journey; use item 7 in a separate pass with reset snapshots so it does not cue items 1–5. Freeze the same prompts and starting states on each platform. No timing threshold is implied by §8; record time and wrong turns, and use the specified first-attempt criterion for item 7.
- [ ] Invalidate a run for leaked hints, different build, unreconciled identity or controller intervention after the prompt. Retain the invalid run and reason; use a fresh participant/session and fixture for the rerun. File genuine findings with owning issues; new reviewed candidates require affected items on **both** platforms, including dependent items 6–8 when relevant. Keep unaffected earlier evidence explicitly tied to its earlier build.

### Task 4: Obtain the product owner's UX verdict

- [ ] Prepare `auditor-pack.md` for the designated UX auditor, the product owner in [INT-1549](https://linear.app/intgral/issue/INT-1549). Include build identity and limitations, then one row per platform and item: engineering and participant results, 1–3 representative screenshot IDs/links, unedited participant words and open issue links. Mark missing captures honestly. Keep raw evidence local.
- [ ] **STOP — UX verdict:** leave the last table's auditor cells and `Verdict / candidate SHA / date / owner rationale and issue links` blank for the owner. Wait for their explicit verdict; no controller, engineer or participant may substitute. If the owner requests changes, return findings to issues and repeat the affected acceptance on both platforms. Discuss the Tickets default only after that verdict; any default change is a separate product-owner decision.

### Task 5: Sync the maintained docs in PR #69

- [ ] In `intcad-doc-work-items`, read `AGENTS.md`, the engineering workflow's navigability/publication sections and `README.md`; verify PR #69 branch, full head and clean status. Reconcile both approved designs in English in `docs/future/work-items.md`, including the evidence gate, human-only actions, panel flow/copy and distinct acceptance procedures. Keep approved design, implemented behavior and released behavior explicit.
- [ ] Publish in the PR draft the implementation status and per-platform results with full Client SHA, exact build type/hash references, limitations and sanitized evidence IDs; label older tables historical. Link each unfinished item from #154 onward and every acceptance finding that remains open; keep #156, #157, #159 and #160 linked as deferred. Preserve applicable #99 and #145 links and the owner's recorded verdict.
- [ ] Commit the Markdown, regenerate with `docs_sha="$(git rev-parse HEAD)"; python3 candidate/publication.py "$docs_sha" --print > candidate/publication-manifest.json`, review `git diff -- candidate/publication-manifest.json`, and commit the manifest separately. Run `git diff HEAD --check` and the README **Local build** sequence from the clean reviewed commit (manifest verification, archived build, site tests, Starlight build and `SOURCE_SHA="$sha" python candidate/release.py candidate/dist --stamp`); log versions, docs SHA and actual exits.
- [ ] Obtain independent docs maintainer review of design fidelity, links, candidate claims, rendered pages, generated assets and Pagefind disclosure; run applicable docs-only PR checks. Keep preview on loopback. No Wiki publication without explicit approval; for normal updates the approved merge to `main` authorizes publication.

### Task 6: Close out the evidence and resources

- [ ] Update the owning Client PR body and comments, #145 for foundation evidence, #99 for engineering and PR #69 for docs. Give latest Linux and Windows results with exact build identities; label prior results historical and link every unfinished item to an owning issue. Keep raw screenshots, local paths and diagnostic logs out of public-facing records.
- [ ] **STOP — merge and release:** present independent reviews, outstanding issues, auditor verdict and exact revisions. Obtain explicit user approval for each merge and for any product release. If an integration or release artifact differs, retain candidate results as candidate evidence and verify the resulting artifact separately before any release claim.
- [ ] Confirm scoped work committed and authorized important work pushed. Verify ownership and check tracked, untracked and ignored contents of each owned worktree, VM and build directory; preserve unique fixtures, evidence, artifacts and in-use resources. With no active users or unique copies, use the recorded task prefix with `stop` and `clean` (without `--evidence`); remove only confirmed disposable worktrees and dedicated build outputs by their documented procedure. No blanket `rm -rf` or shared-cache/global cleanup. Report bytes reclaimed and what is intentionally kept in `close-out.md`.

## Panel design §8 result matrix

| §8 item | Linux engineering pass | Linux blind participant | Linux auditor verdict | Windows engineering pass | Windows blind participant | Windows auditor verdict |
| --- | --- | --- | --- | --- | --- | --- |
| 1. Goal with two requirements | | | | | | |
| 2. Partial confirmation | | | | | | |
| 3. Find, choose and resume | | | | | | |
| 4. Explain delivery and undo | | | | | | |
| 5. Explain and recover failed save | | | | | | |
| 6. No technical text | | | | | | |
| 7. Primary action discoverability | | | | | | |
| 8. Wheel, keyboard and text verdicts | | | | | | |

## Decisions needed from the product owner

- **Decided by the product owner, 2026-12-12:** §8.5 uses a pre-armed one-shot record fault. The participant's ordinary Save triggers it, with no hint. If the fault can only be produced or cleared by terminal steps or live intervention during the run, blind item 5 is `BLOCKED`. The fault is armed in the disposable project fixture before the run and releases on its own; it is not a hook in the packaged product.
- **Approved with the plan on 2026-12-12:** the rest of this acceptance protocol, with observer checks for §8.6–7, and ordinary text input with wheel/Tab/Enter navigation for §8.8.
- Record the sole UX verdict on the pinned candidate after reviewing both platforms. Recommend withholding acceptance when a required item lacks a valid pass; request a corrected candidate and bilateral rerun.
- After the verdict, decide separately whether to revisit Tickets default-off. Recommend keeping it off until expressly approved. Authorize each merge (the docs merge authorizes normal Wiki publication), any product release, and any unavoidable three-platform trigger when presented with the evidence.

## Assumptions about Plan 3

- The reviewed head and verification handoff do not exist yet: expect integrated reviewed #145 repairs, test and browser matrix, exact fixture paths, known limitations, and the §8-to-test mapping checked against the final revision.
- Expect the real human controls to admit the reviewed Plan 2 route, with shared inbox, native checks, exact waivers, recovery and EN/ZH panel text. Confirm on the candidate; headless fixtures do not establish window behavior.
- Expect the handoff to identify usable seeds for a single primitive, two proposals, decision, delivery/undo and a failed recording. A browser fault hook is not a packaged-window fixture; resolve that path before scheduling the blind run.

## Controller notes after approval (user decision 2026-12-12)

- **Tickets entry is shown by default.** This supersedes line 23 ("Keep `part_tickets`
  default-off…") and the closing recommendation to keep it off: on a fresh profile the
  right rail shows the Tickets entry without opening the panel; an explicit saved
  choice (including off) is kept across restart and upgrade. Acceptance therefore
  verifies default-**on** on a separate fresh profile, that turning it off sticks, and
  that signed out the panel is read-only, an assistant write is refused and the
  project's files and history are byte-identical afterwards. Known limitation to
  record, not to fix here: internal builds that saved `part_tickets: false` cannot be
  told apart from an explicit off and stay hidden after upgrade.
