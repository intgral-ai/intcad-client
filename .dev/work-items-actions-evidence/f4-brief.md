# F4 — final-review fixes in the Tickets / Work Items page

You are implementing a small set of fixes in the web page embedded in a desktop CAD
application (IntCAD). The page is React/TypeScript under
`desktop/packages/assistant-web/src/tickets/`; the desktop host (Rust) sends it a state
object and receives messages (`host.ts`: `post`, `ask`). The person using it is a CAD
user who does not know Git. Two rules matter here: the page never tells the person that
nothing changed when a write cannot be verified, and it never offers a control the host
is certain to refuse or leaves a state with no way forward.

These come from a whole-branch final review. Findings verbatim:
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/final-review-findings.md`
(seat C, IDs below; read each before you start); rulings: `final-review-rulings.md` in
the same folder. The owner's standing instruction: keep the engineering simple — the
smallest change that makes each statement true.

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only (clean on
`feat/work-items-r25`). Create `feat/work-items-f4` at
`635513fa833e1b7ece626d32aaa297a82e843667`.

Fence: three other tasks run in other checkouts. Yours: the `.tsx` files and
`shared.ts` / `steps.tsx` under `desktop/packages/assistant-web/src/tickets/`. Not
yours: `host.ts` `post` (another task changes how messages are stamped — do not touch
that function; adding a field to a state type is fine), every Rust file, the locale
overlays (use strings that already exist in `state.strings`; if an item cannot be done
without a new sentence, stop that item and report the sentence you need).

Do not build the Rust host. What you need:
- bundle: `node desktop/packages/assistant-web/tools/build.mjs --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra --write`
  then the same with `--check`. Never hand-edit `dist/`. The regenerated bundle goes in
  its own commit.
- headless page checks: `bash /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/run-browser.sh "$PWD"`
  runs the shared fixtures (they must stay green; do not edit them). For your own
  cases copy the fixture folder
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser` to a private
  `browser-f4/` next to it and run with `WI_BROWSER_FIXTURES=<that folder>`; hand back a
  patch `f4-fixture.patch` relative to the shared folder. `r23-browser.mjs` in the same
  evidence folder shows how a single-file page test mocks the host (`window.ipc`,
  injected state) — follow it.

## Items

1. **C2 (P1, latent) — comparison view after a publish whose answer was lost.**
   `WorkItemsComparisonView.tsx` ~134–141: when the publish may have landed but no
   acknowledgment came, the failure notice says the outcome is uncertain while the
   candidate still says "The task has not changed" and offers Publish again. In that
   state: no "has not changed" assurance, no Publish, and the existing refresh / check
   action so the person can see what the task is now.
2. **C3 (P2) — the smallest truthful form.** Comparing against the task that is open in
   the project: Publish is enabled though the host refuses it before writing, and the
   failure can then offer Recover (nothing to recover) or a Retry wired to Prepare.
   Minimum: a refusal that happened before any write shows its reason with no Recover,
   and a retry control is shown only when it re-sends the action that failed. If the
   state the page receives already tells you the target is the open task, also disable
   Publish with the existing reason; if it does not, do not invent it — report.
3. **C4 (P2)** `WorkItemsGoalView.tsx` ~83–89: Confirm ignores `blocked` (another write
   is running; the banner is shown). Disable it while blocked; the open review stays.
4. **C5 (P2)** `WorkItemRequirementForm.tsx` ~30–40, 84–93: after a receipt timeout the
   form says "Do not submit again" and re-enables Submit — keep Submit disabled until the
   page has refreshed and the pin is current. `WorkItemDefinitionForm.tsx` ~70–81,
   102–110, 197: in the uncertain state Cancel is locked and Refresh never unlocks the
   form — the person can always close the form (draft kept as today), and a refresh that
   brings a matching receipt settles it.
5. **C14 (P2)** `WorkItemsView.tsx` ~41–44: after a setup failure that may have written,
   the page can offer Recover although there is no snapshot and the host rejects it.
   Offer the setup check again (the existing setup action) instead.
6. **C15 (P2)** `steps.tsx` ~104–108 with `View.tsx` ~125–158: a queued edit that is
   dropped because the session changed explains itself only through a toast, and the
   toaster is not mounted when the page has switched to a Work Items project or the
   empty state. Mount the notification once at the shared page boundary so it shows on
   every Tickets surface.
7. **B3, page half (P2)** `WorkItemsView.tsx` ~492: Inspect (look at saved changes that
   are not recorded yet) is hidden together with Record now when the person is signed
   out. It is a read: show it signed out (Record now stays hidden / replaced by the
   sign-in line as today). Another task makes the host answer it.

Not yours (ruled P3 or deferred, see the rulings file): C6, C7, C9, C10, C11, C13.

## Process and checks

For each item: first a failing page test in your private fixture copy or a single-file
test like `r23-browser.mjs` (commit tests under the evidence folder are not in the
repository — record the RED run in a log instead), then the change. Commits: page
sources (one or several), then the regenerated bundle alone, then `desktop/SOURCES.tsv`
working hashes alone (recompute the hash of every indexed file you changed, including
`dist/` files; `python3 /home/hyjing/Code/intgral/.dev/work-items-actions-evidence/inventory-audit.py .`
must end `stale=0`). Checks: bundle `--check`; shared fixtures green via
`run-browser.sh`; your private cases green; `r23-browser.mjs` green (export `CHROMIUM`
as `run-browser.sh` does); `python3 tests/test_product_attribution.py`;
`git diff --check`. First line of every recorded log = SHA of a clean committed tree
(a RED log taken against the old bundle says so), last line `EXIT=<n>`; logs `f4-*.log`
and report `f4-report.md` in `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/`.

No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e. Return only: status,
commits, one-line test summary, per item "fixed / needs a host fact or a sentence /
could not reproduce", concerns.
