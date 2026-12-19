# P4 acceptance fixtures — design and production recipe

Read-only preparation for Plan 4. Code facts are from
`intcad-client-work-items-t2fix` at `ec5e660a` only; the working tree was not read.
This file, `expected-facts.md`, `fault-5.md` and `checklist.md` are the controller's
copy. Nothing here is shown to a blind participant.

## 0. Fixture rule

- Build every state before the participant enters the room. The participant sees only
  the app: no terminal, no Git command, no file manager, no answer screen left open.
- The controller may prepare fixtures with the app's own panels or the project layer's
  public commands. A Git command used only by the controller is acceptable **only** for
  copying/verifying the disposable folder; it must never be needed by the participant.
- Every fixture is a disposable full copy of the base project. Keep the base project and
  its history intact; never reset, rebase or delete refs in it.
- Windows copies: `robocopy /E /COPY:DAT` (include `.git`). Never `git checkout` a
  fixture on Windows, and never let a checkout convert line endings:
  `git -c core.autocrlf=false -c core.eol=lf ...`. Record `core.autocrlf` and the
  design-file SHA-256 in `fixtures.tsv`.
- Freeze one `fixtures.tsv` per run with: fixture id, platform, absolute guest path,
  design SHA-256, project baseline commit, branch tip, item ids/tips, fault state and
  the expected-facts line number. The observer keeps the expected facts private.

## 1. Base project P0

One saved `Box.sc` design: a single box primitive, **20 × 30 × 40 mm**, open in the
window. The design is the "mounting block" in the blind script.

P0 must have, before it is copied:

1. A project folder whose root is the Git top level, with `.intcad/project.toml` and a
   Work Items baseline. Use the app's version-history setup, or the public pair
   `work_item.init_preview` → `work_item.init`
   (`desktop/crates/project/src/command/work_items.rs:77-78`;
   `WorkItems::plan_init` / `apply_init`,
   `desktop/crates/project/src/work_items/store.rs:389,557`). This creates the baseline
   commit; `WorkItems::open` refuses a repository without one.
2. Git **≥ 2.34** (`MIN_TRANSACTION_GIT`,
   `desktop/crates/project/src/work_items/panel_definition.rs:20`).
3. A Git `user.name` and `user.email` for the recording account
   (`Git::require_identity`,
   `desktop/crates/project/src/work_items/git.rs:1232`). If absent, the in-window
   identity form appears; set it during prep so no blind run is blocked by it.
4. Signed-in account A (device sign-in by the owner). Work Items writes refuse without
   an account (`work_items/actor.rs`, `Actor::human`/`agent`). The controller batches
   this sign-in; never record credentials or the sign-in screen.
5. Tickets entry shown (the post-approval default-on decision; see `checklist.md`).
   The project is clean (`git status --porcelain` empty), on an attached `main` branch,
   and has no `.git/index.lock` unless a fixture is deliberately armed.
6. `delivery_target = refs/heads/main` set by a person (`work_item.set_delivery_target`;
   `store.rs:1772`) for fixtures that reach acceptance/delivery.

The participant starts from the **open design**, never from a pre-opened goal, decision
or acceptance page.

## 2. Public operations the window uses (at `ec5e660a`)

The native window admits writes through
`desktop/crates/ui-egui/src/work_items_session/dispatch.rs:34,79-101`
(`WorkAction` variants; commands `work_item.*`). The human inbox constructs
`HumanAction` (`desktop/crates/ui-egui/src/tickets/work_items_inbox.rs:189`).
The same project-layer entry points are:

| Need | Public command (window/MCP tool) | Project function |
| --- | --- | --- |
| Baseline / version history | `work_item.init_preview`, `work_item.init` | `store.rs:389,557` |
| Goal / ticket / requirement create | `work_item.create` (`command/work_items.rs:27`) | `WorkItems::create_as` (`store.rs:694`); phase goal (`store.rs:936`) |
| Pending sourced proposal | `work_item.create` as an **agent**, `requirement.source` + constraint | `create_typed` forces `RequirementState::Pending` for an agent (`command/work_items.rs:267-295`) |
| Link requirement to goal | `work_item.link_requirement` | `store.rs:2368` |
| Confirm requirement | `work_item.confirm_requirement` (`command:39`) | `store.rs:2189` |
| Record a check / measurement | `work_item.check`, `work_item.measure_volume` (`command:36,72`) | `check.rs:152,279` |
| Open a decision | `work_item.open_decision` (`command:48`) | `store.rs:1073` |
| Choose / waive | `work_item.choose_decision` (`command:51`) | `store.rs:1857` |
| Contribution copy | `work_item.start_contribution` (`dispatch.rs:100`) | `contribution.rs:294` |
| Freeze reviewed options | `work_item.integrate` (`command:87`) | `Integration::start` / `finish_review` (`integrate.rs:375,845`) |
| Close a goal | `work_item.close_goal` (`command:63`) | `close_goal` (`panel_goal.rs:1535`) |
| Deliver a goal | `work_item.deliver_goal` (`command:66`) | `deliver_goal` (`deliver.rs:531`) |
| One-step human accept + deliver | acceptance page | `AcceptanceReview::open` / `publish` (`panel_goal.rs:86,166`) |
| Undo a delivery | `work_item.revert` (`command:102`) | `deliver.rs:1327` |
| Definition form | native "New goal/requirement" | `CreateDefinition` / `record` (`panel_definition.rs:57,767`) |

**Agent-only creation matters.** A requirement created by a person is immediately
`Confirmed`; only an agent-created requirement is `Pending` and excluded from the gate
until a person confirms it. Therefore the two "proposed" requirements below must be
created with an agent actor. Production assistant dispatch is the Plan 3 Task 11 route
(`2026-12-12-agent-first-plan-3-panel.md:166,18`); before it is live, a fixture may be
seeded through the project command with an agent host, but that is a **seeded fixture**,
not proof of the production assistant path.

## 3. Blind §8 fixtures

Items 6 and 7 add no new state. Item 8 reuses reset copies of B1–B5.

| Fixture | §8 item | Starting state | How to produce it (public operations) | Dispatch-dependent? |
| --- | --- | --- | --- | --- |
| B1 | 1 | P0, no goals/requirements/decisions/deliveries; `Box.sc` open. | Copy P0. Do not pre-create the goal. The participant's prompt must make the assistant create the goal and both limits. | **Yes** — the assistant must turn the sentence into a goal with volume + envelope requirements. Without Task 11, run is BLOCKED or seed-only (not a blind pass). |
| B2 | 2 | P0 + goal "Slim the mounting block" (design `Box.sc`, target main) + two **pending** requirements linked to it: **size** = envelope `Box.sc` max `[20,30,35]` mm, source `brief.md` quote "The block must fit within 20 × 30 × 35 mm."; **material** = manual (no constraint), source `brief.md` quote "Use 6061 aluminium." Both proposed by an agent; no decision; no checks; no delivery. | Copy P0. Create agent requirements with `work_item.create` (`requirement.source`, `constraint`), then goal and `work_item.link_requirement`; or let the assistant extract them. Verify `work_item.list` shows both `pending`, `work_item.gate` excludes them. | **Yes** for the proposal/extraction story. The records can be seeded with an agent host before Task 11, but the visible "assistant proposed these" card needs the dispatch route. |
| B3 | 3 | P0 + goal "Choose the mounting block" + one ticket under it + an **open** decision resolving the goal/ticket, with two distinct reviewed alternatives: `A` "Lighter, 20 × 30 × 34 mm" and `B` "Stronger, 18 × 30 × 35 mm" (each alternative carries its frozen candidate commit and review id). Assistant session is waiting on the decision; sidebar and conversation show the same request. | Copy P0. Make two contribution copies with the two shapes (`start_contribution`), save, integrate each into a frozen review (`work_item.integrate`), then `work_item.open_decision` with the two candidate/review pairs. Seed the waiting assistant session last. | **Yes** for "assistant keeps working/resumes once" and for both surfaces. A decision record alone can be seeded; the continuation cannot. |
| B4 | 4 | P0 + a **delivered** mounting-block goal: one requirement **measured pass** (e.g. volume ≤ 20,000 mm³, measured 18,000 mm³) and one manual requirement **waived for the exact candidate tree**; delivery receipt into `main`; result page shows who/when/why and per-requirement evidence; Undo visible. Design shows the delivered block. | Copy P0. Seed the contribution, checks/measurement, a human waiver (`work_item.choose_decision` with `waive {candidate_tree, requirements}`), then `AcceptanceReview::open` + `publish` or `work_item.deliver_goal` with the frozen review. Record the receipt commit/tree in `expected-facts.md`. | No for the state itself (human acceptance is allowed). The narrative "why it was delivered" reads recorded evidence; no live assistant needed. |
| B5 | 5 | P0 + a fresh editable block, no unrecorded changes, normal Save available. `.git/index.lock` armed with the fixture marker, one-shot release watcher armed. | Copy P0. Confirm `git status` clean and design hash; then arm exactly per `fault-5.md`. No goal is needed. | No. |

Item prompts, pass criteria and observer-only facts are in the plan (§Task 3 table) and
`expected-facts.md`. B1–B5 must be frozen identically on Linux and Windows; differences
in font/DPI are allowed, differences in bytes, ids or evidence are not.

## 4. Engineering A01–A07 fixtures

All are copies of P0 unless stated. "Expected facts" are in `expected-facts.md`.

| Case | Starting state | Build recipe / public operations | Dispatch-dependent? |
| --- | --- | --- | --- |
| A01 | P0, blank slate. | Copy P0. Assistant (or manual definition form) creates goal + volume ≤ 20,000 mm³ + envelope 20×30×35 on `Box.sc`; then the normal ticket → own copy → save → integrate → measure → close/deliver path. Record every write's actor and exact trees. | **Yes** for the assistant path; the manual path can establish the baseline but does not prove assistant attribution. |
| A02 | P0 + goal with envelope limit 20×30×35; a contribution candidate that **misses** (e.g. 20×30×40) on the goal's task; delivery target main. Open decision with two reviewed alternatives (one pass, one miss). | Copy P0. Build the miss candidate and freeze its review. For the waiver branch, human chooses the miss alternative with `waive {candidate_tree, requirements:[envelope id]}`; then close/deliver. For the fresh repeat, after the choice create one new commit on the goal task (change reviewed tree) before delivery; expect the old waiver invalid and a new review required. For the moved-target variant, move `main` after the choice; expect `expectedTarget` refusal and a new review. | Decision/alternatives can be seeded; assistant attempts to close/deliver need the **agent** route. |
| A03 | Four snapshots: (a) goal with a **manual/uncovered** requirement + open decision; (b) goal with **no in-force requirements** and a completed task; (c) goal with an **unresolved decision**; (d) goal with an **unintegrated ticket**. | Copy P0 four times. (a) manual requirement (`work_item.create` without constraint), assistant records a self-reported pass; try close/deliver. (b) no requirements; human acceptance review. (c) open decision. (d) create a ticket under the goal but do not integrate its task. Record blocker fields from `work_item.gate`. | (a) assistant self-report needs agent; (b) human-only; (c)/(d) seeded. |
| A04 | B2 state plus two surfaces (panel inbox and assistant conversation) and tracked `brief.md`. | Copy B2. Confirm only **size** on the panel (`HumanAction::Confirm` → `confirm_requirement`). Then replay the material/stale reply from the other surface with the old `seen`; expect one refusal and no second write. Repeat the stale reply after a fresh read. | **Yes** for extraction and the two-surface card; seed the pending records if needed. |
| A05 | P0 + goal + one **confirmed** requirement linked to it + one **pending** extract + one **open** decision + a tracked `.intcad/project.toml`. | Copy P0. Human confirms the requirement (`confirm_requirement`); seed a pending extract; open a decision. Attempt: agent weakens/deletes the confirmed requirement; agent unlinks it; agent confirms the extract; agent chooses/alters the decision; agent writes `.intcad/` through `work_item.commit`. Each must refuse and leave the project hash unchanged. Check the generic route and unavailable human controls. | **Yes** for agent attempts and tool approval; the state is seedable. |
| A06 | P0 + fresh editable block; normal save path; then per-subcase fault. | Copy P0. (a) normal assistant save (`WorkAction::Save`); check file, immediate attributed commit, panel readback. (b) arm `.git/index.lock` as in `fault-5.md`; assistant save; verify file kept, no false recorded state, one verified retry after release. (c) make the design's directory/file unwritable for the **disk failure** variant; keep it distinct from (b). (d) for an **uncertain worker outcome**, stop/hang the record worker (engineering only) and verify no false "recorded" claim and distinct copy. | **Yes** for "save through the assistant"; (b)–(d) are engineering injections. |
| A07 | P0 signed in, with one **queued assistant approval** for a project write, plus a second project/copy to switch to. | Copy P0 twice. Start the assistant write so the approval card is queued; do not approve. Sign out with real input. Try the approval; expect refusal and byte-identical project. Switch to the second project/copy while the approval is queued; expect no write to either. Record hashes before/after. | **Yes** for the queued approval/card. |

## 5. Composite fixture recipes

### 5.1 Goal + two sourced proposals (B2/A04)

1. Start from P0; add a tracked `brief.md` with the two sentences in §3 (ordinary
   project file; no `.intcad/` write).
2. Create the goal with `work_item.create` (`kind:"goal"`, `goal.designPath:"Box.sc"`,
   title). A person may create the goal; a person's goal may carry a target.
3. Create each requirement **as an agent** with `work_item.create`:
   `kind:"requirement"`, `requirement.constraint` (size) or omitted (material),
   `requirement.source {kind:"project_file", path:"brief.md", locator, quote}`.
   An agent-created requirement is written `Pending`; a person-created one would be
   `Confirmed` and is not the desired state.
4. Link both to the goal with `work_item.link_requirement` (or create the goal with
   `links:[{rel:"requires",id}]`). Verify `work_item.gate` lists them `pending` and
   `work_item.list` shows the goal waiting for confirmation.

### 5.2 Waiting decision with distinct reviewed options (B3)

1. From P0, create the goal and a ticket under it.
2. Create two contribution copies (`start_contribution`), edit each to one of the two
   shapes, save, and integrate each into a frozen review
   (`Integration::finish_review`, `integrate.rs:845`). Record `candidate` + `review`.
3. `work_item.open_decision` with `resolves:[goal, ticket]` and alternatives carrying
   those `candidate`/`review` ids and different titles/notes. Only a person may choose.
4. Seed the waiting assistant session/card last. The record must be visible on both
   surfaces before the prompt.
5. After the participant chooses, one continuation must resume; the goal must not
   restart the decision.

### 5.3 Delivered block with measured and waived evidence (B4)

1. From P0, create the goal with two requirements: a measurable envelope/volume and a
   manual condition (e.g. "surface finish per drawing").
2. Work the task; record the measured pass with `work_item.measure_volume` /
   `work_item.check`; record the manual condition as uncovered.
3. Open a decision for the manual condition; the person chooses the alternative and
   supplies `waive {candidate_tree, requirements:[manual id]}`. The waiver is bound to
   that exact tree only.
4. Accept/deliver with the frozen review (`AcceptanceReview::open` + `publish`, or
   `work_item.deliver_goal` with `expectedTarget`). Save the receipt commit/tree and the
   evidence rows in `expected-facts.md`.
5. Open the delivered design; the result page must show measured and waived rows,
   who/when/why, and Undo.

### 5.4 Fresh editable block + save fault (B5/A06b)

See `fault-5.md`. Arm the lock only after the copy is clean, the app is closed or the
project is not being written, and the watcher is ready. Verify the design SHA-256 before
arming; arm last.

## 6. Assistant-dispatch dependency summary

**Depend on production dispatch (Plan 3 Task 11):**
B1 (assistant creates goal/limits), B2 and A04 (agent proposals + conversation card),
B3 (waiting decision and resume), A01 (assistant path), A02 (assistant close/deliver
attempts), A03(a) (assistant self-report), A05 (agent attempts/approval), A06(a)
(assistant save), A07 (queued approval).

**Seedable without dispatch, but must be labelled seeded:** B2/B3/B4 records, A02
alternatives, A03(b–d), A05 state. A seeded record is valid fixture state; it is not
evidence that the assistant created it in the run.

**No dispatch needed:** B5, A06(b–d) fault handling, the human undo in B4/A02, and the
signed-out read-only checks (once signed out).

## 7. What the observer must keep private

`expected-facts.md` holds the exact ids, tips, trees, measurements, waiver text, source
quotes, actor names, timestamps and post-undo hashes. Do not put those in the participant
prompt, a visible window title, the fixture folder name, or a shared screenshot path.
