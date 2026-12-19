# Plan 3 Task 10 — independent task review (readable, keyboard-usable panel; panel checklist cleared)

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch `feat/work-items-agent-first-p2t3`).
**Use only `git show` / `git diff` / `git grep` on the SHAs below, never the working tree** (an
implementer keeps working there). No builds, tests, edits, git state changes, GitHub writes or
subagents.

## Under review

`a06e9fe5` (tests) → `63be1003` (fix: read manual waivers, refuse guessed closures, plain panel
text) → `e2dc2c2c`, `1d34b8d3`, `18773691` (side change classified as a write; unused branch word
retired), `a782ba3c`, `d69cdaf6` (untitled Save As message in the native status). Diff:
`…/evidence/review-p3t10.diff` (= `git diff a06e9fe5^ d69cdaf6`, bundle excluded; 14 files
+178/−40). Brief `…/p3t10-brief.md`; plan `…/2026-12-12-agent-first-plan-3-panel.md` Task 10 +
Global Constraints + Review Focus 6; panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md` §5,
§4.5, §4.8, §8 items 6–8; report `…/evidence/p3-10-report.md` (named tests; each panel-checklist
item → commit or stated reason); checklist
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md` section "Plan 3
panel checklist" (two items ruled P3 → #202 by the controller; one, the acceptance interruption
after the write, assigned to Task 11's matrix).

Controller verified at `d69cdaf6`: RED `a06e9fe5` (closure group: manual waiver row missing,
unpinned legacy receipt matched a guessed closure; page-word test fails on "selected tip"); GREEN
closure delivery-result tests, page-word / actor tests, ten browser fixtures EN/ZH ×3, seven UI
suites + `window_work`, project both modes, strict clippy, wasm, MCP, bundle, attribution,
inventory; whole host 925 + exactly the three long-known failures. **Note:** the three named
browser tests (`noTechnicalTextOutsideDisclosure`, `oneVisiblePrimaryAt1024x720`,
`goalJourneyByWheelTabEnter`) passed on the unchanged bundle (earlier tasks had already cleaned
the text); judge whether they are strong enough to catch a regression.

## Check

1. **Coverage of the text scan:** every Work Items surface (home, goal flow, acceptance, decision
   + preview, comparison, history, delivered result, notices, forms, read-only legacy goals,
   signed-out) in EN and ZH, visible text + `title` + accessible names, with hostile values; any
   Git term, id, ref, hash, path, account id or raw error outside collapsed, keyboard-reachable,
   copyable details is a finding (user-authored project text excluded).
2. **Keyboard and layout:** one primary action per actionable card; review pages keep the primary
   bottom-right while the body scrolls at 1024×720 EN/ZH; Tab order reaches it; Enter acts; focus
   returns sensibly after closing a page; verdicts readable without colour.
3. **The checklist items Task 10 ticked** are really fixed (manual-requirement waiver shows who and
   why from the pinned decision; one true sentence when the delivered model is absent; unpinned
   legacy closures "unavailable"; "selected tip" gone; no "Editing branch <name>"; old disclosure
   copyable; untitled Save As failure stated; standalone requirement-edit fallback and acceptance
   handler — the report gives reasons instead of new entries: judge them).
4. **Simplicity:** duplicated scanners or word lists, state that could be derived.

Output — three lists with `path:line` at `d69cdaf6`: **Blocking** (Git terms / ids / raw errors in
normal text; a false statement; a dead end; a primary action unreachable by keyboard — reachable
without Git tools), **Checklist**, **Simpler**. Under 18 lines, then exactly one line:
`FINAL P3T10: no open blocking P1/P2` or `FINAL P3T10: blocking P1/P2 remain — <list>`.
