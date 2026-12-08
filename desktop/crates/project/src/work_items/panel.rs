//! Local snapshots and native actions for the existing Tickets view.

use std::{collections::{BTreeMap, VecDeque}, path::{Path, PathBuf}};

use serde::Serialize;

use crate::project::tickets::{Host, MAX_COMMENT};

use super::{Discovery, Event, Item, Lock, WorkItems, action, check, format, git::{Git, GitError, RefUpdate}};
use super::panel_compare::{Branch, Comparison, contributions};
use super::panel_definition::{self, Request as DefinitionRequest};
use super::deliver::{PanelHistoryResult, Receipt, is_panel_destination, panel_history};
pub use super::panel_definition::{CreateDefinition, DefinitionKind, DefinitionOperation, DefinitionPin, DefinitionReceipt, DefinitionResult, EditDefinition};
pub use super::panel_preview::{ComparisonGeometry, ComparisonPicture, ComparisonPreviewJob};
pub use super::panel_editor::{ThirdEditorProcess, ThirdEditorStatus};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    context: String,
    items: Vec<Row>,
    detail: Option<Detail>,
    error: Option<String>,
    create_base: Option<DefinitionPin>,
    definition_admission_error: Option<String>,
    definition_receipt: Option<DefinitionReceipt>,
    comment: Option<CommentReply>,
    comparison: Option<Comparison>,
    comparison_error: Option<String>,
    history: Option<HistoryView>,
}

/// The correlation tuple shared by a snapshot and its detached worker.
/// `generation` is a string so it round-trips through JavaScript exactly.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct HistoryRequest {
    context: String,
    generation: String,
    item: String,
    target: String,
    tip: String,
}

#[derive(Serialize)]
struct HistoryView {
    #[serde(flatten)]
    request: HistoryRequest,
    #[serde(flatten)]
    state: HistoryState,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum HistoryState {
    Pending,
    Stale,
    Limited,
    Incomplete,
    Empty,
    Receipts { receipts: Vec<HistoryReceipt> },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct HistoryReceipt {
    commit: String,
    path: String,
    actor: String,
    actor_provenance: &'static str,
    target: String,
    source: String,
    candidate: String,
    decision: Option<String>,
    present: bool,
    undone: bool,
}

impl HistoryReceipt {
    fn from_verified(receipt: Receipt) -> Option<Self> {
        let field = |name| receipt.event.extra.get(name)?.as_str().map(str::to_owned);
        Some(Self {
            commit: receipt.commit, path: receipt.path, actor: receipt.event.actor,
            actor_provenance: "reported_unverified",
            target: field("target")?, source: field("source")?, candidate: field("candidate")?,
            decision: field("decision"), present: receipt.present, undone: receipt.undone,
        })
    }
}

/// Send this job to a bounded background worker. Never run it in snapshot/render
/// code. It owns Git and the pin, not the panel, document, session, or account.
pub struct HistoryJob {
    git: Git,
    request: HistoryRequest,
}

/// Pass the result back after observing the live checkout, not the job's root.
pub struct HistoryCompletion {
    request: HistoryRequest,
    state: HistoryState,
}

impl HistoryRequest {
    /// Preserve this correlation tuple for scheduler/worker failure.
    pub fn unavailable(self) -> HistoryCompletion {
        HistoryCompletion { request: self, state: HistoryState::Incomplete }
    }
}

impl HistoryJob {
    pub fn request(&self) -> &HistoryRequest {
        &self.request
    }

    pub fn run(self) -> HistoryCompletion {
        let request = self.request;
        let state = match panel_history(&self.git, &request.item, &request.target, &request.tip) {
            PanelHistoryResult::Stale => HistoryState::Stale,
            PanelHistoryResult::Limited => HistoryState::Limited,
            PanelHistoryResult::Incomplete => HistoryState::Incomplete,
            PanelHistoryResult::Verified(history) if history.receipts.is_empty() => HistoryState::Empty,
            PanelHistoryResult::Verified(history) => {
                match history.receipts.into_iter().map(HistoryReceipt::from_verified).collect() {
                    Some(receipts) => HistoryState::Receipts { receipts },
                    None => HistoryState::Incomplete,
                }
            }
        };
        HistoryCompletion { request, state }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct HistoryTargetsRequest {
    context: String,
    generation: String,
    item: String,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum HistoryTargets {
    Idle,
    Pending { #[serde(flatten)] request: HistoryTargetsRequest },
    Ready { branches: Vec<Branch> },
    Empty,
    Limited,
    Unavailable,
}

/// Enumerates direct local history targets off the panel thread.
pub struct HistoryTargetsJob {
    git: Git,
    request: HistoryTargetsRequest,
}

pub struct HistoryTargetsCompletion {
    request: HistoryTargetsRequest,
    targets: HistoryTargets,
}

impl HistoryTargetsRequest {
    pub fn unavailable(self) -> HistoryTargetsCompletion {
        HistoryTargetsCompletion { request: self, targets: HistoryTargets::Unavailable }
    }
}

impl HistoryTargetsJob {
    pub fn request(&self) -> &HistoryTargetsRequest {
        &self.request
    }

    pub fn run(self) -> HistoryTargetsCompletion {
        let targets = match self.git.bounded_history(true).direct_history_branches("refs/heads") {
            Ok(branches) if branches.is_empty() => HistoryTargets::Empty,
            Ok(branches) => HistoryTargets::Ready {
                branches: branches.into_iter().map(|(reference, tip)| Branch { reference, tip }).collect(),
            },
            Err(GitError::ReadLimited) => HistoryTargets::Limited,
            Err(_) => HistoryTargets::Unavailable,
        };
        HistoryTargetsCompletion { request: self.request, targets }
    }
}

#[derive(Clone, Serialize)]
struct CommentReply {
    request: String,
    item: String,
    #[serde(flatten)]
    result: CommentResult,
}

#[derive(Clone, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum CommentResult {
    Recorded { commit: String, needs_recovery: bool },
    Uncertain { error: String, #[serde(skip)] publication: CommentPublication },
    Stale,
    Refused { error: String },
}

#[derive(Clone)]
struct CommentPublication {
    update: RefUpdate,
    path: String,
    blob: String,
}

enum BranchEvidence {
    Recorded,
    Absent { changed: bool },
    Unknown,
}

#[derive(Serialize)]
struct Row {
    id: String,
    key: Option<String>,
    title: Option<String>,
    kind: Option<String>,
    divergent: bool,
    locations: Vec<Location>,
}

#[derive(Serialize)]
struct Location {
    reference: String,
    tip: String,
    error: Option<String>,
}

#[derive(Serialize)]
struct Detail {
    id: String,
    definition: Option<Item>,
    #[serde(rename = "editTarget")]
    edit_target: Option<DefinitionPin>,
    events: Vec<Event>,
    locations: Vec<Location>,
    contributions: Vec<Branch>,
    delivery_targets: Vec<Branch>,
    #[serde(rename = "historyTargets")]
    history_targets: HistoryTargets,
    error: Option<String>,
}

/// No request may change selection after its checkout has been replaced, even
/// when the new checkout contains the same stable item IDs.
#[derive(Default)]
pub struct Panel {
    root: Option<PathBuf>,
    context: u64,
    history_generation: u64,
    snapshot: Option<Snapshot>,
    discovered: Vec<Discovery>,
    store: Option<WorkItems>,
    comment_receipts: VecDeque<CommentReply>,
    uncertain_items: BTreeMap<String, CommentReply>,
    definition_receipts: BTreeMap<String, ([u8; 32], DefinitionReceipt)>,
}

// Do not evict a request that may be redelivered with the same checkout context.
const MAX_DEFINITION_REQUESTS: usize = 512;

impl Panel {
    /// Begin the picker separately so the panel thread does not enumerate refs.
    pub fn begin_history_targets(&mut self, context: &str, item: &str) -> Result<HistoryTargetsJob, String> {
        let git = self.store.as_ref().ok_or("the local project is unavailable")?.git();
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        let detail = view.detail.as_mut().filter(|detail| detail.id == item).ok_or("the selected Work Item changed")?;
        self.history_generation = self.history_generation.checked_add(1).ok_or("history request generations exhausted")?;
        let request = HistoryTargetsRequest { context: context.into(), generation: self.history_generation.to_string(), item: item.into() };
        detail.history_targets = HistoryTargets::Pending { request: request.clone() };
        view.history = None;
        Ok(HistoryTargetsJob { git: git.clone(), request })
    }

    /// Observe the live checkout before accepting picker or scan results.
    pub fn complete_history_targets(&mut self, completion: HistoryTargetsCompletion) -> bool {
        let Some(detail) = self.snapshot.as_mut().filter(|view| view.context == completion.request.context)
            .and_then(|view| view.detail.as_mut()).filter(|detail| detail.id == completion.request.item) else {
            return false;
        };
        if !matches!(&detail.history_targets, HistoryTargets::Pending { request } if *request == completion.request) {
            return false;
        }
        detail.history_targets = completion.targets;
        true
    }

    /// Admit only the exact selected item, direct ref and full tip shown in the
    /// snapshot. This performs no Git calls and needs no account or write access.
    pub fn begin_history(&mut self, context: &str, item: &str, target: &str, tip: &str) -> Result<HistoryJob, String> {
        let git = self.store.as_ref().ok_or("the local project is unavailable")?.git();
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        let detail = view.detail.as_ref().filter(|detail| detail.id == item).ok_or("the selected Work Item changed")?;
        let HistoryTargets::Ready { branches } = &detail.history_targets else {
            return Err("load the local history branch choices first".into());
        };
        let pin = branches.iter().find(|branch| branch.reference == target && branch.tip == tip)
            .ok_or("choose a listed local history branch and its displayed tip")?;
        self.history_generation = self.history_generation.checked_add(1).ok_or("history request generations exhausted")?;
        let request = HistoryRequest {
            context: context.into(), generation: self.history_generation.to_string(), item: item.into(),
            target: pin.reference.clone(), tip: pin.tip.clone(),
        };
        view.history = Some(HistoryView { request: request.clone(), state: HistoryState::Pending });
        Ok(HistoryJob { git: git.clone(), request })
    }

    /// The caller observes the live checkout immediately before delivery. This
    /// gate performs no Git I/O and discards late or already-consumed results.
    pub fn complete_history(&mut self, completion: HistoryCompletion) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == completion.request.context
            && view.detail.as_ref().is_some_and(|detail| detail.id == completion.request.item)) else {
            return false;
        };
        let Some(history) = view.history.as_mut().filter(|history| history.request == completion.request
            && matches!(history.state, HistoryState::Pending)) else {
            return false;
        };
        history.state = completion.state;
        true
    }

    /// Close just the read-only history view. No comparison or editor is changed.
    pub fn close_history(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else {
            return false;
        };
        let mut closed = view.history.take().is_some();
        if let Some(detail) = view.detail.as_mut() {
            closed |= !matches!(std::mem::replace(&mut detail.history_targets, HistoryTargets::Idle), HistoryTargets::Idle);
        }
        closed
    }

    /// Create a private writable copy of one pinned stage for the native editor.
    pub fn begin_third_edit(&mut self, host: &Host, context: &str, id: &str, path: &str, stage: u8) -> Result<PathBuf, String> {
        let actor = comparison_account(host)?;
        let pin = self.comparison_preview_job(context, id, path, stage)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.begin_third_edit(&root, pin, actor)
    }

    /// Per-launch preferences and recovery, outside the single-file worktree.
    pub fn third_editor_storage(&mut self, context: &str, id: &str) -> Result<PathBuf, String> {
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.third_editor_storage(&root)
    }

    /// Reopen the saved copy after the native editor process has stopped.
    pub fn accept_third_edit(&mut self, host: &Host, context: &str, id: &str) -> Result<(), String> {
        let actor = comparison_account(host)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.accept_third_edit(&root, actor)
    }

    /// Dispose of an owned scratch after the native editor process has stopped.
    pub fn cancel_third_edit(&mut self, context: &str, id: &str) -> Result<(), String> {
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.cancel_third_edit(&root)
    }

    /// Read the exact comparison stage and compute a detached preview scene.
    pub fn comparison_geometry(&self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonGeometry, String> {
        self.comparison_preview_job(context, id, path, stage)?.geometry()
    }

    fn comparison_preview_job(&self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonPreviewJob, String> {
        let store = self.store.as_ref().ok_or("the local project is unavailable")?;
        let comparison = self.snapshot.as_ref().filter(|view| view.context == context)
            .and_then(|view| view.comparison.as_ref()).filter(|comparison| comparison.id == id)
            .ok_or("the comparison is no longer open in this checkout")?;
        comparison.preview_job(store, path, stage)
    }

    /// Bind one request to this comparison. Rendering runs outside the panel.
    pub fn begin_preview(&mut self, context: &str, id: &str, path: &str, stage: u8) -> Result<ComparisonPreviewJob, String> {
        if self.active_comparison(context, id)?.preview_pending {
            return Err("a geometry preview is already running".into());
        }
        let job = self.comparison_preview_job(context, id, path, stage)?;
        let comparison = self.active_comparison(context, id)?;
        comparison.preview = None;
        comparison.preview_error = None;
        comparison.preview_pending = true;
        Ok(job)
    }

    /// Ignore completions after cancel or a checkout switch.
    pub fn complete_preview(&mut self, context: &str, id: &str, result: Result<ComparisonPicture, String>) -> Result<(), String> {
        let comparison = self.active_comparison(context, id)?;
        if !comparison.preview_pending {
            return Err("there is no outstanding preview in this comparison".into());
        }
        comparison.preview_pending = false;
        match result {
            Ok(picture) => comparison.preview = Some(picture),
            Err(error) => comparison.preview_error = Some(error),
        }
        Ok(())
    }

    pub fn start_comparison(&mut self, host: &Host, context: &str, source: &str, tip: &str) -> Result<(), String> {
        comparison_authorized(host)?;
        let store = self.store.as_ref().ok_or("the local project is unavailable")?;
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        if view.comparison.is_some() {
            return Err("close the open comparison first".into());
        }
        let detail = view.detail.as_ref().filter(|detail| detail.definition.is_some()).ok_or("open a local Work Item first")?;
        let branch = detail.contributions.iter().find(|branch| branch.reference == source && branch.tip == tip)
            .ok_or("choose a listed local contribution")?;
        let task = format!("refs/heads/task/{}", detail.id);
        let target = detail.locations.iter().find(|loc| loc.reference == task).ok_or("the item has no local branch")?;
        let comparison = Comparison::start(store, &detail.id, branch, (&task, &target.tip), false).map_err(|error| error.to_string())?;
        view.comparison_error = None;
        view.comparison = Some(comparison);
        Ok(())
    }

    /// Start a distinct review from the owning task into a listed local destination.
    pub fn start_delivery(&mut self, host: &Host, context: &str, target: &str, expected: &str) -> Result<(), String> {
        comparison_authorized(host)?;
        let store = self.store.as_ref().ok_or("the local project is unavailable")?;
        let view = self.snapshot.as_mut().filter(|view| view.context == context).ok_or("the checkout changed")?;
        if view.comparison.is_some() {
            return Err("close the open comparison first".into());
        }
        let detail = view.detail.as_ref().filter(|detail| detail.definition.is_some()).ok_or("open a local Work Item first")?;
        let destination = detail.delivery_targets.iter().find(|branch| branch.reference == target && branch.tip == expected)
            .ok_or("choose a listed local delivery branch")?;
        let task = format!("refs/heads/task/{}", detail.id);
        let source = detail.locations.iter().find(|location| location.reference == task)
            .ok_or("the item has no local task branch")?;
        let branch = Branch { reference: task, tip: source.tip.clone() };
        let comparison = Comparison::start(store, &detail.id, &branch, (&destination.reference, &destination.tip), true)
            .map_err(|error| error.to_string())?;
        view.comparison_error = None;
        view.comparison = Some(comparison);
        Ok(())
    }

    pub fn choose_comparison(&mut self, host: &Host, context: &str, id: &str, path: &str, choice: &str) -> Result<(), String> {
        comparison_authorized(host)?;
        self.active_comparison(context, id)?.choose(path, choice).map_err(|error| error.to_string())
    }

    pub fn prepare_comparison(&mut self, host: &Host, context: &str, id: &str) -> Result<(), String> {
        let actor = comparison_account(host)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.prepare(&root, actor).map_err(|error| error.to_string())
    }

    /// Explicit approval from the signed-in native Tickets surface.
    pub fn confirm_delivery(&mut self, host: &Host, context: &str, id: &str, target_tip: &str, tree: &str) -> Result<(), String> {
        let actor = comparison_account(host)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.confirm_delivery(&root, target_tip, tree, actor)
    }

    /// Explicit native Tickets action: advance only the unchecked-out local task.
    pub fn publish_comparison(&mut self, host: &Host, context: &str, id: &str, shown_commit: &str) -> Result<(), String> {
        comparison_authorized(host)?;
        let root = self.root.clone().ok_or("the project closed")?;
        self.active_comparison(context, id)?.publish(&root, shown_commit).map_err(|error| error.to_string())
    }

    pub fn cancel_comparison(&mut self, context: &str, id: &str) -> Result<(), String> {
        let root = self.root.clone().ok_or("the project closed")?;
        let comparison = self.active_comparison(context, id)?;
        if comparison.has_third_editor() {
            return Err("close or cancel the third-result editor before closing the comparison".into());
        }
        let refresh = comparison.was_published();
        let result = comparison.cancel(&root).map_err(|error| error.to_string());
        // A stale or edited scratch is preserved for recovery rather than
        // being removed blindly. Closing the view still never moves a ref.
        if let Some(view) = self.snapshot.as_mut() {
            view.comparison = None;
        }
        if refresh && result.is_ok() {
            // This internal reread must not drop a terminal reply the page
            // could not display while the comparison was open.
            let refusal = self.snapshot.as_mut().and_then(|view| view.comment
                .take_if(|reply| matches!(reply.result, CommentResult::Refused { .. })));
            self.refresh(context);
            if let Some(view) = self.snapshot.as_mut().filter(|view| view.comment.is_none()) {
                view.comment = refusal;
            }
        }
        result
    }

    pub fn comparison_error(&mut self, context: &str, error: Option<String>) {
        if let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) {
            view.comparison_error = error;
        }
    }

    pub fn comparison_matches(&self, context: &str, id: Option<&str>) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.context == context
            && view.comparison.as_ref().map(|comparison| comparison.id.as_str()) == id)
    }

    fn active_comparison(&mut self, context: &str, id: &str) -> Result<&mut Comparison, String> {
        self.snapshot.as_mut().filter(|view| view.context == context)
            .and_then(|view| view.comparison.as_mut()).filter(|comparison| comparison.id == id)
            .ok_or_else(|| "the comparison is no longer open in this checkout".into())
    }

    /// Record a new definition from the named base shown in this checkout.
    /// Like task publication/delivery, this requires exclusive editing access:
    /// independent Git operations in other worktrees are not serialized here.
    pub fn submit_create(&mut self, host: &Host, context: &str, request: &str, draft: CreateDefinition) {
        self.submit_definition(host, context, request, DefinitionRequest::Create(draft));
    }

    /// Replace only the selected definition's title and description under the
    /// same exclusive-access requirement as creation.
    pub fn submit_edit(&mut self, host: &Host, context: &str, request: &str, draft: EditDefinition) {
        self.submit_definition(host, context, request, DefinitionRequest::Edit(draft));
    }

    fn submit_definition(&mut self, host: &Host, context: &str, request: &str, draft: DefinitionRequest) {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context) else { return };
        if request.len() > 128 || format::safe_id(request).is_err() {
            return;
        }
        let mut receipt = DefinitionReceipt {
            request: request.into(), operation: draft.operation(), result: DefinitionResult::Stale,
        };
        let identity = panel_definition::actor(host).map_err(str::to_owned)
            .and_then(|actor| draft.fingerprint(actor).map(|digest| (actor, digest)));
        match identity {
            Err(error) => receipt.result = DefinitionResult::refused(error),
            Ok((actor, fingerprint)) => {
                if let Some((original, cached)) = self.definition_receipts.get(request) {
                    if original == &fingerprint {
                        receipt = cached.clone();
                    } else {
                        receipt.result = DefinitionResult::refused("this definition request ID is already in use");
                    }
                } else if self.definition_receipts.len() == MAX_DEFINITION_REQUESTS {
                    receipt.result = DefinitionResult::refused("reopen the project before recording more definitions");
                } else {
                    let displayed = match &draft {
                        DefinitionRequest::Create(_) => view.create_base.as_ref(),
                        DefinitionRequest::Edit(draft) => view.detail.as_ref().filter(|detail| detail.id == draft.item)
                            .and_then(|detail| detail.edit_target.as_ref()),
                    };
                    receipt.result = match (&self.store, displayed) {
                        _ if view.comparison.is_some() => DefinitionResult::refused("close the open comparison before recording a definition"),
                        (Some(store), Some(pin)) if pin == draft.pin() => panel_definition::record(store, actor, &draft)
                            .unwrap_or_else(|error| DefinitionResult::refused(error.to_string())),
                        (Some(_), Some(_)) => DefinitionResult::Stale,
                        _ => DefinitionResult::refused("choose a writable local base or Work Item in this checkout"),
                    };
                    self.definition_receipts.insert(request.into(), (fingerprint, receipt.clone()));
                    if let DefinitionResult::Recorded { item, .. } = &receipt.result {
                        self.read(Some(item));
                    }
                }
            }
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.definition_receipt = Some(receipt);
        }
    }

    /// This port is for the trusted native Tickets host only. The request
    /// cannot choose an actor, a repository, a branch, or an event path.
    pub fn submit_comment(&mut self, host: &Host, context: &str, id: &str, seen: &str, request: &str, text: &str) {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context) else { return };
        if format::safe_id(request).is_err() || format::safe_id(id).is_err() {
            return;
        }
        let comparing = view.comparison.is_some();
        if comparing && view.detail.as_ref().is_none_or(|detail| detail.id != id) {
            return;
        }
        if let Some(receipt) = self.comment_receipts.iter().find(|receipt| receipt.request == request) {
            if view.comment.as_ref().is_none_or(|latest| latest.request == request) {
                view.comment = Some(receipt.clone());
            }
            return;
        }
        let refuse = |error: &str| CommentResult::Refused { error: error.into() };
        let result = if let Some(pending) = self.uncertain_items.get(id) {
            pending.result.clone()
        } else if let Some(person) = host.account.as_ref().filter(|person| host.enabled && !person.account.trim().is_empty()) {
            let reference = format!("refs/heads/task/{id}");
            let selected = view.detail.as_ref().filter(|detail| detail.id == id && detail.definition.is_some());
            let tip = selected.and_then(|detail| detail.locations.iter().find(|location| location.reference == reference));
            match (&self.store, tip) {
                // A comment queued behind a delayed comparison still needs a reply.
                _ if comparing => refuse("close the open comparison before submitting a comment"),
                (Some(store), Some(tip)) if tip.tip == seen => {
                    let actor = if person.name.trim().is_empty() { person.account.trim() } else { person.name.trim() };
                    record_comment(store, id, &reference, seen, actor, text)
                }
                (Some(_), Some(_)) => CommentResult::Stale,
                _ => refuse("select a local Work Item without conflicting versions before submitting"),
            }
        } else {
            refuse("sign in to submit a Work Items comment")
        };
        let reply = CommentReply { request: request.into(), item: id.into(), result };
        if matches!(reply.result, CommentResult::Uncertain { .. }) {
            self.uncertain_items.entry(id.into()).or_insert_with(|| reply.clone());
        }
        if matches!(reply.result, CommentResult::Recorded { .. }) {
            self.read(Some(id));
        }
        if matches!(reply.result, CommentResult::Recorded { .. } | CommentResult::Uncertain { .. }) {
            if self.comment_receipts.len() == 32 {
                self.comment_receipts.pop_front();
            }
            self.comment_receipts.push_back(reply.clone());
        }
        if let Some(view) = self.snapshot.as_mut() {
            view.comment = Some(reply);
        }
    }

    pub fn observe(&mut self, root: Option<&Path>) {
        if self.root.as_deref() == root {
            return;
        }
        self.discard_open_comparison();
        self.root = root.map(Path::to_path_buf);
        self.context = self.context.wrapping_add(1);
        self.snapshot = None;
        self.comment_receipts.clear();
        self.uncertain_items.clear();
        self.definition_receipts.clear();
        self.read(None);
    }

    fn discard_open_comparison(&mut self) {
        if let (Some(root), Some(comparison)) = (&self.root, self.snapshot.as_mut().and_then(|view| view.comparison.as_mut())) {
            let _ = comparison.cancel(root);
        }
    }

    pub fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    pub fn has_open_comparison(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|view| view.comparison.is_some())
    }

    pub fn context(&self) -> String {
        self.context.to_string()
    }

    pub fn open(&mut self, context: &str, id: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context && view.comparison.is_none()) else {
            return false;
        };
        let (Some(store), Some(item)) = (&self.store, self.discovered.iter().find(|item| item.id == id)) else {
            return false;
        };
        view.detail = Some(detail(store, item, panel_definition::available(store.git()).is_ok()));
        view.history = None;
        true
    }

    pub fn refresh(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_ref().filter(|view| view.context == context && view.comparison.is_none()) else {
            return false;
        };
        let selected = view.detail.as_ref().map(|detail| detail.id.clone());
        let active = view.comment.as_ref().filter(|reply| matches!(reply.result, CommentResult::Uncertain { .. })).cloned();
        let item_to_recheck = active.as_ref().map(|reply| reply.item.clone()).or_else(|| selected.clone());
        self.read(selected.as_deref());
        if let Some(store) = &self.store {
            for (_, receipt) in self.definition_receipts.values_mut() {
                receipt.result.reconcile(store.git());
            }
            if let Some(reply) = self.snapshot.as_mut().and_then(|view| view.definition_receipt.as_mut())
                && matches!(reply.result, DefinitionResult::Uncertain { .. })
                && let Some((_, reconciled)) = self.definition_receipts.get(&reply.request)
            {
                *reply = reconciled.clone();
            }
        }
        if let Some(id) = item_to_recheck
            && let Some(mut reply) = self.uncertain_items.get(&id).cloned()
        {
            if let Some(active) = active {
                reply.request = active.request;
            }
            if let (Some(store), CommentResult::Uncertain { publication, .. }) = (&self.store, &reply.result) {
                let next = match publication.evidence(store.git()) {
                    BranchEvidence::Recorded => Some(CommentResult::Recorded { commit: publication.update.new.clone(), needs_recovery: true }),
                    BranchEvidence::Absent { .. } => Some(CommentResult::Refused {
                        error: "the comment was not found on the local branch; submit the retained draft if you still want to record it".into(),
                    }),
                    BranchEvidence::Unknown => None,
                };
                if let Some(next) = next {
                    self.uncertain_items.remove(&id);
                    for cached in self.comment_receipts.iter_mut().filter(|cached| cached.item == id
                        && matches!(cached.result, CommentResult::Uncertain { .. }))
                    {
                        cached.result = next.clone();
                    }
                    reply.result = next;
                }
            }
            if let Some(view) = self.snapshot.as_mut() {
                view.comment = Some(reply);
            }
        }
        true
    }

    pub fn close(&mut self, context: &str) -> bool {
        let Some(view) = self.snapshot.as_mut().filter(|view| view.context == context && view.comparison.is_none()) else {
            return false;
        };
        view.detail = None;
        view.history = None;
        true
    }

    fn read(&mut self, id: Option<&str>) {
        self.store = None;
        self.discovered.clear();
        let Some(root) = self.root.as_deref().filter(|root| root.join(".git").exists()) else {
            self.snapshot = None;
            return;
        };
        let mut view = Snapshot {
            context: self.context.to_string(), items: Vec::new(), detail: None, error: None, comment: None,
            create_base: None, definition_admission_error: None,
            definition_receipt: self.snapshot.as_ref().and_then(|view| view.definition_receipt.clone()),
            comparison: None, comparison_error: None,
            history: None,
        };
        let keep_legacy = self.snapshot.is_none() && root.join(super::migrate::LEGACY_DIR).is_dir();
        let store = WorkItems::open(root).and_then(|store| {
            // Decide from ref names first; no object lookup or lazy fetch is
            // needed to keep the legacy-only view in a partial clone.
            if keep_legacy && !store.has_task_refs()? {
                return Ok(None);
            }
            store.exact_local_reads().map(Some)
        });
        match store {
            Ok(None) => return,
            Ok(Some(store)) => match store.discover() {
                Ok(items) => {
                    view.definition_admission_error = panel_definition::available(store.git()).err().map(|error| error.to_string());
                    let writable = view.definition_admission_error.is_none();
                    if writable {
                        view.create_base = panel_definition::create_base(store.git()).ok().flatten();
                    }
                    view.items = items.iter().map(Row::from).collect();
                    view.detail = id.and_then(|id| items.iter().find(|item| item.id == id))
                        .map(|item| detail(&store, item, writable));
                    self.store = Some(store);
                    self.discovered = items;
                }
                Err(error) => view.error = Some(error.to_string()),
            },
            Err(error) => view.error = Some(error.to_string()),
        }
        self.snapshot = Some(view);
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.discard_open_comparison();
    }
}

fn comparison_authorized(host: &Host) -> Result<(), String> {
    comparison_account(host).map(|_| ())
}

fn comparison_account(host: &Host) -> Result<&str, String> {
    host.account.as_ref().filter(|person| host.enabled && !person.account.trim().is_empty())
        .map(|person| person.account.as_str()).ok_or_else(|| "sign in to prepare a local comparison".into())
}

fn record_comment(store: &WorkItems, id: &str, reference: &str, seen: &str, actor: &str, text: &str) -> CommentResult {
    let git = store.git();
    let write = || -> Result<CommentResult, super::ActionError> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > MAX_COMMENT || text.contains('\0') {
            return Err(super::ActionError::Verification(format!("a comment must contain 1–{MAX_COMMENT} characters")));
        }
        if git.is_partial_clone()? {
            return Err(super::ActionError::Verification("comments require a complete local repository".into()));
        }
        let _lock = Lock::acquire(git)?;
        action::require_no_unfinished_action(git)?;
        if git.ref_target(reference)?.as_deref() != Some(seen) {
            return Ok(CommentResult::Stale);
        }
        let configuration = git.unsafe_configuration()?;
        if !configuration.is_empty() {
            return Err(super::ActionError::UnsafeConfiguration(configuration));
        }
        let path = Item::event_path(id, &format::new_id());
        let bytes = format::event_bytes(&Event::new("comment", actor.into(), Some(text.into())))?;
        let tree = git.tree_from(Some(seen), &[(path.clone(), Some(bytes.clone()))])?;
        let commit = git.commit_object(&tree, &[seen.into()], "Work Items: record a local comment\n")?;
        if git.blob(&commit, &path)?.as_deref() != Some(bytes.as_slice()) {
            return Err(super::ActionError::Verification("the commit did not contain the comment".into()));
        }
        let update = RefUpdate { name: reference.into(), new: commit.clone(), old: seen.into() };
        // A checked-out task must be installed with its index and work tree;
        // another checkout owns its own branch publication.
        let publication = CommentPublication { update, path, blob: git.hash_blob(&bytes)? };
        Ok(finish_comment_publication(git, publication,
            |git, update| action::publish_target(git, update, &[])))
    };
    match write() {
        Ok(result) => result,
        Err(error) => {
            if matches!(&error, super::ActionError::Git(_))
                && git.ref_target(reference).is_ok_and(|tip| tip.as_deref().is_some_and(|tip| tip != seen))
            {
                CommentResult::Stale
            } else {
                CommentResult::Refused { error: error.to_string() }
            }
        }
    }
}

fn finish_comment_publication(
    git: &super::Git,
    publication: CommentPublication,
    publish: impl FnOnce(&super::Git, RefUpdate) -> Result<(), super::ActionError>,
) -> CommentResult {
    let commit = publication.update.new.clone();
    if let Err(error) = publish(git, publication.update.clone()) {
        // Publishing a checked-out branch can fail *after* advancing its ref.
        // Check the exact event bytes at the current ref before offering retry.
        let original_error = error.to_string();
        return match publication.evidence(git) {
            BranchEvidence::Recorded => CommentResult::Recorded { commit, needs_recovery: true },
            BranchEvidence::Absent { changed: true } => CommentResult::Stale,
            BranchEvidence::Absent { changed: false } => CommentResult::Refused { error: original_error },
            BranchEvidence::Unknown => CommentResult::Uncertain { error: original_error, publication },
        };
    }
    CommentResult::Recorded { commit, needs_recovery: false }
}

impl CommentPublication {
    fn evidence(&self, git: &super::Git) -> BranchEvidence {
        let Ok(Some(tip)) = git.ref_target(&self.update.name) else { return BranchEvidence::Unknown };
        if tip == self.update.new {
            return BranchEvidence::Recorded;
        }
        match git.tree_entry(&tip, &self.path) {
            Ok(Some((mode, blob))) if mode == "100644" && self.blob == blob => BranchEvidence::Recorded,
            Ok(None) => BranchEvidence::Absent { changed: tip != self.update.old },
            _ => BranchEvidence::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::work_items::{Git, test_support::scratch_repo};

    #[test]
    fn definition_refresh_requires_the_exact_commit_after_ack_loss() {
        use super::panel_definition::{PublicationEvidence, finish_publication};
        use crate::work_items::{GitError, git::DefinitionRefError};
        let root = scratch_repo();
        let design = root.join("Bracket.sc");
        std::fs::write(&design, b"").unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let reference = "refs/heads/task/t01";
        let path = Item::path("t01");
        let bytes = format::item_bytes(&Item::new("t01".into(), "ticket", "Bracket".into())).unwrap();
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, std::slice::from_ref(&base), "candidate\n").unwrap();
        let other = git.commit_object(&tree, std::slice::from_ref(&base), "different commit, same bytes\n").unwrap();
        git.text(&["update-ref", reference, &commit]).unwrap();
        git.text(&["update-ref", reference, &other, &commit]).unwrap();
        let evidence = PublicationEvidence {
            item: "t01".into(), reference: reference.into(), commit: commit.clone(),
            parent: base.clone(), blob: git.hash_blob(&bytes).unwrap(),
        };
        let result = finish_publication(&git, evidence,
            Err(DefinitionRefError::PossiblyCommitted(GitError::Repository("lost commit acknowledgement".into()))));
        assert!(matches!(result, DefinitionResult::Uncertain { .. }));
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        let draft = CreateDefinition {
            base: DefinitionPin { reference: "refs/heads/main".into(), tip: base },
            kind: DefinitionKind::Ticket, title: "Bracket".into(), description: "".into(),
        };
        let host = Host { enabled: true, account: Some(crate::project::tickets::Person {
            account: "native-account".into(), name: "Pat".into(),
        }), ..Default::default() };
        let fingerprint = DefinitionRequest::Create(draft.clone()).fingerprint("native-account").unwrap();
        let pending = DefinitionReceipt { request: "original".into(), operation: DefinitionOperation::Create, result };
        panel.definition_receipts.insert("original".into(), (fingerprint, pending.clone()));
        panel.snapshot.as_mut().unwrap().definition_receipt = Some(pending);
        panel.submit_create(&host, &context, "original", draft.clone());
        assert!(panel.refresh(&context));
        let receipt = |panel: &Panel| serde_json::to_value(panel.snapshot().unwrap()).unwrap()["definitionReceipt"].clone();
        assert_eq!(receipt(&panel)["status"], "uncertain");
        assert_eq!(receipt(&panel)["commit"], commit);
        assert_eq!(receipt(&panel)["reference"], reference);
        assert!(receipt(&panel).get("blob").is_none());
        assert_eq!(git.refs(&["refs/heads/task"]).unwrap(), [(reference.into(), other.clone())]);
        git.text(&["update-ref", "refs/heads/same-candidate", &commit]).unwrap();
        git.text(&["update-ref", "-d", reference, &other]).unwrap();
        git.text(&["symbolic-ref", reference, "refs/heads/same-candidate"]).unwrap();
        assert!(panel.refresh(&context));
        assert_eq!(receipt(&panel)["status"], "uncertain", "an alias resolving to the exact OID is not publication evidence");
        git.text(&["symbolic-ref", "--delete", reference]).unwrap();
        git.text(&["update-ref", reference, &commit]).unwrap();
        assert!(panel.refresh(&context));
        assert_eq!(receipt(&panel)["status"], "recorded");
        assert_eq!(receipt(&panel)["commit"], commit);
        panel.submit_create(&host, &context, "original", draft);
        assert_eq!(receipt(&panel)["status"], "recorded");
        assert_eq!(git.refs(&["refs/heads/task"]).unwrap(), [(reference.into(), commit)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn comment_published_before_cleanup_failure_gets_a_recovery_receipt() {
        let root = scratch_repo();
        let git = Git::open(&root).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let path = Item::event_path("t01", "comment-fixture");
        let bytes = format::event_bytes(&Event::new("comment", "Pat".into(), Some("Saved".into()))).unwrap();
        let tree = git.tree_from(Some(&base), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, &[base.clone()], "comment\n").unwrap();
        let update = RefUpdate { name: "refs/heads/main".into(), old: base, new: commit.clone() };
        let publication = CommentPublication { update, path: path.clone(), blob: git.hash_blob(&bytes).unwrap() };
        let receipt = finish_comment_publication(&git, publication, |git, update| {
            git.update_ref(&update)?;
            Err(super::super::ActionError::Verification("cleanup interrupted".into()))
        });
        assert!(matches!(receipt, CommentResult::Recorded { ref commit, needs_recovery: true } if commit == &git.resolve("HEAD").unwrap()));
        assert_eq!(git.blob("HEAD", &path).unwrap().unwrap(), bytes);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn refresh_reconciles_an_uncertain_comment_without_another_write() {
        let root = scratch_repo();
        let design = root.join("Bracket.sc");
        std::fs::write(&design, b"").unwrap();
        crate::project::attach(&design).unwrap();
        let git = Git::open(&root).unwrap();
        let baseline = git.resolve("HEAD").unwrap();
        let reference = "refs/heads/task/t01";
        let item = Item::new("t01".into(), "ticket", "Bracket".into());
        let tree = git.tree_from(Some(&baseline), &[(Item::path("t01"), Some(format::item_bytes(&item).unwrap()))]).unwrap();
        let parent = git.commit_object(&tree, &[baseline], "task\n").unwrap();
        git.text(&["update-ref", reference, &parent]).unwrap();
        let path = Item::event_path("t01", "comment-fixture");
        let bytes = format::event_bytes(&Event::new("comment", "Pat".into(), Some("Saved".into()))).unwrap();
        let tree = git.tree_from(Some(&parent), &[(path.clone(), Some(bytes.clone()))]).unwrap();
        let commit = git.commit_object(&tree, &[parent.clone()], "comment\n").unwrap();
        let publication = CommentPublication {
            update: RefUpdate { name: reference.into(), old: parent.clone(), new: commit.clone() },
            path, blob: git.hash_blob(&bytes).unwrap(),
        };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, "t01"));
        let result = finish_comment_publication(&git, publication, |git, update| {
            git.text(&["update-ref", "-d", &update.name, &update.old])?;
            Err(super::super::ActionError::Verification("could not read destination".into()))
        });
        assert!(matches!(result, CommentResult::Uncertain { .. }));
        let pending = CommentReply { item: "t01".into(), request: "original".into(), result };
        panel.uncertain_items.insert(pending.item.clone(), pending.clone());
        panel.comment_receipts.push_back(pending.clone());
        panel.snapshot.as_mut().unwrap().comment = Some(pending);
        assert!(panel.refresh(&context));
        assert!(matches!(panel.snapshot().unwrap().comment.as_ref().unwrap().result, CommentResult::Uncertain { .. }));
        git.text(&["update-ref", reference, &commit]).unwrap();
        assert!(panel.refresh(&context));
        assert!(matches!(&panel.snapshot().unwrap().comment.as_ref().unwrap().result,
            CommentResult::Recorded { commit: recorded, needs_recovery: true } if recorded == &commit));
        assert!(panel.uncertain_items.is_empty());
        assert!(matches!(&panel.comment_receipts[0].result, CommentResult::Recorded { .. }));
        assert_eq!(git.resolve(reference).unwrap(), commit);
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn locations(discovery: &Discovery) -> Vec<Location> {
    discovery.found.iter().map(|found| Location {
        reference: found.ref_name.clone(), tip: found.tip.clone(), error: found.error.clone(),
    }).collect()
}

impl From<&Discovery> for Row {
    fn from(discovery: &Discovery) -> Self {
        let divergent = discovery.divergent();
        let item = (!divergent && discovery.errors().is_empty())
            .then(|| discovery.found.iter().find_map(|found| found.item.as_ref())).flatten();
        Self {
            id: discovery.id.clone(), key: item.and_then(|item| item.key.clone()),
            title: item.map(|item| item.title.clone()), kind: item.map(|item| item.kind.clone()),
            divergent, locations: locations(discovery),
        }
    }
}

fn detail(store: &WorkItems, discovery: &Discovery, writable: bool) -> Detail {
    let mut view = Detail {
        id: discovery.id.clone(), definition: None, edit_target: None, events: Vec::new(),
        locations: locations(discovery), contributions: Vec::new(), delivery_targets: Vec::new(), error: None,
        history_targets: HistoryTargets::Idle,
    };
    if !discovery.divergent() && discovery.errors().is_empty()
        && let Some(found) = discovery.found.first()
    {
        match store.git().is_partial_clone() {
            Ok(false) => {}
            Ok(true) => {
                view.error = Some("reading activity requires a complete local repository, not a partial clone".into());
                return view;
            }
            Err(error) => {
                view.error = Some(error.to_string());
                return view;
            }
        }
        view.definition = found.item.clone();
        if writable {
            view.edit_target = panel_definition::edit_target(store.git(), discovery).ok().flatten();
        }
        view.contributions = contributions(store, &discovery.id).unwrap_or_default();
        view.delivery_targets = store.git().refs(&["refs/heads"]).unwrap_or_default().into_iter()
            .filter(|(reference, _)| is_panel_destination(reference))
            .map(|(reference, tip)| Branch { reference, tip }).collect();
        match store.events_at(&discovery.id, &found.tip) {
            Ok(mut events) => {
                for event in &mut events {
                    check::label_git_check(event);
                }
                view.events = events;
            }
            Err(error) => view.error = Some(error.to_string()),
        }
    }
    view
}
