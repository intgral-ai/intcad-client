//! Git-backed Work Items for a CAD project.
//!
//! The model, the work records and the reasons for a delivery live in the same Git history.
//! Version 1 stores one definition per item and one file per event under
//! `.intcad/work-items/`, on a `task/<id>` branch. Every finished action is a local commit; a
//! push is a separate, explicit act.

pub mod action;
pub mod actor;
pub mod check;
pub mod contribution;
pub mod deliver;
pub mod format;
pub mod gate;
pub mod git;
mod git_history_process;
pub mod integrate;
pub mod kinds;
pub mod lock;
pub mod migrate;
pub mod panel;
mod panel_compare;
mod panel_definition;
mod panel_delivery;
mod panel_editor;
mod panel_goal;
mod panel_history_change;
mod panel_history_snapshot;
mod panel_preview;
mod panel_third;
pub mod policy;
pub mod store;
mod situation;
pub mod transport;

#[cfg(test)]
pub(crate) mod test_support;

/// Save adoption: snapshot a design just written by the Engine, then record its bytes as one
/// local commit without installing or rewriting the work-tree file. `unrecorded_changes` and
/// `record_current` expose the "saved changes not recorded" recovery route to the desktop.
#[cfg(feature = "test-support")]
pub use action::{set_test_publication_failure, set_test_replace_failure};
#[cfg(feature = "test-support")]
pub use deliver::set_test_before_delivery_publication;
#[cfg(feature = "test-support")]
pub use deliver::{set_test_before_delivery_commit, set_test_before_delivery_objects};
#[cfg(feature = "test-support")]
pub use contribution::{set_test_after_contribution_ref, set_test_before_contribution_ref};
#[cfg(feature = "test-support")]
pub use action::set_test_before_shared_commit;
#[cfg(feature = "test-support")]
pub use action::{set_test_after_shared_tree, set_test_before_checkout_install, set_test_before_publication_install,
    set_test_before_publication_ref, set_test_before_shared_ref};
#[cfg(feature = "test-support")]
pub use deliver::set_test_after_delivery_ref;
#[cfg(feature = "test-support")]
pub use deliver::set_test_delivery_readback_fail;
#[cfg(feature = "test-support")]
pub use integrate::{set_test_after_integrate_tree, set_test_before_integrate_checkpoint, set_test_before_integrate_write};
#[cfg(feature = "test-support")]
pub use store::test_hooks::set_before_checked_commit as set_test_before_edit_commit;
#[cfg(feature = "test-support")]
pub use store::test_hooks::set_before_edit_load as set_test_before_edit_load;
#[cfg(feature = "test-support")]
pub use store::test_hooks::set_before_create as set_test_before_create;
#[cfg(feature = "test-support")]
pub use store::test_hooks::set_before_closure_commit as set_test_before_closure_commit;
#[cfg(any(test, feature = "test-support"))]
pub use action::set_test_fail_after_ref;
pub use panel_definition::goal_copy_id as goal_copy;
#[cfg(any(test, feature = "test-support"))]
pub use action::test_sha256;
pub use action::{
    ActionError, ActionResult, DiscardConfirmation, DiscardOutcome, RecordOutcome, Recovery,
    RecoveryArchive, RecoveryArchiveFile, RestoreConflict, RestoreOutcome, SavedSnapshot, Writer,
    discard_publication_archive, keep_recovery_archive, record_banner, record_current, record_current_changes, record_saved, recover,
    recovery_archives, restore_recovery_archive, snapshot_saved, unfinished_action,
    discard_publication_archive_tracked, keep_recovery_archive_tracked, recover_tracked, restore_recovery_archive_tracked,
    unrecorded_changes, try_unrecorded_changes,
};
pub use actor::{Actor, ActorKind, actor_of_commit, append_trailers, attributed_message};
pub use check::{Check, CheckResult, Inputs, Mass, MassOutcome};
pub use contribution::{
    ContributionError, ContributionPlan, ContributionStarted, plan_contribution,
    start_contribution,
};
pub use deliver::{Confirm, Delivery, DeliveryAttempt, DeliveryError, History, ReconciledDelivery,
    deliver_goal_checked, reconcile_delivery};
pub use format::{Event, FormatError, Item, Link};
pub use gate::{evaluate, GateReport, RequirementVerdict};
pub use git::{Git, GitError};
#[cfg(feature = "test-support")]
pub use git::{test_spawn_count as test_git_spawn_count, reset_test_spawn_count as test_reset_git_spawn_count};
pub use integrate::{Candidate, Choice, Integration, IntegrationError};
pub use lock::{Lock, LockError, Presence};
pub use migrate::ImportReport;
pub use panel_definition::{MAX_VOLUME_MM3, MIN_TRANSACTION_GIT};
pub use situation::{Action, FileName, PageError, RefusalReason, Situation};
pub use store::{Confirmed, CreateDraft, Created, Discovery, Edited, Found, StoreError, WorkItems};
pub use panel_goal::{GoalClosed, close_goal, close_goal_checked};
pub use transport::{Publish, PublishReport};

/// Why a Work Items operation was refused.
#[derive(Debug)]
pub enum WorkItemsError {
    GateBlocked(Box<gate::GateReport>, policy::Refusal),
    WriterRevoked,
    /// The project is not a usable Work Items repository.
    Store(StoreError),
    /// Git was unavailable or refused the command.
    Git(GitError),
    /// Another writer holds the lock.
    Lock(LockError),
    /// A definition or event could not be read.
    Format(FormatError),
    /// An action could not be recorded safely.
    Action(ActionError),
    /// Integration could not produce a candidate.
    Integration(IntegrationError),
}

impl std::fmt::Display for WorkItemsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GateBlocked(report, refusal) => write!(f, "{}: {}", refusal, report.reasons().join("; ")),
            Self::WriterRevoked => f.write_str("the original writer is no longer authorized"),
            Self::Store(error) => write!(f, "{error}"),
            Self::Git(error) => write!(f, "{error}"),
            Self::Lock(error) => write!(f, "{error}"),
            Self::Format(error) => write!(f, "{error}"),
            Self::Action(error) => write!(f, "{error}"),
            Self::Integration(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for WorkItemsError {}

impl WorkItemsError {
    /// Whether the refusal is Git having no author identity, through any wrapping layer.
    pub fn is_identity(&self) -> bool {
        match self {
            Self::Store(error) => error.is_identity(),
            Self::Git(error) => error.is_identity(),
            Self::Action(error) => error.is_identity(),
            Self::Integration(error) => error.is_identity(),
            Self::Lock(_) | Self::Format(_) | Self::GateBlocked(..) | Self::WriterRevoked => false,
        }
    }
}

impl From<StoreError> for WorkItemsError {
    fn from(error: StoreError) -> Self {
        Self::Store(error)
    }
}
impl From<GitError> for WorkItemsError {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}
impl From<LockError> for WorkItemsError {
    fn from(error: LockError) -> Self {
        Self::Lock(error)
    }
}
impl From<FormatError> for WorkItemsError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}
impl From<ActionError> for WorkItemsError {
    fn from(error: ActionError) -> Self {
        Self::Action(error)
    }
}
impl From<IntegrationError> for WorkItemsError {
    fn from(error: IntegrationError) -> Self {
        Self::Integration(error)
    }
}
