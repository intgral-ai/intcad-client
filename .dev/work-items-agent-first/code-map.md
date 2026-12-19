# Work Items agent-first: code map at `intcad-client-work-items-actions` @ `f27bdbc`

Repository root used for all line numbers: `/home/hyjing/Code/intgral/intcad-client-work-items-actions`
Commit: `f27bdbc` ("Hide web views by the surfaces that overlap them"). All reads were
`git show f27bdbc:<path>` / `git grep f27bdbc`; the worktree itself was not touched.

The approved design is `.dev/work-items-agent-first/2026-12-11-agent-first-work-items-design.md`.
This map describes the code as it is **before** that design.

---

## 0. Three facts that shape the whole implementation

1. **There is no agent write route today.** The `work_item.*` command registry exists
   (`desktop/crates/project/src/command/work_items.rs`) but is **not wired into**
   `SolveApp::run` (`desktop/crates/ui-egui/src/lib.rs:1491`) or the MCP `Headless`
   backend (`desktop/crates/mcp/src/backend.rs:1049-1055`). Only `intcad-cli exec`
   calls `intcad_project::command::execute`
   (`desktop/apps/solidcraft-cli/src/main.rs:846-863`), plus tests. The window and MCP
   cannot reach those commands; MCP additionally refuses their names in
   `held_ticket_write`.
2. **The native page is a separate, direct IPC route.** The Work Items page talks to
   `solidcraft_ui_egui::tickets::receive` (`desktop/crates/ui-egui/src/tickets.rs:1910`),
   which calls project functions directly (not `engine.execute`, not `ControlRequest`).
   Its write checks are the signed-in `Host` and `account.is_installed()`; no MCP/agent
   entry category exists, and the last catch-all says "the Work Items view is read-only"
   (`tickets.rs:2190`).
3. **"Agent" identity does not exist in the data.** `Event.actor` and the delivery/check
   actor are unverified strings. The only real identity is the Git author/committer
   (`git config user.name`/`user.email`), plus optional `Work-Items-Actor:` and
   `IntCAD-Contribution-Label:` trailers. There is no session id, agent id, or account
   binding on a commit.

---

## 1. Data format: `desktop/crates/project/src/work_items/format.rs`

Version 1, one definition per item, one file per independent event. Unknown members are
preserved. All line refs are `format.rs`.

### 1.1 Constants and on-disk layout

| Item | Line | Exact value / signature |
|---|---|---|
| Version | 13 | `pub const SCHEMA_VERSION: u32 = 1;` |
| Definition file | 15 | `pub const ITEM_FILE: &str = "item.json";` |
| Events directory | 17 | `pub const EVENTS_DIR: &str = "events";` |
| Root under `.intcad/` | 19 | `pub const ROOT: &str = "work-items";` |
| Kinds | 22 | `pub const KINDS: [&str; 4] = ["goal", "ticket", "requirement", "decision"];` |

Paths (lines 144-158):
- `Item::path(id) == ".intcad/work-items/<id>/item.json"`
- `Item::event_dir(id) == ".intcad/work-items/<id>/events"`
- `Item::event_path(id,event) == ".intcad/work-items/<id>/events/<event>.json"`

The branch for an item is `refs/heads/task/<id>` (`store.rs:863-865`,
`WorkItems::task_ref_for` at `store.rs:853`).

### 1.2 `Item` (lines 26-45)

```rust
pub struct Item {
    pub v: u32,
    pub id: String,                 // lowercase UUID, or a safe legacy id
    pub kind: String,               // goal|ticket|requirement|decision; unknown preserved
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,        // display key such as T01; NOT identity
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, deserialize_with = "deserialize_null_default",
            skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,  // every newer/typed member lives here
}
```

Note: there are **no typed per-kind fields** in v1. A requirement's volume bound and
any future state/alternatives/choice/delivery-target must be (and currently are) members
of `extra` on disk, or new top-level members handled by `flatten`.

### 1.3 `Link` (lines 63-70)

```rust
pub struct Link {
    pub rel: String,   // "parent" | "requires" | "resolves" | newer
    pub id: String,    // target definition id, never a title
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
```

`deserialize_null_default` (lines 53-60) makes a hand-written `"links": null` read as an
empty list. The parser never infers a relation from `description`.

### 1.4 `Event` (lines 75-90)

```rust
pub struct Event {
    pub v: u32,
    #[serde(rename = "type")]
    pub kind: String,   // comment, check, check_report, check_measurement, delivery, goal_closure...
    pub actor: String,  // attribution is a claim unless a host policy verifies it
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>, // check inputs, candidate, max_mm3, decision tuple...
}
```

Event files are identified by their directory and filename (`event_id` at lines
245-255), never by the event's own membership.

### 1.5 Parse/serialize/versioning rules

| Function | Line | Signature / rule |
|---|---|---|
| `Item::new` | 130 | `pub fn new(id: String, kind: &str, title: String) -> Self`; fills `v=1`, empty links/extra |
| `Item::validate` | 160 | `pub fn validate(&self) -> Result<(), FormatError>`; safe id, `v<=1`, non-empty title/kind, every `rel` non-empty and `link.id` safe. It does **not** check `KINDS`. |
| `Item::editable` | 184 | `pub fn editable(&self) -> bool { self.v == SCHEMA_VERSION }` |
| `parse_item` | 203 | `pub fn parse_item(bytes:&[u8]) -> Result<Item,FormatError>`; rejects `v>1` with `NewerVersion`, then `validate()` |
| `parse_event` | 216 | `pub fn parse_event(bytes:&[u8]) -> Result<Event,FormatError>`; rejects `v>1`, empty `type` |
| `item_bytes` | 231 | pretty JSON + trailing `\n` |
| `event_bytes` | 238 | pretty JSON + trailing `\n` |
| `safe_id` | 257 | one path component, 1..=128 bytes, ASCII alnum/`-_.`, not `.`/`..`, no surrounding whitespace |
| `next_key` | 274 | prefix `goal→G`, `ticket→T`, `requirement→R`, `decision→D`, else `W`; next free number, `format!("{prefix}{next:02}")` |
| `new_id` | 296 | lowercase UUID-v4-shaped from `RandomState` + clock + pid; identity, never a secret |

Unknown-field preservation:
- `Item.extra`, `Link.extra`, `Event.extra` are `#[serde(flatten)]`; a round trip through
  `parse_item`/`item_bytes` keeps them (test `unknown_members_survive_a_round_trip`,
  `format.rs` tests).
- `parse_item`/`parse_event` reject `v>1` read-only, so an older writer refuses to edit a
  newer file rather than silently dropping fields.
- `panel_definition::edit_bytes` (`panel_definition.rs:452-474`) patches the original raw
  JSON map, preserving optional/unknown members, instead of reserializing `Item`.
- `add_requires_bytes` (`panel_definition.rs:609-629`) appends a raw link and keeps every
  other link's raw bytes.

### 1.6 `volume_limit` storage/read path (the only typed requirement today)

Write (native page route, `panel_definition.rs:706-709`):

```rust
let mut rule = Item::new(requirement.clone(), "requirement", draft.title.trim().into());
rule.extra.insert(
    "volume_limit".into(),
    json!({"path": draft.path, "max_mm3": draft.max_mm3}),
);
let requirement_bytes = format::item_bytes(&rule)?;
```

On disk this is a top-level `"volume_limit": {"path": "...", "max_mm3": N}` member
(because `Item.extra` is flattened). Read sites:

| Site | Line | Behavior |
|---|---|---|
| `check.rs` `compute_volume` | 380-382 | decodes `TypedVolumeRequirement { volume_limit }` from the **original bytes**, `VolumeLimit` has `#[serde(deny_unknown_fields)]`; this is deliberate so duplicate keys cannot pick the passing value |
| `check.rs` `compute_volume` | 348-397 | requires `item.links` to contain `{rel:"requires", id:<requirement>}`, `requirement.kind=="requirement"`, finite non-negative limit, then pins `limit.path` + requirement at the candidate |
| `panel_definition::volume_requirement` | 567-604 | display-only read from the tip; requires exactly one extra key, no description, no links, canonical path, finite limit |
| `panel_goal::measure` | 378-430 | closure requires the requirement to have exactly one extra key, `volume_limit`; any other member blocks closure |
| `panel_definition::AddVolumeRequirement::validate` | 338-367 | native form: `0 < max_mm3 <= MAX_VOLUME_MM3`, `canonical_project_path`, selected from manifest designs |
| `MAX_VOLUME_MM3` | 23 | `pub const MAX_VOLUME_MM3: f64 = 1.0e12;` (also duplicated in `WorkItemRequirementForm.tsx:9`) |

The manifest design list is `requirement_models` (`panel_definition.rs:498-524`,
max 256 entries) and must be a regular file at the tip.

### 1.7 Where kinds are validated

| Site | Line | What it enforces |
|---|---|---|
| `format.rs:22` | 22 | the four known kind strings |
| `format.rs::Item::validate` | 160-181 | only non-empty `kind`; unknown kinds are preserved |
| `store.rs::create` | 547-553 | `KINDS.contains(&draft.kind)` before writing |
| `panel_definition.rs::DefinitionKind` | 34-51 | native create form can only name the four |
| `panel_delivery.rs` | 57 | reading a history/delivery definition requires `format::KINDS` |
| `panel_history_snapshot.rs` | 460 | same for delivered-snapshot reading |
| `migrate.rs` | 569 | legacy import counts `kind == "goal"` |

There is no `RequirementState` (`pending`/`confirmed`), no `Decision` alternatives/choice,
and no `delivery_target` field anywhere in `format.rs` at this commit.

---

## 2. Store and commands

### 2.1 `desktop/crates/project/src/work_items/store.rs`

Store/type entry points:

| Item | Line | Signature / note |
|---|---|---|
| `StoreError` | 18 | `NotAProject`, `Missing`, `Ambiguous`, `Conflict`, `Format`, `Action`, `Lock`, `GitMissing`, `Io`; `is_identity()` at 77 |
| `CreateDraft` | 109-116 | `{ kind, title, key: Option<String>, description, links: Vec<Link>, extra: Map<String,Value> }` |
| `Created` | 120-125 | `{ item: Item, branch: String, commit: String, tree: String }` |
| `Found` / `Source` / `Discovery` | 129-174 | `Found { ref_name, tip, source, item, error }`; `Source::{Local,Remote(String)}`; `Discovery` dedups tips and reports `divergent()`/`errors()` |
| `InitPlan` | 178-221 | preview of repo/baseline; `confirmation()` is a digest, not permission |
| `Commit` | 225-230 | `{ ref_name, commit, tree, recorded }` |
| `WorkItems` | 234-236 | `{ git: Git }`; `open(root)` requires a project |
| `open` | 240 | `pub fn open(root:&Path) -> Result<Self,StoreError>` |
| `git` / `root` | 249 / 261 | accessors |
| `plan_init` / `plan_init_with_paths` | 266 / 271 | read-only init preview |
| `identity_available` | 384 | `pub fn identity_available(root:&Path) -> Result<bool,StoreError>` |
| `set_local_identity` | 418 | `pub fn set_local_identity(root:&Path,name:&str,email:&str) -> Result<(),StoreError>`; takes the writer lock, writes `git config --local` only |
| `apply_init` / `apply_init_with_identity` | 427 / 433 | writes `git init`, baseline commit only after revalidating the plan |
| `create` | **547** | `pub fn create(&self, draft: CreateDraft) -> Result<Created,StoreError>` — one definition + its task branch, **parent `HEAD`**, `expect_absent=true` |
| `discover` | 611 | `pub fn discover(&self) -> Result<Vec<Discovery>,StoreError>` over `refs/heads/task` and `refs/remotes` |
| `load` | 677 | `pub fn load(&self,id:&str) -> Result<Found,StoreError>`; ambiguous tips are an error |
| `load_at` | 704 | `pub fn load_at(&self,id:&str,tip:&str) -> Result<Item,StoreError>` |
| `events` / `events_at` | 722 / 732 | sorted event files at the task tip / a pinned tip |
| `comment` | **758** | `pub fn comment(&self,id:&str,actor:&str,text:&str,action:Option<&str>) -> Result<Commit,StoreError>`; event type `"comment"`, message `Work Items: comment on <id>`, no actor/trailer |
| `edit` | **806** | `pub fn edit(&self,item:&Item,seen:Option<&str>,why:Option<&str>) -> Result<Commit,StoreError>`; `seen` must equal the current task tip; message `Work Items: edit <id>: <title>` (+ optional why); no kind/state/actor check |
| `task_ref_for` | 853 | `pub fn task_ref_for(id:&str) -> String` → `refs/heads/task/<id>` |
| `recover` | 858 | `pub fn recover(&self) -> Result<Vec<action::Recovery>,StoreError>` |

`create` detail (lines 547-608): validates `KINDS`, trims title, makes `new_id()`, gathers
taken keys from `discover()` (first item per discovery), accepts an explicit `draft.key`
or `next_key`, fills `item.extra = draft.extra`, calls `commit_on_ref(&git,
&ref_name, Some("HEAD"), &[(Item::path(&id), Some(bytes))], message, true)`.
**The base is the current `HEAD`, not a delivery target.** `work_item.create` has no
base parameter; the native page form's base pin is checked to equal `HEAD`
(`panel_definition.rs:406-416`, `746-748`).

### 2.2 `desktop/crates/project/src/work_items/panel_definition.rs`

Native-page definition writes and the volume requirement:

| Item | Line | Signature / note |
|---|---|---|
| `MAX_VOLUME_MM3` | 23 | `pub const MAX_VOLUME_MM3: f64 = 1.0e12;` |
| `DefinitionPin` | 29-32 | `{ reference: String, tip: String }` (`deny_unknown_fields`) |
| `DefinitionKind` | 36-51 | `Goal|Ticket|Requirement|Decision`; `as_str()` maps to lowercase |
| `CreateDefinition` | 56-61 | `{ base: DefinitionPin, kind: DefinitionKind, title, description }` (`deny_unknown_fields`) |
| `EditDefinition` | 65-70 | `{ item, target: DefinitionPin, title, description }` (`deny_unknown_fields`) |
| `AddVolumeRequirement` | 76-82 | `{ item, target: DefinitionPin, title, path, max_mm3 }` (`deny_unknown_fields`) |
| `VolumeRequirement` | 87-92 | display `{ id, title, path, max_mm3 }` |
| `RequirementResult` | 103-121 | `Recorded { item, requirement, reference, commit }`, `Stale`, `Refused { error, identity }`, `Uncertain { … }` |
| `DefinitionResult` | 195-208 | `Recorded { item, reference, commit }`, `Stale`, `Refused { error, identity }`, `Uncertain { … }` |
| `available` | 390 | requires Git ≥2.34, complete repo, safe config, no publication hooks, no checkout operation |
| `create_base` | 406-416 | `pub(super) fn create_base(git:&Git) -> Result<Option<DefinitionPin>,GitError>`; current **attached symbolic branch** + tip, commit object; `None` on detached/alias |
| `edit_target` | 418-438 | canonical local `task/<id>`, non-divergent, non-symbolic, not checked out, regular file |
| `validate_title` | 329-336 | one nonempty line, ≤ `MAX_TITLE` |
| `actor` | 323-327 | `pub(super) fn actor(host:&Host) -> Result<&str,&'static str>`; requires `host.enabled` and `host.account` non-empty/non-control; error text "sign in to record a Work Item definition" |
| `requirement_admission` | 529-552 | closure-acceptable shape: editable `kind=="goal"`, no description, no links, no extra fields |
| `volume_requirement` | 567-604 | display reader described in §1.6 |
| `record_requirement` | **665-731** | `pub(super) fn record_requirement(store:&WorkItems,actor:&str,draft:&AddVolumeRequirement) -> Result<RequirementResult,WorkItemsError>`; commits **both** the goal link and the new requirement on `refs/heads/task/<goal>` (not a requirement task branch); message `Work Items: add volume requirement\n\nWork-Items-Actor: <actor>\n` |
| `record` | **733-802** | `pub(super) fn record(store:&WorkItems,actor:&str,request:&Request) -> Result<DefinitionResult,WorkItemsError>`; `Create` requires `head == parent` **and** `create_base == pin`; `Edit` requires canonical local task, exact tip, non-divergent; message `Work Items: <create|edit> definition\n\nWork-Items-Actor: <actor>\n` |
| `publish_prepared` | 804-829 | expected-old ref update, exact symbolic/task checks, exclusive editing access |

The requirement form also checks the path is one of the manifest designs at the tip
(`record_requirement` lines 698-700); `canonical_project_path` is at 489-494.

### 2.3 `desktop/crates/project/src/work_items/panel_goal.rs` — goal closure today

Goal review/closure is deliberately very narrow:

| Item | Line | Note |
|---|---|---|
| `GoalReviewView` | 28-40 | `{ id, context, item, reference, tip, tree, actor, check: Option<Check>, max_mm3: Option<f64>, can_confirm, reasons }` |
| `GoalPublication` | 54-69 | `Recorded { receipt }`, `Stale`, `Refused { error, identity }`, `Uncertain { receipt, error }` |
| `GoalClosure` | 75-87 | historical decision + locally recomputed check |
| `Request` | 90-96 | `{ id, context, item, tip, actor }` |
| `GoalReviewJob::run` | 202 | `review(&git.bounded_history(false), &request)` |
| `review` | **254-315** | pins exact goal tip, `exact_ref`, complete local history, no checkout change; `measure`; reasons; `can_confirm = reasons.is_empty() && check.result == Pass` |
| `measure` | **378-430** | exactly **one** `links` element, `kind=="goal"`, empty `extra`, empty description, link `rel=="requires"` with no extra; requirement `kind=="requirement"`, no links/description, exactly one extra key `volume_limit`; peer refs may not link to the goal/requirement; requirement may have no additional activity; then `check::recompute_goal_volume` |
| `incoming_on_refs` | 473-520 | competing goal tips blocked; requirement blob must match at every other ref; other refs may not have `resolves` edges to the goal/requirement |
| `blocking_current_events` | 535-552 | allowed events only `comment`, `check`, `check_report`, `check_measurement`, `delivery`; a `goal_closure` or any other type blocks |
| `blocking_activity` | 613-623 | prior closure claim blocks re-closing |
| `prepare_inner` | **643-723** | rechecks unchanged checkout/refs, lock, complete local, `write_admission`, fresh `measure` must be `Pass` with no uncovered and equal to the displayed check/tree; then writes exactly two new events: `check_measurement` (actor `"intcad.engine"`, candidate=tip, max_mm3, check) and `goal_closure` (actor = signed-in human, `actor_provenance:"reported_unverified"`, `goal_ref`, `candidate`, `candidate_tree`, `review {check, decision:"closed", inputs}`), commit message `Work Items: record human goal closure\n` |
| `write_admission` | 802-812 | `panel_definition::available`, no unfinished action, not currently on the goal branch, clean checkout |
| `publish_inner` | 738-800 | five-second bounded reads, writer lock, exact expected-old goal ref update, exact additions check |
| `read_goal_history` | 842-870 | read-only closure history; `applicable` from `check::applies` |
| `goal_actor` (panel.rs) | 1836-1838 | `panel_definition::actor(host)` with "sign in to review or confirm a goal" |

**What is validated:** exact local goal tip, no competing refs, no linked work/decisions,
only one volume requirement, volume measurement passes, clean checkout, not on goal branch.
**What is not validated:** child Tickets' integration into the goal branch, unresolved
Decision state, a human-set delivery target, requirement pending/confirmed state, or any
non-volume/envelope requirement. Delivery is a separate operation with no evidence gate.

### 2.4 `contribution.rs` (public entry points)

| Item | Line | Signature / note |
|---|---|---|
| `ContributionPlan` | 92-100 | `{ item, key, task_ref, task_tip, label, directory: PathBuf, reference }` |
| `ContributionStarted` | 105-110 | `{ reference, start_commit, directory, design }` |
| `ContributionCopy` | 114-117 | `{ directory, design }` |
| `plan_contribution` | **218-263** | `pub fn plan_contribution(git:&Git,item_id:&str,label:&str,directory:Option<&Path>) -> Result<ContributionPlan,ContributionError>`; reads only, task must exist, label cleaned, default sibling folder |
| `start_contribution` | **267-274** | `pub fn start_contribution(git:&Git,plan:&ContributionPlan) -> Result<ContributionStarted,ContributionError>`; re-plan under lock, expected-absent `refs/heads/work/<item>/<uuid>` at a commit whose tree == task tip and parent == task tip, message `Work Items: start contribution\n\nIntCAD-Contribution-Label: <label>\n`, then `git worktree add` |
| `start_contribution_with` | 276-398 | lock, revalidate, rollback on failure |
| `registered_copy` | (in `panel`/contribution helpers) | resolves an existing registered worktree; page's Open launches a **new process** (`ContributionLaunch`, `tickets/contribution.rs:452-469`) rather than rebinding the current session |

### 2.5 `integrate.rs` (only the public entry points)

| Item | Line | Signature / note |
|---|---|---|
| `Choice` | 90-97 | `Current`, `Incoming`, `Third(Vec<u8>)` |
| `Candidate` | 129-138 | `{ review, commit, tree, source, target, base, parents, conflicts }` |
| `TaskPublication` | 155-160 | `{ reference, previous, commit, tree }` |
| `publish_task` | **163** | `pub fn publish_task(root:&Path,item:&str,review_id:&str,expected_target:&str) -> Result<TaskPublication,IntegrationError>`; expected-old task ref update from a frozen review |
| `Integration::start` | **280** | `pub fn start(root:&Path, source:&str, target:&str) -> Result<Self,IntegrationError>`; private worktree, merge `--no-ff --no-commit`, no commit |
| `Integration::start_pinned` | 284 | `pub(super)` with exact tips (panel) |
| `checkpoint` | 372 | releases the lock, keeps the exact merge checkpoint |
| `resume` | 399 | `pub fn resume(root:&Path,id:&str) -> Result<Self,IntegrationError>` |
| `worktree` / `source_tip` / `target_tip` / `base_commit` / `target` | 527-543 | accessors |
| `conflicts` / `resolve` | 548 / 553 | conflict list and explicit path choice |
| `finish` / `finish_review` | 631 / 636 | freeze a candidate commit under `refs/intcad/candidates/<review>` and write `.git/intcad-work-items/reviews/<review>.json` |
| `cancel` | 708 | abandon; refs untouched |

`FrozenReview` (private, lines 142-151) records `{ item, source_ref, source, target_ref,
target, commit, tree, parents }`. Only `finish_review(Some(item), …)` can be delivered.

### 2.6 `deliver.rs` — target selection/validation today

| Item | Line | Signature / note |
|---|---|---|
| `Confirm` | 98-106 | `{ review, item, source, target_ref, target, candidate }`; `candidate` is the frozen tree id, `target` the expected target tip |
| `Delivery` | 110-122 | `{ commit, tree, receipt, candidate, checked_out, paths }` |
| `Receipt` / `History` | 126-140 | read-back receipts |
| `deliver` | **144-151** | `pub fn deliver(root:&Path,confirm:&Confirm,actor:&str,decision:&str) -> Result<Delivery,DeliveryError>` |
| `deliver_with_review` | **157-281** | requires `decision == "approved"`; exact-local repo; lock; safe config; identity; target ref exists; target not checked out in another worktree; **target tip equals `confirm.target`**; frozen review matches; source tip still exact; no duplicate/undone receipt; candidate must contain the item and exactly one added receipt; commits with `frozen.parents`; publishes expected-old target ref plus source/candidate guards |
| `read_review` | **306-348** | reads `.git/intcad-work-items/reviews/<id>.json`; requires review.item == confirm.item, `review.target_ref == target_ref`, `review.target == confirm.target`, `review.source == confirm.source`, `review.source_ref != target_ref`, `review.tree == confirm.candidate`, `review.parents[0] == confirm.target`, candidate ref exactly points to review.commit, commit tree/parents match, candidate contains the item definition |
| `is_panel_destination` | 301-304 | panel targets: `refs/heads/*` except `task/` and `work/`; **the command/CLI path does not apply this filter** unless `shown` (panel) is passed |
| `history` | 351 | `pub fn history(root:&Path,item:&str,target_ref:&str,tip:&str) -> Result<History,DeliveryError>` |
| `revert` | **717-722** | `pub fn revert(root:&Path,target_ref:&str,commit:&str,mainline:Option<u32>) -> Result<String,DeliveryError>` |
| `restore` | **801-807** | `pub fn restore(root:&Path,target_ref:&str,revision:&str,paths:&[String],message:&str) -> Result<action::ActionResult,DeliveryError>` |

**There is no requirement/check gate in `deliver`.** It only verifies the frozen review and
receipt. `panel.rs:2037-2043` lists every local branch except `task/*`/`work/*` as a
"delivery target"; the page chooses one per delivery. Nothing stores a target on a Goal.

### 2.7 `check.rs` — pins, reports, volume evidence, `single_box_volume`

| Item | Line | Signature / note |
|---|---|---|
| `Pin` / `RequirementPin` | 16-27 | `{ path, blob }`, `{ id, blob }` |
| `Inputs` | 30-46 | `{ paths, requirements, selection, method, version, units }` |
| `CheckResult` | 51-59 | `Pass`, `Miss`, `NotChecked`, `Manual` |
| `Check` | 62-70 | `{ inputs, measured: Option<f64>, uncovered: Vec<String>, result }` |
| `VOLUME_METHOD` / `VOLUME_ENGINE` | 73-74 | `"intcad.engine.single_box_volume"`, pinned engine revision `"bf8988db…"` |
| `VolumeLimit` / `TypedVolumeRequirement` | 76-86 | `deny_unknown_fields` on `{path,max_mm3}` |
| `VolumeRun` | 88-93 | `{ check, evidence_commit, event_path }` |
| `CheckError` | 96-105 | Git/Action/Format/Missing; `is_identity()` |
| `record_report` | **143-196** | `pub fn record_report(root:&Path,item:&str,actor:&str,check:&Check,action:Option<&str>) -> Result<store::Commit,CheckError>`; event type `"check_report"`, on `task/<item>`; fingerprint via optional action id |
| `pin_paths` / `pin_inputs` | **199 / 204** | pin regular blobs at one immutable commit; missing file is an error |
| `measure_volume` | **267-304** | `pub fn measure_volume(root:&Path,candidate:&str,item:&str,requirement:&str) -> Result<VolumeRun,CheckError>`; exact candidate, item linked to requirement, typed limit, pins, recompute, writes `check_measurement` event under **private** `refs/intcad/checks/<id>` with parent = candidate |
| `verify_volume` | **410-462** | `pub fn verify_volume(root:&Path,current:&str,evidence:&str,item:&str,event_id:&str,requirement:&str) -> Result<VolumeVerification,CheckError>`; read-only; evidence event must be `check_measurement` with exactly one parent equal to its recorded `candidate`; re-measures and compares; returns `LocallyRecomputed`, `Stale`, or `ReportedUnverified` |
| `single_box_volume` | **471-475** | `fn single_box_volume(bytes:&[u8]) -> Result<f64,String>`; `read_design`, `require_single_box`, `measure_box` |
| `goal_box_volume` | **477-502** | same plus rejects assembly/canvases/point clouds/render resources/body components/body offsets; bounds archive metadata |
| `require_single_box` | **503-512** | **accepts only**: no links, parts, components, occurrences, configs, no marker, and exactly one feature that is an unsuppressed `FeatureKind::Box` |
| `measure_box` | **514-533** | fresh `Session::opened(doc,None)`; requires no param errors/errors/warnings/stale/skipped; executes `inspect.measure` with `{}`; requires exactly one body, `closed==true`, finite positive `volume_mm3` |
| `applies` / `stale_reasons` | 535 / 548 | applicability by pins, selection, method/version, units; matching inputs do not attest provenance |
| `label_git_check` | 465-469 | read-time `provenance:"reported_unverified"` for `check*` events |
| `Mass*` | 570-640 | mass outcomes are separate; not used by Work Items closure |

The measurement is **volume only**: `measure_box` never returns a bbox. Envelope needs a
new reader from `inspect.measure`'s per-body `bbox` (see §7).

### 2.8 `action.rs` — public entry points, writer lock, journal/adoption

| Item | Line | Signature / note |
|---|---|---|
| `ActionError` | 46-69 | Git/Lock/UnsafeConfiguration/Dirty/Identity/Path/UnsafeFile/Io/Verification/Refused/Format; `is_identity()` 110 |
| `ActionResult` | 137-146 | `{ commit, tree, paths, recorded }` |
| `SavedSnapshot` | 155-166 | `{ root: PathBuf, path: String, blob: String, base_commit: String, branch_ref: String }` (camelCase serde) |
| `RecordOutcome` | 171-201 | `Recorded { commit, tree, paths, warning }`, `NoChange`, `Superseded`, `NotRecorded { reason, retryable, identity }` |
| `Journal` | 275-290 | typed private record: kind install/adoption, action, branch, base, commit/tree, paths, import refs, publication guard, start nanos |
| `Writer<'a>` | 294-299 | `{ git, lock, base, branch }` |
| `Writer::begin` | **303-328** | `pub fn begin(git:&'a Git) -> Result<Self,ActionError>`; takes `Lock::acquire`, refuses unfinished action/no HEAD/unsafe config/dirty tree, records `(branch, base)`, `require_identity` |
| `lock` / `branch` / `base` | 331-341 | accessors |
| `Writer::commit` | **345-507** | `pub fn commit(&mut self,message:&str,changes:&[(String,Option<Vec<u8>>)]) -> Result<ActionResult,ActionError>`; installs own bytes, journals before replacement, commits on current branch with trailer `Work-Items-Action: <action>` (line 460) |
| `safe_path` | 1043-1103 | repository-relative literal path; rejects control chars, `\`, `..`/`.`, `.git`, Windows device names, trailing dots/spaces; **does not reject `.intcad/`** |
| `commit_on_ref` | **1107-1180** | `pub fn commit_on_ref(git:&Git,ref_name:&str,base_for_new:Option<&str>,changes:&[(String,Option<Vec<u8>>)],message:&str,expect_absent:bool) -> Result<ActionResult,ActionError>`; takes lock, refuses unfinished/unsafe config, requires identity, expected-old ref update, verifies every path's bytes |
| `snapshot_saved` | **1189-~1270** | `pub fn snapshot_saved(design_path:&Path) -> Result<Option<SavedSnapshot>,ActionError>`; locates project, opens WorkItems, requires baseline/attached branch, hashes saved bytes with `hash-object -w`; does not touch work tree/index |
| `record_saved` | **1579-1615** | `pub fn record_saved(git:&Git,snapshot:&SavedSnapshot,message:&str) -> RecordOutcome`; validates same root/path/design extension/object ids/branch ref, then adoption |
| `unrecorded_changes` | **1626-1671** | `pub fn unrecorded_changes(git:&Git) -> Vec<String>`; tracked ` M` designs only, no journal |
| `record_current` | **1725-1759** | `pub fn record_current(git:&Git,paths:&[String]) -> RecordOutcome`; only paths from `unrecorded_changes`, fresh snapshot, adoption |
| `unfinished_action` | 2515 | `pub fn unfinished_action(git:&Git) -> bool` |
| `recover` | 2564 | `pub fn recover(git:&Git) -> Result<Vec<Recovery>,ActionError>` |
| `recovery_archives` | 2853 | `pub fn recovery_archives(git:&Git) -> Result<Vec<RecoveryArchive>,ActionError>` |
| `restore_recovery_archive` | 2931 | `pub fn restore_recovery_archive(…)`; confirm/current-sha gate |
| `keep_recovery_archive` | 3003 | `pub fn keep_recovery_archive(git:&Git,action:&str) -> Result<(),ActionError>` |
| `current_bytes` / `indexed_paths` | 4046 / 4051 | read helpers for recovery |

Lock (`lock.rs`): `Lock::acquire` (145-157) is a kernel-file-lock guard plus a diagnostic
owner record; `Lock::presence` (158-190) yields `Presence::{None,Live{pid},Stale{pid}}`;
`path` 349, `pid` 353, `owner_is_alive` 399. Every writer takes it; page record jobs use
it indirectly through `snapshot_saved`/`record_saved`.

Adoption/journal semantics:
- `record_saved` does **not** install bytes; it stages exactly the snapshot path, verifies
  the blob/tree, and advances the captured branch with expected-old.
- `snapshot_saved` is called on the save worker **before** reporting completion
  (`save_job.rs:187-190`).
- `recorded: false` means tree unchanged; `Warning` means the commit landed but journal
  cleanup failed and ordinary writes remain blocked until `recover`.

### 2.9 `desktop/crates/project/src/command/work_items.rs` — every `CommandSpec`

All specs use `.doc_only()` (`reads_model=false`) and **no `contract`** (`CommandSpec`
has `contract: Option<&dyn Contract>` at `command/mod.rs:23`). The `root` helper
(`work_items.rs:86-101`) only checks `host.enabled` and locates a project; it does not
check an account. All handlers are `fn(&mut Session, &Host, &Value) -> Result<Value>`.

| # | Command | Line | Parameters (from the spec) | Read/Write |
|---|---|---|---|---|
| 1 | `work_item.list` | 15 | `path?` → `{id,kind,key,title,tips,divergent,errors,locations}` | **Read** |
| 2 | `work_item.inspect` | 18 | `id`, `path?` → `{item,events,tips}` | **Read** |
| 3 | `work_item.create` | 21 | `kind`, `title`, `key?`, `description?`, `links?`, `extra?` (handler 168-191) | **Write**: one definition commit on `task/<id>` from `HEAD` |
| 4 | `work_item.comment` | 24 | `id`, `actor`, `text`, `action?`, `path?` | **Write**: event file on `task/<id>` |
| 5 | `work_item.edit` | 27 | `id`, `title`, `description?`, `links?` (handler 234-261), `seen?`, `why?` | **Write**: definition commit on `task/<id>` |
| 6 | `work_item.check` | 30 | `item`, `actor`, `inputs` or `paths`+`revision?`+`requirements?`, `result`, `measured?`, `uncovered?`, `action?` | **Write**: `check_report` event |
| 7 | `work_item.measure_volume` | 33 | `item`, `candidate` (exact commit), `requirement`, `path?`; handler rejects any other key (299-313) | **Write**: private `refs/intcad/checks/<id>` evidence; no task advance |
| 8 | `work_item.verify_volume` | 36 | `item`, `current`, `evidence`, `event`, `requirement`, `path?` | **Read** (recomputes; writes nothing) |
| 9 | `work_item.init_preview` | 39 | `path?`, `additionalPaths?` | **Read** |
| 10 | `work_item.init` | 42 | `path?`, `additionalPaths?`, `confirmation` | **Write**: repo/baseline |
| 11 | `work_item.migrate_preview` | 45 | `path?` | **Read** |
| 12 | `work_item.migrate` | 48 | `confirmation`, `path?` | **Write**: import |
| 13 | `work_item.integrate` | 51 | `source`+`target` or `integrationId`, `item?`, `resolutions?`, `path?` | **Write**: private worktree/checkpoint/candidate/review |
| 14 | `work_item.integrate_cancel` | 54 | `integrationId`, `path?` | **Write**: private checkpoint cleanup |
| 15 | `work_item.integrate_publish` | 57 | `item`, `review`, `expectedTarget`, `path?` | **Write**: advances `task/<item>` |
| 16 | `work_item.deliver` | 60 | `review`, `item`, `source`, `target`, `expectedTarget`, `candidate`, `actor`, `decision:"approved"`, `path?` | **Write**: target commit + receipt |
| 17 | `work_item.history` | 63 | `item`, `ref?`, `path?` | **Read** |
| 18 | `work_item.revert` | 66 | `ref`, `commit`, `mainline?`, `path?` | **Write** |
| 19 | `work_item.restore` | 69 | `ref`, `revision`, `paths`, `message`, `path?` | **Write** |
| 20 | `work_item.fetch` | 72 | `remote`, `path?` | **Write**: fetches `task/*` and `work/*` |
| 21 | `work_item.publish` | 75 | `remote`, `refspecs`, `dryRun?`, `path?` | **Write**: pushes |
| 22 | `work_item.commit` | 78 | `message`, `changes:[{path,text?}|{path,delete:true}]`, `path?` | **Write**: arbitrary project paths through `Writer::commit` |
| 23 | `work_item.recover` | 81 | `path?` | **Write**: journal cleanup/roll-forward |

Notes:
- `create` handler (168-191) builds `CreateDraft` including `extra: p.get("extra")`; it
  does not reject unknown top-level keys and does not check a signed-in account.
- `edit` (234-261) parses `links` with `parse_links_for` (195-215), so any `rel` and target
  id can be supplied; it can remove a `requires` link.
- `deliver` (521-552) takes `actor` and `decision` from the caller; `deliver` only checks
  `decision == "approved"`.
- `commit` (616-635) opens `Writer::begin` and writes any safe path; `.intcad/work-items/`
  paths are accepted by `safe_path` (only `.git`, runtime cache, and Windows-unsafe names
  are refused).
- `check` (325-386) accepts `actor` and a caller-supplied `result`/`measured`; the reply
  says `status:"reported_unverified"`.

### 2.10 Create base, closure and delivery in one line each

- **Create base:** `store.create` → `commit_on_ref(..., Some("HEAD"), ..., expect_absent=true)`
  (`store.rs:594-600`); native page additionally requires the displayed `create_base`
  (current attached `HEAD`) to equal the board's head (`panel_definition.rs:746-748`).
- **Goal closure:** native `panel_goal::review` + `measure` + `prepare_inner`; only one
  standalone goal with one `volume_limit` requirement and a passing app recomputation.
- **Delivery target:** page lists local branches except `task/*`/`work/*`
  (`panel.rs:2037-2043`, `deliver.rs:301-304`); command path accepts any existing local
  ref with the expected tip; `deliver` validates the frozen review, target tip and source
  tip, but no Requirement/Check evidence.
- **`single_box_volume` accepts:** exactly one unsuppressed `Box` feature, no links/parts/
  components/occurrences/configs/marker, clean evaluation, exactly one closed body with a
  finite positive volume. Goal variant additionally rejects assembly/canvas/point-cloud/
  render-resource/body-component/offset state and gates archive metadata.

---

## 3. MCP side: `desktop/crates/mcp/src/*`

### 3.1 `document_guard.rs` — `held_ticket_write` and tests

- `held_ticket_write(method: &str, params: &Value) -> Option<&'static str>` at **102-155**.
- `write_id` (103-131) resolves the id via `intcad_project::command::find` (case-insensitive)
  and returns it only for this exact set:
  `ticket.create`, `ticket.draft`, `ticket.edit`, `ticket.update`, `goal.create`,
  `goal.update`, `work_item.create`, `work_item.comment`, `work_item.commit`,
  `work_item.edit`, `work_item.check`, `work_item.measure_volume`, `work_item.init`,
  `work_item.migrate`, `work_item.integrate`, `work_item.integrate_cancel`,
  `work_item.integrate_publish`, `work_item.deliver`, `work_item.publish`,
  `work_item.revert`, `work_item.restore`, `work_item.recover`.
- `scan` (132-155) unwraps nested `engine.execute`/`command`/`execute`,
  `engine.batch`/`batch`/`engine.script`, depth 32, and checks the inner command ids.
- **Not held:** `work_item.list`, `work_item.inspect`, `work_item.init_preview`,
  `work_item.migrate_preview`, `work_item.history`, `work_item.verify_volume` (all reads).
- `check_supported` (230-245) and `check_step` (157-228) are the guarded-execution
  allowlist. `work_item.*` is **not** in that allowlist, so a guarded `engine.execute` of
  a Work Item command is refused as `unsupported` even without the hold.
- `validate_request` (284-289) requires `expectedDocument` and then `check_supported`.

Tests:
- Integration: `desktop/crates/mcp/tests/ticket_write_hold.rs`
  - `auto_refuses_held_ticket_writes_before_discovering_a_peer` (4-9)
  - `remote_refuses_nested_ticket_writes_instead_of_replaying_a_batch` (11-49; the exact
    id table at 14-37)
  - `guarded_remote_refuses_ticket_writes_without_a_peer` (51-62)
  - `engine_execute_work_item_commit_is_still_refused` (64-71)
- Unit: `desktop/crates/mcp/src/tools.rs:1826-1849`,
  `held_ticket_write_refuses_oversized_batch_before_any_step`.

### 3.2 `backend.rs` — modes and the hold boundary

| Item | Line | Note |
|---|---|---|
| `Backend` trait | 26-77 | `call`, `call_guarded`, `has_ui`, `describe`, `part_tickets`, `design_path`, `in_process`, `notice`, `param_check`, `tool_context`, `begin_tool_call`/`end_tool_call` |
| `Remote` | 222-252 | running app over loopback `addr`, optional explicit token, local launch credential, outstanding guarded request, negotiated capabilities |
| `Remote::connect`/`new` | 261-293 | token lookup; no account/session |
| `token` | 316-326 | `solidcraft_engine::control_auth::client_token(port, explicit)` for loopback; otherwise explicit only |
| `try_connect` | 355 | connects once to test, drops |
| `request_line` | 449-470 | fresh id, `allow_paths`/`design_folders`, token on every request |
| `ensure_guarded_capability` | 720-743 | negotiates `control.capabilities`; only `engine.execute`/`engine.batch` guarded |
| `call_guarded_connected` | 787-851 | single-send, validates request, requires capabilities, rejects outstanding, adds `param_check`, handles `running`/pending |
| `Headless` | 1016-1023 | in-process `Session`, no window, CPU render |
| `Headless::execute_command` | 1049-1055 | panel commands via `InMemoryPanelBackend`, otherwise `Session::execute`; **never `intcad_project::command::execute`** |
| `Headless::call` | 1182-1194 | preflight `refuse_held_ticket_write`, legacy guard, param check, then `call_at_current_level` |
| `Headless::call_guarded` | 1195-1246 | preflight hold, `expectedDocument`, `check_supported`, `execute_if_current`/`batch_if_current` |
| `Auto` | 1270-1299 | starts Headless; `look_for_app` switches to `Remote` only while headless has no work |
| `Auto::call` / `call_guarded` | 1301-1326 | preflight hold before discovery/forwarding |
| `refuse_held_ticket_write` | 1371-1376 | error text `ticket writes are not available in this Client candidate (<id>)` |

Request path: `Server::tools/call` → `call_tool` → `ticket_tools::call` or
`tools::exec` → `Backend::call("engine.execute", …)` → `Remote` (control port) or
`Headless` (same process). There is no separate "agent session" object; a Remote is a
loopback token holder, not an account-bound session.

### 3.3 `ticket_tools.rs` — existing ticket/goal tools and command mapping

| Item | Line | Signature / note |
|---|---|---|
| `NAMES` | 17 | `["ticket_list","ticket_get","ticket_save","ticket_move","ticket_comment","goal_close","goal_round"]` |
| `is_ticket_tool` | 20 | membership |
| `ticket_tool_writes` | 26-28 | every ticket tool except `ticket_list`/`ticket_get` is a write for chat-turn purposes |
| `definitions` | 37-166 | JSON schemas; `ticket_save` can create/edit ticket or goal; `goal_close` accepts caller `results` (check/measured/pass) |
| `alias` | 169-187 | maps likely wrong argument names to canonical ones |
| `call` | 190-198 | `command_for` then `tools::exec`, then narrows the reply |
| `command_for` | **222-349** | the actual tool→engine-command map: `ticket_list→ticket.list`, `ticket_get→ticket.inspect`, `ticket_save`→`ticket.create`/`ticket.edit`/`goal.create`/`goal.update(action=edit)`, `ticket_move`→`ticket.update`/`goal.update(action=state)`, `ticket_comment`→`ticket.update`/`goal.update(action=comment)`, `goal_close`/`goal_round`→`goal.update(action=close|round)` |
| `changed` | 368-414 | write replies only |
| `one` / `line` | 478-516 | ticket/goal reading and record lines |

**These tools target the legacy ticket store (`ticket.*`/`goal.*` in
`desktop/crates/project/src/project/tickets.rs`), not `work_item.*`.** There is no MCP tool
for Work Items at this commit. `goal_close` is exactly the design's anti-pattern: it takes
the agent's own `results` array and the legacy `goal.update` close path (the tool text says
"measure first", but nothing app-side re-measures in that route).

### 3.4 `tools.rs` — tool definition/dispatch details

| Item | Line | Signature / note |
|---|---|---|
| `Effect` | 38-47 | `ReadOnly`, `Edits`, `Replaces`, `Files`; maps to MCP annotations |
| `tool` | 49-63 | `{name,title,description,inputSchema,annotations}` |
| `tool_definitions` | 120-124 | base tools + `ticket_tools::definitions()` |
| `check_arguments` | 520-571 | required fields, unknown fields, types/enums; ticket aliases improve errors |
| `call_tool` | 599-620 | `tool_guard` (guarded or not), special tools, `dispatch` |
| `exec` | 1010-1012 | `b.call("engine.execute", {"command":command,"params":params})` — the only tool→command bridge for normal tools |
| `dispatch` | 1123-1197 | `execute`/`batch`/`measure`/`inspect_design`/…; ticket tools at 1195 |
| `Expect` | 781-927 | `execute`/`batch` `expect` check: calls `inspect.measure`, aggregates body `bbox`, compares volume/bodies/bbox |
| `measure_summary` | 1936-1960 | per-body `name,volume_mm3,bbox,faces,closed` |
| `batch_run` hold | 1667-1669 | preflight `held_ticket_write("engine.batch", …)` before any step |
| `ticket_hold_tests` | 1826-1849 | synthetic backend proves a held batch contacts nothing |

### 3.5 `server.rs` — JSON-RPC and caller context

| Item | Line | Note |
|---|---|---|
| `Server` | 89-94 | `{ backend, initialized, scope, authority }` |
| `Authority` | 75-87 | `Closed`, `Metered`, `Forwarded`, test `LocalTest` |
| `new` | 130 | default external server; charged tools fail closed |
| `with_forwarded_authority` | 145 | Mastra bridge forwards host context; no local billing |
| `with_path_scope` | 150 | agent folders |
| `with_billing` | 157 | host billing + budget |
| `tools/list` | 283-290 | filters ticket tools unless `backend.part_tickets()` |
| `tools/call` | 291-403 | rejects forged provenance fields (`account::provenance_claim`), checks arguments, adds open-design scope, chooses authority, calls `call_tool`, appends `notice`, ends tool context |
| `resources/read` | 410-431 | design/commands reads |

**What identifies the caller/session today:**
- External MCP: only the loopback control token (`ClientToken`) and the connection; no
  account, user, window, or agent session id. `control_server.rs:958` constructs every
  control-port request as `ControlRequest::trusted_control` (`EntryCategory::DirectControl`,
  `Capability::Control`), not `GuiBridgeMcp`/`HeadlessMcp`.
- In-app Assistant/Mastra: `agent_chat::host_bridge` constructs `trusted_bridge`,
  `trusted_bridge_forwarded`, or `trusted_bridge_helper`; a forwarded call carries a
  host-minted `TrustedContext` (account/installation/session) only for billing, and a
  `chat_turn` cancellation flag. `ToolCallContext` (`mcp/src/account.rs:23-35`) is
  billing identity, not Work Items identity.
- `Server::initialize` does not use `clientInfo` for authorization.
- `control.capabilities` exposes only `param_check`, `guardedExecution`, `partTickets`
  (`control_server.rs:836-840`); no account or session.

---

## 4. Window side

### 4.1 `desktop/crates/ui-egui/src/control.rs`

`ControlRequest` (79-126) fields that matter:
`method`, `params`, `entry: EntryCategory`, `operation: Option<OperationId>`,
`admission`, `admission_scope: Option<AuthenticatedHostScope>`, `guarded`,
`trusted: Option<TrustedContext>`, `helper`, `chat_turn`, `work_started`,
`local_no_effect`, `local_unknown_effect`.

Entry categories/capabilities (129-143):

| Entry | Capability | Constructor |
|---|---|---|
| `HumanGuiFree` | none (free) | `trusted_gui` 338 |
| `WebGuiFree` | none (free) | `trusted_web` 343 |
| `Mastra` | `Harness` | `trusted_mastra` 348 |
| `GuiBridgeMcp` | `Mcp` | `trusted_bridge` 353; `trusted_bridge_forwarded` 360; `trusted_bridge_helper` 396 |
| `ExternalAcpMcp` | `Mcp` | `trusted_acp` 426 |
| `HeadlessMcp` | `Mcp` | `trusted_mcp` 431 |
| `DirectControl` | `Control` | `trusted_control` 436 |
| `ReviewPanel` | `Review` | `trusted_review_panel` 441 |
| `CliDfm` | `Dfm` | `trusted_cli_dfm` 446 |
| `ExternalUiAutomation` | `Control` | `trusted_external_ui` 451 |
| `Unknown` | none | test-only 456 |

Admission/refusal:
- `admit_control_request` 624-666: helper refusal, trusted context binding, deadline,
  direct-control/UI automation auxiliary-method and ticket-command classification,
  async-native-work refusal, billing admission.
- `admit_for_app` 669-728: bridge admission, journal, `Admission::NewlyAdmitted`.
- `admit_once` 735+; `may_dispatch` 966; `entry_refusal` 896-911;
  `trusted_refusal` 916-937; `admission_binding_refusal` 952-962.
- `free_entry` 129; `entry_capability` 135-143.
- `helper_refusal` 253-265 enforces that a helper is only a `GuiBridgeMcp`/
  `HeadlessMcp`/`ExternalAcpMcp` request and only its exact methods.
- `ticket_tool_command` 194-207 / `ticket_command` 211-219: the legacy ticket tool
  allowlist. Work Items are absent.
- `execute` 1851-1919: resolves the id, panel commands via `app.run`, `engine.commands`
  decoration, `view.pick`, otherwise `app.run`; **no save_job**.
- `dispatch` `"engine.execute" | "command"` 2616-2629: special-cases only
  `ticket.create`/`ticket.draft` as `Unsupported`; everything else goes to `execute`.
- `run_control` in `lib.rs:3774-3804`; `admit`/queue in `lib.rs:3700-3770`.

### 4.2 `agent_chat/gate.rs` — verdicts and approval

| Item | Line | Note |
|---|---|---|
| `Verdict` | 26-33 | `Run { change: bool }`, `Ask(String)`, `Refuse(String)` |
| `METHODS` | 37 | only `engine.commands`, `document.inspect`, `engine.execute`, `engine.batch`, `ui.view`, `ui.render`, `ui.screenshot` |
| `reads_only` | 71-80 | `inspect.*`, `model.*`, `*.inspect`, `*.list`, plus a few |
| `command` | 167-201 | refuses diagnostics/crash/app/prefs; asks for file paths, file verbs, `file.*`/`doc.*`, undo past the turn; otherwise `Run { change: !reads_only }` |
| `request` | 204-248 | maps method+params to a verdict; batches aggregate asks/refusals |
| `tool_key` / `describe` | 251 / 265 | approval key/description |
| `canonicalize` | 138-158 | rewrites the id that will run to the registered id |

How an approval happens: `agent_chat/mod.rs:3019-3087` canonicalizes, calls
`gate::request`, and turns `Ask` into a card or auto-approval depending on mode /
"Always allow". This gate is for the **in-app Assistant**, not external MCP; it does not
check the account, and ticket/work_item commands resolve to `Run { change: true }` (or
`Refuse` if `document.inspect` is not in `METHODS` for a non-engine method). There is no
Work Items tool name in the gate.

### 4.3 `tickets.rs` — page IPC, `panel_write_allowed`, routes

| Item | Line | Note |
|---|---|---|
| `State` | 143-255 | holds `work_items: Panel`, goal/contribution/snapshot/record state, `host: tickets::Host`, roots, etc. |
| `root(app)` | 321-330 | if the open design path changed, recompute project root and clear caches |
| `pass_host(app)` | 1244-1279 | `host.enabled = preferences.part_tickets`; if account port installed, `host.account = Person { account: account_label (trimmed, signed_in, non-empty), name: computer_user_name() }`; plan Free; projects list |
| `page_state` | 1597-1700 | serializes the Work Items snapshot plus `workItemsContext`, `workItemsCanComment`, `workItemsRecord`, `workItemsUnrecorded`, goal/contribution/delivery/snapshot state, `answered` |
| `receive` | 1910-2197 | the page's IPC entry; validates max 64 KiB, `context`, page generation, then routes `ticket_work_items_*` |
| route: history | 1961-1971 | `Panel::close_history` / `start_work_items_history` |
| route: delivery open/confirm | 1972-2022 | `app.account.is_installed()` required for both; delivery target must be checked out; `panel.start_delivery`/`confirm_delivery_failure`; reload paths |
| route: third editor | 2024-2039 | `begin_third_editor`/`finish_third_editor` |
| route: compare preview/choose/prepare/publish/cancel | 2040-2099 | account required for non-cancel |
| route: record/recovery | 2100-2105 | `work_items_record::receive` |
| route: create/edit | 2106-2126 | `signed_in_host = app.account.is_installed()`; if false uses `Host::default()`; `panel.submit_create`/`submit_edit` |
| route: requirement | 2127-2144 | same signed-in host rule; `panel.submit_requirement` |
| route: comment | 2145-2153 | **guard `if app.account.is_installed()`**; re-reads `pass_host`; `panel.submit_comment` |
| route: setup/identity | 2154-2170 | `new_project_baseline::open` / `open_identity` |
| route: open/refresh/close | 2171-2189 | `Panel::open`/`refresh`/`close` |
| catch-all | 2190 | `_ if snapshot.is_some() => Err("the Work Items view is read-only")` |
| fallback legacy | 2191 | `_ if kind.starts_with("ticket_") => act(...)` |

`Panel` (project crate, `panel.rs:336`) holds `context: u64`, `snapshot`, `store`,
`create_base` etc. `context()` is `self.context.to_string()` (`panel.rs:1634-1636`); it
increments in `observe` when the root changes (`panel.rs:1597-1617`, `1611`) and is copied
into every snapshot (`panel.rs:1746-1747`). It is a **project activation generation**, not
a user/session id.

`work_items.context()` used by the page is this Panel context. The page keys the whole
Work Items view on it (`View.tsx:116`, `WorkItemsView.tsx:78`).

### 4.4 `save_job.rs` — start / after_save / record path

| Item | Line | Signature / note |
|---|---|---|
| `SavedCapture` | 20 | `Option<Result<SavedSnapshot,String>>` |
| `RecordStateView` | 24-30 | `Recording`, `Recorded{commit,warning}`, `NoChange`, `Superseded`, `NotRecorded{reason,retryable,identity}` |
| `Saving` | 41-50 | one save per window: command, session uid, path, root, receiver |
| `start` | **166-212** | `pub fn start(app:&mut SolveApp,command:&'static str,params:Value) -> bool`; `guard_work_item_save`; refuses if another save/loader; spawns `save` thread, calls `copy.execute`, takes `snapshot_after_save` **on the worker before completion**, or runs inline |
| `snapshot_after_save` | 216-223 | `snapshot_saved(Path::new(path))` |
| `tick` | 226-263 | adopts the saved session, `finish_command`, then `after_save` |
| `after_save` | **296-316** | `pub fn after_save(app:&mut SolveApp,capture:SavedCapture)`; starts `RecordTask::Snapshot` or reports NotRecorded |
| `start_record` | 326-353 | one running + one queued task |
| `spawn_record` / `tick_record` | 356 / 387 | worker thread `work-item-record`; generation checks |
| `run_record_task` | 445-485 | `Snapshot`/`Resnapshot`/`Current`; `run_snapshot` |
| `run_snapshot` | 491-523 | `record_saved(git,snapshot,"Save <path>")`, one retry with fresh snapshot if retryable and same branch |
| `complete_record` | 526-554 | maps `RecordOutcome` to view, saves identity retry, starts queued |
| `retry_record` / `record_now` | 587 / 600 | both require `panel_write_allowed` |
| `panel_write_allowed` | **633-645** | `app.account.is_installed()` + `pass_host` + `host.enabled` + non-empty `host.account`; the rule for Work Items writes |
| `record_page` | 649-… | last record status scoped to open root/design |

`guard_work_item_save` (`ui-egui/src/lib.rs:1476-1488`) only applies to the isolated
third-result editor: it forces `cache:false`, `preview:false` and requires the assigned
scratch path. It does **not** route saves through recording.

**Agent save bypass:** `control.rs::execute` (`1851-1919`) calls `app.run` directly; MCP
`save` tool (`tools.rs:1194`) and `execute`/`batch` steps call `engine.execute` →
`execute`. None of those call `save_job::start`, `snapshot_saved`, or `after_save`.
Only the window's own Ctrl+S / Save As / save-on-close paths do
(`toolbar.rs:954,982`, `tickets.rs:1375`, `open_elsewhere.rs:254`).

### 4.5 `tickets/work_items_record.rs`

| Item | Line | Note |
|---|---|---|
| `State` | 55-81 | scan key, `paths`, `manual`, `archives`, `restore_confirm`, `inspect`, `error`, `lock`, `recovered`, `wait`, `force_recovery`, test injection |
| `changed` | 84-88 | invalidate scan/inspect/restore-confirm |
| `tick` | 91-220 | once per checkout: recover an interrupted journal, read lock presence, list `unrecorded_changes`, archives, recovery directories; defers while save/record/load is in progress |
| `apply_recovery` | 237-256 | typed recovery outcomes |
| `page` | 289-302 | banner JSON |
| `receive` | **308-339** | `pub fn receive(app:&mut SolveApp,kind:&str,action:&Value) -> Result<(),String>`; requires snapshot context, `panel_write_allowed`; routes retry/record-now/inspect/lock-recover/recovery force/restore/keep |
| `recovery_archive` | 343-401 | restore/keep, dirty-session and save-in-progress guards |
| `force_recovery` | 404-422 | 30-second wait |
| `recover_lock` | 426-439 | `store.recover()` |
| `inspect` | 444-471 | base/current blob ids without writing objects |

The route comment at 304-307 states: these are not Engine commands and never reachable
through `engine.execute`, the Assistant, the control channel or MCP; every one requires
the same signed-in native host as a Work Items comment.

### 4.6 `new_project_baseline.rs` and the signed-in account

- `Baseline` (26-47) holds `needs_identity`, `name`, `email`, `identity_mode`.
- `identity_only` (109-111), `ready` (129-141), `confirm` (146-212):
  identity-only writes `WorkItems::set_local_identity` and never reads HEAD/branch;
  normal confirm calls `WorkItems::apply_init_with_identity` after re-validating the plan.
- `open_identity` (227-229) is the "Set Git name and email" form used by
  `ticket_work_items_identity`; it is not an account login.
- `identity_available`/`set_local_identity` in `store.rs:384-423` use Git's own
  `user.name`/`user.email`, repository-local only. The test fixture "Alice Designer"
  (`assistant_web/new_project_tests.rs:364-365`) is just a name typed into this form.

Account state:
- `account/mod.rs:394-396` `is_installed() -> bool` (a native account port exists).
- `AccountView { signed_in, account_label, … }`; `pass_host` maps `account_label` to
  `Person.account` and `computer_user_name()` to `Person.name`.
- `workItemsCanComment` = `app.account.is_installed() && host.enabled && host.account.is_some()`
  (`tickets.rs:1617`); `panel_write_allowed` additionally requires a non-empty trimmed
  account. The page never supplies an identity.

---

## 5. Web page: `desktop/packages/assistant-web`

### 5.1 `src/tickets/WorkItemsView.tsx` (694 lines)

| Block | Line | Note |
|---|---|---|
| `WorkItemsUnavailable` | 28-57 | no project / no readable Work Items; setup banner / third-retained |
| `WorkItemsView` props | 59-76 | `view`, `words`, `canComment`, setup/history/goal/contribution/delivery/snapshot/record props |
| context/items/detail | 77-136 | `byId`, short-id prefix disambiguation, `open(id)` posts `ticket_work_items_open`, goal detection `detail.definition.kind === 'goal'` |
| record status/banner | 99-127 | `record.status` texts; unrecorded/recovery/lock actions |
| active goal/history/comparison | 128-147 | page-generation gating, `ticket_work_items_compare`/`delivery_open` |
| definition editor | 151-173 | `DefinitionEditor` create/edit, request ids, `role=status` text |
| contribution form | 177-240 | plan/start/open; page generation `page` |
| draft comment | 241-275 | posts `ticket_work_items_comment`; request correlated |
| navigation/focus | 243-318 | focus return after editor/history/comparison |
| comparison/history early returns | 305-315 | `WorkItemsComparisonView` / `WorkItemsHistoryView` |
| header/list/detail | 320-529 | New Work Item enabled only when `view.createBase`; list rows show key/short id/title/kind |
| detail actions | 498-529 | Read-only badge when `!canWrite || !editTarget || !definition`; Edit; Add requirement only when `kind === 'goal' && !hasRequirement` |
| requirement form | 514-525 | `WorkItemRequirementForm` only for goals |
| contribution list | 600-640 | branch rows, label/author, Open/Compare |
| links | 641-653 | `requires` shows `workItemsRequirementRequires`; other links are clickable ids |
| activity | 664-673 | event actor/type/provenance/text |
| comment form | 674-687 | signed-in only; posts `ticket_work_items_comment` |
| delivery target selector | 581-599 | `detail.deliveryTargets`, then `ticket_work_items_delivery_open` |

`canWrite = canComment && !view.definitionAdmissionError` (line 157). The page has no
per-kind fields beyond `kind`, title, description; the requirement form is a separate
goal-only surface.

### 5.2 `src/tickets/WorkItemDefinitionForm.tsx` (198 lines)

| Item | Line | Note |
|---|---|---|
| `DefinitionEditor` | 12-15 | create with `pin`, or edit with `item/title/description` |
| `currentVersion` | 22-29 | create uses `view.createBase`; edit requires matching `detail.editTarget` |
| `WorkItemDefinitionForm` | 48-198 | props `{ editor, view, words, canWrite, onClose }` |
| kind state | 57 | defaults to `ticket`; only a create field |
| `writable` | 75 | `canWrite && !view.definitionAdmissionError && !view.comparison` |
| refresh | 99-108 | posts `ticket_work_items_refresh` |
| submit | 119-132 | posts `ticket_work_items_create` with `{base: pin, kind, title, description}` or `ticket_work_items_edit` with `{item, target: pin, title, description}` |
| kinds | 133-136 | all four labels |
| form body | 137-197 | base/target pin display, stale/candidate review, kind select (create only), title/description |

There are no per-kind requirement/decision/goal fields in this form.

### 5.3 `src/tickets/WorkItemRequirementForm.tsx`

- `MAX_VOLUME_MM3 = 1e12` (9), comment "Decision 6's one typed goal requirement" (11).
- Props `{ view, pin, words, canWrite, onClose }` (12-15).
- `models = view.detail?.requirementModels ?? []` (17), path select (59-68).
- `validMax = finite && >0 && <= 1e12` (29).
- submit posts `{type:'ticket_work_items_requirement_add', context, request, draft:{item,target:pin,title,path,max_mm3}}` (38-47).
- This is goal-only by construction; the host also refuses non-goal shapes.

### 5.4 `src/host.ts` Work Items types

| Type | Line | Note |
|---|---|---|
| `WorkItemsRecord` | 578-582 | recording/recorded/noChange/superseded/notRecorded |
| `WorkItemsUnrecorded` | 585-601 | paths/manual/inspect/lock/recovered/recoveryWait/archives/restoreConfirm |
| `WorkItemDefinitionPin` | 605 | `{ reference, tip }` |
| `WorkItemsGoalCheck` | 606-612 | same `Inputs` + measured/uncovered/result |
| `WorkItemsGoalReview` | 613-616 | review fields |
| `WorkItemsGoalReceipt` / `Uncertain` / `Closure` | 617-622 | closure history |
| `WorkItemsDeliveryChange` family | 638-666 | undo/restore and delivery result |
| `WorkItemsContribution` | 780-787 | reference/tip/label/author/open |
| `WorkItemsCheckout` | 790-799 | `{root,branch,head,kind,item,key,contribution,label}` |
| `WorkItemsSnapshot` | **834-870** | `context`, `baselineMissing`, `items`, `detail` (editTarget/requirementModels/requirementError/volumeRequirement/definition/events/locations/contributions/deliveryTargets/historyTargets/error), `error`, `createBase`, `definitionAdmissionError`, `definitionReceipt`, `requirementReceipt`, `comparison`, `history`, `checkout`, `comment` |
| `WorkItemsComparison` | 872-891 | conflicts/choices/candidate/formalDelivery/delivery |
| `WorkItemsPanelAction` | 903-925 | all `ticket_work_items_*` action shapes, including create/edit/comment/requirement |
| `TicketsState` | 927-960 | `workItems?`, `workItemsContext?`, `workItemsCanComment?`, `workItemsRecord?`, `workItemsUnrecorded?`, goal/contribution/delivery/snapshot fields |
| `WorkItemDefinitionKind` | 761 | four kinds |
| `WorkItemDefinitionReceipt` | 764-769 | recorded/uncertain/stale/refused |
| `WorkItemRequirementReceipt` | 772-777 | same for requirement |
| String key union | 492-540 | `workItems*` keys; `page_strings` must cover them |

### 5.5 Strings and locales

- `page_strings()` in `desktop/crates/ui-egui/src/tickets.rs:2643-…` maps page keys to
  locale ids (`workItemsTitle → ui.work_items_title`, etc.). It is the single source the
  page receives in `TicketsState.strings`.
- `desktop/assets/locales/pending/work-items-*.json` holds EN/ZH additions:
  `work-items-definition.json`, `-requirement.json`, `-record.json`,
  `-contribution.json`, `-goal.json`, `-history.json`, `-snapshot.json`,
  `-project.json`, `-read-only.json`, `-shell.json`, `-copy.json`, `-guards.json`,
  `-preferences.json`.
- `desktop/crates/ui-egui/build.rs:119-168` `merged_locales()` folds every
  `pending/*.json` (`{"<locale>":{"<id>":"<text>"}}`) into `$OUT_DIR/locales/<id>.json`;
  duplicate ids or unknown locales fail the build.
- `desktop/crates/ui-egui/tests/web_text_order.rs:55-91` `WORK_ITEMS_WORDS` lists keys
  that must be in **reading order** for `he`/`ar`; test at 93-111. `tickets.rs` must use
  `tr_reading`/`format_reading`, enforced by 125-134.
- `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs:1260-1273` asserts every
  `workItems*` key declared in `host.ts` is present in `page_strings()` in EN and ZH;
  1300-1325 asserts no raw locale key is shown.
- `desktop/SOURCES.tsv:320-326` records the checked-in `dist/` files (fonts,
  `assistant.js`, `index.html`, `style.css`) and `:1281` `inventory.json`; both
  "frozen" and working SHA-256 columns are present.

### 5.6 `dist/` regeneration

- `desktop/packages/assistant-web/tools/build.mjs` (1-12) documents:
  `node packages/assistant-web/tools/build.mjs --mastra <checkout> --check` (default)
  verifies byte-for-byte, `--write` writes.
- It builds in a scratch folder, requires the pinned Mastra commit
  (`mastra.json`), refuses `ee/` modules, checks npm licences, and writes
  `dist/`, `THIRD-PARTY-NOTICES.txt`, `inventory.json`.
- `README.md:12-31` gives the exact `pnpm install` and build commands; "Do not edit the
  generated bundle by hand."
- The desktop embeds `dist/` bytes at compile time: `assistant_web.rs:98-105` `FILES`
  includes `dist/index.html`, `assistant.js`, `style.css`, fonts. Changing `dist/`
  without rebuilding the app is not enough for the embedded page.
- `source` is React/TS; there is **no package.json or JS test runner in this tree** at
  f27bdbc. The only executable page checks are the Rust host tests and the build check.

---

## 6. Tests and harnesses

### 6.1 Project tests (`desktop/crates/project`)

Fixtures: `desktop/crates/project/src/work_items/test_support.rs`
- `Temp` (11-44): scratch directory removed on drop, `keep()`.
- `scratch_repo()` (47-76): `git init -b main`, fixed `IntCAD Test` identity,
  `gc.auto=0`, `maintenance.auto=false`, one baseline `README.md` commit.

Project integration tests:
- `desktop/crates/project/tests/work_items_commands.rs` — command surface and panel
  definitions. Relevant tests include
  `the_command_surface_creates_lists_comments_and_inspects`,
  `create_records_one_definition_on_an_absent_task_without_touching_checkout`,
  `create_rejects_another_named_head_at_the_same_commit_and_a_moved_base`,
  `create_has_no_success_receipt_if_git_cannot_lock_the_base`,
  `edit_preserves_the_pinned_definition_fields_and_rejects_stale_and_noop`,
  `definitions_refuse_unauthorized_invalid_or_unsafe_contexts`,
  `volume_check_recomputes_an_exact_candidate_and_invalidates_changed_inputs`,
  `a_check_report_pins_model_and_requirements_from_the_same_revision`,
  `panel_delivery_*`, `panel_goal_*` aliases, etc.
- `desktop/crates/project/tests/work_items_goal.rs` — real Git + headless Engine:
  `a_read_only_review_and_affirmative_confirmation_record_exact_evidence_once`,
  `a_forged_pass_with_exact_inputs_does_not_override_a_measured_miss`,
  `unsupported_obligations_missing_definitions_and_incoming_work_do_not_close`,
  `duplicate_volume_limit_keys_cannot_select_the_passing_value`,
  `packaged_resources_are_outside_the_supported_scope`,
  `moved_symbolic_or_checked_out_goal_refs_cannot_publish`,
  `confirmation_worker_cannot_publish_and_live_account_or_cancel_revokes_authority`,
  etc.
- `desktop/crates/project/tests/work_items_git.rs` — action/journal/store:
  `create_commits_a_definition_and_its_task_ref`,
  `discovery_groups_every_tip_and_refuses_to_choose_between_different_ones`,
  `a_pending_journal_prevents_new_actions_until_recovery`,
  `integration_*`, `delivery_*`, `initialization_*`, etc.
- `desktop/crates/project/tests/ticket_store.rs` — legacy ticket store.

Unit tests inside the source:
- `format.rs` tests: unknown members, newer version, safe ids, keys, event paths,
  generated ids.
- `check.rs` tests: recorded volume method names the pinned engine, SHA-256 exact
  candidate, applicability, mass outcomes, pin resolution.
- `action.rs` tests: adoption, recovery, locks, save snapshots, record_current, etc.
- `panel_definition.rs` tests: requirement add/closure shape, canonical path, identity,
  duplicate keys, `MAX_VOLUME_MM3` page constant.
- `panel_goal.rs` tests: closure admission, recompute/stale, history, forged claims.
- `panel.rs` tests: definitions, contributions, goal/delivery views.

Commands (run from `desktop/`):
```sh
cargo test -p intcad-project --test work_items_commands
cargo test -p intcad-project --test work_items_goal
cargo test -p intcad-project --test work_items_git
cargo test -p intcad-project --test ticket_store
cargo test -p intcad-project --lib work_items::format::tests
cargo test -p intcad-project --lib work_items::check::tests
cargo test -p intcad-project --lib work_items::action::tests
cargo test -p intcad-project --lib work_items::panel::tests
cargo test -p intcad-project --lib work_items::panel_definition::tests
cargo test -p intcad-project --lib work_items::panel_goal::tests
```

### 6.2 Host tests (`desktop/apps/solidcraft/src/assistant_web`)

They are module tests of the `intcad` binary (package `solidcraft`), linked with
`intcad-project`/`solidcraft-ui-egui` `test-support` features
(`apps/solidcraft/Cargo.toml:156-159`). They use a real Git repo and a headless
`SolveApp`, not a browser.

- `goal_tests.rs`:
  - `Account` fake port (13-33), `Goal` fixture (35-170): temp repo, 2×3×4 box, goal +
    `volume_limit 25`, `GOAL_REF = refs/heads/task/goal`, page open;
    `state()` = `tickets::page_state`, `post` = `AssistantWeb::tickets` receive,
    `send` = `tickets::receive`, `request/review/confirm`, `ready/settle`.
  - Key tests at 428-1924: delivery/history, snapshot, result, goal review/confirm,
    account transition, page strings. Test names listed in the module include
    `tickets_requirement_host_adds_the_closure_shape_and_a_goal_review_measures_it`,
    `tickets_goal_host_ready_worker_can_publish_in_the_still_visible_frame`,
    `tickets_goal_host_ready_worker_cannot_publish_on_the_rail_close_frame`,
    `tickets_result_host_*`, `tickets_delivery_host_*`,
    `tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese`,
    `tickets_work_items_words_never_show_a_raw_locale_key_in_english_or_chinese`.
- `work_items_record_tests.rs`:
  - `Host` fixture (48-170): real Git, 2×3×4 design, account fake, save helper;
  - `record_ctrl_s_save_commits_the_saved_design_without_touching_the_document`,
    `record_save_as_into_the_project_records_and_outside_records_nothing`,
    `record_two_quick_saves_never_lose_the_last_save`,
    `record_status_and_banner_follow_the_open_design_in_one_project`,
    `record_page_state_clears_on_an_account_lifecycle`,
    `record_missing_identity_offers_the_identity_form_and_records_after_it`,
    `record_reopen_banner_lists_saved_changes_and_record_now_commits`,
    `record_interrupted_adoption_journal_is_recovered_without_a_second_commit`,
    `record_third_result_editor_save_never_records`,
    `record_page_ipc_requires_a_signed_in_host_and_record_now_records`,
    recovery/lock/archive tests, etc.
- `work_items_contribution_tests.rs`:
  - `Host` fixture; tests
    `contribution_plan_carries_the_edited_label_and_folder`,
    `contribution_plan_start_open_use_the_exact_page_payloads`,
    `contribution_row_open_launches_the_registered_copy_and_ignores_a_page_path`,
    `contribution_is_refused_when_signed_out_or_the_page_is_stale`,
    `contribution_start_is_stale_when_the_task_moved_since_the_plan`,
    `contribution_identity_refusal_is_structured`,
    `contribution_start_has_no_assistant_or_control_route`, etc.
- `new_project_tests.rs`: baseline/identity dialog layout and identity form;
  `baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible` uses
  `Alice Designer` / `alice@example.invalid` (364-365).

Commands (from `desktop/`):
```sh
cargo test -p solidcraft --bin intcad assistant_web::goal_tests
cargo test -p solidcraft --bin intcad assistant_web::work_items_record_tests
cargo test -p solidcraft --bin intcad assistant_web::work_items_contribution_tests
cargo test -p solidcraft --bin intcad assistant_web::new_project_tests
# single example:
cargo test -p solidcraft --bin intcad tickets_requirement_host_adds_the_closure_shape_and_a_goal_review_measures_it
```

### 6.3 MCP tests

`desktop/crates/mcp/tests/ticket_write_hold.rs` (4 tests listed §3.1) and
`desktop/crates/mcp/src/tools.rs:1826-1849` unit hold test.

```sh
cargo test -p solidcraft-mcp --test ticket_write_hold
cargo test -p solidcraft-mcp --lib ticket_hold_tests
```

### 6.4 UI text/order tests

`desktop/crates/ui-egui/tests/web_text_order.rs:55-111`:
`WORK_ITEMS_WORDS` and `the_work_items_page_gets_its_words_in_reading_order`;
`the_tickets_page_gets_its_words_in_reading_order` (38-49);
`the_assistant_page_gets_its_words_in_reading_order` (113-121);
`the_tickets_host_words_nothing_in_display_order` (125-134).

```sh
cargo test -p solidcraft-ui-egui --test web_text_order
cargo test -p solidcraft-ui-egui --lib agent_chat::gate
```

### 6.5 Browser fixtures

There is **no committed JS/TS test fixture, package.json, or test runner** under
`desktop/packages/assistant-web` at f27bdbc. The plans refer to a "browser fixture"
(`docs/superpowers/plans/2026-12-07-work-items-pinned-preview.md:18,33`;
`2026-12-08-work-items-panel-definition.md:11-12`;
`2026-12-10-work-items-desktop-actions.md:30`), and
`new_project_tests.rs:440-441` says "the browser fixture checks the same state next to
this test's JSON", but that fixture is not in this repository snapshot. In-repo
expectations are:
- every `host.ts` string key is in `page_strings()` for EN/ZH (`goal_tests.rs:1260`);
- no raw locale key (`goal_tests.rs:1300`);
- `WorkItemsView` uses `role="status"`/`role="alert"` and keyboard buttons
  (e.g. 343-360, 367, 397, 430, 674);
- plan T3's browser checklist: status texts EN/ZH, buttons by keyboard, `role=status`.

Build/bundle check:
```sh
node desktop/packages/assistant-web/tools/build.mjs --check --mastra /path/to/mastra
```

---

## 7. Engine measurement available to the client today

### 7.1 Existing call sites

| Site | Line | What it does |
|---|---|---|
| `check::single_box_volume` | 471-475 | `solidcraft_io::read_design(bytes)` → `require_single_box` → `measure_box` |
| `check::goal_box_volume` | 477-502 | same but stricter self-contained/archive metadata admission |
| `check::measure_box` | 514-533 | `solidcraft_engine::Session::opened(doc, None)`; execute `inspect.measure` with `{}`; read `bodies[0].closed`, `bodies[0].volume_mm3` |
| `panel_preview::detached_scene` | 69-76 | `solidcraft_engine::view::bounds(session)` for the preview camera fit |
| `panel_preview::evaluate` | 153-165 | `view::bounds(&session)` sanity check (non-empty, finite diagonal) |
| `backend::Headless` `ui.view` fit | 1125-1140 | `solidcraft_engine::view::bounds(s)` then `camera.fit` |
| `mcp::tools::Expect::check` | 866-868 | `exec(b,"inspect.measure",{})` after a write, compares volume/bodies/bbox |
| `mcp::tools::Expect::compare` | 871-926 | reads `m["body_count"]`, `m["total"]["volume_mm3"]`, per-body `body["bbox"] {min,max}`, aggregates; 0.002 relative volume tolerance, 0.05 mm coordinate tolerance |
| `mcp::tools::measure_summary` | 1936-1960 | per body `name`, `volume_mm3`, `bbox`, `faces`, `closed` |
| `ui-egui/src/viewport.rs::bounds_of` | 3267 | viewport selection bounds, not a model check |
| `solidcraft-cli/src/spatial.rs::bounds` | 132 | triangle array bounds for CLI spatial output |
| `ui-egui/src/edit_in_place.rs::bounds` | 558 | edited-part bounds |

There is **no existing client-crate helper that returns a model AABB as a check result**.
The only model-wide extent helper reachable from the project crate is
`solidcraft_engine::view::bounds(&Session)` (used for camera/preview sanity), and the
`inspect.measure` reply's per-body `bbox`. A new envelope check should either:
- parse `inspect.measure`'s `bodies[*].bbox` (same source as MCP `Expect`), or
- call `solidcraft_engine::view::bounds(&session)` and require it to be a real model AABB,
  or
- add a typed Engine command/return if the engine exposes one; at f27bdbc no such
  client-side check helper exists.

### 7.2 What commit `320c7e3` changed

`320c7e3` ("Recompute pinned volume checks with the local Engine", author
`OpenCode <opencode@localhost>`, 2026-12-07) is an ancestor of `f27bdbc`. Its diff:

- `desktop/crates/project/src/work_items/check.rs` (+127):
  added `VOLUME_METHOD = "intcad.engine.single_box_volume"`,
  `VOLUME_ENGINE = "bf8988db47105666e33d29a5fad32d4d95d857db"`,
  `VolumeLimit {path,max_mm3}` (deny unknown), `VolumeRun`,
  `measure_volume(root,candidate,item,requirement)`, `single_box_volume`.
  At that commit `measure_volume` used `Git::without_replacements()`, checked
  `object_kind(candidate)=="commit"`, read the item/requirement from `rule.extra`, pinned
  `limit.path` + requirement, and wrote `check_measurement` under
  `refs/intcad/checks/<id>` with parent candidate.
- `desktop/crates/project/src/command/work_items.rs` (+19):
  added `work_item.measure_volume` spec and handler; rejects any parameter other than
  `item/candidate/requirement/path`; returns `check`, `evidenceCommit`, `eventPath`,
  `provenance:"locally_recomputed"`.
- `desktop/crates/mcp/src/document_guard.rs` (+1): added `work_item.measure_volume` to
  the MCP hold.
- `desktop/crates/mcp/tests/ticket_write_hold.rs` (+1): added it to the tested id list.
- `desktop/crates/project/tests/work_items_commands.rs` (+91): end-to-end tests for the
  regression (forged 1 mm³ result against a real 2×3×4 box, 20 mm³ miss, unchanged task
  ref, comment applicability, model/requirement invalidation).
- `docs/superpowers/plans/2026-12-07-work-items-local-measurement.md` (new): the plan and
  constraints (exact commit, no replacement refs, no live model, reject caller numbers,
  fresh Engine session, single self-contained box only).

At `f27bdbc` the code has evolved beyond that commit: `measure_volume` uses
`check::exact_commit` (accepts exact 40/64-hex, rejects abbreviations/refs), the evidence
commit's parent is checked by `verify_volume`, and `recompute_goal_volume` is used by
goal closure (`check.rs:344-346`, `410-462`). The **method remains single-box volume
only**.

---

## 8. Things that would surprise an implementer

1. **`work_item.*` commands are not reachable from the window/MCP.** `SolveApp::run`
   never calls `intcad_project::command::execute`; only `intcad-cli exec` does
   (`solidcraft-cli/src/main.rs:846-863`), with
   `Host { enabled: true, account: None }`. MCP `Headless`/`Remote` would return
   "unknown command" for them even without the hold. The hold exists to keep them out of
   MCP; it does not make them a usable route.
2. **The command layer has no account check.** `work_item.create`/`comment`/`edit`/
   `check`/`deliver`/`commit`/`publish` are callable by `intcad-cli` with no signed-in
   account. `work_item.create` writes from `HEAD`; `work_item.comment` and
   `work_item.check` take the actor string from the caller; `work_item.deliver` takes
   `actor` and `decision` from the caller and only checks `decision=="approved"`.
3. **`work_item.commit` is a generic writer for `.intcad/`.** `action::safe_path` permits
   `.intcad/work-items/...`, `.intcad/project.toml`, etc.; `Writer::commit` only refuses
   `.git`/runtime cache/unsafe names. So an unlocked agent command route could bypass the
   record flow by writing item JSON directly. This is exactly the design's anti-goal and
   must be locked or removed from the agent route.
4. **`work_item.create` accepts arbitrary `extra`.** A caller can send
   `{"extra":{"volume_limit":{...}}}` for a requirement or inject any future typed field.
   No per-kind validation exists in `store.create`; `Item.extra` is simply copied.
5. **`work_item.edit` can rewrite links.** `parse_links_for` accepts any `rel`; `store.edit`
   has no kind/state restriction. An agent could remove a `requires` link from a Goal or
   edit an active Requirement's text today if it reaches the command.
6. **Goal closure is hard-coded to one standalone volume Goal.** `panel_goal::measure`
   rejects a description, any extra field, any second link, any non-volume requirement,
   and any peer link. `panel_definition::requirement_admission` and
   `volume_requirement` duplicate the same narrow shape. Adding per-kind Goal/
   Requirement fields will make the existing closure refuse until all three sites are
   updated.
7. **Requirement creation is inconsistent.** The native requirement form commits the new
   Requirement and the Goal link on `task/<goal>` (no requirement task branch), while
   `work_item.create` gives every Requirement its own `task/<id>` from HEAD. The design's
   "Requirement/Decision from the delivery target branch" is not represented anywhere.
8. **Delivery has no evidence gate and no Goal target field.** `deliver` validates the
   frozen review/receipt/target tip but never checks Requirements, Checks, Decisions, or
   child Tickets. The panel target list is every local branch except `task/*`/`work/*`;
   the command path can deliver to a `task/*` branch too because `is_panel_destination`
   is only used when a `shown` review is passed.
9. **Goal closure does not check child Tickets or their integration.** It rejects any Goal
   with more than one link, so a Goal with Ticket links cannot close at all today. There
   is no "Ticket branch is ancestor of Goal branch" check anywhere.
10. **`Event.actor` / delivery actor / check actor are claims.** `label_git_check` marks
    check events `reported_unverified` on read; `goal_closure` is explicitly
    `reported_unverified`; `deliver` records `actor_provenance:"reported_unverified"`.
    Nothing verifies an agent identity. The only real author is Git's configured
    `user.name`/`user.email`, and no commit carries an agent/account trailer except
    `Work-Items-Actor:` on definition/requirement commits and
    `IntCAD-Contribution-Label:` on contribution starts.
11. **Save attribution is absent.** `record_saved` uses message `Save <path>`
    (`save_job.rs:500`); there is no actor/agent trailer. Agent `file.save` through
    `engine.execute` bypasses `save_job` entirely, so it records nothing and never shows
    "Recording…".
12. **The page's write gate is `account_label`, not the Work Items identity.** `pass_host`
    maps the product account label to `Person.account` and the OS user name to
    `Person.name`; `workItemsCanComment` checks `host.account.is_some()`, while
    `panel_write_allowed` checks non-empty. The page never sends an identity, but the
    account label is the only identity the native route has.
13. **Contribution "Open" launches a new process.** `tickets/contribution.rs:452-469`
    uses `ContributionLaunch::from_environment` and `spawn`/`open`; the design's
    "rebind the same session to the contribution copy" does not exist. `contribution.rs`
    also has no agent entry point; it is a native-page-only flow.
14. **The guarded-execution allowlist does not include Work Items.**
    `execution_guard::check_supported` (`execution_guard.rs:245-260`) only admits the
    listed engine areas/commands plus ticket tools. A guarded `work_item.*` request is
    refused as `UNSUPPORTED_CAPABILITY` before dispatch, independently of the MCP hold.
15. **`work_item.measure_volume`/`verify_volume` are the only read/write split for
    evidence.** The former writes a private ref; the latter is genuinely read-only and
    must stay out of the MCP hold. New evidence commands should follow that split.
16. **`store.create` key allocation is display-only and not unique.** `next_key` scans
    discovered keys; an explicit `key` is accepted without a collision check, and keys
    are not part of identity (`format.rs:31-39`, `store.rs:560-574`).
17. **`format::Item::validate` does not enforce `KINDS`.** Only `store.create` does;
    `work_item.commit` or a hand-written file can introduce an unknown kind, which is
    preserved and read-only-ish. New code must validate kinds at the write boundary, not
    assume the parser did.
18. **The legacy MCP ticket tools are still exposed and still self-report goal results.**
    `goal_close` takes `results` from the agent (`ticket_tools.rs:130-155`,
    `command_for` 336-345). They are held for writes, but a new route must not reuse
    `goal_close` as the evidence gate.
19. **The `Alice Designer` identity is a test fixture, not a product path.**
    `new_project_tests.rs:364-365` writes a name/email into `Baseline`; the real path is
    `WorkItems::set_local_identity` / `apply_init_with_identity`, repository-local
    `user.name`/`user.email`. There is no per-agent Git identity.
20. **`page_strings` and `dist/` are two separate contracts.** Adding a page string needs
    a pending locale file, a `page_strings` entry, `web_text_order` coverage, and a
    rebuilt `dist/`; `SOURCES.tsv` records the dist hashes. The desktop embeds
    `dist/` at compile time (`assistant_web.rs:98-105`).

### Trailers in use at f27bdbc

| Trailer | Where written | Meaning |
|---|---|---|
| `Work-Items-Action: <action-id>` | `action.rs:460` (`Writer::commit`) | journaled action identity |
| `Work-Items-Actor: <account>` | `panel_definition.rs:711` (requirement), `785` (create/edit definition) | claimed human actor on the definition commit |
| `IntCAD-Contribution-Label: <label>` | `contribution.rs:337-339` | person label on a contribution start commit; parsed by `panel_compare.rs:150-184` |

There is no `Signed-off-by`, `Co-authored-by`, agent name, account id, or session id
trailer on Work Items commits.

---

## 9. Ten riskiest integration points for the approved design

1. **Building the one authorized route at all.** `work_item.*` is not wired into
   `SolveApp::run`, `Headless`, or the control server; only `intcad-cli exec` can run it,
   with no account (`solidcraft-cli/src/main.rs:846-863`). The new route must connect the
   in-app Assistant/MCP tool surface to the project functions without re-exposing the
   commands on `engine.execute`, and must close the CLI path or make it account-bound.
2. **Removing/relaxing `held_ticket_write` without reopening bypasses.** The hold is a
   command-id denylist inside `engine.execute`/`batch`/`script`
   (`document_guard.rs:102-155`), tested at `ticket_write_hold.rs:11-49`. New Work Item
   tool names, aliases, and nested batch spellings must be classified; `work_item.commit`
   and `work_item.restore` must remain unavailable to agents, while read commands stay
   visible.
3. **Agent identity vs. Git author.** Every human-check (`panel_definition::actor`,
   `goal_actor`, `submit_comment`, `comparison_account`, `panel_write_allowed`) assumes a
   signed-in `Host`; every commit assumes Git `user.name`/`user.email`; event actors are
   unverified. The design needs a verified agent attribution (which agent, on whose
   behalf) without breaking the existing "only a signed-in human can…" checks or letting
   an agent impersonate the account in `Event.actor`.
4. **Per-kind data fields and backward compatibility.** `format.rs` v1 has only
   `extra`/links; Requirement pending/confirmed, Decision alternatives/choice,
   Goal delivery target, and envelope fields are all new. `panel_goal::measure`,
   `panel_definition::requirement_admission`, and `volume_requirement` reject any extra
   Goal/Requirement member, so adding fields will break closure/review unless all readers
   are updated and old files remain readable.
5. **Requirement write protection.** `work_item.edit`/`work_item.commit` can remove or
   alter a `requires` link and write item JSON; `store.edit` and `store.create` have no
   active-requirement/kind/state checks. The design's "agent cannot modify or delete an
   active Requirement" needs enforcement in the project layer, not only in a tool schema.
6. **Goal closure rewrite.** Today closure is exactly one standalone volume Goal with no
   child Tickets, no Decisions, no extra fields (`panel_goal.rs:378-430`, `643-723`), and
   it requires the goal branch not checked out and a clean checkout. The design needs
   child-Ticket integration, Decision-state coverage, pending/confirmed requirements,
   envelope checks, and app-side re-measure of a frozen delivery candidate — a near-total
   rewrite of `measure`/`prepare_inner`/`incoming_on_refs`.
7. **Delivery target and evidence gate.** `deliver` only validates a frozen review and
   receipt (`deliver.rs:157-348`); it has no Requirement/Check gate, no Goal target field,
   and the command path accepts any local ref. The design's "Goal has a human-set delivery
   target; app re-measures the frozen target+goal tree; old approval invalidates when the
   target moves" is new logic in `deliver`/`panel_compare` plus a new Goal field with
   human-only write protection.
8. **Create base = HEAD everywhere.** `store.create` (`store.rs:547-608`) and native
   create (`panel_definition.rs:746-748`) are HEAD-bound. The design's bases (Ticket from
   Goal branch, Goal from delivery target, Requirement/Decision from delivery target) need
   a base parameter/app-chosen base, while preserving the existing task-branch invariants,
   `createBase` page state, and `commit_on_ref` expected-absent semantics.
9. **Save recording for agent saves.** `control.rs::execute` (1851) runs `app.run`
   directly; MCP `save`/`execute` never call `save_job::start`/`snapshot_saved`/
   `after_save`, so an agent save is not recorded and has no actor. Routing all agent saves
   through `save_job` must handle the single `Saving` slot, `RecordState` queue,
   `guard_work_item_save` third-editor restrictions, save-in-progress guards for
   delivery/recovery, and the `Recorded/NotRecorded/Superseded` status.
10. **Evidence engine scope and provenance.** The only real check is single-box volume
    (`check.rs:471-533`); `inspect.measure` bbox is available only by parsing the reply
    (`mcp/tools.rs:866-926`), and `view::bounds` is a view helper. Envelope/general
    designs, pinned blobs, archive metadata, and `verify_volume`'s parent/provenance rules
    all need careful reuse; otherwise agents can self-report a pass or the app can say
    "passed" without a measurement.

---

## 10. Quick file index

- Format: `desktop/crates/project/src/work_items/format.rs`
- Store: `desktop/crates/project/src/work_items/store.rs`
- Native definition/requirement: `desktop/crates/project/src/work_items/panel_definition.rs`
- Goal review/closure: `desktop/crates/project/src/work_items/panel_goal.rs`
- Panel/IPC state: `desktop/crates/project/src/work_items/panel.rs`
- Contributions: `desktop/crates/project/src/work_items/contribution.rs`
- Integration: `desktop/crates/project/src/work_items/integrate.rs`
- Delivery: `desktop/crates/project/src/work_items/deliver.rs`
- Checks/evidence: `desktop/crates/project/src/work_items/check.rs`
- Action/journal/lock: `desktop/crates/project/src/work_items/action.rs`,
  `desktop/crates/project/src/work_items/lock.rs`
- Commands: `desktop/crates/project/src/command/work_items.rs`,
  `desktop/crates/project/src/command/mod.rs`
- MCP: `desktop/crates/mcp/src/document_guard.rs`, `backend.rs`, `ticket_tools.rs`,
  `tools.rs`, `server.rs`, `tests/ticket_write_hold.rs`
- Window: `desktop/crates/ui-egui/src/control.rs`, `execution_guard.rs`,
  `agent_chat/gate.rs`, `tickets.rs`, `tickets/goal.rs`, `tickets/contribution.rs`,
  `tickets/work_items_record.rs`, `save_job.rs`, `new_project_baseline.rs`, `lib.rs`
- Page: `desktop/packages/assistant-web/src/tickets/WorkItemsView.tsx`,
  `WorkItemDefinitionForm.tsx`, `WorkItemRequirementForm.tsx`, `host.ts`,
  `desktop/assets/locales/pending/work-items-*.json`,
  `desktop/packages/assistant-web/tools/build.mjs`
- Tests: `desktop/crates/project/tests/work_items_commands.rs`,
  `work_items_goal.rs`, `work_items_git.rs`,
  `desktop/crates/project/src/work_items/test_support.rs`,
  `desktop/apps/solidcraft/src/assistant_web/{goal_tests,work_items_record_tests,work_items_contribution_tests,new_project_tests}.rs`,
  `desktop/crates/ui-egui/tests/web_text_order.rs`
