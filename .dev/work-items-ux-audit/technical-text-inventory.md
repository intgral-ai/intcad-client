# Work Items technical-text inventory

Repository: `/home/hyjing/Code/intgral/intcad-client-work-items-actions`  
Commit: `298e46a8f10f5c95c3e0093bd4f279854cb7f7c1` (`298e46a`, “Clear a stale discard confirmation with its archive”)  
Method: read-only `git show 298e46a:<path>` / `git grep -n … 298e46a -- <paths>` only. No build, test, edit or run in the worktree.

Scope covered:
- Page: every component under `desktop/packages/assistant-web/src/tickets/` (Work Items view, definition and requirement forms, comparison/integration, delivery review/history, undo/restore, goal review, contribution form, record banner/recovery, goal/ticket legacy views that share `parts.tsx`).
- Strings: `page_strings()` in `desktop/crates/ui-egui/src/tickets.rs:2649-2998` and `desktop/assets/locales/pending/work-items-*.json`.
- Rust: `desktop/crates/ui-egui/src/tickets.rs`, `tickets/*.rs`, `save_job.rs`; and the `Display` texts of `GitError`, `ActionError`, `StoreError`, `DeliveryError`, `IntegrationError`, `ContributionError`, `CheckError`, `LockError`, `FormatError`, `WorkItemsError`, `DeliverySnapshotError`.

Counts at a glance:
- 348 page string keys, all with en + zh; 101 contain at least one Git/implementation word from the requested list.
- 31 native-only Work Items keys (baseline/setup/session) in the same locale files; 14 contain the vocabulary.
- 60 page render sites for an id, hash, ref name, mode, path or raw enum (A).
- 68 error/refusal variants can forward text; 25 fixed `Display` templates, the rest free-form (B).
- 6 browser fixtures and the Rust tests listed in E assert on the texts or shapes that a rewrite would change (E).

## A. Places the page renders an id, hash, ref, mode or filesystem path

Legend for “Available”: data already in the page state that can replace the technical value without a native change. “Rust addition” names the struct and where it is built when nothing suitable exists.

| ID | Component:line | Value rendered | View | Human-meaningful data already available | If nothing suitable: Rust addition |
|---|---|---|---|---|---|
| A01 | `WorkItemsView.tsx:50,466` (the `WorkItemsUnavailable` function is in the same file); `View.tsx:154` | `workItemsThirdRetained` / `thirdRetained`: absolute path of a retained third-result scratch file | all Work Items surfaces, comparison, unavailable shell | none beyond the path; the comparison item key/title is not carried with it | `tickets::State.third_retained` (`tickets.rs:162`, set at `:489`/`:553`) should store `{itemKey, title, fileName}`, or the page should render only the basename |
| A02 | `WorkItemsView.tsx:103` | `record.shortCommit` or `record.commit.slice(0,7)` (7-char commit) | record status line above list/detail | `record.path` (saved file name); no commit author, subject or time | `RecordStatus` / `RecordStateView` (`save_job.rs:34`, `:24`) should add `at`, `author`, `title` (or the page moves the hash into Technical details) |
| A03 | `WorkItemsView.tsx:462` | `recorded.item`: full item UUID | definition “recorded” confirmation | for an edit, `view.detail.definition.key` and `.title` are still in the snapshot; a newly created item is not in `detail` | `PublicationEvidence` / `DefinitionReceipt` (`panel_definition.rs:230`, `:179`) should carry `key`, `title`, `shortCommit`, `at` |
| A04 | `WorkItemsView.tsx:463` | `recorded.reference`: `refs/heads/task/<uuid>` | definition “recorded” confirmation | item key/title as A03; the branch kind (“task branch”) is derivable from the id | same as A03; do not render the raw ref |
| A05 | `WorkItemsView.tsx:464` | `recorded.commit`: 40-char commit | definition “recorded” confirmation | none; only short form is possible | same as A03 |
| A06 | `WorkItemsView.tsx:488` | orphan-draft item UUID | “Unsubmitted comment — item not found” section | none; by definition the item is absent from `byId` | no native data exists; keep the id inside a collapsed Technical details block |
| A07 | `WorkItemsView.tsx:515` | `${row.key} · ${label}` where label is the 8-char id prefix or the full UUID on collision; `title={row.id}` is the full UUID | list row | `row.key`, `row.title`, `row.kind`; use `key · title` and drop the UUID from the visible row | none for normal rows; `Row` (`panel.rs:293`) already has key/title/kind |
| A08 | `WorkItemsView.tsx:533` | `${detail.definition.key} · ${detail.id}`: full UUID after the key | detail header | `detail.definition.key` / `.title` | none when a definition exists; repair/divergent rows need only the error, not the UUID |
| A09 | `WorkItemsView.tsx:601` | `started.directory`: absolute contribution folder | contribution result line | `contributionStartLabel` and the user-chosen folder; `taskRef`/`startCommit` are not rendered | `WorkItemsContributionStarted.directory` (`contribution.rs:105`) is already a person-chosen folder; show its basename, no native addition |
| A10 | `WorkItemsView.tsx:618` | delivery target option: `branch.reference` with `refs/heads/` stripped | detail, delivery selector | branch short name; `branch.open` is shown as a word | none; `DeliveryTarget` (`panel_compare.rs:25`) has reference/tip/open |
| A11 | `WorkItemsView.tsx:621` | `deliveryTarget.tip`: 40-char commit | detail, delivery selector | branch short name only; no author/time/subject | `DeliveryTarget` (`panel_compare.rs:25`, built in `panel.rs:2037`) should add `short`, `author`, `at`, or the page hides it |
| A12 | `WorkItemsView.tsx:631` | unnamed contribution: last path segment `slice(0,8)` (a UUID prefix) | contribution row | `branch.label`, `branch.author`, `branch.open`; no title | `Contribution` (`panel_compare.rs:33`, built at `:56`) already has label/author; use “Unnamed contribution by {author}” |
| A13 | `WorkItemsView.tsx:645-647` | `branch.reference` with `refs/heads/` stripped: `work/<uuid>/<uuid>` | contribution row | `branch.label` and `branch.author`; the ref adds no person-readable information | none; hide the ref |
| A14 | `WorkItemsView.tsx:680` | `link.rel` raw relationship plus `link.id` UUID (or `byId` key) | linked items | `byId.get(link.id).key`/`.title` when the target is in the snapshot; unknown target has nothing | `Link` (`format.rs:63`) carries only rel/id; page needs a localized relationship map, or Rust adds a display label |
| A15 | `WorkItemsView.tsx:688` | `location.reference`: `refs/heads/task/<uuid>` or `refs/heads/work/<uuid>/<uuid>` | detail, “Branches and revisions” | `detail.definition.key` for the task ref; `detail.contributions[]` (label/author) matches work refs | `Location` (`panel.rs:303`, built `:1982`) should add a display name for refs that are neither the task nor a listed contribution |
| A16 | `WorkItemsView.tsx:689` | `location.tip`: 40-char commit | detail, “Branches and revisions” | none; no author, subject or time in `Location` | `Location` (`panel.rs:303`) add `short`, `author`, `at`/subject |
| A17 | `WorkItemsView.tsx:690` | `location.error`: raw error text (may contain paths/refs/git stderr) | detail, “Branches and revisions” | none structured | `Location` (`panel.rs:303`) add a typed `errorKind`/human summary; keep raw text in details |
| A18 | `WorkItemsView.tsx:698` | `event.actor · event.type` (raw event kind, e.g. `goal_closure`, `check_measurement`) | detail activity | `actor` is a person/claim; `text` is human | `format::Event` (`format.rs:75`) has no `at` and a raw `kind`; add a localized kind and timestamp, or map kinds in the page |
| A19 | `WorkItemsView.tsx:386,393,406,418,435,440,451` | recovery/archive/inspect/discard file paths (project-relative or absolute recovery folders) | saved-changes/recovery banner | project-relative paths are meaningful; absolute recovery folder names are not | `RecoveryArchive` (`action.rs`), `Recovery::Manual` and `InspectEntry` (`work_items_record.rs:25`) should carry a display root name; the page can basename the rest |
| A20 | `WorkItemsView.tsx:419` | `currentSha256`/`savedSha256` first 12 hex chars and byte sizes | restore confirmation | file path and “current file differs”; no human name for a hash | `RestoreConflict` (`action.rs`) already has sizes/hashes; page should say “differs” and keep hashes in details |
| A21 | `WorkItemsView.tsx:452-453` | Inspect: `entry.path`, `entry.base`, `entry.current` (40-char blob ids) | Inspect recovery | path plus “recorded version”/“current file” | `InspectEntry` (`work_items_record.rs:25`) add a same/changed flag and file size; hashes belong in details |
| A22 | `WorkItemDefinitionForm.tsx:43-44` | `pin.reference` (`refs/heads/...`) and `pin.tip` (40-char commit), for base/edit target/updated pin | definition editor | edit: `detail.definition.key`/`.title`; create: only “current project version” | `DefinitionPin` (`panel_definition.rs:29`) add `label`, `short`, `at`; or page hides both under details |
| A23 | `WorkItemDefinitionForm.tsx:145` | `editor.item`: full UUID | edit definition form | parent snapshot has `detail.definition.key`/`.title`; the form does not receive them | pass key/title from `WorkItemsView.tsx:540`; no struct change needed if passed |
| A24 | `WorkItemRequirementForm.tsx:66` | project-relative model path (`Box.sc`) | requirement form | design file name; this is meaningful project content | none; optionally show basename |
| A25 | `WorkItemsComparisonView.tsx:44` | `sourceRef → targetRef` with `refs/heads/` stripped: `work/<uuid>/<uuid> → task/<uuid>` | comparison header | `sourceAuthor`, `targetAuthor`; branch short names; no contribution label | `Comparison` (`panel_compare.rs:240`) add `sourceLabel`/`targetLabel` (or pass `detail.contributions[].label` from the parent) |
| A26 | `WorkItemsComparisonView.tsx:76-78` | each side’s `ref`, full `revision` (tip/base), `author` | comparison side cards | side author; branch short name; no commit subject/time | `Comparison` (`panel_compare.rs:240`) add `sourceAt`/`targetAt`/`baseShort`; or page hides revisions |
| A27 | `WorkItemsComparisonView.tsx:84` | `candidate.tree`: 40-char tree id | frozen delivery candidate | none; only file list and “validated” status are human | `Frozen` (`panel_compare.rs:294`) add a human candidate label/time, or page hides the tree |
| A28 | `WorkItemsComparisonView.tsx:89,100` | `file.object`: 40-char blob id (or “No file in this version”) | candidate files/models | `file.path`, `canPreview` | `ReviewFile` (`panel_delivery.rs:9`) only has path/mode/object; hide object |
| A29 | `WorkItemsComparisonView.tsx:113-114` | `view.delivery.commit` and `view.delivery.receipt` (receipt path) | delivery recorded | `targetAuthor`; branch short name; no date | `Delivery` (`deliver.rs:110`) add `at`/`actor`; receipt path stays in details |
| A30 | `WorkItemsComparisonView.tsx:128` | `candidate.commit`: 40-char commit | private result candidate | none; `view.published` is human | `Frozen` (`panel_compare.rs:294`) add subject/time or hide |
| A31 | `WorkItemsComparisonView.tsx:153` | `stage.object · stage.mode` (`<40-hex> · 100644`) | conflict stages | `path.path`, side name (“Common ancestor/Current task/Incoming contribution”) | `StagePreview` (`panel_compare.rs:278`) add a human file-status word; hide mode/object |
| A32 | `WorkItemsHistoryView.tsx:163` | `item`: full UUID | history heading | `view.detail.definition.key`/`.title` (whole snapshot is in `view`) | none; pass key/title |
| A33 | `WorkItemsHistoryView.tsx:175` | branch option: full `refs/heads/...` | history branch picker | branch short name | none |
| A34 | `WorkItemsHistoryView.tsx:177` | `pin.reference` + `pin.tip` (40-char) | history picker | branch short name; no author/time | `Branch`/history request (`panel.rs:108`) add `short`, `at`; or page hides tip |
| A35 | `WorkItemsHistoryView.tsx:232-238` | receipt `commit`, `path`, `actor`, `target`, `source`, `candidate`, `decision` | receipt card | `actor` (reported), `decision`, present/undone; no date, no short target/source labels | `HistoryReceipt` (`panel.rs:137`, built `:151`) add `commitAt`, `subject`, `targetShort`, `sourceShort`; keep hashes in details |
| A36 | `WorkItemsDeliveryChangeView.tsx:170-173` | target ref, tip, commit, receipt path | delivery review pins | `review.actor` (person), branch short name | `DeliveryChangePreview` / `Request` (`panel_history_change.rs:79`, `:39`) add `at`, `subject`, `shortTip` |
| A37 | `WorkItemsDeliveryChangeView.tsx:176-178` | checkout ref, checkout tip, actual source commit | delivery review pins | `review.checkoutRef` branch short; `review.actor` | same as A36; hide source/tip or shorten |
| A38 | `WorkItemsDeliveryChangeView.tsx:195-196` | version option labels with `{commit}` / `{parent}` hashes | restore form | “delivery version” and “version before the change” are already the option labels | none; drop hashes from options |
| A39 | `WorkItemsDeliveryChangeView.tsx:214` | `Parent {number}: <commit>` | delivery parents list | parent number; “which side” is derivable from order; no author/time | `DeliveryParent` (`panel_history_change.rs:59`) add subject/author/at |
| A40 | `WorkItemsDeliveryChangeView.tsx:224-225` | `before.mode + object` / `after.mode + object` (`100644 <40-hex>`) | file evidence | `entry.path`; before/after existence; no human status word | `DeliveryFile` (`panel_history_change.rs:65`) add status word; hide mode/object |
| A41 | `WorkItemsDeliveryChangeView.tsx:236` | option `Parent 1: <commit>` for merge mainline | mainline picker | “keep the target side” is the human meaning; no date | same as A39 |
| A42 | `WorkItemsDeliveryChangeView.tsx:253` | generic `Pin` values: target, tip, commit, path, actor, checkout, checkout tip, source | delivery review | target branch short, actor; no times | same as A36 |
| A43 | `WorkItemsDeliveryChangeView.tsx:265-266` | result target ref + result commit | delivery result | target branch short; no author/time | `DeliveryChangeOutcome` (`panel_history_change.rs:92`) add short/at, or page hides |
| A44 | `WorkItemsSnapshotView.tsx:112-113` | snapshot commit + receipt path | delivered snapshot | none beyond model/definition; no date | `DeliverySnapshotRequest` (`panel_history_snapshot.rs:74`) add short/at; keep raw in details |
| A45 | `WorkItemsSnapshotView.tsx:120,124-125` | restore path, parent commit, result commit | resulting version | `header.path` is a real project path; hashes have no human equivalent | `DeliveryResultHeader` (`panel_history_snapshot.rs:147`) add short/at; hide hashes |
| A46 | `WorkItemsSnapshotView.tsx:130` | changed paths | resulting version | project-relative paths are meaningful | keep |
| A47 | `WorkItemsSnapshotView.tsx:135` | result commit | resulting version (before reply) | none; hide or shorten | `DeliveryResultRequest` (`panel_history_snapshot.rs:128`) add short/at |
| A48 | `WorkItemsSnapshotView.tsx:145,154-155` | model path option, selected model path, `selected.model.object` blob | snapshot/result model picker | path is meaningful; blob is not | `DeliverySnapshotModel` (`panel_history_snapshot.rs:85`) has mode/object; hide object |
| A49 | `WorkItemsSnapshotView.tsx:172` | activity `path`, `event.type`, `event.actor` | snapshot/result activity | path and actor; type is raw; no timestamp | `DeliverySnapshotActivity` (`panel_history_snapshot.rs:92`) wraps `format::Event`; add localized kind/time |
| A50 | `WorkItemsSnapshotView.tsx:183` | notice `path` | unselectable files | project-relative path; reason is already localized | keep path; optionally basename |
| A51 | `WorkItemsSnapshotView.tsx:198` | `[details.kind, details.key, details.id].join(' · ')` (kind · key · UUID) | definition at delivery/result | `details.key`, `details.title`, `details.kind` | hide `id`; no Rust change |
| A52 | `WorkItemsSnapshotView.tsx:202` | `link.rel: link.id` (UUID) | definition links | none for an unknown target; target title if looked up elsewhere | `Link` (`format.rs:63`) add display label, or page resolves id against the snapshot |
| A53 | `WorkItemsSnapshotView.tsx:211-214` | evidence `path`, `kind`, `actor`, `requirement` (UUID) | recorded evidence | path and actor; kind maps to claim/closure/check; no timestamp | `DeliveryResultEvidence` (`panel_history_snapshot.rs:158`) add `at`, requirement title; kind is already mapped in page |
| A54 | `WorkItemsGoalView.tsx:117,133-134,139` | `pin.tip`, `review.reference/tip/tree/actor`, `refs/heads/task/<uuid>`, `sheet.tip` | goal review/history | `review.actor`; key/title from the parent `detail` (not passed to this component) | `GoalReviewView` (`panel_goal.rs:28`) add `itemKey`, `itemTitle`, `at`; hide ref/tip/tree |
| A55 | `WorkItemsGoalView.tsx:154,161-162` | facts in mono; `JSON.stringify(check.inputs.selection)`; method/version/units | goal evidence | method/version/units are human; selection JSON is implementation detail | `Check.inputs` (project `check.rs`) should provide a human selection summary; else hide under details |
| A56 | `WorkItemsGoalView.tsx:166-167` | model path + `blob`, requirement id + `blob` | goal evidence | model path; requirement title may be in `detail.volumeRequirement`; blobs are technical | `Check.inputs` lacks requirement titles; add them or hide blobs |
| A57 | `WorkItemsGoalView.tsx:173-174` | receipt `reference`, `commit`, `checkPath`, `closurePath` | recorded goal closure | none; only key/title and time would help | `GoalReceipt` (`panel_goal.rs:45`) add `itemKey`, `at`; hide paths/hashes |
| A58 | `WorkItemsGoalView.tsx:194-196` | closure `commit`, `candidate`, `tree`, `actor`, paths | goal closure history | `actor`; no date; hashes/paths technical | `GoalClosure` (`panel_goal.rs:75`) add `at`, `shortCommit`, `checkLabel`, `closureLabel` |
| A59 | `parts.tsx:56,69,78` | `checkout.root` absolute path; `checkout.branch`; `checkout.head.slice(0,7)` | active-copy header (all views) | `checkout.key`, `.item`, `.label`, `.contribution`, `.kind` | `Checkout` (`panel.rs:94`, built `:1932`) should add a project folder display name; branch short is already derivable |
| A60 | `WorkItemsView.tsx:680` | `link.rel` raw (`parent`, `requires`, `resolves`, newer names) | linked items | no localized relationship word exists in page strings | `Link` (`format.rs:63`) has only `rel`; page needs a word map |

Notes:
- “Timestamp” is nowhere available for Work Items records. The only timestamped page type is the legacy `TicketEvent.at` (`host.ts:448`); Work Items use `format::Event`, which has no `at`. `shared.ts` has `day()`/`moment()` (`shared.ts:73-77`) but no Work Items caller.
- “Author” is available for contributions (`Contribution.author`), comparison sides (`sourceAuthor`/`targetAuthor`), and as a reported actor for history/goal/delivery/evidence (`actor`). It is **not** available for the save record, definition receipt, requirement receipt, or commit author distinct from the event actor.

## B. Error/refusal paths that can put raw Git output on the page

### B1. Fixed `Display` texts (source of the raw text)

| ID | Type / variant (source) | Fixed text | Can carry |
|---|---|---|---|
| B01 | `GitError::Failed` (`git.rs:44-56`) | `` `git {command}` failed ({code})`` or `` `git {command}` failed ({code}): {stderr}`` | full argv (including `-c core.hooksPath=... add -- :(literal)...`) and arbitrary Git stderr (e.g. `fatal: Unable to create '…/index.lock'`) |
| B02 | `GitError::Unavailable` (`git.rs:42`) | `{message}; install Git to use versioned Work Items` | OS “not found/permission” error |
| B03 | `GitError::Identity` (`git.rs:58`) | `Git has no author identity: {message}` | Git’s own identity text |
| B04 | `GitError::Repository` / `OutsideRepository` (`git.rs:59`) | `{message}` | paths, refs, raw Git messages (`<git> did not finish`, `could not send input`) |
| B05 | `GitError::ReadLimited` (`git.rs:60`) | `reading the project history took too long; try again` | — |
| B06 | `StoreError::Ambiguous` (`store.rs:51-55`) | `` `{id}` has different tips ({tips}); inspect the refs and choose one explicitly `` | refs/OIDs |
| B07 | `StoreError::Missing` (`store.rs:56`) | `` `{id}` does not exist as a Work Item definition `` | id/ref |
| B08 | `StoreError::Conflict` (`store.rs:57-64`) | `` `{ref_name}` moved from {expected} to {found}; reload the item before recording `` | ref + OIDs |
| B09 | `StoreError::GitMissing` (`store.rs:68`) | `{message}; install Git to use versioned Work Items` | OS error |
| B10 | `StoreError::NotAProject` / `Io` (`store.rs:48`, `:67`) | free-form | paths, refs, `git init` errors |
| B11 | `ActionError::UnsafeConfiguration` (`action.rs:76-82`) | `this repository configures content rewriting or merge drivers ({keys}); Work Items will not record while they are active` | config keys |
| B12 | `ActionError::Dirty` (`action.rs:83-94`) | `the project already has changes that are not committed ({code path,…}); inspect, adopt or recover them before recording new work` | `git status` codes/paths |
| B13 | `ActionError::Path` (`action.rs:96`) | `` `{path}` is not a safe repository-relative path `` | path |
| B14 | `ActionError::UnsafeFile` / `Io` / `Verification` / `Refused` (`action.rs:97-100`) | free-form | paths, “another worktree”, “switch off the task branch”, `git init`/`add`/`update-ref` failures |
| B15 | `LockError::Busy` (`lock.rs:24-31`) | `another writer{owner} holds the project lock at {path}; wait…` | absolute lock path, PID |
| B16 | `LockError::Io` (`lock.rs:32-37`) | `the project lock at {path} could not be used: {message}` | path + OS error |
| B17 | `DeliveryError::Stale` (`deliver.rs:43-46`) | `` `{reference}` moved from {expected} to {found}; review… `` | ref + OIDs |
| B18 | `DeliveryError::MissingCandidate` (`deliver.rs:47-50`) | `frozen review {candidate} is not in this repository` | candidate id |
| B19 | `DeliveryError::Unresolved` (`deliver.rs:51-55`) | `the operation still has unresolved paths: {paths}` | paths |
| B20 | `DeliveryError::Invalid` / `Io` (`deliver.rs:42`, `:56`) | free-form | refs, OIDs, receipt paths |
| B21 | `IntegrationError::Unrelated` (`integrate.rs:40-43`) | `` `{source}` and `{target}` have no common ancestor; integration needs shared history `` | refs/OIDs |
| B22 | `IntegrationError::Missing` / `Unresolved` / `Invalid` / `Io` (`integrate.rs:39-50`) | fixed/free-form | refs, paths, “moved or is missing; open a new review” |
| B23 | `FormatError::Missing` / `NewerVersion` / `UnsafeId` (`format.rs:104-117`) | ids, versions | id/path component |
| B24 | `DeliverySnapshotError::{Limited,Incomplete,Unsupported,Refused}` (`panel_history_snapshot.rs:43-67`) | its `error` field is already `error.to_string()` from the above | raw Git/refs/paths |
| B25 | Manual panel/UI strings (`panel_definition.rs:385/393/401`, `panel.rs:2015`, `goal.rs:326/404`, `tickets.rs:1949/2007/2094/2194`, `work_items_record.rs:368/372/402`) | e.g. `could not inspect the Git repository`, `checked out in another worktree`, `switch off the task branch`, `complete local repository`, `unknown Tickets review action` | refs/paths/commands |

### B2. Routes into page fields

| Route | Native origin | Page field | Render site |
|---|---|---|---|
| Panel read / discovery | `panel.rs:1785/1788` (`Snapshot.error = error.to_string()`) | `workItems.error`, `workItems.detail.error` | `WorkItemsView.tsx:352` |
| Per-location discovery error | `panel.rs:1984` (`Discovery.found.error`) | `detail.locations[].error` | `WorkItemsView.tsx:690` |
| Definition write | `panel_definition.rs:128/215` (`DefinitionResult::Refused.error`, `refused_error`) | `workItems.definitionReceipt.error`, `workItems.definitionAdmissionError` | `WorkItemDefinitionForm.tsx:159-161`; `WorkItemsView.tsx:458` |
| Requirement write | `panel_definition.rs:124/211` (`RequirementResult`) | `workItems.requirementReceipt.error`, `detail.requirementError` | `WorkItemRequirementForm.tsx:81-83`; `WorkItemsView.tsx:550` |
| Comment | `panel.rs:1887`, `:1902-1907` | `workItems.comment.error` | `WorkItemsView.tsx:477` (uncertain), `:711` (refused) |
| Comparison | `panel.rs:1274/1300/1377/1424` (`comparison_error`) | `workItems.comparisonError` | `WorkItemsComparisonView.tsx:58` |
| Preview | `panel.rs:1256` (`preview_error`) | `comparison.previewError` | `WorkItemsComparisonView.tsx:60` |
| Contribution plan/start | `panel.rs` `complete_contribution_plan/start`; `ui-egui/tickets/contribution.rs:283/292/394/414/437` | `workItemsContributionPlan.error`, `workItemsContribution.error`, `workItemsContributionOpenError` | `WorkItemsView.tsx:578/606/596` |
| Goal review/history/publication | `tickets/goal.rs:345/358` (`Outcome::Failed`), `panel_goal.rs:59-68` | `workItemsGoal.error` / `workItemsGoal.publication.error` / `workItemsGoalUncertain.error` | `WorkItemsGoalView.tsx:119/121/180/188` |
| Delivery change | `panel_history_change.rs:130-136` / `panel.rs` completion | `workItemsDeliveryChange.error` or `result.error` | `WorkItemsDeliveryChangeView.tsx:154/166/269` |
| Snapshot/result | `panel_history_snapshot.rs:61-67` / `complete_delivery_*` | `workItemsSnapshot.error` / refusal `error` | `WorkItemsSnapshotView.tsx:150`; status words at `:92` |
| Save record | `action.rs:1830` (`not_recorded_error`) and `record_adoption` failures; `save_job.rs:534-546` | `workItemsRecord.reason` / `.warning` | `WorkItemsView.tsx:106/357` |
| Unrecorded / lock | `work_items_record.rs:173/180/201/350/360/402/430/464` | `workItemsUnrecorded.error`, `.lock.error` | `WorkItemsView.tsx:443/430` |
| Setup | `new_project_baseline` error -> `tickets.rs:1616` | `workItemsSetupError` / `setupError` | `WorkItemsView.tsx:343`; `WorkItemsView.tsx:38` (Unavailable) |
| Third editor | `tickets.rs:552-556/100` | `workItems.comparisonError` or `workItemsThirdRetained` | `WorkItemsView.tsx:468/466` |

### B3. Count

- **68 enum variants** can forward text to the page: Git 6, Store 10, Action 11, Delivery 7, Integration 7, Contribution 5, Check 4, Lock 2, Format 4, WorkItems 6, DeliverySnapshot 6.
- **25 fixed `Display` templates** (Git 6, Store 4, Action 4, Lock 2, Delivery 3, Integration 3, Format 3). The other variants are free-form pass-throughs (`Invalid`, `Io`, `Verification`, `Refused`, `NotAProject`, `DeliverySnapshotError.error`), so concrete messages are unbounded.
- Only `GitError::Failed` puts a literal Git argv + stderr on the page. `GitError::Unavailable` and the free-form `Io`/`Repository` paths add OS errors, command names, refs and filesystem paths. Status-like text (`ActionError::Dirty`) adds `git status` codes and paths.

### B4. Situations a person can act on

| Situation | Messages that belong here | Page action that makes sense |
|---|---|---|
| S1 Another program is using/editing the project | `GitError::Failed` with `index.lock`/`HEAD.lock`, `LockError::Busy`, `LockError::Io`, “checked out in another worktree”, “switch off the task branch” | “Wait for the other program, then Retry” / “Recover” after 30 s; copy details |
| S2 The project has changes Intcad did not make | `ActionError::Dirty`, “changes outside the saved file(s)”, “index already contains a change”, staged-entry refusals, `DeliveryError::Unresolved`, `IntegrationError::Unresolved` | “Inspect changes” / “Record only this file” / “Recover” |
| S3 Git is missing or too old | `GitError::Unavailable`, `StoreError::GitMissing`, “needs Git 2.26/2.34 or newer” | “Install/upgrade Git” with a link/instructions |
| S4 The saved design could not be recorded | `GitError::Failed` from `git add`/`update-ref`, `ActionError::Io/Verification/UnsafeFile/Path`, record `warning` | “Retry” or “Recover” + “Copy draft”; raw command in details |
| S5 The branch/version changed; refresh | `StoreError::Conflict`, `DeliveryError::Stale`, “branch moved since the save”, “the checked-out branch changed”, `IntegrationError::Missing/Invalid` “moved… open a new review” | “Refresh” / “Start a new review” |
| S6 The project is not a usable Work Items repository | `GitError::Repository/OutsideRepository`, `StoreError::NotAProject`, `FormatError`, “partial clone”, “no baseline”, “not the root”, unsafe config/hooks | “Set up version history” / “Open repository root” / explain required layout |
| S7 Git needs your name and email | `GitError::Identity`, `ActionError::Identity`, `identity: true` receipts | “Set Git name and email” (already present) |
| S8 The local history could not be read | `GitError::ReadLimited`, `DeliverySnapshotError::Limited/Incomplete`, history `limited/incomplete` | “Try again” / “Close and reopen” |
| S9 An earlier write was interrupted | `ActionError::Refused` “unfinished action”, stale lock marker, journal warnings, `recovery_archive` errors | “Recover” / “Inspect” / “Restore or keep” |

## C. Work Items strings

### C0. Sources and counts

- `page_strings()` is the only table for the web page; there is no `WORK_ITEMS_WORDS` constant in production. `WORK_ITEMS_WORDS` exists only in the test `desktop/crates/ui-egui/tests/web_text_order.rs:55-95`.
- 348 page keys are sent to the page. All 348 have both `en` and `zh` in the merged `desktop/assets/locales/pending/work-items-*.json` files (no duplicate/conflicting keys).
- 31 additional `ui.work_items_*` keys are native-only (baseline dialog, session busy/dirty); they are user-visible in the Work Items setup/recovery flow but are not in `page_strings()`. Listed separately in C2.
- **⚑** marks a key whose English text contains at least one of: branch, ref, commit, checkout, worktree, tree, blob, tip, HEAD, repository, definition, candidate, receipt, parent, mainline, pinned, frozen. 101 page keys and 14 native keys are marked.
- The flag is vocabulary-level, not a judgement that every flagged string is bad; e.g. “model path” is harmless, “Receipt commit” is not.

### C1. Page keys (348), `page_strings()` order

| # | Key | English | Chinese |
|---|---|---|---|
| 001 | `workItemsTitle` | Work Items | 工作项 |
| 002 | `workItemsCopyRegion` | Active copy | 当前副本 |
| 003 | `workItemsCopyEditingContribution` | Editing {label}'s contribution to {key} · {root} | 正在编辑 {label} 对 {key} 的贡献 · {root} |
| 004 | `workItemsCopyEditingUnnamed` | Editing an unnamed contribution to {key} · {root} | 正在编辑 {key} 的一个未命名贡献 · {root} |
| 005 | `workItemsCopyEditingResult` | Editing the shared result of {key} | 正在编辑 {key} 的共享结果 |
| 006 | `workItemsCopyEditingBranch` | Editing branch {branch} (not a Work Item) **⚑** | 正在编辑分支 {branch}（不是工作项） |
| 007 | `workItemsCopyDetached` | Detached at {commit} — read-only **⚑** | 分离头指针于 {commit} — 只读 |
| 008 | `workItemsContributionUnnamed` | Unnamed contribution {contribution} | 未命名贡献 {contribution} |
| 009 | `workItemsContributionBy` | by {author} | 作者：{author} |
| 010 | `workItemsContributionStart` | Start a contribution | 开始贡献 |
| 011 | `workItemsContributionHeading` | Start a contribution | 开始贡献 |
| 012 | `workItemsContributionLabel` | Your name | 你的名字 |
| 013 | `workItemsContributionLabelHint` | 1–64 characters, no line breaks | 1–64 个字符，不能换行 |
| 014 | `workItemsContributionFolder` | Folder | 文件夹 |
| 015 | `workItemsContributionFolderHint` | A new or empty folder outside the project. | 项目外的一个新文件夹或空文件夹。 |
| 016 | `workItemsContributionCreate` | Create | 创建 |
| 017 | `workItemsContributionCheck` | Check folder | 检查文件夹 |
| 018 | `workItemsContributionCancel` | Cancel | 取消 |
| 019 | `workItemsContributionPlanning` | Choosing a folder… | 正在选择文件夹… |
| 020 | `workItemsContributionStarting` | Starting… | 正在开始… |
| 021 | `workItemsContributionStarted` | Contribution started for {label} · {folder} | 已为 {label} 开始贡献 · {folder} |
| 022 | `workItemsContributionOpen` | Open in a new window | 在新窗口打开 |
| 023 | `workItemsContributionInWindow` | Open in this window | 已在此窗口中打开 |
| 024 | `workItemsContributionStale` | The Work Item changed. Refresh Tickets and start again. | 工作项已变化。请刷新 Tickets 后重试。 |
| 025 | `workItemsContributionRefused` | The contribution was not started: {reason} | 贡献未开始：{reason} |
| 026 | `workItemsSetupAction` | Set up version history | 设置版本历史 |
| 027 | `workItemsSetupHint` | This project has no version history yet. Set it up to record Work Items and design changes. | 此项目还没有版本历史。设置后即可记录工作项和设计更改。 |
| 028 | `workItemsRecordRecording` | Recording locally… | 正在本地记录… |
| 029 | `workItemsRecordRecorded` | Recorded locally {commit} **⚑** | 已在本地记录 {commit} |
| 030 | `workItemsRecordNoChange` | No change to record | 没有需要记录的更改 |
| 031 | `workItemsRecordSuperseded` | Superseded by a newer save | 已被较新的保存取代 |
| 032 | `workItemsRecordNotRecorded` | Saved, but not recorded: {reason} | 已保存，但未记录：{reason} |
| 033 | `workItemsRecordRetry` | Retry | 重试 |
| 034 | `workItemsRecordIdentity` | Set Git name and email | 设置 Git 姓名和邮箱 |
| 035 | `workItemsRecordUnrecordedTitle` | Saved changes not recorded | 已保存的更改尚未记录 |
| 036 | `workItemsRecordUnrecordedHint` | These saved project files are modified in the checkout but not committed. **⚑** | 这些已保存的项目文件在工作区中已修改，但尚未提交。 |
| 037 | `workItemsRecordNow` | Record now | 立即记录 |
| 038 | `workItemsRecordInspect` | Recover | 恢复 |
| 039 | `workItemsRecordInspectClose` | Close recovery | 关闭恢复 |
| 040 | `workItemsRecordBase` | Committed blob **⚑** | 已提交的数据对象 |
| 041 | `workItemsRecordCurrent` | Current blob **⚑** | 当前数据对象 |
| 042 | `workItemsRecordManual` | Recovery needs attention; the saved bytes are kept here: | 恢复需要处理；保存的字节保留在： |
| 043 | `workItemsRecordRecoveryError` | Saved changes could not be checked: {reason} | 无法检查已保存的更改：{reason} |
| 044 | `workItemsRecoveryCompleted` | An interrupted delivery was completed. | 已补全一个中断的交付。 |
| 045 | `workItemsRecoveryUndone` | An interrupted delivery was undone. | 已撤销一个中断的交付。 |
| 046 | `workItemsRecoveryWaiting` | Recovery waits for the current save or file load to finish | 恢复正在等待当前保存或文件加载完成 |
| 047 | `workItemsRecoveryForce` | Recover anyway | 仍然恢复 |
| 048 | `workItemsRecoveryForceWarning` | A save or file load has not finished; recovering now may conflict with it | 保存或文件加载尚未完成；现在恢复可能会与它冲突 |
| 049 | `workItemsRecoveryRestore` | Restore this saved version | 恢复此保存版本 |
| 050 | `workItemsRecoveryKeep` | Keep the current file | 保留当前文件 |
| 051 | `workItemsRecoveryReplace` | Replace the current file with the saved version | 用已保存版本替换当前文件 |
| 052 | `workItemsRecoveryDiffer` | The current file differs from the archive's base: | 当前文件与归档基线不同： |
| 053 | `workItemsRecoveryManualOnly` | Manual only — this archive contains a file the window cannot restore. | 仅手动处理 — 此归档包含窗口无法恢复的文件。 |
| 054 | `workItemsRecoveryDiscard` | Discard the unfinished delivery | 放弃未完成的交付 |
| 055 | `workItemsRecoveryDiscardConfirm` | These files will be reset to the unfinished delivery's starting version. This cannot be undone: | 这些文件将恢复到未完成交付开始前的版本，且无法撤销： |
| 056 | `workItemsRecoveryDiscardAction` | Confirm discard | 确认放弃 |
| 057 | `workItemsRecoveryDiscardCancel` | Keep the unfinished delivery | 保留未完成的交付 |
| 058 | `workItemsRecordSignIn` | Sign in to record saved changes | 登录后记录已保存的更改 |
| 059 | `workItemsLockNotice` | Another Work Items write is running or was interrupted. | 另一个工作项写入正在进行或已中断。 |
| 060 | `workItemsLockRecover` | Recover | 恢复 |
| 061 | `workItemsNew` | New Work Item | 新建工作项 |
| 062 | `workItemsEdit` | Edit definition **⚑** | 编辑定义 |
| 063 | `workItemsCreate` | Create Work Item | 创建工作项 |
| 064 | `workItemsSave` | Save definition **⚑** | 保存定义 |
| 065 | `workItemsKind` | Kind | 类型 |
| 066 | `workItemsKindGoal` | Goal | 目标 |
| 067 | `workItemsKindTicket` | Ticket | 任务 |
| 068 | `workItemsKindRequirement` | Requirement | 需求 |
| 069 | `workItemsKindDecision` | Decision | 决策 |
| 070 | `workItemsDescription` | Description | 描述 |
| 071 | `workItemsBase` | Draft base | 草稿基准 |
| 072 | `workItemsEditTarget` | Draft target | 草稿目标 |
| 073 | `workItemsUpdatedPin` | Version from Refresh | 刷新后读取的版本 |
| 074 | `workItemsUseUpdated` | Use updated version | 使用更新后的版本 |
| 075 | `workItemsDefStale` | The draft’s version is no longer current. Refresh locally, review the versions, then choose whether to use the updated version. Your draft is unchanged. | 草稿所用的版本已不是当前版本。请先刷新本地数据，对比版本，再决定是否使用更新后的版本。草稿内容未变。 |
| 076 | `workItemsDefExclusive` | Only write with exclusive editing access to this repository. Stop other Git operations, including those in other worktrees, before submitting. **⚑** | 请仅在独占此仓库的编辑权时写入。提交前请停止其他 Git 操作，包括其他工作树中的操作。 |
| 077 | `workItemsDefRecording` | Recording definition… **⚑** | 正在记录定义… |
| 078 | `workItemsDefRecorded` | Work Item definition recorded locally. **⚑** | 工作项定义已记录到本地。 |
| 079 | `workItemsDefAdmission` | Definition changes are unavailable. Resolve the issue below, then use Refresh to check again. **⚑** | 暂时无法修改定义。请解决下方问题，再点击“刷新”重新检查。 |
| 080 | `workItemsDefRefused` | The definition was not recorded. Resolve the issue, then submit again when ready. Your draft is unchanged. **⚑** | 定义未记录。请解决下方问题，准备好后再提交。草稿内容未变。 |
| 081 | `workItemsDefUncertain` | Could not verify whether the definition was recorded. Use Refresh to check the local branch, or copy your draft for safekeeping. Do not submit again. **⚑** | 无法确认定义是否已记录。请点击“刷新”检查本地分支，或复制草稿以便保留。不要再次提交。 |
| 082 | `workItemsDefMissingReceipt` | No recording result was received. Use Refresh to check the local branch, or copy your draft for safekeeping. Do not submit again. **⚑** | 未收到记录结果。请点击“刷新”检查本地分支，或复制草稿以便保留。不要再次提交。 |
| 083 | `workItemsDefNativeDetail` | Native detail | 本机诊断详情 |
| 084 | `workItemsDefRetainedDraft` | Retained draft | 保留的草稿 |
| 085 | `workItemsRefresh` | Refresh | 刷新 |
| 086 | `workItemsReadOnly` | Read-only | 只读 |
| 087 | `workItemsEmpty` | No Work Items found in this checkout. **⚑** | 当前工作区没有发现工作项。 |
| 088 | `workItemsNoProject` | Open a project folder to use Work Items. | 打开项目文件夹即可使用工作项。 |
| 089 | `workItemsFieldTitle` | Title | 标题 |
| 090 | `workItemsActivity` | Activity | 活动 |
| 091 | `workItemsComment` | Comment | 评论 |
| 092 | `workItemsCancel` | Cancel | 取消 |
| 093 | `workItemsRepair` | Work item needs repair | 工作项需要修复 |
| 094 | `workItemsDivergent` | Versions differ | 版本有分歧 |
| 095 | `workItemsLocations` | Branches and revisions **⚑** | 分支和版本 |
| 096 | `workItemsUnverified` | Reported, not verified | 已报告，未验证 |
| 097 | `workItemsSubmitComment` | Submit comment | 提交评论 |
| 098 | `workItemsCommentStale` | The local work item changed. Refresh and submit again; your draft is still here. | 本地工作项已更新。草稿仍在，请刷新后重新提交。 |
| 099 | `workItemsCommentRecorded` | Recorded locally | 已记录到本地 |
| 100 | `workItemsCommentRecording` | Recording… | 正在记录… |
| 101 | `workItemsCommentRecovery` | The comment is saved. Recover the checkout before making another change. **⚑** | 评论已保存。请先恢复工作区，再进行下一次修改。 |
| 102 | `workItemsCommentUncertain` | Could not verify whether the comment was saved. Keep the draft and check the local branch before retrying. **⚑** | 无法确认评论是否已保存。请保留草稿，先检查本地分支再重试。 |
| 103 | `workItemsOrphanDraft` | Unsubmitted comment — item not found | 评论未提交：找不到工单 |
| 104 | `workItemsCopyDraft` | Copy draft | 复制草稿 |
| 105 | `workItemsCompare` | Compare contribution | 对比贡献 |
| 106 | `workItemsAncestor` | Common ancestor | 共同祖先 |
| 107 | `workItemsCurrent` | Current task | 当前工单 |
| 108 | `workItemsIncoming` | Incoming contribution | 传入贡献 |
| 109 | `workItemsKeepCurrent` | Keep current file | 保留当前文件 |
| 110 | `workItemsTakeIncoming` | Take incoming file | 采用传入文件 |
| 111 | `workItemsUnresolved` | Unresolved files | 未解决的文件 |
| 112 | `workItemsFileAbsent` | No file in this version | 此版本没有该文件 |
| 113 | `workItemsPrepare` | Prepare result | 生成对比结果 |
| 114 | `workItemsCandidate` | Private result prepared. The task branch has not changed. **⚑** | 已生成本地候选。工单分支未改变。 |
| 115 | `workItemsPublishTask` | Publish to local task | 发布到本地工单分支 |
| 116 | `workItemsTaskPublished` | Published to local task. No delivery or push. | 已发布到本地工单分支，未交付或推送。 |
| 117 | `workItemsPublishScope` | Only the local task branch will change. Do not check out the task in another Git client while publishing. **⚑** | 此操作只更新本地工单分支。发布期间，请勿在其他 Git 客户端检出该工单分支。 |
| 118 | `workItemsCloseComparison` | Close comparison | 关闭对比 |
| 119 | `workItemsDeliveryTarget` | Local delivery branch **⚑** | 本地交付分支 |
| 120 | `workItemsDeliveryOpenInWindow` | open in this window | 已在当前窗口打开 |
| 121 | `workItemsDeliveryWindowUpdate` | This branch is open in this window. Confirming updates this window's files to the delivered version. **⚑** | 此分支已在当前窗口打开。确认交付后，当前窗口的文件将更新为交付的版本。 |
| 122 | `workItemsDeliverySource` | Source task | 来源工单分支 |
| 123 | `workItemsDeliveryOpen` | Review delivery | 审阅交付 |
| 124 | `workItemsDeliveryHeading` | Formal delivery review | 正式交付审阅 |
| 125 | `workItemsDeliveryPrepare` | Freeze delivery candidate **⚑** | 冻结交付候选 |
| 126 | `workItemsDeliveryFrozen` | Frozen delivery candidate · read-only **⚑** | 固定交付候选 · 只读 |
| 127 | `workItemsDeliveryScope` | Confirm only the tree and destination shown here. This records a local receipt, not a measurement or a push. Keep the destination unchecked out and do not use another Git client during delivery. **⚑** | 只确认此处显示的候选树和目标版本。此操作记录本地交付回执，不表示测量通过，也不会推送。请勿检出目标分支，交付期间请勿同时使用其他 Git 客户端。 |
| 128 | `workItemsDeliveryConfirm` | Confirm local delivery | 确认本地交付 |
| 129 | `workItemsDeliveryRecorded` | Delivery recorded on the local target. Not pushed. | 已在本地目标分支记录交付，未推送。 |
| 130 | `workItemsDeliveryBlocked` | Close this review and refresh before confirming a new candidate. **⚑** | 请关闭本次审阅并刷新，再确认新的候选。 |
| 131 | `workItemsDeliveryNoChanges` | The frozen tree matches the reviewed target tree. **⚑** | 固定候选树与审阅时的目标树相同。 |
| 132 | `workItemsDeliveryModels` | Models in the frozen tree **⚑** | 固定候选中的模型 |
| 133 | `workItemsDeliveryValidated` | Model and Work Item validation passed for this tree. This is not a measurement. **⚑** | 此候选树已通过模型和工单校验。这不代表测量通过。 |
| 134 | `workItemsHistoryOpen` | Delivery history | 交付历史 |
| 135 | `workItemsHistoryClose` | Close history | 关闭历史 |
| 136 | `workItemsHistoryScope` | Read-only receipts for this Work Item at a chosen local branch tip. This does not switch branches or close any goals. **⚑** | 只读检查此工作项在所选本地分支顶端提交处的交付回执。此操作不会切换分支或关闭目标。 |
| 137 | `workItemsHistoryBranch` | Local branch **⚑** | 本地分支 |
| 138 | `workItemsHistoryChoose` | Choose a local branch **⚑** | 选择本地分支 |
| 139 | `workItemsHistoryReload` | Reload local branches **⚑** | 重新读取本地分支 |
| 140 | `workItemsHistoryInspect` | Inspect pinned history **⚑** | 检查指定提交的交付历史 |
| 141 | `workItemsHistoryTargetsPending` | Reading local branches… **⚑** | 正在读取本地分支… |
| 142 | `workItemsHistoryTargetsLimited` | The branch read reached its limit. A complete list is unavailable. **⚑** | 分支读取已达到限制，无法列出完整的分支。 |
| 143 | `workItemsHistoryTargetsUnavailable` | Could not read local branches. **⚑** | 无法读取本地分支。 |
| 144 | `workItemsHistoryTargetsEmpty` | No local branches are available to inspect. **⚑** | 没有可供检查的本地分支。 |
| 145 | `workItemsHistoryPending` | Checking delivery receipts… **⚑** | 正在检查交付回执… |
| 146 | `workItemsHistoryStale` | The selected branch moved or disappeared. Reload local branches and choose a pin again. **⚑** | 所选分支已更新或不存在。请重新读取本地分支并选择要检查的提交。 |
| 147 | `workItemsHistoryLimited` | The history check reached its read limit. Results are not complete. | 历史检查已达到读取限制，结果不完整。 |
| 148 | `workItemsHistoryIncomplete` | The history check could not be completed. | 无法完成历史检查。 |
| 149 | `workItemsHistoryEmpty` | No verified delivery receipts at this branch tip. **⚑** | 此分支的顶端提交处没有已验证的交付回执。 |
| 150 | `workItemsHistoryCommit` | Receipt commit **⚑** | 回执提交 |
| 151 | `workItemsHistoryPath` | Receipt path **⚑** | 回执路径 |
| 152 | `workItemsHistoryActor` | Recorded actor (unverified) | 记录中的操作者（身份未验证） |
| 153 | `workItemsHistoryTarget` | Previous target commit **⚑** | 交付前的目标提交 |
| 154 | `workItemsHistorySource` | Source commit **⚑** | 来源提交 |
| 155 | `workItemsHistoryCandidate` | Candidate tree **⚑** | 候选树 |
| 156 | `workItemsHistoryDecision` | Decision | 决策 |
| 157 | `workItemsHistoryPresent` | Original receipt bytes match at this tip **⚑** | 此顶端提交中的回执内容与原始回执相同 |
| 158 | `workItemsHistoryAbsent` | Original receipt bytes are missing or changed at this tip **⚑** | 此顶端提交中的原始回执缺失或内容已改变 |
| 159 | `workItemsHistoryUndone` | Verified undo active | 已验证的撤销当前有效 |
| 160 | `workItemsHistoryNotUndone` | No active verified undo | 当前没有有效的已验证撤销 |
| 161 | `workItemsSnapshotOpen` | View delivered model (read-only) | 查看交付模型（只读） |
| 162 | `workItemsSnapshotHeading` | Delivered snapshot (read-only) | 交付快照（只读） |
| 163 | `workItemsSnapshotClose` | Close delivered snapshot | 关闭交付快照 |
| 164 | `workItemsSnapshotScope` | Model and Work Item records from the verified delivery commit. The model is shown in a fixed isometric view. Your open design and branch do not change. **⚑** | 模型和工作项记录来自已验证的交付提交。模型以固定等轴测视图显示，当前打开的设计和分支不会改变。 |
| 165 | `workItemsSnapshotCommit` | Delivery commit **⚑** | 交付提交 |
| 166 | `workItemsSnapshotModel` | Model at delivery | 交付时的模型 |
| 167 | `workItemsSnapshotChoose` | Choose a model | 选择模型 |
| 168 | `workItemsSnapshotPath` | Model path at delivery | 交付时的模型路径 |
| 169 | `workItemsSnapshotPicture` | Fixed isometric view (read-only) | 固定等轴测视图（只读） |
| 170 | `workItemsSnapshotReading` | Reading the exact delivery snapshot… | 正在读取指定的交付快照…… |
| 171 | `workItemsSnapshotBuilding` | Preparing the selected historical model… | 正在准备选定的历史模型…… |
| 172 | `workItemsSnapshotReady` | Fixed isometric view ready. This is not an interactive CAD view. | 固定等轴测视图已就绪。这不是可交互的 CAD 视图。 |
| 173 | `workItemsSnapshotEmpty` | No model files were identified in this delivery. | 此交付中未识别到模型文件。 |
| 174 | `workItemsSnapshotStale` | This snapshot selection expired. Return to delivery history and select a verified receipt again. **⚑** | 此快照选择已失效。请返回交付历史并重新选择已验证的回执。 |
| 175 | `workItemsSnapshotBusy` | Another Tickets operation is still running. | 另一项工作项操作仍在运行。 |
| 176 | `workItemsSnapshotLimited` | The snapshot reached its read limit. | 快照读取已达到限制。 |
| 177 | `workItemsSnapshotIncomplete` | The local snapshot could not be read completely. | 无法完整读取本地快照。 |
| 178 | `workItemsSnapshotUnsupported` | This model cannot be shown in the read-only viewer. | 此模型无法在只读查看器中显示。 |
| 179 | `workItemsSnapshotRefused` | The requested snapshot or model does not match the verified selection. | 请求的快照或模型与已验证的选择不匹配。 |
| 180 | `workItemsSnapshotRequestLimit` | Snapshot request limit reached. Close and reopen Tickets to continue. | 快照请求已达到次数上限。请关闭并重新打开工作项面板后继续。 |
| 181 | `workItemsSnapshotRenderFailed` | The native renderer could not display this model. | 本机渲染器无法显示此模型。 |
| 182 | `workItemsSnapshotDefinition` | Work Item definition at delivery **⚑** | 交付时的工作项定义 |
| 183 | `workItemsSnapshotActivity` | Work Item activity at delivery | 交付时的工作项活动 |
| 184 | `workItemsSnapshotNoActivity` | No activity was recorded for this Work Item at delivery. | 交付时没有此工作项的活动记录。 |
| 185 | `workItemsSnapshotNotices` | Unselectable files | 不可选择的文件 |
| 186 | `workItemsSnapshotNoticesOverflow` | Additional notices were omitted; the model list is complete. | 已省略其他提示；模型列表完整。 |
| 187 | `workItemsSnapshotJsonBlobSize` | This JSON file exceeds the local read limit. | 此 JSON 文件超出本地读取限制。 |
| 188 | `workItemsSnapshotJsonParserLimit` | This JSON file exceeds the model parser limit. | 此 JSON 文件超出模型解析限制。 |
| 189 | `workItemsSnapshotJsonUnreadable` | This JSON file could not be identified as a model. | 无法确认此 JSON 文件是否为模型。 |
| 190 | `workItemsResultInspect` | Inspect resulting version (read-only) | 查看结果版本（只读） |
| 191 | `workItemsResultHeading` | Resulting version (read-only) | 结果版本（只读） |
| 192 | `workItemsResultClose` | Close resulting version | 关闭结果版本 |
| 193 | `workItemsResultScope` | Model and Work Item records from the exact commit recorded by this delivery change. The model is shown in a fixed isometric view. Your open design and branch do not change. Refresh retires this view and offers no new write. **⚑** | 模型和工作项记录来自此交付更改记录的指定提交。模型以固定等轴测视图显示。当前打开的设计和分支不会改变。刷新后此视图不再提供，也不会提供新的写入。 |
| 194 | `workItemsResultOperation` | Recorded operation | 已记录的操作 |
| 195 | `workItemsResultUndo` | Undo | 撤销 |
| 196 | `workItemsResultPartial` | Partial restore of one file | 恢复单个文件（部分恢复） |
| 197 | `workItemsResultRestorePath` | Restored file path | 恢复的文件路径 |
| 198 | `workItemsResultRestoreVersion` | Restored version | 恢复的版本 |
| 199 | `workItemsResultVersionDelivery` | Delivery version | 交付提交 |
| 200 | `workItemsResultVersionParent` | Delivery target parent **⚑** | 交付目标父提交 |
| 201 | `workItemsResultParent` | Parent commit **⚑** | 父提交 |
| 202 | `workItemsResultCommit` | Result commit **⚑** | 结果提交 |
| 203 | `workItemsResultChangedPaths` | Changed paths | 更改的路径 |
| 204 | `workItemsResultEvidence` | Recorded evidence applicability | 记录的证据适用性 |
| 205 | `workItemsResultEvidenceOverflow` | Additional evidence rows were omitted; the most applicable rows are shown. | 已省略其他证据行；仅显示最适用的证据。 |
| 206 | `workItemsResultNoEvidence` | No recorded volume check or goal closure evidence applies to this result. | 此结果没有适用的已记录体积检查或目标达成证据。 |
| 207 | `workItemsResultActorNote` | Each actor is the one recorded in the claim; it is reported, not verified. | 每个操作者均为记录中的声明者；该信息仅为报告，未经核验。 |
| 208 | `workItemsResultDefinitionAbsent` | No Work Item definition exists at this result commit. This undo removed the item's first delivery. **⚑** | 此结果提交中没有工作项定义。此次撤销移除了该工作项的首次交付。 |
| 209 | `workItemsResultDefinitionAbsentRestore` | No Work Item definition exists at this result commit. The restore changed only the selected file. **⚑** | 此结果提交中没有工作项定义。此次恢复仅更改了选定的文件。 |
| 210 | `workItemsResultDefinition` | Work Item definition at the result commit **⚑** | 结果提交时的工作项定义 |
| 211 | `workItemsResultActivity` | Work Item activity at the result commit **⚑** | 结果提交时的工作项活动 |
| 212 | `workItemsResultNoActivity` | No Work Item activity exists at the result commit. **⚑** | 结果提交时没有此工作项的活动记录。 |
| 213 | `workItemsResultCheckClaim` | Portable volume check claim | 便携体积检查声明 |
| 214 | `workItemsResultClosureClaim` | Goal closure claim | 目标达成声明 |
| 215 | `workItemsResultRecomputedPass` | Locally recomputed: pass | 已在本地重新计算：通过 |
| 216 | `workItemsResultRecomputedMiss` | Locally recomputed: miss | 已在本地重新计算：未通过 |
| 217 | `workItemsResultRecomputedUnmeasured` | Locally recomputed: not measurable (not checked) | 已在本地重新计算：无法测量（未检查） |
| 218 | `workItemsResultEvidenceStale` | Stale | 已过期 |
| 219 | `workItemsResultEvidenceUnverified` | Reported, not verified | 仅报告，未经核验 |
| 220 | `workItemsResultReading` | Reading the recorded result… | 正在读取已记录的结果…… |
| 221 | `workItemsResultBuilding` | Preparing the selected result model… | 正在准备选定的结果模型…… |
| 222 | `workItemsResultReady` | Fixed isometric view ready. This is not an interactive CAD view. | 固定等轴测视图已就绪。这不是可交互的 CAD 视图。 |
| 223 | `workItemsResultEmpty` | No model files were identified in this result. | 此结果中未识别到模型文件。 |
| 224 | `workItemsResultStale` | This result inspection expired. Refresh and inspect the new recorded change from delivery history. | 此结果检查已失效。请刷新后从交付历史重新检查新记录的结果版本。 |
| 225 | `workItemsResultBusy` | Another Tickets operation is still running. | 另一项工作项操作仍在运行。 |
| 226 | `workItemsResultLimited` | The result view reached its read limit. No result is shown. | 结果视图已达到读取限制，不会显示结果。 |
| 227 | `workItemsResultIncomplete` | The local result could not be read completely. | 无法完整读取本地结果。 |
| 228 | `workItemsResultUnsupported` | This model cannot be shown in the read-only viewer. | 此模型无法在只读查看器中显示。 |
| 229 | `workItemsResultRefused` | The recorded result does not match this checkout, item, target or history generation. **⚑** | 已记录的结果与当前检出、工作项、目标或历史代次不匹配。 |
| 230 | `workItemsResultRequestLimit` | Result request limit reached. Close and reopen Tickets to continue. | 结果请求已达到次数上限。请关闭并重新打开工作项面板后继续。 |
| 231 | `workItemsResultRenderFailed` | The native renderer could not display this model. | 本机渲染器无法显示此模型。 |
| 232 | `workItemsResultModel` | Model at the result commit **⚑** | 结果提交时的模型 |
| 233 | `workItemsResultChoose` | Choose a model | 选择模型 |
| 234 | `workItemsResultPath` | Model path at the result commit **⚑** | 结果提交时的模型路径 |
| 235 | `workItemsChangeUndo` | Review delivery undo | 审查撤销交付 |
| 236 | `workItemsChangeRestore` | Review one-file restore | 审查单文件恢复 |
| 237 | `workItemsChangeClose` | Close delivery review | 关闭交付审查 |
| 238 | `workItemsChangePreviewRestore` | Preview one-file restore | 预览单文件恢复 |
| 239 | `workItemsChangeConfirmUndo` | Confirm delivery undo | 确认撤销交付 |
| 240 | `workItemsChangeConfirmRestore` | Confirm one-file restore | 确认恢复单个文件 |
| 241 | `workItemsChangeUndoScope` | Undo reverses the verified delivery, not the branch history. Only confirmation can record a commit on the selected local branch. **⚑** | 撤销会反转已验证的交付，不会改写分支历史。只有确认后才会在所选本地分支记录提交。 |
| 242 | `workItemsChangeWindowUpdate` | This branch is open in this window. Confirming updates this window's files to the changed version. **⚑** | 此分支已在当前窗口打开。确认后，当前窗口的文件将更新为更改后的版本。 |
| 243 | `workItemsChangeRestoreScope` | Restore does not undo the delivery. | 恢复文件不会撤销交付。 |
| 244 | `workItemsChangeRestoreWriteScope` | Only confirmation can record the chosen file version on the selected local branch. **⚑** | 只有确认后才会将文件所选版本记录到选定的本地分支。 |
| 245 | `workItemsChangeVersion` | Exact restore version | 要恢复的确切版本 |
| 246 | `workItemsChangeChooseVersion` | Choose an exact version | 选择一个确切版本 |
| 247 | `workItemsChangeDeliveryVersion` | Delivery commit **⚑** | 交付提交 |
| 248 | `workItemsChangeParentVersion` | Delivery target parent **⚑** | 交付的目标侧父提交 |
| 249 | `workItemsChangePath` | Literal regular-file path | 普通文件的字面路径 |
| 250 | `workItemsChangePathTooLong` | The path must be at most 1,024 bytes in UTF-8. | 路径采用 UTF-8 编码时不得超过 1,024 字节。 |
| 251 | `workItemsChangeTip` | Pinned branch tip **⚑** | 选定的分支顶端提交 |
| 252 | `workItemsChangeParents` | Delivery parents in order **⚑** | 按顺序列出的交付父提交 |
| 253 | `workItemsChangeParent` | Parent **⚑** | 父提交 |
| 254 | `workItemsChangeMainline` | Merge mainline **⚑** | 合并主线 |
| 255 | `workItemsChangeChooseMainline` | Choose parent 1 to keep the target side **⚑** | 选择父提交 1 以保留目标侧 |
| 256 | `workItemsChangeExclusive` | I have exclusive editing access to this local repository. **⚑** | 我拥有此本地仓库的独占编辑权限。 |
| 257 | `workItemsChangeReading` | Reading a preview. Nothing is being recorded… | 正在读取预览，不会记录更改… |
| 258 | `workItemsChangeReady` | Preview ready. Review the pinned evidence before confirming. **⚑** | 预览已就绪。请核对选定的依据后再确认。 |
| 259 | `workItemsChangePreparing` | Preparing the confirmed change… | 正在准备已确认的更改… |
| 260 | `workItemsChangeRecorded` | The change was recorded on the local branch. Reload local branches to inspect its new tip. **⚑** | 更改已记录到本地分支。请重新读取本地分支以检查新的顶端提交。 |
| 261 | `workItemsChangeCommit` | Delivery change commit **⚑** | 交付更改提交 |
| 262 | `workItemsChangeNoChange` | No change was needed. Nothing was recorded. | 无需更改，未记录任何内容。 |
| 263 | `workItemsChangeConflict` | The change conflicts with later edits. Nothing was recorded. | 此更改与后续编辑冲突，未记录任何内容。 |
| 264 | `workItemsChangeStale` | The pinned history or checkout is no longer current. Nothing was recorded. Reload local branches and choose a pin again. **⚑** | 选定的历史或检出状态已变化，未记录任何内容。请重新读取本地分支并选择提交。 |
| 265 | `workItemsChangeLimited` | The change check reached its limit. Nothing was recorded. | 更改检查达到读取限制，未记录任何内容。 |
| 266 | `workItemsChangeRefused` | The local change was refused. Nothing was recorded. | 本地更改被拒绝，未记录任何内容。 |
| 267 | `workItemsChangeUncertain` | The change may have been recorded. Inspect the local branch. Do not retry. **⚑** | 此更改可能已记录。请检查本地分支，不要重试。 |
| 268 | `workItemsChangeCheckout` | Active checkout **⚑** | 当前检出 |
| 269 | `workItemsChangeDetached` | Detached checkout **⚑** | 分离头指针检出 |
| 270 | `workItemsChangeCheckoutTip` | Active checkout commit **⚑** | 当前检出的提交 |
| 271 | `workItemsChangePaths` | File evidence (not a prediction of how later edits will merge) | 文件依据（不预测后续编辑的合并结果） |
| 272 | `workItemsChangeBefore` | Before | 更改前 |
| 273 | `workItemsChangeAfter` | After | 更改后 |
| 274 | `workItemsChangeActualSource` | Pinned restore source **⚑** | 选定的恢复来源 |
| 275 | `workItemsGoalReview` | Review goal | 检查目标 |
| 276 | `workItemsGoalHeading` | Goal review | 目标检查 |
| 277 | `workItemsGoalClose` | Close goal review | 关闭目标检查 |
| 278 | `workItemsGoalConfirm` | Confirm and record goal closure | 确认并记录目标达成 |
| 279 | `workItemsGoalHistory` | Read goal closure history | 读取目标达成历史 |
| 280 | `workItemsGoalHistoryHeading` | Goal closure history | 目标达成历史 |
| 281 | `workItemsGoalHistoryClose` | Close goal closure history | 关闭目标达成历史 |
| 282 | `workItemsGoalReading` | Checking the pinned goal… **⚑** | 正在检查目标的固定版本… |
| 283 | `workItemsGoalConfirming` | Preparing to record the confirmed closure… | 正在准备记录已确认的目标达成… |
| 284 | `workItemsGoalHistoryReading` | Reading closure history at the pinned goal tip… **⚑** | 正在读取目标固定版本的达成历史… |
| 285 | `workItemsGoalPass` | Measured pass — not a closure | 实测通过，尚未确认目标达成 |
| 286 | `workItemsGoalMiss` | Measured miss | 实测未达到要求 |
| 287 | `workItemsGoalUncovered` | Not checked — unsupported or uncovered | 未检查：不支持或未覆盖 |
| 288 | `workItemsGoalStale` | This review is stale. Refresh and start a new review before confirming. | 此检查已过时。请刷新并重新检查，然后再确认。 |
| 289 | `workItemsGoalRefused` | The goal action was not completed. Close this review and resolve the issue before starting another. | 未完成目标操作。请关闭此检查并解决问题，再重新检查。 |
| 290 | `workItemsGoalRecorded` | Goal closure recorded locally. | 目标达成已记录在本地。 |
| 291 | `workItemsGoalUncertain` | The closure may have been recorded. Do not submit again. Use Refresh, then read goal closure history and compare the proposed commit. History is not a confirmation receipt. **⚑** | 目标达成可能已记录。请勿再次提交。请刷新后读取目标达成历史，并比对拟记录的提交。历史记录不是确认回执。 |
| 292 | `workItemsGoalHistoryEmpty` | No locally verified goal closure records at this pinned tip. **⚑** | 此固定提交没有经过本地核验的目标达成记录。 |
| 293 | `workItemsGoalHistoryFailed` | Could not finish reading goal closure history. | 无法完成目标达成历史的读取。 |
| 294 | `workItemsGoalHistoryStale` | The displayed goal pin changed. Refresh and explicitly read the history of the new tip. **⚑** | 显示的目标版本已变化。请刷新，再主动读取新版本的历史。 |
| 295 | `workItemsGoalScope` | Read-only history of this exact local goal tip. Historical evidence is not a fresh passing review or a formal delivery. **⚑** | 仅查看指定本地提交的历史。历史证据不代表当前检查已通过，也不是正式交付。 |
| 296 | `workItemsGoalProcedure` | Review the pinned goal and measured evidence before confirming. Only the explicit confirmation records closure. It does not deliver the work. Keep the goal branch unchecked out and ensure exclusive Git access when recording. **⚑** | 确认前，请查看目标的固定版本和实测证据。只有主动确认才会记录目标达成，不会交付工作。记录时不要检出目标分支，并确保独占 Git 仓库。 |
| 297 | `workItemsGoalReference` | Local goal ref **⚑** | 本地目标引用 |
| 298 | `workItemsGoalTip` | Goal commit reviewed **⚑** | 检查的目标提交 |
| 299 | `workItemsGoalTree` | Goal tree reviewed **⚑** | 检查的目标树 |
| 300 | `workItemsGoalActor` | Signed-in reviewer | 已登录的检查人 |
| 301 | `workItemsGoalActorUnverified` | Recorded actor (unverified) | 记录中的操作者（未验证） |
| 302 | `workItemsGoalModel` | Model path | 模型路径 |
| 303 | `workItemsGoalRequirement` | Requirement ID | 要求 ID |
| 304 | `workItemsGoalBlob` | Exact blob **⚑** | 固定的 Git blob |
| 305 | `workItemsGoalSelection` | Measured selection | 测量对象 |
| 306 | `workItemsGoalMethod` | Method | 方法 |
| 307 | `workItemsGoalVersion` | Method version | 方法版本 |
| 308 | `workItemsGoalUnits` | Units | 单位 |
| 309 | `workItemsGoalMeasured` | Measured value | 实测值 |
| 310 | `workItemsGoalMaximum` | Maximum allowed | 允许的上限 |
| 311 | `workItemsGoalCommit` | Closure commit **⚑** | 达成记录的提交 |
| 312 | `workItemsGoalCheckPath` | Check record path | 检查记录路径 |
| 313 | `workItemsGoalClosurePath` | Closure record path | 达成记录路径 |
| 314 | `workItemsGoalHistoricalCheck` | Recomputed check for this historical closure | 为此历史达成记录重新计算的检查 |
| 315 | `workItemsGoalApplicable` | This historical evidence applies to the selected version | 此历史记录适用于所选版本 |
| 316 | `workItemsGoalNotApplicable` | This historical evidence does not apply to the selected version | 此历史记录不适用于所选版本 |
| 317 | `workItemsGoalPresent` | Original records match at the selected tip **⚑** | 原始记录在所选提交中一致 |
| 318 | `workItemsGoalAbsent` | Original records are missing or changed at the selected tip **⚑** | 原始记录在所选提交中缺失或已更改 |
| 319 | `workItemsGoalRefresh` | Use Refresh to reread the local goal separately. | 可用“刷新”单独重新读取本地目标。 |
| 320 | `workItemsGoalCurrentTip` | Now displayed goal commit **⚑** | 当前显示的目标提交 |
| 321 | `workItemsRequirementAdd` | Add volume requirement | 添加体积要求 |
| 322 | `workItemsRequirementHeading` | Add a volume requirement | 添加体积要求 |
| 323 | `workItemsRequirementTitle` | Requirement title | 要求标题 |
| 324 | `workItemsRequirementPath` | Model | 模型 |
| 325 | `workItemsRequirementPathHint` | A design file named in the project manifest and present at this goal revision. | 项目清单中列出、且在此目标版本中存在的设计文件。 |
| 326 | `workItemsRequirementMaximum` | Maximum volume (mm³) | 最大体积（mm³） |
| 327 | `workItemsRequirementMaximumHint` | Greater than 0 and at most 1,000,000,000,000 mm³. | 大于 0，且不超过 1,000,000,000,000 mm³。 |
| 328 | `workItemsRequirementCreate` | Add requirement | 添加要求 |
| 329 | `workItemsRequirementCancel` | Cancel | 取消 |
| 330 | `workItemsRequirementRecording` | Recording the volume requirement… | 正在记录体积要求… |
| 331 | `workItemsRequirementRecorded` | Volume requirement recorded locally. The goal now links it. | 体积要求已在本地记录。目标现已链接该要求。 |
| 332 | `workItemsRequirementStale` | The goal moved. Refresh and open it again before adding a requirement. | 目标已移动。请刷新并重新打开目标后再添加要求。 |
| 333 | `workItemsRequirementRefused` | The volume requirement was not recorded. | 体积要求未记录。 |
| 334 | `workItemsRequirementUncertain` | The requirement may have been recorded. Do not submit again. Refresh, then inspect the goal and its requirement link. | 该要求可能已被记录。请勿再次提交。刷新后检查目标及其要求链接。 |
| 335 | `workItemsRequirementUnavailable` | This goal cannot take a volume requirement: {reason} | 此目标无法添加体积要求：{reason} |
| 336 | `workItemsRequirementRequires` | requires: {title} (≤ {max} mm³ on {path}) | 需要 {title}（≤ {max} mm³，基于 {path}） |
| 337 | `workItemsNoConflicts` | No conflicting files | 没有冲突文件 |
| 338 | `workItemsPreviewGeometry` | Preview geometry | 预览几何 |
| 339 | `workItemsPreviewUnavailable` | This stage cannot be matched to a file at the same path in its pinned commit. **⚑** | 无法在此版本的固定提交中找到同一路径的匹配文件。 |
| 340 | `workItemsPreviewPending` | Preparing geometry preview… | 正在生成几何预览… |
| 341 | `workItemsThirdOpen` | Edit third result | 编辑第三结果 |
| 342 | `workItemsThirdImport` | Import saved result | 导入保存的结果 |
| 343 | `workItemsThirdCancel` | Discard scratch | 丢弃编辑副本 |
| 344 | `workItemsThirdRunning` | Save in the separate editor and close it before importing or discarding. | 请在独立编辑器中保存并关闭它，然后再导入或丢弃副本。 |
| 345 | `workItemsThirdReady` | Editor closed. Import the saved model or discard the scratch. | 编辑器已关闭。可以导入保存的模型或丢弃副本。 |
| 346 | `workItemsThirdFailed` | Editor exited unsuccessfully. No result was imported. | 编辑器异常退出，未导入结果。 |
| 347 | `workItemsThirdRetained` | The previous comparison's scratch was kept at: | 上一次对比的编辑副本保留在： |
| 348 | `workItemsThirdChoice` | Use edited model | 使用编辑后的模型 |

### C2. Native-only Work Items keys (31)

| # | Locale key | English | Chinese |
|---|---|---|---|
| 001 | `ui.work_items_session_dirty` | Save or discard your changes to {path} first; this operation updates this window's files | 请先保存或放弃对 {path} 的更改；此操作会更新此窗口中的文件 |
| 002 | `ui.work_items_session_busy` | Wait for the current save or file load to finish; this operation updates this window's files | 请等待当前保存或文件加载完成；此操作会更新此窗口中的文件 |
| 003 | `ui.work_items_baseline_title` | Version history | 版本历史 |
| 004 | `ui.work_items_baseline_intro` | Review what version history will create in this project. Nothing is written until you confirm. | 请确认要在此项目中创建的版本历史。确认之前不会写入任何内容。 |
| 005 | `ui.work_items_baseline_install` | Git is not installed. Install Git, then reopen this step to create version history. | 未安装 Git。请先安装 Git，再重新打开此步骤以创建版本历史。 |
| 006 | `ui.work_items_baseline_repository` | Repository **⚑** | 仓库 |
| 007 | `ui.work_items_baseline_repository_create` | Create a new repository at {root} **⚑** | 在 {root} 创建新仓库 |
| 008 | `ui.work_items_baseline_repository_existing` | This project is already a Git repository **⚑** | 此项目已经是 Git 仓库 |
| 009 | `ui.work_items_baseline_commit_label` | First baseline | 初始基线 |
| 010 | `ui.work_items_baseline_create` | Create one root commit with the files below **⚑** | 用下列文件创建一个根提交 |
| 011 | `ui.work_items_baseline_commit_project` | Commit the project files below on top of the current branch **⚑** | 在当前分支上提交下列项目文件 |
| 012 | `ui.work_items_baseline_existing` | The project already has a baseline commit **⚑** | 项目已有基线提交 |
| 013 | `ui.work_items_baseline_identity_save` | Save name and email | 保存姓名和邮箱 |
| 014 | `ui.work_items_baseline_identity_title` | Set Git name and email | 设置 Git 姓名和邮箱 |
| 015 | `ui.work_items_baseline_identity_intro` | Set the name and email this repository uses for commits. This action never creates a repository or commits project files. **⚑** | 设置此仓库用于创建提交的姓名和邮箱。此操作不会创建仓库，也不会提交项目文件。 |
| 016 | `ui.work_items_baseline_identity_needs_history` | This project has no Git repository yet. Set up version history first. **⚑** | 此项目还没有 Git 仓库。请先设置版本历史。 |
| 017 | `ui.work_items_baseline_identity_applied` | Git name and email saved. | Git 姓名和邮箱已保存。 |
| 018 | `ui.work_items_baseline_checkout_branch` | Check out a branch before committing the project files; a detached HEAD has no branch to advance. **⚑** | 提交项目文件前请先检出一个分支；分离的 HEAD 没有可推进的分支。 |
| 019 | `ui.work_items_baseline_target` | Branch **⚑** | 分支 |
| 020 | `ui.work_items_baseline_files` | Baseline files | 基线文件 |
| 021 | `ui.work_items_baseline_no_files` | No files will be added to the baseline | 不会向基线添加文件 |
| 022 | `ui.work_items_baseline_pending` | Changes that must be reviewed first | 需要先检查的更改 |
| 023 | `ui.work_items_baseline_exclusions` | Excluded from the baseline | 不纳入基线 |
| 024 | `ui.work_items_baseline_identity` | Git needs a name and email to author commits. They are written to this repository only, never to your global Git configuration. **⚑** | Git 需要姓名和邮箱来创建提交。它们只会写入此仓库，不会修改全局 Git 配置。 |
| 025 | `ui.work_items_baseline_name` | Name | 姓名 |
| 026 | `ui.work_items_baseline_email` | Email | 邮箱 |
| 027 | `ui.work_items_baseline_confirm` | Create repository and baseline **⚑** | 创建仓库和基线 |
| 028 | `ui.work_items_baseline_later` | Not now | 暂不创建 |
| 029 | `ui.work_items_baseline_applied` | Version history is ready. | 版本历史已就绪。 |
| 030 | `ui.work_items_baseline_branch` | Branch **⚑** | 分支 |
| 031 | `ui.work_items_baseline_commit` | Commit **⚑** | 提交 |

### C3. The labels the product owner named

| PO label | Key | Where |
|---|---|---|
| “Delivery history” | `workItemsHistoryOpen` | `tickets.rs:2784`; heading in `WorkItemsHistoryView.tsx:161` |
| “Edit definition” | `workItemsEdit` | `tickets.rs:2712`; button in `WorkItemsView.tsx:542` |
| “Work Item definition recorded locally.” | `workItemsDefRecorded` | `tickets.rs:2728`; `WorkItemsView.tsx:461` |
| “Editing branch main (not a Work Item)” | `workItemsCopyEditingBranch` | `tickets.rs:2656`; `parts.tsx:71-73` |
| “Common ancestor” | `workItemsAncestor` | `tickets.rs:2756`; `WorkItemsComparisonView.tsx:33` |
| “Current task” | `workItemsCurrent` | `tickets.rs:2757`; `WorkItemsComparisonView.tsx:34` |
| “Incoming contribution” | `workItemsIncoming` | `tickets.rs:2758`; `WorkItemsComparisonView.tsx:35` |
| “Frozen delivery candidate · read-only” | `workItemsDeliveryFrozen` | `tickets.rs:2776`; `WorkItemsComparisonView.tsx:83` |
| “Parent 1: <commit>” | `workItemsChangeParent` (`Parent`) + page concatenation | `tickets.rs:2903`; `WorkItemsDeliveryChangeView.tsx:214,236` |
| “I have exclusive editing access to this local repository.” | `workItemsChangeExclusive` | `tickets.rs:2906`; `WorkItemsDeliveryChangeView.tsx:241` |
| “Only write with exclusive editing access to this repository…” | `workItemsDefExclusive` | `tickets.rs:2726`; `WorkItemDefinitionForm.tsx:144` |

## D. Existing disclosure / copy / timestamp support

- **Disclosure:** no Work Items component uses `<details>`/`<summary>`. The design-system `DisclosureChevron` is used only by the legacy `Board.tsx:98-99,157-158` for sub-ticket/goal folding. A “Technical details” block would be new for the Work Items page but can reuse `DisclosureChevron` + local state, or plain `<details>`.
- **Copy:** yes. The page posts `{ type: 'copy', text }` from `WorkItemsView.tsx:490` (orphan draft) and `WorkItemDefinitionForm.tsx:187` (copy draft). The native route is `agent_chat/web.rs:1117-1119`, which calls `ctx.copy_text`. A “Copy details” button can reuse this exact message; no native change.
- **Timestamps:** none for Work Items. `shared.ts:73-77` has `day()`/`moment()` and `Intl.DateTimeFormat`, but Work Items state has no dates. The legacy `TicketEvent` has `at` (`host.ts:448`), not the Work Items `format::Event`. `HistoryReceipt`, `Comparison`, `DeliveryChangePreview`, `DeliveryParent`, `GoalReviewView`, `GoalClosure`, `DeliverySnapshotActivity`, `DefinitionReceipt`, `RequirementReceipt` and `RecordStatus` have no commit/author time. Rust must add them (or send a preformatted relative time).
- **Author names:** present as `Comparison.sourceAuthor/targetAuthor`, `Contribution.author`, `GoalReviewView.actor`, `GoalClosure.actor`, `DeliveryChangePreview.actor`, `DeliveryResultEvidence.actor`, `HistoryReceipt.actor` (reported, `actorProvenance: reported_unverified`), and `Detail.events[].actor`. Git commit author is only read for contribution rows and comparison side cards; the save record, definition/requirement receipts and history receipt commit author are not available.
- **Commit subject:** not present anywhere in the page state. Git log is read for contribution labels, but subjects are not carried into `HistoryReceipt`/`Comparison`/`DeliveryChangePreview`/`GoalReviewView`.

## E. Fixtures and tests that assert the current texts/shapes

### E1. Browser fixtures

| Fixture | What it pins | Lines |
|---|---|---|
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-panel.mjs` | exact `pin.reference`/`pin.tip`, delivery target tip, receipt `commit/path/target/source/candidate`, “Candidate tree”, `Parent 1/2: <hash>`, `100644 <hash>`, goal `tree` hash, `closurePath`, “Delivery history”, “Edit definition”, raw error text | 112, 129, 155, 258, 286/293, 352, 433, 526, 538, 557, 563, 967, 1011, 1097/1199, 1185 |
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-checkout.mjs` | exact active-copy sentences: “Editing Alice's contribution to T01 · /home/example/alice”, contribution ref visible, “Unnamed contribution 22222222”, “Editing branch main (not a Work Item)”, “Detached at aaaaaaa — read-only” (and zh) | 101-104, 168-169, 173, 191, 194, 203-208 |
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-contribution.mjs` | absolute folder/design paths in the started line, raw refusal reason interpolation, `Git has no author identity` | 140-142, 154, 164, 177 |
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-record.mjs` | “Recorded locally abcdef1”, “Saved, but not recorded: …”, 40-hex `Committed blob`/`Current blob`, absolute manual recovery path `/tmp/intcad-recovery/abc`, lock notice, sign-in texts | 76-78, 82, 88, 103-105, 123-125, 137, 143-157 |
| `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/check-requirement.mjs` | `Box.sc` model path, `requires: Volume bound (≤ 25 mm³ on Box.sc)`, raw refusal reason interpolation, `Git has no author identity` | 108-119, 129-133, 139-155 |
| `/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/browser/check-panel.mjs` | older sibling of the actions panel fixture; branch options `main`/`release`, pin ref/tip, receipt fields, `Parent 1/2: <hash>`, `100644 <hash>`, tree hashes, `closurePath` | 193, 198, 457, 476, 482, 886, 930, 1016, 1091, 1105, 1251 |

### E2. Rust tests

| Test / file | What it asserts | Lines |
|---|---|---|
| `desktop/crates/ui-egui/tests/web_text_order.rs` → `the_work_items_page_gets_its_words_in_reading_order` | `WORK_ITEMS_WORDS` maps 40 page keys to locale ids and asserts reading-order equality; renaming/removing a key breaks it | 55-95, 98-115 |
| `desktop/apps/solidcraft/src/assistant_web/goal_tests.rs` → `tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese` | parses `host.ts` declarations; all declared keys must exist in `page_strings()` for en+zh | 1260-1273 |
| `goal_tests.rs` → `tickets_work_items_words_never_show_a_raw_locale_key_in_english_or_chinese` | scans all `words.*` in `WorkItems*.tsx`; asserts 7 exact values (Title/Activity/Comment/Cancel/…) | 1277-1338 |
| `goal_tests.rs` → `tickets_contribution_worktree_page_state_names_the_checkout_in_english_and_chinese` | exact “Editing Alice's contribution to goal · {root}” / zh, and checkout ref fields | 1341-1368 |
| `goal_tests.rs` → `tickets_page_detail_lists_each_local_delivery_target_and_opens_the_exact_one` | exact `deliveryTargets` refs/tips JSON | 1371-1380 |
| `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs` → `baseline_dialog_at_1024x720_keeps_identity_ok_and_error_visible` | embeds the exact PO example: `` `git update-index … 100644,<hash>,…` failed (128): fatal: Unable to create '…index.lock' `` and requires it visible | 359-385 (literal at 367) |
| `new_project_tests.rs` → setup failure / `new_project_missing_git_child` | exact `workItemsSetupError` equality; “install Git” | 400-435, 555-566 |
| `desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs` → `record_ctrl_s_save_commits…` | `Recorded locally` in status and page | 203, 219 |
| `work_items_record_tests.rs` → `record_failure_keeps…`, `record_snapshot_refusal…`, `record_missing_identity_child`, `a_live_lock…`, `record_recovery_refusal…` | reasons containing path/identity/lock/recover; “Saved, but not recorded” shape | 341/356, 371/392, 426/442, 1266/1289, 1395/1430 |
| `desktop/crates/ui-egui/src/save_job.rs` → `a_recorded_warning_is_kept_on_the_page_and_in_the_status` | “Recorded locally” + warning with journal | 818-832 |
| `desktop/apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs` | plan `taskRef` = `refs/heads/task/<item>`, `reference` starts `refs/heads/work/<item>/` | 237-240 |
| `desktop/crates/project/src/work_items/git.rs` → `work_items_requires_git_2_26_with_a_clear_message` | exact version message (`Work Items needs Git 2.26 or later; this computer has Git 2.25.9`) | 1812-1817 |
| `desktop/crates/project/src/work_items/action.rs` unit tests | reason/error `contains` checks for symlink, index, journal, hooks, fsmonitor, unfinished action, lock | 5448, 6167, 7042, 7128, 7278, 7426, 7474 |
| `desktop/crates/project/src/work_items/lock.rs` → `a_linked_worktree_waits_for_the_shared_writer_lock` | `LockError::Busy`; lock size limit | 412-421, 506 |
| `desktop/crates/project/tests/work_items_git.rs` | many `error.to_string().contains(...)` assertions for journal, UTF-8, delivery-before, symlink, runtime state, Git root | 372, 441, 573, 704, 736, 849, 1180, 1402, 1483, 1508, 1562, 2017 |
| `desktop/crates/project/tests/work_items_commands.rs` | `contains("moved")`, `contains("hook")`, `contains("another worktree")`, `contains("in-progress")`, `contains("unfinished action")`, `contains("not a Work Item kind")` | 167, 1159, 1187, 1291, 1335, 1404, 1446, 3699-3802, 3878, 3934 |
| `desktop/crates/project/src/work_items/panel.rs` tests | serialized page keys; exact `deliveryTargets` refs/tips; contribution refs/labels; checkout kinds/refs | 2152, 2176, 2191, 2627, 2712, 2783, 2817, 2872 |

### E3. Practical rewrite impact

- Renaming or removing any Work Items key requires touching `host.ts` (the declared-key union/template literals), `page_strings()`, the locale files, `web_text_order.rs:55-95`, and the `tickets_page_strings…`/`tickets_work_items_words…` tests.
- Changing labels in `WorkItemsView`, `WorkItemsComparisonView`, `WorkItemsHistoryView`, `WorkItemsDeliveryChangeView` or `WorkItemsGoalView` breaks both panel fixtures (the actions one is the maintained one; the tickets one is the older sibling).
- Moving hashes/refs/modes into a collapsed “Technical details” block does not break Rust JSON-shape tests, but it **will** break the fixtures that call `getByText(hash, { exact: true })` unless they are updated to open the disclosure and assert inside it. The most affected assertions are `pin.tip`/receipt fields/`Parent 1/2`/`100644`/tree/closurePath in the two `check-panel.mjs` files.
- Rewording `Display` messages breaks Rust `contains` tests; changing the exact Git version/identity/lock wording also breaks `git.rs:1812`, `lock.rs:412`, `new_project_tests.rs:367/566`, and `work_items_record_tests.rs:1289`.
- Hiding the raw Git reason behind a “Copy details” button does not break the JSON/route tests, but the record fixture’s exact `reason` and the raw-error fixtures’ exact texts still need the technical copy to remain available somewhere.

