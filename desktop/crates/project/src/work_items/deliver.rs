//! Formal delivery, receipts, history and undo.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::action::{ActionError, current_ref, ensure_target_checkout, publish_target, safe_path};
use super::actor::Actor;
use super::check::{self, CheckError};
use super::format::{self, Event};
use super::gate;
use super::git::{Git, GitError, RefUpdate};
use super::integrate::FrozenReview;
use super::kinds;
use super::lock::{Lock, LockError};
use super::panel_goal;
use super::policy::{self, Change};

/// The refusal of an Assistant delivery for a goal it has not closed for the reviewed version.
/// The window reports it in its own words (INT-1679).
pub const CLOSE_BEFORE_DELIVERY: &str = "close the goal for this candidate before delivering";

/// Why a delivery or history operation was refused.
#[derive(Debug)]
pub enum DeliveryError {
    GateBlocked(Box<gate::GateReport>, policy::Refusal),
    WriterRevoked,
    Git(GitError),
    Lock(LockError),
    /// The item id, ref or candidate is not usable.
    Invalid(String),
    /// The delivery target branch is checked out in another worktree or window.
    TargetOpenElsewhere { branch: String, folder: String },
    /// A reviewed ref moved after the reviewer saw it.
    Stale {
        reference: String,
        expected: String,
        found: String,
    },
    /// The local frozen review no longer exists.
    MissingCandidate(String),
    /// The same source's earlier delivery to this target is still undone.
    Undone { source: String, target: String },
    /// The item belongs to a goal through its parent links, so it leaves only with that goal.
    ItemInGoal { title: String, kind: &'static str },
    /// The delivery adds or changes a goal's definition relative to the destination, so it
    /// carries the goal's own work; that leaves only through the goal's acceptance page.
    GoalWorkNotAccepted { title: String },
    /// A path could not be restored.
    Unresolved(Vec<String>),
    Io(String),
}

impl fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GateBlocked(report, refusal) => write!(f, "{}: {}", refusal, report.reasons().join("; ")),
            Self::WriterRevoked => f.write_str("the original writer is no longer authorized"),
            Self::Git(error) => write!(f, "{error}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::Invalid(message) => write!(f, "{message}"),
            Self::TargetOpenElsewhere { branch, folder } => write!(
                f,
                "`{branch}` is open in {folder}; deliver from the window that has it open"
            ),
            Self::Stale { reference, expected, found } => write!(
                f,
                "`{reference}` moved from {expected} to {found}; review the updated candidate before confirming again"
            ),
            Self::MissingCandidate(candidate) => write!(
                f,
                "frozen review `{candidate}` is not in this repository"
            ),
            Self::Undone { source, target } => write!(
                f,
                "this task's delivery was undone for {source} to {target}; change the task and review it again, or restore the delivered files from its history"
            ),
            Self::ItemInGoal { title, kind } => write!(
                f,
                "This {kind} is part of the goal ‘{title}’. Merge it into the goal, then accept the goal."
            ),
            Self::GoalWorkNotAccepted { title } => write!(
                f,
                "This change includes work of the goal ‘{title}’ that has not been accepted. Merge it into the goal, then accept the goal."
            ),
            Self::Unresolved(paths) => write!(
                f,
                "the operation still has unresolved paths: {}",
                paths.join(", ")
            ),
            Self::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for DeliveryError {}

impl DeliveryError {
    /// Whether the refusal is Git having no author identity, through any wrapping layer.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Git(error) => error.is_identity(),
            _ => false,
        }
    }
}

impl From<GitError> for DeliveryError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<LockError> for DeliveryError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}
impl From<ActionError> for DeliveryError {
    fn from(error: ActionError) -> Self {
        // A dirty checkout is a refusal before any write, not an I/O failure. Keep the typed
        // class so the page can name only a control that resolves it.
        let carrier = match &error {
            ActionError::Dirty(_) => Some(GitError::UnrecordedChanges(error.to_string())),
            ActionError::OtherChanges(_) => Some(GitError::OtherChanges(error.to_string())),
            ActionError::UnfinishedChanges(_) => Some(GitError::UnfinishedChanges(error.to_string())),
            _ => None,
        };
        if let Some(error) = carrier {
            return Self::Git(error);
        }
        match error {
            ActionError::Git(error) => Self::Git(error),
            ActionError::Identity(message) => Self::Git(GitError::Identity(message)),
            ActionError::Lock(error) => Self::Lock(error),
            ActionError::Path(path) => Self::Invalid(format!("`{path}` is not a safe path")),
            other => Self::Io(other.to_string()),
        }
    }
}

/// The human confirmation a delivery records. `candidate` is the frozen tree id `C`; `target`
/// is the expected target tip `P`.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    /// The local frozen review issued by the integration operation.
    pub review: String,
    pub item: String,
    pub source: String,
    pub target_ref: String,
    pub target: String,
    pub candidate: String,
}

/// A recorded delivery.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Delivery {
    pub commit: String,
    pub tree: String,
    pub receipt: String,
    pub candidate: String,
    /// The delivery target was checked out in the project window that requested it, so its
    /// files were installed there and the session must reload.
    #[serde(skip)]
    pub checked_out: bool,
    /// The work-tree paths the delivery changed, for the checked-out session reload.
    #[serde(skip)]
    pub paths: Vec<String>,
}

/// One receipt read back from history.
#[derive(Clone, Debug, PartialEq)]
pub struct Receipt {
    pub event: Event,
    pub path: String,
    pub commit: String,
    /// Whether the original receipt bytes remain in the current target tree.
    pub present: bool,
    /// A recorded undo is still in effect, regardless of whether the receipt file was restored.
    pub undone: bool,
    /// The commit that last changed the receipt's undo state.
    pub undo_change: Option<String>,
}

/// Read a delivery receipt and its containing commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub receipts: Vec<Receipt>,
}

/// The earlier delivery of this exact source to a target, when history still holds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PriorDelivery {
    /// A recorded undo is still in effect.
    Undone,
    /// The receipt file is no longer present at the target tip.
    ReceiptMissing,
    /// A current receipt exists.
    Present,
}

/// The one typed check behind both re-delivery and reopening a delivery review: the same source
/// at the same target tip may not be delivered again while its earlier delivery is undone.
pub(super) fn prior_delivery(
    git: &Git,
    item: &str,
    target_ref: &str,
    target_tip: &str,
    source: &str,
) -> Result<Option<PriorDelivery>, DeliveryError> {
    let mut present = false;
    for receipt in history_at(git, item, target_ref, target_tip)?.receipts {
        if receipt.event.extra.get("source").and_then(Value::as_str) != Some(source) {
            continue;
        }
        if receipt.undone {
            return Ok(Some(PriorDelivery::Undone));
        }
        if !receipt.present {
            return Ok(Some(PriorDelivery::ReceiptMissing));
        }
        present = true;
    }
    Ok(present.then_some(PriorDelivery::Present))
}

/// Publish the confirmed candidate on the target, with a receipt that can be removed to prove
/// the candidate's exact content.
pub fn deliver(
    root: &Path,
    confirm: &Confirm,
    actor: &Actor,
    decision: &str,
) -> Result<Delivery, DeliveryError> {
    policy::authorize(actor, &Change::LegacyDeliver)
        .map_err(|refusal| DeliveryError::Invalid(refusal.to_string()))?;
    if decision != "approved" {
        return Err(DeliveryError::Invalid(
            "delivery records only an approved decision; an agent delivers a goal with evidence"
                .into(),
        ));
    }
    deliver_with_review(root, confirm, actor, decision, None, |_| {})
}

/// A refused delivery together with the one typed fact the caller needs: did the
/// publication step start? A request refused before that point wrote nothing.
pub(super) struct DeliveryAttemptError {
    pub(super) error: DeliveryError,
    pub(super) proposal: Option<Box<DeliveryProposal>>,
}

pub(super) struct DeliveryProposal {
    pub(super) target: String,
    pub(super) commit: String,
    pub(super) receipt: String,
    pub(super) base: String,
    checked_out: bool,
}

/// The publication the writer started, kept by a caller that must read its outcome back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeliveryAttempt {
    pub target: String,
    pub commit: String,
    pub receipt: String,
    /// The destination tip the publication started from.
    pub base: String,
    pub checked_out: bool,
}

impl From<DeliveryProposal> for DeliveryAttempt {
    fn from(proposal: DeliveryProposal) -> Self {
        Self {
            target: proposal.target,
            commit: proposal.commit,
            receipt: proposal.receipt,
            base: proposal.base,
            checked_out: proposal.checked_out,
        }
    }
}

/// What the exact read-back of a started publication proves.
pub enum ReconciledDelivery {
    /// The destination holds this commit and its exact receipt (or history still holds it).
    Recorded(Delivery),
    /// The destination ref is unchanged and no receipt exists: nothing durable happened.
    NoEffect,
    /// The read-back could not prove either, or the commit landed without its receipt.
    Uncertain,
}

pub(super) fn deliver_panel(root: &Path, confirm: &Confirm, shown: &FrozenReview, actor: &Actor) -> Result<Delivery, DeliveryAttemptError> {
    policy::authorize(actor, &Change::LegacyDeliver).map_err(|refusal| DeliveryAttemptError {
        error: DeliveryError::Invalid(refusal.to_string()), proposal: None,
    })?;
    let mut proposal = None;
    deliver_with_review(root, confirm, actor, "approved", Some(shown), |value| proposal = Some(Box::new(value)))
        .map_err(|error| DeliveryAttemptError { error, proposal })
}

fn deliver_with_review(
    root: &Path,
    confirm: &Confirm,
    actor: &Actor,
    decision: &str,
    shown: Option<&FrozenReview>,
    began: impl FnOnce(DeliveryProposal),
) -> Result<Delivery, DeliveryError> {
    let git = Git::open(root)?.exact_local_objects();
    require_delivery_evidence(&git)?;
    let lock = Lock::acquire(&git)?;
    deliver_with_review_held(&git, &lock, confirm, actor, decision, shown, None, began)
}

fn require_delivery_evidence(git: &Git) -> Result<(), DeliveryError> {
    git.require_complete_local_objects().map_err(|error| match error {
        GitError::ReadLimited => DeliveryError::Git(error),
        other => DeliveryError::Invalid(format!("delivery needs complete local Git evidence: {other}")),
    })
}

struct GoalDeliveryPins<'a> {
    authorized: &'a dyn Fn() -> bool,
    source_tip: &'a str,
    task_refs: &'a [(String, String)],
    acceptance: Option<Value>,
    waiver_versions: BTreeMap<String, String>,
}

#[allow(clippy::too_many_arguments)]
fn deliver_with_review_held(
    git: &Git,
    _lock: &Lock,
    confirm: &Confirm,
    actor: &Actor,
    decision: &str,
    shown: Option<&FrozenReview>,
    goal_pins: Option<GoalDeliveryPins<'_>>,
    began: impl FnOnce(DeliveryProposal),
) -> Result<Delivery, DeliveryError> {
    format::safe_id(&confirm.item).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    if !matches!(decision, "approved" | "evidence") {
        return Err(DeliveryError::Invalid(
            "delivery requires an affirmative `approved` or `evidence` decision".into(),
        ));
    }
    let unsafe_configuration = git.unsafe_configuration()?;
    if !unsafe_configuration.is_empty() {
        return Err(DeliveryError::Invalid(format!(
            "the repository configures {}; delivery is disabled until it is trusted",
            unsafe_configuration.join("; ")
        )));
    }
    git.require_identity()?;
    let target_ref = full_ref(git, &confirm.target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{}` does not exist", confirm.target_ref)))?;
    ensure_delivery_checkout(git, &target_ref)?;
    super::action::require_no_publication_archive(git, &target_ref)?;
    if current_ref(git, &target_ref) {
        super::action::require_checkout_idle(git, super::action::CheckoutAdmission::HoldingLock)?;
    }
    if shown.is_some() && !is_panel_destination(&target_ref) {
        return Err(DeliveryError::Invalid("choose a local delivery branch; a task or contribution branch is not a destination".into()));
    }
    let target_tip = git.ref_target(&target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{target_ref}` does not exist")))?;
    if target_tip != confirm.target {
        return Err(DeliveryError::Stale {
            reference: target_ref.clone(),
            expected: confirm.target.clone(),
            found: target_tip,
        });
    }
    let frozen = read_review(git, confirm, &target_ref)?;
    let reads = git.evidence_reads();
    for (revision, required) in [(&frozen.source, shown.is_some()), (&frozen.commit, true)] {
        let (item, _) = match check::read_definition_at(&reads, revision, &confirm.item) {
            Ok(definition) => definition,
            Err(CheckError::Missing(_)) if !required => continue,
            Err(error) => return Err(delivery_check(error)),
        };
        if item.kind == "goal" && goal_pins.is_none() {
            return Err(invalid("open the goal's acceptance review to deliver it"));
        }
        if let Some(title) = delivery_goal_ancestor(&reads, revision, &item).map_err(delivery_check)? {
            let kind = if item.kind == "ticket" { "ticket" } else { "Work Item" };
            return Err(DeliveryError::ItemInGoal { title, kind });
        }
    }
    let write_set = super::action::checkout_write_set(git, &target_tip, &frozen.tree)?;
    for path in &write_set {
        safe_path(path)?;
    }
    if goal_pins.is_none()
        && let Some(title) = delivery_goal_write(&reads, &frozen.tree, &target_tip, &write_set)
            .map_err(delivery_check)?
    {
        return Err(DeliveryError::GoalWorkNotAccepted { title });
    }
    if let Some(shown) = shown {
        if shown != &frozen || frozen.source_ref != format!("refs/heads/task/{}", confirm.item) {
            return Err(DeliveryError::Invalid("the stored review does not match the delivery candidate shown in Tickets".into()));
        }
        for reference in [&target_ref, &frozen.source_ref, &format!("refs/intcad/candidates/{}", confirm.review)] {
            if git.output(&["symbolic-ref", "--quiet", reference])?.status.code() != Some(1) {
                return Err(DeliveryError::Invalid(format!("`{reference}` is no longer a direct ref")));
            }
        }
    }
    let accepted_source = goal_pins.as_ref().map_or(frozen.source.as_str(), |pins| pins.source_tip);
    let current_source = git.ref_target(&frozen.source_ref)?;
    if current_source.as_deref() != Some(accepted_source) {
        return Err(DeliveryError::Stale {
            reference: frozen.source_ref.clone(),
            expected: accepted_source.into(),
            found: current_source.unwrap_or_else(|| "missing source ref".into()),
        });
    }
    let history_reads = git.bounded_history(false);
    prepare_history_scan(&history_reads, &target_tip)?;
    match prior_delivery(&history_reads, &confirm.item, &target_ref, &target_tip, &frozen.source)? {
        Some(PriorDelivery::Undone) => {
            return Err(DeliveryError::Undone {
                source: frozen.source.clone(),
                target: target_ref.clone(),
            });
        }
        Some(PriorDelivery::ReceiptMissing) => {
            return Err(DeliveryError::Invalid(
                "this source was delivered before but its receipt is no longer present; revert the undo or review a new change".into(),
            ));
        }
        Some(PriorDelivery::Present) if shown.is_some() => {
            return Err(DeliveryError::Invalid("this source already has a delivery receipt on the selected target".into()));
        }
        _ => {}
    }
    let event_id = format::new_id();
    let path = ItemEvent::delivery_path(&confirm.item, &event_id);
    if git.blob(&confirm.candidate, &path)?.is_some() {
        return Err(DeliveryError::Invalid(format!(
            "the candidate already has a receipt at `{path}`"
        )));
    }
    let mut event = Event::new("delivery", actor.label(), None);
    let mut extra = Map::new();
    extra.insert("actor_provenance".into(), Value::String("reported_unverified".into()));
    extra.insert("source_ref".into(), Value::String(frozen.source_ref.clone()));
    extra.insert("item".into(), Value::String(confirm.item.clone()));
    extra.insert("source".into(), Value::String(confirm.source.clone()));
    extra.insert(
        "target_ref".into(),
        Value::String(target_ref.clone()),
    );
    extra.insert("target".into(), Value::String(confirm.target.clone()));
    extra.insert("candidate".into(), Value::String(confirm.candidate.clone()));
    extra.insert("decision".into(), Value::String(decision.into()));
    if let Some(acceptance) = goal_pins.as_ref().and_then(|pins| pins.acceptance.as_ref()) {
        extra.insert("acceptance".into(), acceptance.clone());
    }
    if let Some(pins) = &goal_pins {
        if !pins.waiver_versions.is_empty() {
            extra.insert("waiver_versions".into(), serde_json::json!(pins.waiver_versions));
        }
        if accepted_source != frozen.source {
            extra.insert("closure_commit".into(), Value::String(accepted_source.into()));
        }
    }
    event.extra = extra;
    let bytes =
        format::event_bytes(&event).map_err(|error| DeliveryError::Io(error.to_string()))?;
    #[cfg(any(test, feature = "test-support"))]
    before_delivery_objects();
    // The first durable effect is object creation below. Recheck the admitted writer here, as
    // every other writer does under its lock, so a sign-out during the preflight writes nothing.
    if super::action::require_write_admission(git).is_err() {
        return Err(DeliveryError::WriterRevoked);
    }
    if let Some(pins) = &goal_pins
        && !(pins.authorized)()
    {
        return Err(DeliveryError::WriterRevoked);
    }
    let tree = git.tree_from(Some(&confirm.candidate), &[(path.clone(), Some(bytes))])?;
    let subject = format!(
        "Work Items: deliver {} to {} at {}",
        confirm.item, confirm.target_ref, confirm.candidate
    );
    let message = super::actor::attributed_message(&subject, actor)
        .map_err(|error| DeliveryError::Invalid(error.into()))?;
    // Verify the receipt before publishing. It must be the candidate's only addition.
    let reconstructed = git.tree_from(Some(&tree), &[(path.clone(), None)])?;
    if reconstructed != confirm.candidate {
        return Err(DeliveryError::Invalid(format!(
            "the receipt changed the candidate tree: {reconstructed} != {}",
            confirm.candidate
        )));
    }
    #[cfg(any(test, feature = "test-support"))]
    before_delivery_commit();
    // The delivery commit is the object a receipt and a published ref can name. Recheck the
    // admitted writer here, after the receipt verification, so a sign-out during it writes no
    // commit at all.
    if super::action::require_write_admission(git).is_err() {
        return Err(DeliveryError::WriterRevoked);
    }
    if let Some(pins) = &goal_pins
        && !(pins.authorized)()
    {
        return Err(DeliveryError::WriterRevoked);
    }
    let commit = git.commit_object(&tree, &frozen.parents, &message)?;
    #[cfg(test)]
    super::action::tests::interrupt_at("delivery-commit");
    #[cfg(any(test, feature = "test-support"))]
    before_delivery_publication();
    // The publication outcome is sampled under the writer lock: a checked-out target is
    // installed through the journal and reports its actual write set; an unchecked target is
    // one expected-old ref update transaction with the source and candidate checks. A gated
    // goal delivery also pins every task ref it evaluated, so a task that moved during the call
    // cannot leave a partial delivery.
    let candidate_ref = format!("refs/intcad/candidates/{}", confirm.review);
    let mut expected: Vec<(&str, &str)> = vec![
        (&frozen.source_ref, accepted_source),
        (&candidate_ref, &frozen.commit),
    ];
    if let Some(GoalDeliveryPins { task_refs, .. }) = &goal_pins {
        if git.refs(&["refs/heads/task"])? != task_refs.to_vec() {
            return Err(DeliveryError::Invalid(
                "the Work Items evidence changed during delivery; review the goal again".into(),
            ));
        }
        for (name, tip) in *task_refs {
            if !expected.iter().any(|(existing, _)| *existing == name.as_str()) {
                expected.push((name.as_str(), tip.as_str()));
            }
        }
    }
    let mut revoked = false;
    let checked_out = current_ref(git, &target_ref);
    let publication = super::action::publish_target_tracked(
        git, RefUpdate { name: target_ref.clone(), new: commit.clone(), old: target_tip },
        &expected,
        || {
            if goal_pins.as_ref().is_some_and(|pins| !(pins.authorized)()) {
                revoked = true;
                return Err(ActionError::Verification("the original writer is no longer authorized".into()));
            }
            began(DeliveryProposal { target: target_ref.clone(), commit: commit.clone(), receipt: path.clone(),
                base: confirm.target.clone(), checked_out });
            Ok(())
        },
    );
    if revoked {
        return Err(DeliveryError::WriterRevoked);
    }
    let publication = publication?;
    #[cfg(any(test, feature = "test-support"))]
    if take_test_after_delivery_ref(git.root()) {
        return Err(DeliveryError::Git(GitError::Repository(
            "injected failure after the delivery ref update".into(),
        )));
    }
    Ok(Delivery {
        commit,
        tree,
        receipt: path,
        candidate: confirm.candidate.clone(),
        checked_out: publication.checked_out,
        paths: publication.paths,
    })
}

fn delivery_check(error: CheckError) -> DeliveryError {
    match error {
        CheckError::Git(error) => DeliveryError::Git(error),
        CheckError::Action(error) => DeliveryError::from(error),
        CheckError::Format(message) | CheckError::Missing(message) => DeliveryError::Invalid(message),
    }
}

fn invalid(message: impl Into<String>) -> DeliveryError {
    DeliveryError::Invalid(message.into())
}

/// Follow the reviewed item's parent links, using a local task definition only when
/// a parent is not carried in the reviewed version. An unreadable parent cannot
/// establish that the item is standalone.
pub(super) fn delivery_goal_ancestor(
    git: &Git, revision: &str, item: &format::Item,
) -> Result<Option<String>, CheckError> {
    let mut pending: Vec<_> = item.links.iter().filter(|link| link.rel == "parent").map(|link| link.id.clone()).collect();
    let mut seen = BTreeSet::from([item.id.clone()]);
    while let Some(id) = pending.pop() {
        if !seen.insert(id.clone()) { continue; }
        let parent = match check::read_definition_at(git, revision, &id) {
            Ok((parent, _)) => parent,
            Err(CheckError::Missing(_)) => {
                let reference = super::WorkItems::task_ref_for(&id);
                let Some(tip) = git.ref_target(&reference)? else {
                    return Err(CheckError::Missing("a parent work item cannot be read".into()));
                };
                check::read_definition_at(git, &tip, &id)?.0
            }
            Err(error) => return Err(error),
        };
        if parent.kind == "goal" { return Ok(Some(parent.title)); }
        pending.extend(parent.links.into_iter().filter(|link| link.rel == "parent").map(|link| link.id));
    }
    Ok(None)
}

/// The goal whose definition this delivery adds or changes relative to the destination.
///
/// A ticket can be created from whatever branch is open, including a goal's own copy, and a
/// copy has no parent link to refuse it. The change set still names every Work Item record it
/// writes, so a goal definition in it is the goal's work; that leaves only through the goal's
/// acceptance page. No history walk: only the candidate and destination trees are read.
fn delivery_goal_write(
    git: &Git, candidate: &str, destination: &str, write_set: &[String],
) -> Result<Option<String>, CheckError> {
    for path in write_set {
        let Some(id) = format::definition_id(path) else { continue };
        for revision in [candidate, destination] {
            match check::read_definition_at(git, revision, id) {
                Ok((item, _)) if item.kind == "goal" => return Ok(Some(item.title)),
                Ok(_) | Err(CheckError::Missing(_)) => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(None)
}

/// Deliver one goal's frozen review, but only to the delivery target a person set.
///
/// The review must have been frozen from `refs/heads/task/<goal>` into that target. The gate is
/// re-evaluated on the review's merged candidate under the writer lock; the review's source and
/// target tips must still be the current ones (the single event-only closure commit the agent
/// flow records on the goal branch is accepted as the source tip). An agent additionally needs
/// that closure for this exact candidate tree and its receipt says `evidence`; a person says
/// `approved`.
/// Who may deliver a goal. A person delivers only through acceptance pins; the Assistant
/// delivers only through the native writer admitted for its window. There is no third caller.
pub(crate) enum DeliveryCaller<'a> {
    HumanAcceptance {
        checked: &'a [String],
        shown: Option<&'a FrozenReview>,
        authorized: &'a dyn Fn() -> bool,
    },
    AssistantEvidence {
        authorized: &'a dyn Fn() -> bool,
    },
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn deliver_goal(
    root: &Path,
    actor: &Actor,
    goal: &str,
    review: &str,
    expected_target: &str,
    caller: DeliveryCaller<'_>,
) -> Result<Delivery, DeliveryError> {
    deliver_goal_with_writer(root, actor, goal, review, expected_target, caller, |_| {})
}

/// The Assistant's evidence writer. Only an agent delivers this way, and only inside the
/// window write scope that carries the live writer predicate.
pub fn deliver_goal_checked(
    root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str,
) -> Result<Delivery, DeliveryError> {
    deliver_goal_checked_with(root, actor, goal, review, expected_target, |_| {})
}

/// The Assistant's delivery, keeping the publication attempt it began for exact read-back.
pub fn deliver_goal_checked_with(
    root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str,
    began: impl FnOnce(DeliveryAttempt),
) -> Result<Delivery, DeliveryError> {
    if !actor.is_agent() {
        return Err(invalid(
            "only the Assistant delivers a goal on evidence; a person accepts it in the Tickets panel",
        ));
    }
    let Some(admitted) = super::action::current_write_admission() else {
        return Err(invalid(
            "the Assistant delivers only through its admitted window; retry from the chat",
        ));
    };
    deliver_goal_with_writer(
        root,
        actor,
        goal,
        review,
        expected_target,
        DeliveryCaller::AssistantEvidence { authorized: &|| admitted() },
        |proposal| began(proposal.into()),
    )
}

/// Read a started Assistant delivery back through the foundation's exact-receipt mechanism.
#[cfg(any(test, feature = "test-support"))]
static TEST_DELIVERY_READBACK_FAIL: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Host tests: make the next exact delivery read-back at `root` unreadable.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_delivery_readback_fail(root: &Path) {
    TEST_DELIVERY_READBACK_FAIL.lock().unwrap().insert(root.to_path_buf());
}

pub fn reconcile_delivery(root: &Path, goal: &str, attempt: &DeliveryAttempt) -> ReconciledDelivery {
    #[cfg(any(test, feature = "test-support"))]
    if TEST_DELIVERY_READBACK_FAIL.lock().unwrap().remove(root) {
        return ReconciledDelivery::Uncertain;
    }
    let Ok(base) = Git::open(root) else { return ReconciledDelivery::Uncertain };
    let git = base.exact_local_objects().with_strict_refs();
    let reads = git.bounded_history(false);
    let tip = match reads.ref_target(&attempt.target) {
        Ok(Some(tip)) => tip,
        // A missing destination cannot prove the attempt did not publish.
        Ok(None) => return ReconciledDelivery::Uncertain,
        Err(_) => return ReconciledDelivery::Uncertain,
    };
    let Ok(history) = history_at(&reads, goal, &attempt.target, &tip) else {
        return ReconciledDelivery::Uncertain;
    };
    let exact = history.receipts.iter().any(|receipt| {
        receipt.commit == attempt.commit
            && receipt.path == attempt.receipt
            && receipt.present
            && !receipt.undone
    });
    if exact {
        let Ok(Some(paths)) = read_back_publication(root, None, None, goal, attempt, None, None) else {
            return ReconciledDelivery::Uncertain;
        };
        let Ok(tree) = git.commit_tree(&attempt.commit) else {
            return ReconciledDelivery::Uncertain;
        };
        return ReconciledDelivery::Recorded(Delivery {
            commit: attempt.commit.clone(),
            tree: tree.clone(),
            receipt: attempt.receipt.clone(),
            candidate: tree,
            checked_out: attempt.checked_out,
            paths,
        });
    }
    if super::action::journal_matches_commit(&git, &attempt.commit).unwrap_or(true) {
        // A pending publication journal means files may already be installed even though no
        // receipt is visible: never call that "no effect".
        return ReconciledDelivery::Uncertain;
    }
    if tip == attempt.base {
        // The destination still holds exactly the tip this attempt started from, no receipt
        // and no journal: nothing durable happened.
        ReconciledDelivery::NoEffect
    } else {
        // A moved destination is not proof of no effect.
        ReconciledDelivery::Uncertain
    }
}

/// Publish the exact candidate reviewed by a person. The exact stored review is required, so a
/// caller cannot skip the acceptance evidence. Only genuinely manual rows can be confirmed here;
/// failed or unsupported measurements still need a reviewed waiver.
#[cfg(any(test, feature = "test-support"))]
pub fn accept_and_deliver_goal(
    root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str, checked: &[String],
) -> Result<Delivery, DeliveryError> {
    let git = Git::open(root)?.exact_local_objects().with_strict_refs();
    let frozen = read_frozen_review(&git, goal, review)?;
    deliver_goal(
        root,
        actor,
        goal,
        review,
        expected_target,
        DeliveryCaller::HumanAcceptance { checked, shown: Some(&frozen), authorized: &|| true },
    )
}

/// Read a started publication back exactly: destination ref, exact receipt, retired journal and,
/// for a checked-out target, the verified installed checkout. `Ok(None)` means the checkout was
/// installed but needs recovery; an `Err` is Uncertain, never an empty reload list.
fn read_back_publication(
    root: &Path, actor: Option<&Actor>, review: Option<&str>, goal: &str, attempt: &DeliveryAttempt,
    shown: Option<&FrozenReview>, result: Option<&Delivery>,
) -> Result<Option<Vec<String>>, DeliveryError> {
    let git = Git::open(root)?.exact_local_objects().with_strict_refs();
    let read = git.bounded_history(false);
    if !read.ref_published(&attempt.target, &attempt.commit)?
        || read.output(&["symbolic-ref", "--quiet", &attempt.target])?.status.code() != Some(1)
    {
        return Err(invalid("could not verify the published destination"));
    }
    let receipts = history_at(&read, goal, &attempt.target, &attempt.commit)?.receipts;
    let verified = receipts.iter().any(|receipt| {
        receipt.commit == attempt.commit && receipt.path == attempt.receipt && receipt.present && !receipt.undone
            && match (shown, actor, review) {
                (Some(shown), Some(actor), Some(review)) => {
                    receipt.event.actor == actor.label()
                        && receipt.event.extra.get("acceptance").is_some_and(|acceptance| {
                            acceptance["review"] == review && acceptance["candidate_tree"] == shown.tree
                        })
                }
                _ => true,
            }
    });
    if !verified {
        return Err(invalid("could not verify the exact delivery receipt"));
    }
    let paths = if let Some(delivery) = result {
        delivery.paths.clone()
    } else {
        let Some(parent) = read.parents(&attempt.commit)?.first().cloned() else {
            return Err(invalid("the delivered commit has no parent to read its files from"));
        };
        read.text(&["diff-tree", "--no-commit-id", "--name-only", "-r", "-z", &parent, &attempt.commit])?
            .split_terminator('\0').filter(|path| !path.is_empty()).map(str::to_owned).collect()
    };
    if attempt.checked_out {
        match super::action::finish_checked_out_publication(&git, &attempt.target, &attempt.base, &attempt.commit)? {
            super::action::PublicationCompletion::Complete { .. } => {}
            super::action::PublicationCompletion::NeedsRecovery => return Ok(None),
        }
    }
    if super::action::journal_matches_commit(&git, &attempt.commit).unwrap_or(true) {
        return Err(invalid("the publication journal is still pending"));
    }
    Ok(Some(paths))
}

/// The panel uses the same writer with a live admission check and reconciles the exact
/// receipt even if the ref update lost its acknowledgement.
pub(super) fn publish_acceptance(
    root: &Path, actor: &Actor, goal: &str, review: &str, shown: &FrozenReview, checked: &[String],
    authorized: &dyn Fn() -> bool,
) -> (super::panel::DeliveryChangeOutcome, String) {
    use super::panel::{ComparisonFailure, DeliveryChangeOutcome};
    let mut proposal = None;
    let result = deliver_goal_with_writer(
        root,
        actor,
        goal,
        review,
        &shown.target,
        DeliveryCaller::HumanAcceptance { checked, shown: Some(shown), authorized },
        |attempt| proposal = Some(attempt),
    );
    let Some(attempt) = proposal else {
        let error = result.expect_err("successful delivery starts publication");
        let error = if matches!(error, DeliveryError::GateBlocked(..)) {
            ComparisonFailure::message(super::RefusalReason::NotReady, error.to_string())
        } else {
            ComparisonFailure::from_delivery(error)
        };
        return (DeliveryChangeOutcome::Refused { error: error.error, identity: error.identity }, String::new());
    };
    let read_back = DeliveryAttempt {
        target: attempt.target.clone(), commit: attempt.commit.clone(), receipt: attempt.receipt.clone(),
        base: shown.target.clone(), checked_out: attempt.checked_out,
    };
    let confirm = || read_back_publication(
        root, Some(actor), Some(review), goal, &read_back, Some(shown), result.as_ref().ok(),
    );
    let outcome = match confirm() {
        Ok(Some(paths)) => DeliveryChangeOutcome::Recorded { target: attempt.target, commit: attempt.commit, paths },
        Ok(None) => DeliveryChangeOutcome::RecordedNeedsRecovery { target: attempt.target, commit: attempt.commit,
            error: super::PageError::incomplete("the delivered revision was recorded but its checkout needs recovery") },
        Err(error) => DeliveryChangeOutcome::Uncertain { target: attempt.target, commit: attempt.commit,
            error: super::PageError::interrupted(error.to_string()) },
    };
    (outcome, attempt.receipt)
}

fn deliver_goal_with_writer(
    root: &Path, actor: &Actor, goal: &str, review: &str, expected_target: &str,
    caller: DeliveryCaller<'_>,
    began: impl FnOnce(DeliveryProposal),
) -> Result<Delivery, DeliveryError> {
    let (authorized, acceptance) = match caller {
        DeliveryCaller::HumanAcceptance { checked, shown, authorized } => {
            (authorized, Some((checked, shown)))
        }
        DeliveryCaller::AssistantEvidence { authorized } => (authorized, None),
    };
    format::safe_id(goal).map_err(|error| invalid(error.to_string()))?;
    let git = Git::open(root)?.exact_local_objects().with_strict_refs();
    let lock = Lock::acquire(&git)?;
    let reads = git.bounded_history(false);
    require_delivery_evidence(&reads)?;
    let task_refs_before = reads.refs(&["refs/heads/task"])?;
    let (confirm, decision, source_tip, shown, recorded_acceptance, waiver_versions) = {
        let git = reads;
        let frozen = read_frozen_review(&git, goal, review)?;
        if let Some((_, Some(shown))) = acceptance
            && shown != &frozen
        {
            return Err(invalid("the frozen candidate changed; review it again"));
        }
        let goal_ref = format!("refs/heads/task/{goal}");
        if frozen.source_ref != goal_ref {
            return Err(invalid("the review is not for this goal"));
        }
        let Some(goal_tip) = git.ref_target(&goal_ref)? else {
            return Err(invalid("the goal has no task branch"));
        };
        let (item, bytes) =
            check::read_definition_at(&git, &goal_tip, goal).map_err(delivery_check)?;
        if item.kind != "goal" {
            return Err(invalid("this Work Item is not a goal"));
        }
        let target = kinds::goal(&bytes)
            .map_err(|error| invalid(error.to_string()))?
            .delivery_target
            .ok_or_else(|| invalid("this goal has no delivery target; a person sets it"))?;
        if frozen.target_ref != target {
            return Err(invalid("this review is for another target"));
        }
        if expected_target != frozen.target {
            return Err(invalid("the goal or its target changed; review it again"));
        }
        let source_ok = goal_tip == frozen.source
            || acceptance.is_none() && panel_goal::closure_advance(
                &git,
                goal,
                &frozen.source,
                &goal_tip,
                &frozen.tree,
            )
            .map_err(delivery_check)?;
        if !source_ok {
            return Err(invalid("the goal or its target changed; review it again"));
        }
        let source_tip = goal_tip;
        let Some(target_tip) = git.ref_target(&frozen.target_ref)? else {
            return Err(invalid("the goal or its target changed; review it again"));
        };
        if target_tip != frozen.target {
            return Err(invalid("the goal or its target changed; review it again"));
        }
        let report = gate::evaluate_at(&git, goal, &frozen.commit, Some(&frozen.source))
            .map_err(delivery_check)?;
        let require_closure = || {
            let closed = panel_goal::has_goal_closure(&git, goal, &source_tip, &report.candidate_tree)
                .map_err(delivery_check)?;
            if actor.is_agent() && !closed {
                return Err(invalid(CLOSE_BEFORE_DELIVERY));
            }
            Ok(())
        };
        let recorded_acceptance = if let Some((checked, _)) = acceptance {
            Some(acceptance_evidence(actor, review, checked, &report)?)
        } else {
            None
        };
        if recorded_acceptance.is_none()
            && let Err(refusal) = policy::authorize(actor, &Change::Deliver { gate: &report.summary() })
        {
            return Err(DeliveryError::GateBlocked(Box::new(report), refusal));
        }
        if acceptance.is_none() {
            require_closure()?;
        }
        (
            Confirm {
                review: review.into(),
                item: goal.into(),
                source: frozen.source.clone(),
                target_ref: frozen.target_ref.clone(),
                target: frozen.target.clone(),
                candidate: frozen.tree.clone(),
            },
            if actor.is_agent() { "evidence" } else { "approved" },
            source_tip,
            acceptance.map(|_| frozen),
            recorded_acceptance,
            report.waiver_versions,
        )
    };
    if git.refs(&["refs/heads/task"])? != task_refs_before {
        return Err(invalid(
            "the Work Items evidence changed during review; review the goal again",
        ));
    }
    let pins = GoalDeliveryPins {
        source_tip: &source_tip, task_refs: &task_refs_before, authorized,
        acceptance: recorded_acceptance,
        waiver_versions,
    };
    deliver_with_review_held(&git, &lock, &confirm, actor, decision, shown.as_ref(), Some(pins), began)
}

pub(super) fn acceptance_evidence(
    actor: &Actor, review: &str, checked: &[String], report: &gate::GateReport,
) -> Result<Value, DeliveryError> {
    policy::authorize(actor, &Change::LegacyDeliver).map_err(|error| invalid(error.to_string()))?;
    let supplied: BTreeSet<_> = checked.iter().map(String::as_str).collect();
    if supplied.len() != checked.len() || supplied != report.manual_requirements() {
        return Err(invalid("confirm exactly the manual requirements in this review"));
    }
    if !report.ready_for_human_acceptance() {
        return Err(DeliveryError::GateBlocked(Box::new(report.clone()), policy::Refusal(
            "the review still has requirements or decisions to resolve".into(),
        )));
    }
    let mut verdicts = panel_goal::gate_event(report)["requirements"].take();
    for (row, (id, _, check)) in verdicts.as_array_mut().expect("gate records requirement rows").iter_mut().zip(&report.requirements) {
        if supplied.contains(id.as_str()) {
            row["verdict"] = Value::String("human_checked".into());
        }
        if let Some(check) = check {
            row["check"] = serde_json::to_value(check).map_err(|error| invalid(error.to_string()))?;
        }
    }
    Ok(serde_json::json!({
        "reviewer": actor.label(),
        "actor_provenance": actor.provenance(),
        "review": review,
        "candidate_tree": report.candidate_tree,
        "checked": supplied,
        "verdicts": verdicts,
    }))
}

/// A delivery or undo target checked out by another worktree is refused with the folder that
/// owns it. The current project window may deliver into its own checkout; the publication path
/// installs that index and work tree under the writer lock.
fn ensure_delivery_checkout(git: &Git, reference: &str) -> Result<(), DeliveryError> {
    let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference);
    for entry in git.worktrees()? {
        if entry.branch.as_deref() == Some(reference)
            && !super::contribution::same_path(&entry.path, git.root())
        {
            return Err(DeliveryError::TargetOpenElsewhere {
                branch: branch.to_owned(),
                folder: entry.path.display().to_string(),
            });
        }
    }
    ensure_target_checkout(git, reference).map_err(Into::into)
}

pub(super) fn is_panel_destination(reference: &str) -> bool {
    reference.starts_with("refs/heads/") && !reference.starts_with("refs/heads/task/")
        && !reference.starts_with("refs/heads/work/")
}

/// Read and validate one frozen review by id, independently of any confirmation tuple.
///
/// The review file is a bounded regular file; its candidate ref, commit tree, parents and the
/// named item definition must all still match the recorded pins. This is the reader the gated
/// closure and delivery entry points use; the legacy [`Confirm`] path adds its own pins.
pub(super) fn read_frozen_review(
    git: &Git,
    item: &str,
    review_id: &str,
) -> Result<FrozenReview, DeliveryError> {
    format::safe_id(item).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    let review = read_review_record(git, review_id)?;
    if review.item.as_deref() != Some(item) {
        return Err(DeliveryError::Invalid(
            "confirmation does not match the frozen review; review the candidate again".into(),
        ));
    }
    let definition = format::Item::path(item);
    let bytes = git.blob(&review.commit, &definition)?
        .ok_or_else(|| DeliveryError::Invalid("the reviewed candidate does not contain the named work item".into()))?;
    let parsed = format::parse_item(&bytes).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    if parsed.id != item {
        return Err(DeliveryError::Invalid("the reviewed work item definition has a different id".into()));
    }
    Ok(review)
}

/// Where a frozen review's record is kept.
///
/// A frozen review belongs to the repository, not to one checkout: its candidate is a shared ref,
/// and the Assistant's window work freezes its reviews through the project's own checkout while a
/// person reads them from whichever design is open. An editing copy is a linked worktree with a
/// private Git directory of its own, so a record this checkout does not hold is looked for in the
/// repository's shared Git directory. The caller still checks that the file is a bounded regular
/// file and that its pins match.
pub(super) fn review_record_path(git: &Git, review_id: &str) -> Result<PathBuf, GitError> {
    let name = format!("{review_id}.json");
    let own = git.git_dir().join("intcad-work-items/reviews").join(&name);
    if std::fs::symlink_metadata(&own).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
        let shared = git.common_dir()?.join("intcad-work-items/reviews").join(&name);
        if shared != own {
            return Ok(shared);
        }
    }
    Ok(own)
}

/// Read and validate one app-issued frozen review record without binding it to an item.
///
/// The record is a bounded regular file; its candidate ref, commit tree and parents must still
/// match the recorded pins. Callers that know the item check that association themselves.
pub(super) fn read_review_record(
    git: &Git,
    review_id: &str,
) -> Result<FrozenReview, DeliveryError> {
    format::safe_id(review_id).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    let record = review_record_path(git, review_id)?;
    let open_error = |error: std::io::Error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            DeliveryError::MissingCandidate(review_id.to_string())
        } else {
            DeliveryError::Io(error.to_string())
        }
    };
    const MAX_REVIEW_BYTES: u64 = 64 * 1024;
    let info = std::fs::symlink_metadata(&record).map_err(open_error)?;
    let inbox = git.is_inbox_read();
    if !info.is_file() || info.len() > MAX_REVIEW_BYTES {
        if inbox && info.is_file() {
            return Err(GitError::ReadLimited.into());
        }
        return Err(DeliveryError::Invalid("expected a bounded regular frozen review file".into()));
    }
    let file = std::fs::File::open(&record).map_err(open_error)?;
    let mut bytes = Vec::new();
    file.take(MAX_REVIEW_BYTES + 1).read_to_end(&mut bytes).map_err(open_error)?;
    if bytes.len() as u64 > MAX_REVIEW_BYTES {
        return Err(if inbox { GitError::ReadLimited.into() }
            else { DeliveryError::Invalid("the frozen review exceeds its size limit".into()) });
    }
    let review: FrozenReview = serde_json::from_slice(&bytes).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    let reference = format!("refs/intcad/candidates/{review_id}");
    let mismatch = || DeliveryError::Invalid("confirmation does not match the frozen review; review the candidate again".into());
    let found = git.ref_target(&reference)?;
    if found.as_deref() != Some(review.commit.as_str()) {
        if !inbox { return Err(mismatch()); }
        return Err(DeliveryError::Stale { reference, expected: review.commit, found: found.unwrap_or_default() });
    }
    let tree = git.commit_tree(&review.commit)?;
    if tree != review.tree {
        if !inbox { return Err(mismatch()); }
        return Err(DeliveryError::Stale { reference: format!("{reference} tree"), expected: review.tree, found: tree });
    }
    let parents = git.parents(&review.commit)?;
    if parents != review.parents {
        if !inbox { return Err(mismatch()); }
        return Err(DeliveryError::Stale {
            reference: format!("{reference} parents"), expected: review.parents.join(" "), found: parents.join(" "),
        });
    }
    Ok(review)
}

fn read_review(git: &Git, confirm: &Confirm, target_ref: &str) -> Result<FrozenReview, DeliveryError> {
    let review = read_frozen_review(git, &confirm.item, &confirm.review)?;
    if !target_ref.starts_with("refs/heads/")
        || review.target_ref != target_ref || review.target != confirm.target
        || review.source != confirm.source
        || review.source_ref == target_ref || review.tree != confirm.candidate
        || review.parents.first() != Some(&confirm.target)
    {
        return Err(DeliveryError::Invalid("confirmation does not match the frozen review; review the candidate again".into()));
    }
    Ok(review)
}

/// Verified receipt contents on the first-parent history. Actor identity is not inferred.
pub fn history(root: &Path, item: &str, target_ref: &str, tip: &str) -> Result<History, DeliveryError> {
    format::safe_id(item).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    let git = Git::open(root)?;
    if !target_ref.starts_with("refs/heads/") || tip.is_empty() || tip.starts_with('-') {
        return Err(DeliveryError::Invalid("expected a history revision".into()));
    }
    git.text(&["check-ref-format", target_ref])?;
    let tip = git.resolve(&format!("{tip}^{{commit}}"))?;
    if git.is_inbox_read() {
        prepare_history_scan(&git, &tip)?;
    }
    history_at(&git, item, target_ref, &tip)
}

/// Read the receipt affected by the latest verified change on a captured target's first parent.
pub fn latest_receipt_for_tip(git: &Git, item: &str, target_ref: &str, tip: &str) -> Result<Option<Receipt>, DeliveryError> {
    format::safe_id(item).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    if !kinds::valid_delivery_target(target_ref)
        || !matches!(tip.len(), 40 | 64) || !tip.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(DeliveryError::Invalid("expected a pinned delivery target".into()));
    }
    let git = git.evidence_reads();
    prepare_history_scan(&git, tip)?;
    let (mut receipts, latest) = receipts_at(&git, item, target_ref, tip, true)?;
    Ok(latest.map(|index| receipts.swap_remove(index)))
}

/// Index event paths once per destination tip. The index only skips empty histories;
/// the receipt reader still verifies the original event and any undo.
pub fn inbox_history_items(git: &Git, tip: &str) -> Result<BTreeSet<String>, DeliveryError> {
    prepare_history_scan(git, tip)?;
    let directory = format!(".intcad/{}", format::ROOT);
    let paths = git.text(&[
        "log", "--first-parent", "--full-history", "-m", "--format=",
        "--name-only", "-z", tip, "--", &directory,
    ])?;
    let prefix = format!("{directory}/");
    Ok(paths.split('\0').filter_map(|path| {
        let path = path.trim_start_matches('\n');
        let (item, _) = path.strip_prefix(&prefix)?.split_once('/')?;
        format::event_id(path, item).map(|_| item.to_owned())
    }).collect())
}

#[cfg(test)]
#[test]
fn delivery_history_index_accepts_the_git_2_26_option_set() {
    use super::{format::Item, git::set_test_fail_command_after, test_support::scratch_repo};
    let root = scratch_repo();
    let git = Git::open(&root).unwrap().evidence_reads();
    let parent = git.resolve("HEAD").unwrap();
    let side = git.commit_object(&git.commit_tree(&parent).unwrap(), std::slice::from_ref(&parent), "Side branch").unwrap();
    let path = Item::event_path("indexed-goal", "receipt");
    let tree = git.tree_from(Some(&parent), &[(path, Some(b"{}".to_vec()))]).unwrap();
    let tip = git.commit_object(&tree, &[parent, side], "Indexed merge").unwrap();
    // The floor has -m and --first-parent, but none of the --diff-merges forms.
    set_test_fail_command_after("--diff-merges=first-parent", 0);
    assert!(inbox_history_items(&git, &tip).unwrap().contains("indexed-goal"));
}

pub(super) enum PanelHistoryResult {
    Verified(History),
    Stale,
    Incomplete,
    Limited,
}

/// The panel accepts an exact direct ref and full object ID from its snapshot;
/// unlike CLI history this never resolves a revision expression or follows a ref.
pub(super) fn panel_history(git: &Git, item: &str, target: &str, tip: &str) -> PanelHistoryResult {
    at_history_pin(git, target, tip, |git| history_at(git, item, target, tip))
}

fn at_history_pin(
    git: &Git, target: &str, tip: &str, scan: impl FnOnce(&Git) -> Result<History, DeliveryError>,
) -> PanelHistoryResult {
    use PanelHistoryResult::*;
    fn read_error(error: DeliveryError) -> PanelHistoryResult {
        if matches!(error, DeliveryError::Git(GitError::ReadLimited)) { Limited } else { Incomplete }
    }
    let matches = |git: &Git| -> Result<bool, GitError> {
        Ok(git.direct_history_branches(target)?.iter().any(|(name, object)| name == target && object == tip))
    };
    let read = git.bounded_history(false);
    match matches(&read) {
        Ok(false) => return Stale,
        Err(error) => return read_error(error.into()),
        Ok(true) => {}
    }
    let result = prepare_history_scan(&read, tip).and_then(|()| scan(&read));
    match matches(&git.bounded_history(true)) {
        Ok(false) => Stale,
        Err(error) => read_error(error.into()),
        Ok(true) => match result {
            Ok(history) => Verified(history),
            Err(error) => read_error(error),
        },
    }
}

fn prepare_history_scan(git: &Git, tip: &str) -> Result<(), DeliveryError> {
    let incomplete = || DeliveryError::Invalid("delivery history requires complete local Git objects".into());
    git.require_complete_local_objects().map_err(|error| match error {
        GitError::Repository(_) => incomplete(),
        other => other.into(),
    })?;
    if git.text(&["cat-file", "-t", tip])? != "commit" {
        return Err(incomplete());
    }
    // Probe the unfiltered walk first; limiting only path-matching commits is
    // not a bound when a long history has little or no Work Items activity.
    let count = git.text(&["rev-list", "--first-parent", "--max-count=2049", "--count", tip])?;
    if count.parse::<usize>().map_err(|_| incomplete())? > 2048 {
        return Err(GitError::ReadLimited.into());
    }
    Ok(())
}

fn history_tree_entry(entry: &str) -> Option<(&str, &str)> {
    let (meta, path) = entry.split_once('\t')?;
    let (mode_kind, oid) = meta.rsplit_once(' ')?;
    matches!(mode_kind, "100644 blob" | "100755 blob").then_some((oid, path))
}

fn history_at(git: &Git, item: &str, target_ref: &str, tip: &str) -> Result<History, DeliveryError> {
    let (receipts, _) = receipts_at(git, item, target_ref, tip, git.is_inbox_read())?;
    Ok(History { receipts })
}

fn receipts_at(git: &Git, item: &str, target_ref: &str, tip: &str, inbox: bool) -> Result<(Vec<Receipt>, Option<usize>), DeliveryError> {
    let dir = format::Item::event_dir(item);
    let commits = git.text(&["log", "--first-parent", "--full-history", "--reverse", "--format=%H", tip, "--", &dir])?;
    let mut receipts = Vec::new();
    let mut seen = BTreeSet::new();
    let mut decoded = BTreeMap::<String, Event>::new();
    for commit in commits.lines().filter(|commit| !commit.is_empty()) {
        let parents = git.parents(commit)?;
        let paths = if git.has_history_budget() {
            git.text(&["ls-tree", "-r", "-z", commit, "--", &dir])?
        } else {
            git.text(&["ls-tree", "-r", "-z", "--name-only", commit, "--", &dir])?
        };
        for entry in paths.split_terminator('\0') {
            let (blob, path) = if git.has_history_budget() {
                let Some((blob, path)) = history_tree_entry(entry) else {
                    if inbox && entry.split_once('\t').is_none_or(|(_, path)| format::event_id(path, item).is_some()) {
                        return Err(invalid("a delivery activity record is not a readable regular file"));
                    }
                    continue;
                };
                (Some(blob), path)
            } else {
                (None, entry)
            };
            if (!inbox && seen.contains(path)) || format::event_id(path, item).is_none() {
                continue;
            }
            let (event, original_bytes) = match (inbox, blob) {
                (true, Some(blob)) => (match decoded.entry(blob.to_owned()) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.get().clone(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        let event: Event = format::parse_event(&git.history_blob(blob)?)
                            .map_err(|error| invalid(error.to_string()))?;
                        entry.insert(event).clone()
                    }
                }, None),
                _ => {
                    let bytes = if let Some(blob) = blob {
                        git.history_blob(blob)?
                    } else {
                        let Some(bytes) = git.blob(commit, path)? else { continue };
                        bytes
                    };
                    let Ok(event) = format::parse_event(&bytes) else { continue };
                    (event, blob.is_none().then_some(bytes))
                }
            };
            if inbox && event.kind == "delivery"
                && ["item", "target_ref", "source", "target", "candidate"].iter().any(|key| event.extra.get(*key).and_then(Value::as_str).is_none())
            {
                return Err(invalid("the recorded delivery has unreadable receipt fields"));
            }
            if seen.contains(path) || event.kind != "delivery"
                || event.extra.get("item").and_then(Value::as_str) != Some(item)
                || event.extra.get("target_ref").and_then(Value::as_str) != Some(target_ref)
                || !verify_historical_receipt(git, commit, &parents, path, &event, inbox)?
            {
                continue;
            }
            seen.insert(path.to_string());
            let present = if let Some(blob) = blob {
                // Object IDs prove unchanged bytes without loading a newer payload
                // or interpreting an unreadable tree as a missing receipt.
                let entries = git.text(&["ls-tree", "-z", tip, "--", path])?;
                entries.split_terminator('\0').filter_map(history_tree_entry)
                    .any(|(object, entry)| entry == path && object == blob)
            } else {
                git.blob(tip, path)?.as_deref() == original_bytes.as_deref()
            };
            receipts.push(Receipt {
                event,
                path: path.to_string(),
                commit: commit.to_string(),
                present,
                undone: false,
                undo_change: None,
            });
        }
    }
    let latest = if receipts.is_empty() { None } else { read_undo_history(git, tip, &mut receipts, inbox)? };
    if inbox && latest.is_none() && !receipts.is_empty() {
        return Err(invalid("could not order verified receipts on the delivery history"));
    }
    Ok((receipts, latest))
}

fn read_undo_history(git: &Git, tip: &str, receipts: &mut [Receipt], inbox: bool) -> Result<Option<usize>, DeliveryError> {
    let log = git.text(&["log", "--first-parent", "--reverse", "--format=%H%x00%B%x00", tip])?;
    let mut effects: BTreeMap<String, (usize, bool)> = receipts.iter().enumerate()
        .map(|(index, receipt)| (receipt.commit.clone(), (index, false))).collect();
    let mut latest = None;
    let mut fields = log.split('\0');
    while let Some((commit, body)) = fields.next().zip(fields.next()) {
        let commit = commit.trim();
        if inbox && (commit.len() != tip.len() || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())) {
            return Err(invalid("could not decode the recorded undo history"));
        }
        if let Some(&(index, _)) = effects.get(commit) {
            latest = Some(index);
        }
        let Some(previous) = body.lines().find_map(|line| {
            line.strip_prefix("Work-Items-Reverts: ").or_else(|| {
                line.strip_prefix("This reverts commit ")
                    .and_then(|text| text.split_once(['.', ',']).map(|(object, _)| object))
            })
        }) else {
            continue;
        };
        let Some(&(index, prior)) = effects.get(previous) else { continue };
        if !has_inverse_delta(git, commit, previous)? {
            continue;
        }
        receipts[index].undone = !prior;
        receipts[index].undo_change = Some(commit.to_owned());
        effects.insert(commit.to_string(), (index, !prior));
        latest = Some(index);
    }
    Ok(latest)
}

/// A message is only a locator. Compare the recorded path, mode and object changes.
pub(super) fn has_inverse_delta(git: &Git, undo: &str, change: &str) -> Result<bool, DeliveryError> {
    let undo_parents = git.parents(undo)?;
    let change_parents = git.parents(change)?;
    let (Some(target), Some(mainline)) = (undo_parents.first(), change_parents.first()) else {
        return Ok(false);
    };
    let diff = |from: &str, to: &str| -> Result<Vec<u8>, DeliveryError> {
        let output = git.output(&["diff-tree", "-r", "-z", "--no-renames", "--no-abbrev", "--raw", from, to])?;
        if !output.status.success() {
            return Err(DeliveryError::Invalid("could not verify the undo's recorded tree change".into()));
        }
        Ok(output.stdout)
    };
    let expected = diff(change, mainline)?;
    let actual = diff(target, undo)?;
    if expected.is_empty() || actual.is_empty() {
        return Ok(false);
    }
    if actual == expected {
        return Ok(true);
    }
    // A clean text revert can preserve later edits to the same file. Replay just the inverse
    // three-way text merge and compare its output; do not invoke repository merge drivers.
    let expected = raw_delta_entries(&expected)?;
    let actual = raw_delta_entries(&actual)?;
    if actual.keys().any(|path| !expected.contains_key(path)) {
        return Ok(false);
    }
    for (path, inverse) in expected {
        let Some(&observed) = actual.get(path) else {
            // The revert can omit a path already at the mainline version
            // (including an already deleted path). Compare exact tree entries
            // instead of interpreting its absence from a diff as evidence.
            let Ok(path) = std::str::from_utf8(path) else { return Ok(false) };
            if git.tree_entry(target, path)? != git.tree_entry(mainline, path)? {
                return Ok(false);
            }
            continue;
        };
        if inverse == observed {
            continue;
        }
        let Some((mode, base, incoming)) = modified_blob_pair(inverse) else { return Ok(false) };
        let Some((current_mode, current, result)) = modified_blob_pair(observed) else { return Ok(false) };
        if mode != current_mode {
            return Ok(false);
        }
        let load = |object| -> Result<Vec<u8>, DeliveryError> {
            if git.has_history_budget() {
                return Ok(git.history_blob(object)?);
            }
            let output = git.output(&["cat-file", "blob", object])?;
            if !output.status.success() {
                return Err(DeliveryError::Invalid("could not load an undo verification blob".into()));
            }
            Ok(output.stdout)
        };
        if !matches_text_revert(git, [&load(current)?, &load(base)?, &load(incoming)?], &load(result)?)? {
            return Ok(false);
        }
    }
    Ok(true)
}

fn raw_delta_entries(bytes: &[u8]) -> Result<BTreeMap<&[u8], &[u8]>, DeliveryError> {
    let invalid = || DeliveryError::Invalid("could not parse the undo's recorded tree change".into());
    let mut fields = bytes.strip_suffix(b"\0").ok_or_else(invalid)?.split(|&byte| byte == 0);
    let mut entries = BTreeMap::new();
    while let Some(metadata) = fields.next() {
        let path = fields.next().ok_or_else(invalid)?;
        if !metadata.starts_with(b":") || path.is_empty() || entries.insert(path, metadata).is_some() {
            return Err(invalid());
        }
    }
    Ok(entries)
}

fn modified_blob_pair(metadata: &[u8]) -> Option<(&str, &str, &str)> {
    let mut fields = std::str::from_utf8(metadata).ok()?.strip_prefix(':')?.split(' ');
    let mode = fields.next()?;
    let (new_mode, old, new, status) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
    (matches!(mode, "100644" | "100755") && mode == new_mode && status == "M"
        && fields.next().is_none()).then_some((mode, old, new))
}

fn matches_text_revert(git: &Git, blobs: [&[u8]; 3], result: &[u8]) -> Result<bool, DeliveryError> {
    // Git's merge-file rejects a NUL in the first 8,000 bytes of any input.
    // Binary deltas can still be verified by exact equality above, but this
    // text-only fallback cannot prove a non-exact binary undo.
    const GIT_BINARY_PROBE: usize = 8_000;
    if git.has_history_budget() && blobs.iter().any(|bytes| bytes[..bytes.len().min(GIT_BINARY_PROBE)].contains(&0)) {
        return Ok(false);
    }
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            for name in ["current", "base", "incoming"] {
                let _ = std::fs::remove_file(self.0.join(name));
            }
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let temp = if git.has_history_budget() {
        // Text replay needs scratch files, but never inside the user's project,
        // its Git metadata, or a linked worktree's common Git directory.
        let canonical = |path: &Path| {
            std::fs::canonicalize(path)
                .map_err(|error| DeliveryError::Io(error.to_string()))
                .and_then(|real| crate::path::plain_path(&real).map_err(|error| DeliveryError::Io(error.to_string())))
        };
        let scratch = canonical(&std::env::temp_dir())?;
        let common = canonical(&git.root().join(git.text(&["rev-parse", "--git-common-dir"])?))?;
        if scratch.starts_with(git.root()) || scratch.starts_with(git.git_dir()) || scratch.starts_with(common) {
            return Err(DeliveryError::Invalid("undo verification requires a temporary directory outside the checkout".into()));
        }
        scratch
    } else {
        std::env::temp_dir()
    };
    let dir = temp.join(format!("intcad-undo-{}", format::new_id()));
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let builder = {
        use std::os::unix::fs::DirBuilderExt;
        let mut builder = builder;
        builder.mode(0o700);
        builder
    };
    builder.create(&dir).map_err(|error| DeliveryError::Io(error.to_string()))?;
    let scratch = Scratch(dir);
    let files = ["current", "base", "incoming"].map(|name| scratch.0.join(name));
    for (file, bytes) in files.iter().zip(blobs) {
        std::fs::write(file, bytes).map_err(|error| DeliveryError::Io(error.to_string()))?;
    }
    let [current, base, incoming] = files.each_ref().map(|file| file.as_os_str());
    use std::ffi::OsStr;
    let output = git.output(&[OsStr::new("merge-file"), OsStr::new("--stdout"), OsStr::new("--"), current, base, incoming])?;
    if git.has_history_budget() && ((git.is_inbox_read() && !output.stderr.is_empty()) || !matches!(output.status.code(), Some(0..=127))) {
        return Err(DeliveryError::Invalid("could not replay the recorded undo's text changes".into()));
    }
    Ok(output.status.success() && output.stdout == result)
}

fn verify_historical_receipt(git: &Git, commit: &str, parents: &[String], path: &str, event: &Event, inbox: bool) -> Result<bool, DeliveryError> {
    let field = |name| event.extra.get(name).and_then(Value::as_str);
    let (Some(target), Some(source), Some(candidate), Some(reference)) =
        (field("target"), field("source"), field("candidate"), field("target_ref"))
    else {
        return Ok(false);
    };
    let valid_id = |id: &str| matches!(id.len(), 40 | 64) && id.bytes().all(|byte| byte.is_ascii_hexdigit())
        && (!git.has_history_budget() || id.len() == commit.len());
    if !reference.starts_with("refs/heads/") || !valid_id(source) || !valid_id(candidate) || (inbox && !valid_id(target)) {
        return if inbox { Err(invalid("the recorded delivery has invalid receipt pins")) } else { Ok(false) };
    }
    if parents.first().map(String::as_str) != Some(target) {
        return Ok(false);
    }
    if git.has_history_budget() {
        if git.text(&["cat-file", "-t", candidate])? != "tree" || git.text(&["cat-file", "-t", source])? != "commit" {
            return if inbox { Err(invalid("the recorded delivery pins the wrong object kinds")) } else { Ok(false) };
        }
    } else if git.object_kind(candidate)?.as_deref() != Some("tree") {
        return Ok(false);
    }
    match parents {
        [_, second] if second == source => {}
        [first] => {
            let status = git.output(&["merge-base", "--is-ancestor", source, first])?.status;
            if !status.success() {
                if git.has_history_budget() && status.code() != Some(1) {
                    return Err(DeliveryError::Invalid("could not verify the delivery source's ancestry".into()));
                }
                return Ok(false);
            }
        }
        _ => return Ok(false),
    }
    let tree = git.commit_tree(commit)?;
    let diff = git.output(&["diff-tree", "-r", "-z", "--no-renames", "--name-status", candidate, &tree])?;
    if git.has_history_budget() && !diff.status.success() {
        return Err(DeliveryError::Invalid("could not verify the delivery tree delta".into()));
    }
    Ok(diff.status.success() && diff.stdout == format!("A\0{path}\0").as_bytes())
}

/// Add a revert of `commit` to the target ref, using the named mainline for a merge.
pub fn revert(
    root: &Path,
    actor: &Actor,
    target_ref: &str,
    commit: &str,
    mainline: Option<u32>,
) -> Result<String, DeliveryError> {
    policy::authorize(actor, &Change::UndoDelivery)
        .map_err(|refusal| DeliveryError::Invalid(refusal.to_string()))?;
    let git = Git::open(root)?;
    let _lock = Lock::acquire(&git)?;
    let unsafe_configuration = git.unsafe_configuration()?;
    if !unsafe_configuration.is_empty() {
        return Err(DeliveryError::Invalid(format!(
            "the repository configures {}; undo is disabled until it is trusted",
            unsafe_configuration.join("; ")
        )));
    }
    git.require_identity()?;
    let target_ref = full_ref(&git, target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{target_ref}` does not exist")))?;
    ensure_delivery_checkout(&git, &target_ref)?;
    let tip = git
        .ref_target(&target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{target_ref}` does not exist")))?;
    if current_ref(&git, &target_ref) {
        super::action::require_checkout_idle(&git, super::action::CheckoutAdmission::HoldingLock)?;
        super::action::require_publication_base(&git, &target_ref, &tip)?;
    }
    if commit.is_empty() || commit.starts_with('-') {
        return Err(DeliveryError::Invalid("expected a revision to undo".into()));
    }
    let commit = git.resolve(&format!("{commit}^{{commit}}"))?;
    let scratch = RevertWorktree::create(&git, &tip)?;
    let worktree = scratch.path.as_path();
    let mut args: Vec<String> = vec!["revert".into(), "--no-commit".into()];
    if let Some(mainline) = mainline {
        args.push("-m".into());
        args.push(mainline.to_string());
    }
    args.push(commit.clone());
    let output = run_in(
        worktree,
        &args.iter().map(String::as_str).collect::<Vec<_>>(),
    )?;
    if !output.status.success() {
        let conflicts = conflict_paths(worktree)?;
        if !conflicts.is_empty() {
            return Err(DeliveryError::Unresolved(conflicts));
        }
        return Err(DeliveryError::Git(GitError::Failed {
            command: "revert".into(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    let tree = run_text(worktree, &["write-tree"])?;
    let message = format!("Work Items: undo {commit} on {target_ref}\n\nWork-Items-Reverts: {commit}\n");
    let message = super::actor::append_trailers(&message, actor);
    let new_commit = git.commit_object(&tree, std::slice::from_ref(&tip), &message)?;
    publish_target(&git, RefUpdate {
        name: target_ref,
        new: new_commit.clone(),
        old: tip,
    }, &[])?;
    Ok(new_commit)
}

/// Remove only the disposable checkout created by this revert, including on early return.
struct RevertWorktree<'a> {
    git: &'a Git,
    path: PathBuf,
}

impl<'a> RevertWorktree<'a> {
    fn create(git: &'a Git, tip: &str) -> Result<Self, GitError> {
        let path = git.private("worktrees")?.join(format::new_id());
        git.worktree_add(&path, tip)?;
        Ok(Self { git, path })
    }
}

impl Drop for RevertWorktree<'_> {
    fn drop(&mut self) {
        let _ = self.git.worktree_remove(&self.path);
    }
}

/// Restore selected paths from a revision onto the target, without touching other paths.
pub fn restore(
    root: &Path,
    actor: &Actor,
    target_ref: &str,
    revision: &str,
    paths: &[String],
    message: &str,
) -> Result<super::action::ActionResult, DeliveryError> {
    policy::authorize(actor, &Change::RestoreFile)
        .map_err(|refusal| DeliveryError::Invalid(refusal.to_string()))?;
    let message = super::actor::attributed_message(message, actor)
        .map_err(|error| DeliveryError::Invalid(error.into()))?;
    let git = Git::open(root)?;
    let _lock = Lock::acquire(&git)?;
    git.require_identity()?;
    let target_ref = full_ref(&git, target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{target_ref}` does not exist")))?;
    ensure_delivery_checkout(&git, &target_ref)?;
    if current_ref(&git, &target_ref) {
        super::action::require_checkout_idle(&git, super::action::CheckoutAdmission::HoldingLock)?;
    }
    let tip = git
        .ref_target(&target_ref)?
        .ok_or_else(|| DeliveryError::Invalid(format!("`{target_ref}` does not exist")))?;
    for path in paths {
        safe_path(path).map_err(|error| DeliveryError::Invalid(error.to_string()))?;
    }
    let tree = git.restore_tree(&tip, revision, paths)?;
    if tree == git.commit_tree(&tip)? {
        return Ok(super::action::ActionResult {
            commit: tip,
            tree,
            paths: paths.to_vec(),
            recorded: false,
        });
    }
    let commit = git.commit_object(&tree, std::slice::from_ref(&tip), &message)?;
    publish_target(&git, RefUpdate {
        name: target_ref,
        new: commit.clone(),
        old: tip,
    }, &[])?;
    Ok(super::action::ActionResult {
        commit,
        tree,
        paths: paths.to_vec(),
        recorded: true,
    })
}

struct ItemEvent;
impl ItemEvent {
    fn delivery_path(item: &str, event: &str) -> String {
        format::Item::event_path(item, event)
    }
}

fn run_in(directory: &Path, args: &[&str]) -> Result<std::process::Output, DeliveryError> {
    crate::path::git_command_in(directory)
        .map_err(|error| DeliveryError::Io(error.to_string()))?
        .args(["-c", "core.quotepath=false", "--no-pager"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|error| DeliveryError::Io(format!("could not run `git`: {error}")))
}

fn run_text(directory: &Path, args: &[&str]) -> Result<String, DeliveryError> {
    let output = run_in(directory, args)?;
    if !output.status.success() {
        return Err(DeliveryError::Git(GitError::Failed {
            command: args.join(" "),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string())
}

fn full_ref(git: &Git, name: &str) -> Result<Option<String>, DeliveryError> {
    for candidate in [name.to_string(), format!("refs/heads/{name}"), format!("refs/remotes/{name}")] {
        if git.ref_target(&candidate)?.is_some() { return Ok(Some(candidate)); }
    }
    Ok(None)
}

fn conflict_paths(worktree: &Path) -> Result<Vec<String>, DeliveryError> {
    let output = run_in(worktree, &["diff", "--name-only", "--diff-filter=U", "-z"])?;
    if !output.status.success() {
        return Err(DeliveryError::Git(GitError::Failed {
            command: "diff --diff-filter=U".into(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .split_terminator('\0')
        .map(str::to_string)
        .collect())
}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static BEFORE_DELIVERY_PUBLICATION: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    static BEFORE_DELIVERY_OBJECTS: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
    /// Run once after a delivery's receipt tree is verified and before its commit. Test-only.
    static BEFORE_DELIVERY_COMMIT: std::cell::RefCell<Option<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Run once, immediately before a delivery writes its first object. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_delivery_objects(hook: Box<dyn FnOnce()>) {
    BEFORE_DELIVERY_OBJECTS.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn before_delivery_objects() {
    let hook = BEFORE_DELIVERY_OBJECTS.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

/// Run once, immediately before a delivery creates its commit. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_delivery_commit(hook: Box<dyn FnOnce()>) {
    BEFORE_DELIVERY_COMMIT.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn before_delivery_commit() {
    let hook = BEFORE_DELIVERY_COMMIT.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

/// Host tests: the deliveries whose next publication answer is lost after the ref update.
#[cfg(any(test, feature = "test-support"))]
static TEST_AFTER_DELIVERY_REF: std::sync::Mutex<std::collections::BTreeSet<std::path::PathBuf>> =
    std::sync::Mutex::new(std::collections::BTreeSet::new());

/// Host tests: fail the next delivery at `root` after its ref update.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_after_delivery_ref(root: &Path) {
    TEST_AFTER_DELIVERY_REF.lock().unwrap().insert(root.to_path_buf());
}

#[cfg(any(test, feature = "test-support"))]
fn take_test_after_delivery_ref(root: &Path) -> bool {
    TEST_AFTER_DELIVERY_REF.lock().unwrap().remove(root)
}

/// Run once, immediately before a delivery's publication transaction. Test-only.
#[cfg(any(test, feature = "test-support"))]
pub fn set_test_before_delivery_publication(hook: Box<dyn FnOnce()>) {
    BEFORE_DELIVERY_PUBLICATION.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(any(test, feature = "test-support"))]
fn before_delivery_publication() {
    let hook = BEFORE_DELIVERY_PUBLICATION.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

#[cfg(test)]
mod panel_history_tests {
    use super::*;

    #[test]
    fn panel_history_checks_the_same_direct_pin_again_after_scanning() {
        let root = crate::work_items::test_support::scratch_repo();
        let git = Git::open(&root).unwrap();
        let target = "refs/heads/release";
        let tip = git.resolve("HEAD").unwrap();
        git.text(&["update-ref", target, &tip]).unwrap();
        let result = at_history_pin(&git, target, &tip, |scan_git| {
            let history = history_at(scan_git, "item", target, &tip)?;
            git.text(&["update-ref", "-d", target, &tip]).unwrap();
            Ok(history)
        });
        assert!(matches!(result, PanelHistoryResult::Stale));
    }
}

#[cfg(test)]
mod delivery_tests {
    use super::*;
    use crate::work_items::{Item, Recovery, WorkItems, integrate, recover, test_support::Temp};

    fn actor() -> Actor {
        Actor::human("alice").unwrap()
    }

    fn fixture() -> (Temp, PathBuf, Git, Confirm) {
        let parent = Temp::new("deliver-checked-out");
        let created = crate::project::create(&parent, "project", "Box").unwrap();
        let root = created.project.root().to_path_buf();
        let run = |args: &[&str]| {
            let output = std::process::Command::new("git").current_dir(&root).args(args)
                .env("LC_ALL", "C").output().unwrap();
            assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
        };
        run(&["init", "-q", "-b", "main", "."]);
        run(&["config", "user.name", "IntCAD Test"]);
        run(&["config", "user.email", "test@example.invalid"]);
        run(&["config", "gc.auto", "0"]);
        run(&["config", "maintenance.auto", "false"]);
        let git = Git::open(&root).unwrap();
        git.text(&["add", "-A"]).unwrap();
        git.text(&["commit", "-qm", "project baseline"]).unwrap();
        let base = git.resolve("HEAD").unwrap();
        let item = format::new_id();
        let definition = Item::new(item.clone(), "ticket", "Deliver the bracket".into());
        let mut changed = solidcraft_engine::Session::default();
        changed.execute("solid.box", &serde_json::json!({"length": 10, "width": 6, "height": 2})).unwrap();
        let design = solidcraft_engine::io::write_design(&changed.doc);
        let tree = git.tree_from(Some(&base), &[
            (Item::path(&item), Some(format::item_bytes(&definition).unwrap())),
            ("Box.sc".into(), Some(design)),
        ]).unwrap();
        let source = git.commit_object(&tree, &[base.clone()], "task change\n").unwrap();
        let reference = WorkItems::task_ref_for(&item);
        git.text(&["update-ref", &reference, &source]).unwrap();
        let candidate = integrate::Integration::start(&root, &reference, "main").unwrap()
            .finish_review(Some(&item), &actor(), "review\n").unwrap();
        let confirm = Confirm {
            item, source, target_ref: "refs/heads/main".into(), target: base,
            candidate: candidate.tree, review: candidate.review,
        };
        (parent, root, git, confirm)
    }

    #[test]
    fn foundation_delivery_history_accepts_a_legacy_encoded_commit_body() {
        let (_parent, root, git, confirm) = fixture();
        let delivery = deliver(&root, &confirm, &actor(), "approved").unwrap();
        let output = git.output_stdin(
            &["-c", "i18n.commitEncoding=ISO-8859-1", "commit-tree", &delivery.tree, "-p", &delivery.commit, "-F", "-"],
            b"Caf\xe9 notes\n",
        ).unwrap();
        assert!(output.status.success(), "{output:?}");
        let tip = String::from_utf8(output.stdout).unwrap().trim().to_owned();
        git.text(&["config", "i18n.logOutputEncoding", "ISO-8859-1"]).unwrap();
        git.text(&["update-ref", &confirm.target_ref, &tip]).unwrap();
        let body = git.output(&["log", "-1", "--format=%B", &tip]).unwrap();
        assert!(body.status.success() && std::str::from_utf8(&body.stdout).is_err(), "{body:?}");
        let result = panel_history(&git, &confirm.item, &confirm.target_ref, &tip);
        assert!(matches!(result, PanelHistoryResult::Verified(history) if history.receipts.len() == 1));
    }

    #[test]
    fn foundation_delivery_history_accepts_an_ordinary_git_warning() {
        let (_parent, root, git, confirm) = fixture();
        let delivery = deliver(&root, &confirm, &actor(), "approved").unwrap();
        git.text(&["update-ref", &format!("refs/tags/{}", delivery.commit), &delivery.commit]).unwrap();
        let log = git.output(&["log", "-1", "--format=%B", &delivery.commit]).unwrap();
        assert!(log.status.success() && String::from_utf8_lossy(&log.stderr).contains("ambiguous"), "{log:?}");
        // Read the same exact receipt through the bounded foundation reader. The panel's
        // stricter ref picker independently rejects ambiguous presentation names.
        let history = history_at(&git.evidence_reads(), &confirm.item, &confirm.target_ref, &delivery.commit).unwrap();
        assert_eq!(history.receipts.len(), 1);
    }

    #[test]
    fn an_undone_delivery_refuses_a_new_review_without_a_candidate() {
        let (_parent, root, git, confirm) = fixture();
        let delivery = deliver(&root, &confirm, &Actor::human("reported-actor").unwrap(), "approved").unwrap();
        let undo = revert(&root, &actor(), "refs/heads/main", &delivery.commit, Some(1)).unwrap();
        let candidates = git.refs(&["refs/intcad/candidates"]).unwrap();
        let task = WorkItems::task_ref_for(&confirm.item);

        let mut integration = integrate::Integration::start(&root, &task, "main").unwrap();
        let error = integration.finish_review(Some(&confirm.item), &actor(), "review\n").unwrap_err();
        assert_eq!(
            crate::work_items::Situation::from(&error).code(),
            "delivery_undone",
            "{error:?}"
        );
        assert!(error.to_string().contains("delivery was undone"), "{error}");
        assert_eq!(git.refs(&["refs/intcad/candidates"]).unwrap(), candidates, "the refused review wrote a candidate");
        assert_eq!(git.resolve("refs/heads/main").unwrap(), undo, "the refused review moved the target");
        integration.cancel().unwrap();

        // Changing the task makes the journey work again: its definition now differs from the
        // undone delivery's base, so the comparison can restore it from the task and deliver.
        let definition_path = Item::path(&confirm.item);
        let bytes = git.blob(&task, &definition_path).unwrap().unwrap();
        let mut changed_item = format::parse_item(&bytes).unwrap();
        changed_item.title = "Changed after the undo".into();
        let definition_tree = git.tree_from(Some(task.as_str()), &[(
            definition_path.clone(),
            Some(format::item_bytes(&changed_item).unwrap()),
        )]).unwrap();
        let definition_commit = git.commit_object(&definition_tree, &[task.clone()], "change the task\n").unwrap();
        let mut changed = solidcraft_engine::Session::default();
        changed.execute("solid.box", &serde_json::json!({"length": 8, "width": 5, "height": 2})).unwrap();
        let design = solidcraft_engine::io::write_design(&changed.doc);
        let tree = git.tree_from(Some(definition_commit.as_str()), &[("Box.sc".into(), Some(design))]).unwrap();
        let source = git.commit_object(&tree, &[definition_commit], "change the design\n").unwrap();
        git.text(&["update-ref", &task, &source]).unwrap();

        let mut integration = integrate::Integration::start(&root, &task, "main").unwrap();
        assert!(
            integration.conflicts().unwrap().iter().any(|conflict| conflict.path == definition_path),
            "changing the definition after an undo is a modify/delete conflict"
        );
        integration.resolve(&definition_path, integrate::Choice::Incoming).unwrap();
        integration.resolve("Box.sc", integrate::Choice::Incoming).unwrap();
        let candidate = integration.finish_review(Some(&confirm.item), &actor(), "review\n").unwrap();
        assert!(
            git.tree_entry(&candidate.commit, &definition_path).unwrap().is_some(),
            "the changed task carries its definition into the new candidate"
        );
        drop(integration);
        let again = deliver(&root, &Confirm {
            item: confirm.item.clone(),
            source,
            target_ref: "refs/heads/main".into(),
            target: undo,
            candidate: candidate.tree,
            review: candidate.review,
        }, &Actor::human("reported-actor").unwrap(), "approved").unwrap();
        assert_ne!(again.commit, delivery.commit, "the changed task delivered again");
    }

    #[test]
    fn a_frozen_review_confirmed_after_an_undo_takes_the_direct_refusal() {
        let (_parent, root, git, confirm) = fixture();
        let delivery = deliver(&root, &confirm, &Actor::human("reported-actor").unwrap(), "approved").unwrap();
        let undo = revert(&root, &actor(), "refs/heads/main", &delivery.commit, Some(1)).unwrap();
        let review = format::new_id();
        let candidate = confirm.candidate.clone();
        let redo = git.commit_object(&candidate, &[undo.clone()], "re-delivery candidate\n").unwrap();
        git.text(&["update-ref", &format!("refs/intcad/candidates/{review}"), &redo]).unwrap();
        let frozen = integrate::FrozenReview {
            item: Some(confirm.item.clone()),
            source_ref: WorkItems::task_ref_for(&confirm.item),
            source: confirm.source.clone(),
            target_ref: "refs/heads/main".into(),
            target: undo.clone(),
            commit: redo,
            tree: candidate.clone(),
            parents: vec![undo.clone()],
        };
        let reviews = git.private("reviews").unwrap();
        std::fs::write(reviews.join(format!("{review}.json")), serde_json::to_vec(&frozen).unwrap()).unwrap();
        let error = deliver(&root, &Confirm {
            review,
            item: confirm.item,
            source: confirm.source,
            target_ref: "refs/heads/main".into(),
            target: undo.clone(),
            candidate,
        }, &Actor::human("reported-actor").unwrap(), "approved").unwrap_err();
        assert!(matches!(error, DeliveryError::Undone { .. }), "the direct path lost its typed refusal: {error:?}");
        assert_eq!(git.resolve("refs/heads/main").unwrap(), undo, "the refused confirmation moved the target");
    }

    #[test]
    fn checkout_admission_blocks_delivery_undo_and_restore_during_a_clean_merge() {
        use super::super::action::tests::without_checkout_writes;
        let (_parent, root, git, confirm) = fixture();
        let merge = git.git_dir().join("MERGE_HEAD");
        let refuse_during_merge = |write: &dyn Fn() -> DeliveryError| {
            assert!(git.blocking_status().unwrap().is_empty());
            std::fs::write(&merge, format!("{}\n", git.resolve("HEAD").unwrap())).unwrap();
            without_checkout_writes(&git, || assert!(matches!(write(), DeliveryError::Git(GitError::UnfinishedChanges(_)))));
            std::fs::remove_file(&merge).unwrap();
        };
        refuse_during_merge(&|| deliver(&root, &confirm, &Actor::human("reported-actor").unwrap(), "approved").unwrap_err());
        let delivered = deliver(&root, &confirm, &Actor::human("reported-actor").unwrap(), "approved").unwrap();
        refuse_during_merge(&|| revert(&root, &actor(), &confirm.target_ref, &delivered.commit, Some(1)).unwrap_err());
        let undone = revert(&root, &actor(), &confirm.target_ref, &delivered.commit, Some(1)).unwrap();
        assert_ne!(undone, delivered.commit);
        let paths = ["Box.sc".into()];
        refuse_during_merge(&|| restore(&root, &actor(), &confirm.target_ref, &delivered.commit, &paths, "Restore Box").unwrap_err());
        assert!(restore(&root, &actor(), &confirm.target_ref, &delivered.commit, &paths, "Restore Box").unwrap().recorded);
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn windows_unsafe_name_in_a_task_cannot_be_delivered_to_an_unchecked_target() {
        let (_owner, root, git, mut confirm) = fixture();
        let task = WorkItems::task_ref_for(&confirm.item);
        let path = "a:b.sc";
        let tree = git.tree_from(Some(&confirm.source), &[(path.into(), Some(b"legacy bytes".to_vec()))]).unwrap();
        confirm.source = git.commit_object(&tree, &[confirm.source.clone()], "old task path").unwrap();
        git.text(&["update-ref", &task, &confirm.source]).unwrap();
        confirm.target_ref = "refs/heads/release".into();
        git.text(&["update-ref", &confirm.target_ref, &confirm.target]).unwrap();
        let candidate = integrate::Integration::start(&root, &task, "release").unwrap()
            .finish_review(Some(&confirm.item), &actor(), "legacy path review").unwrap();
        confirm.candidate = candidate.tree;
        confirm.review = candidate.review;
        super::super::action::tests::without_checkout_writes(&git, || {
            let result = deliver(&root, &confirm, &Actor::human("owner").unwrap(), "approved");
            assert!(matches!(&result, Err(DeliveryError::Invalid(message)) if message.contains(path)), "{result:?}");
        });
    }

    #[test]
    fn a_checked_out_delivery_refuses_saved_changes_without_publishing() {
        let (_parent, root, git, confirm) = fixture();
        let base = git.resolve("refs/heads/main").unwrap();
        let mut changed = solidcraft_engine::Session::default();
        changed.execute("solid.box", &serde_json::json!({"length": 9, "width": 4, "height": 3})).unwrap();
        std::fs::write(root.join("Box.sc"), solidcraft_engine::io::write_design(&changed.doc)).unwrap();

        let error = deliver(&root, &confirm, &Actor::human("reported-actor").unwrap(), "approved").unwrap_err();
        let situation = crate::work_items::Situation::from(&error);
        assert_eq!(situation.code(), "unrecorded_changes", "{error:?}");
        assert_eq!(situation.summary().0, "The project has saved changes that are not recorded yet.");
        assert_eq!(situation.next().0, "Use Record now to record the saved changes, then try again.");
        assert_eq!(git.resolve("refs/heads/main").unwrap(), base, "the refused delivery moved the target");
    }

    #[test]
    #[ignore = "launched by delivery_recovery_at_each_checked_out_publication_step"]
    fn checked_out_delivery_crash_child() {
        let env = |name: &str| std::env::var(name).unwrap();
        let confirm = Confirm {
            item: env("INTCAD_TEST_DELIVERY_ITEM"),
            source: env("INTCAD_TEST_DELIVERY_SOURCE"),
            target_ref: env("INTCAD_TEST_DELIVERY_TARGET_REF"),
            target: env("INTCAD_TEST_DELIVERY_TARGET"),
            candidate: env("INTCAD_TEST_DELIVERY_CANDIDATE"),
            review: env("INTCAD_TEST_DELIVERY_REVIEW"),
        };
        deliver_with_review(std::path::Path::new(&env("INTCAD_TEST_ACTION_ROOT")), &confirm, &Actor::human("reported-actor").unwrap(), "approved", None, |_| {}).unwrap();
    }

    #[test]
    fn delivery_recovery_at_each_checked_out_publication_step() {
        for (stop, guard_failed) in [
            ("delivery-commit", false), ("publication-journal", false),
            ("publication-checkout", false), ("publication-checkout-guard", true),
            ("publication-ref", false), ("publication-retire", false),
        ] {
            let (_parent, root, git, confirm) = fixture();
            let base = git.resolve("refs/heads/main").unwrap();
            let delivered = git.blob(&confirm.candidate, "Box.sc").unwrap().unwrap();
            let checkpoint = stop.strip_suffix("-guard").unwrap_or(stop);
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "work_items::deliver::delivery_tests::checked_out_delivery_crash_child"])
                .env("INTCAD_TEST_ACTION_ROOT", &root)
                .env("INTCAD_TEST_ACTION_STOP", checkpoint)
                .env("INTCAD_TEST_DELIVERY_ITEM", &confirm.item)
                .env("INTCAD_TEST_DELIVERY_SOURCE", &confirm.source)
                .env("INTCAD_TEST_DELIVERY_TARGET_REF", &confirm.target_ref)
                .env("INTCAD_TEST_DELIVERY_TARGET", &confirm.target)
                .env("INTCAD_TEST_DELIVERY_CANDIDATE", &confirm.candidate)
                .env("INTCAD_TEST_DELIVERY_REVIEW", &confirm.review)
                .status().unwrap();
            assert_eq!(status.code(), Some(77), "{stop}");
            if guard_failed {
                // Move the source after the journal was written; finishing would publish a
                // candidate whose source guard no longer holds, so recovery must restore.
                git.text(&["update-ref", &WorkItems::task_ref_for(&confirm.item), &base]).unwrap();
            }
            let consistent = |git: &Git| git.status().unwrap().iter()
                .all(|entry| entry.code.as_bytes().get(1) == Some(&b' '));
            assert!(consistent(&git), "{stop}: index and work tree must agree");
            let outcomes = recover(&git).unwrap();
            match stop {
                "delivery-commit" => {
                    assert!(outcomes.is_empty(), "{stop}: {outcomes:?}");
                    assert_eq!(git.resolve("refs/heads/main").unwrap(), base);
                    assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), created_design(&root));
                }
                "publication-journal" => {
                    assert!(matches!(outcomes.as_slice(), [Recovery::OriginalIntact { .. }]), "{stop}: {outcomes:?}");
                    assert_eq!(git.resolve("refs/heads/main").unwrap(), base);
                    assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), created_design(&root));
                }
                "publication-checkout" => {
                    let [Recovery::PublicationRestored { paths, .. }] = outcomes.as_slice() else { panic!("{stop}: {outcomes:?}") };
                    assert!(paths.iter().any(|path| path == "Box.sc"), "{stop}: {paths:?}");
                    assert_eq!(git.resolve("refs/heads/main").unwrap(), base, "{stop}: an unmoved target is not advanced");
                    assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), created_design(&root));
                }
                "publication-checkout-guard" => {
                    let [Recovery::PublicationRestored { paths, .. }] = outcomes.as_slice() else { panic!("{stop}: {outcomes:?}") };
                    assert!(paths.iter().any(|path| path == "Box.sc"), "{stop}: {paths:?}");
                    assert_eq!(git.resolve("refs/heads/main").unwrap(), base);
                    assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), created_design(&root));
                }
                "publication-ref" | "publication-retire" => {
                    let [Recovery::PublicationCompleted { paths, .. }] = outcomes.as_slice() else { panic!("{stop}: {outcomes:?}") };
                    assert!(paths.iter().any(|path| path == "Box.sc"), "{stop}: {paths:?}");
                    assert_ne!(git.resolve("refs/heads/main").unwrap(), base);
                    assert_eq!(std::fs::read(root.join("Box.sc")).unwrap(), delivered);
                }
                _ => unreachable!(),
            }
            assert!(consistent(&git), "{stop}: recovery leaves a consistent checkout");
        }
    }

    #[test]
    fn the_legacy_delivery_path_records_only_an_approved_decision() {
        let (_parent, root, _git, confirm) = fixture();
        let error = deliver(&root, &confirm, &actor(), "evidence").unwrap_err();
        assert_eq!(
            error.to_string(),
            "delivery records only an approved decision; an agent delivers a goal with evidence"
        );
        let delivery = deliver(&root, &confirm, &actor(), "approved").unwrap();
        assert!(!delivery.commit.is_empty());
    }

    #[test]
    #[ignore = "launched by formal_delivery_waits_for_an_archived_undo"]
    fn archived_undo_child() {
        let root = PathBuf::from(std::env::var_os("INTCAD_TEST_ACTION_ROOT").unwrap());
        let commit = std::env::var("INTCAD_TEST_DELIVERY_TARGET").unwrap();
        revert(&root, &actor(), "main", &commit, Some(1)).unwrap();
    }

    #[test]
    fn formal_delivery_waits_for_an_archived_undo() {
        use crate::project::tickets::{Host, Person};
        use crate::work_items::{Situation, action, panel::Panel};

        let (_parent, root, git, mut confirm) = fixture();
        let delivered = deliver(&root, &confirm, &Actor::human("owner").unwrap(), "approved").unwrap();
        let task = WorkItems::task_ref_for(&confirm.item);
        let tree = git.tree_from(Some(&confirm.source), &[("new.txt".into(), Some(b"new task change\n".to_vec()))]).unwrap();
        let source = git.commit_object(&tree, std::slice::from_ref(&confirm.source), "new task change").unwrap();
        git.text(&["update-ref", &task, &source]).unwrap();
        let candidate = integrate::Integration::start(&root, &task, "main").unwrap()
            .finish_review(Some(&confirm.item), &actor(), "a separate review").unwrap();
        confirm.source = source;
        confirm.target = delivered.commit.clone();
        confirm.candidate = candidate.tree;
        confirm.review = candidate.review;
        let frozen = read_review(&git, &confirm, &confirm.target_ref).unwrap();

        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--ignored", "--exact", "work_items::deliver::delivery_tests::archived_undo_child"])
            .env("INTCAD_TEST_ACTION_ROOT", &root)
            .env("INTCAD_TEST_ACTION_STOP", "publication-checkout")
            .env("INTCAD_TEST_DELIVERY_TARGET", &delivered.commit)
            .status().unwrap();
        assert_eq!(status.code(), Some(77));
        std::fs::write(root.join("Box.sc"), b"outside edit while undo was interrupted\n").unwrap();
        let outcomes = recover(&git).unwrap();
        let [Recovery::Manual { action: archive, .. }] = outcomes.as_slice() else { panic!("{outcomes:?}") };
        git.text_without_hooks(&["read-tree", "--reset", "-u", &delivered.commit]).unwrap();
        assert!(git.blocking_status().unwrap().is_empty());
        assert!(recover(&git).unwrap().is_empty(), "the archive alone still holds the target");
        assert!(matches!(action::discard_publication_archive(&git, archive, false, || Ok(())).unwrap(),
            action::DiscardOutcome::ConfirmationRequired { .. }));

        let host = Host { enabled: true, account: Some(Person { account: "owner".into(), name: "Owner".into() }), ..Host::default() };
        let mut panel = Panel::default();
        panel.observe(Some(&root));
        let context = panel.context();
        assert!(panel.open(&context, &confirm.item));
        let open = panel.start_delivery(&host, &context, &confirm.target_ref, &confirm.target);
        let publish = deliver_panel(&root, &confirm, &frozen, &Actor::human("owner").unwrap());
        assert!(
            matches!(&open, Err(error) if error.situation() == Situation::Interrupted)
                && matches!(&publish, Err(failure) if failure.proposal.is_none()
                    && Situation::from(&failure.error) == Situation::Interrupted),
            "review admitted: {}; publication admitted: {}; target: {}",
            open.is_ok(), publish.is_ok(), git.resolve("HEAD").unwrap(),
        );
        assert_eq!(git.resolve("HEAD").unwrap(), delivered.commit);
        assert!(matches!(action::discard_publication_archive(&git, archive, true, || Ok(())).unwrap(),
            action::DiscardOutcome::Discarded { .. }));
        assert!(action::recovery_archives(&git).unwrap().is_empty());
        panel.start_delivery(&host, &context, &confirm.target_ref, &confirm.target).unwrap();
        assert!(deliver_panel(&root, &confirm, &frozen, &Actor::human("owner").unwrap()).is_ok());
    }

    fn created_design(root: &Path) -> Vec<u8> {
        let git = Git::open(root).unwrap();
        git.blob(&git.resolve("refs/heads/main").unwrap(), "Box.sc").unwrap().unwrap()
    }
}
