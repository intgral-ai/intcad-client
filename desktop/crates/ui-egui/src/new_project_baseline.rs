//! The Work Items baseline step after a project is made.
//!
//! It shows exactly what `WorkItems::plan_init` would create: the repository, the baseline files
//! and the exclusions, or the project files that need one commit when the repository already has
//! history. Nothing is written until the person confirms. When Git has no identity, the name and
//! email typed here are written into the repository's own configuration only; the same form is
//! opened as "Set Git name and email" from the Work Items view, including when a baseline exists.

use std::path::{Path, PathBuf};

use intcad_project::work_items::{
    GitError, MIN_TRANSACTION_GIT, PageError, Situation, StoreError, WorkItems,
    git::{Version, WORK_ITEMS_GIT}, store::InitPlan,
};

use crate::{SolveApp, ui_kit};
use crate::i18n::{format as localize, tr};

const GIT_FOR_WINDOWS_URL: &str = "https://gitforwindows.org/";

// Only these store errors prove the version check failed before any write was attempted.
fn git_version_block(error: &StoreError) -> bool {
    matches!(error, StoreError::GitMissing(_)
        | StoreError::Git(GitError::TooOld { .. } | GitError::VersionUnknown(_)))
}

/// How far a confirmation attempt got before it failed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmState {
    /// No failed attempt is waiting to be checked.
    #[default]
    None,
    /// A write may have happened or been partly done; the preview may be stale.
    MayHaveWritten,
    /// The write is known to have landed, but its branch or commit could not be read back.
    AppliedUnread,
}

/// What the last read-only "Check again" found.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckOutcome {
    /// No check has run for this failure.
    #[default]
    NotRun,
    /// The baseline or saved identity was found.
    Found,
    /// The read succeeded and no baseline exists.
    NotFoundBaseline,
    /// The read succeeded and the identity was not saved.
    NotFoundIdentity,
    /// The project could not be read, so the result is still unknown.
    Unreadable,
}

/// A baseline that was created, as the step reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Applied {
    pub branch: String,
    pub commit: String,
    /// The confirmation only wrote the repository-local Git identity; no branch or commit was
    /// touched, so the window shows "Git name and email saved" instead of a version history.
    pub identity_saved: bool,
}

/// The baseline preview for one project folder.
pub struct Baseline {
    pub root: PathBuf,
    /// What initialization would write; `None` when the preview was refused.
    pub plan: Option<InitPlan>,
    /// Why the preview was refused: the typed situation and next step, with the original text
    /// kept for the folded Technical details control.
    pub error: Option<PageError>,
    /// The preview failure's technical details are open.
    pub preview_details_open: bool,
    /// Git could not be run, so the step offers installation guidance instead of a confirm.
    pub git_missing: bool,
    /// The installed Git did not meet the version-history floor.
    git_too_old: Option<Version>,
    /// Git has no author identity here: the step asks for a name and email.
    pub needs_identity: bool,
    pub name: String,
    pub email: String,
    /// The baseline that was created, and the branch and commit it wrote.
    pub applied: Option<Applied>,
    /// Why a confirmed baseline was not written; the preview stays for another try. A write may
    /// have happened, so the original text is kept behind the folded Technical details control.
    pub confirm_error: Option<PageError>,
    /// The confirmation failure's technical details are open.
    pub confirm_details_open: bool,
    /// How far the failed confirmation got: this decides the visible words, the readback action
    /// and whether the preview can be confirmed again.
    pub confirm_state: ConfirmState,
    /// The latest read-only check's outcome.
    pub check_outcome: CheckOutcome,
    /// A check found the write landed; the page's setup failure must be cleared through
    /// `work_items_setup_changed(app, None)` once this frame is laid out.
    pub setup_success_pending: bool,
    /// A check found a saved identity; the page's identity refusal and record state must be
    /// notified through the same hand-off a direct identity save uses.
    pub identity_saved_pending: bool,
    /// A confirm just failed: scroll its error into view once the body is laid out.
    pub scroll_to_confirm_error: bool,
    /// Open the body at its first line: a new step or a fresh result, whose first line is the
    /// introduction or the result. The body keeps its scroll offset under the window's id.
    scroll_to_top: bool,
    /// This form was opened as "Set Git name and email" and may never create a repository or
    /// commit project files, even when the preview finds pending files.
    pub identity_mode: bool,
    /// A Tickets page form must still have a signed-in writer at confirmation.
    ticket_activation: Option<u64>,
    /// The Tickets session changed between the form's last draw and its confirmation.
    ticket_stale: bool,
    // The refreshed preview cannot tell whether the failed action was an identity save.
    attempted_identity: bool,
    // Likewise, it cannot tell whether the failed action was a first version or project files.
    attempted_project_files: bool,
}

impl Baseline {
    /// Preview `root` without writing anything.
    pub fn new(root: &Path) -> Self {
        let mut baseline = Self {
            root: root.to_path_buf(),
            plan: None,
            error: None,
            preview_details_open: false,
            git_missing: false,
            git_too_old: None,
            needs_identity: false,
            name: String::new(),
            email: String::new(),
            applied: None,
            confirm_error: None,
            confirm_details_open: false,
            confirm_state: ConfirmState::None,
            check_outcome: CheckOutcome::NotRun,
            setup_success_pending: false,
            identity_saved_pending: false,
            scroll_to_confirm_error: false,
            scroll_to_top: true,
            identity_mode: false,
            ticket_activation: None,
            ticket_stale: false,
            attempted_identity: false,
            attempted_project_files: false,
        };
        baseline.reload();
        baseline
    }

    fn new_identity(root: &Path) -> Self {
        let mut baseline = Self::new(root);
        baseline.identity_mode = true;
        baseline
    }

    /// Read the plan again after a failed apply or a changed project, keeping what was typed.
    fn reload(&mut self) {
        self.plan = None;
        self.error = None;
        self.git_missing = false;
        self.git_too_old = None;
        self.needs_identity = false;
        self.preview_details_open = false;
        match WorkItems::plan_init(&self.root) {
            Ok(plan) => {
                // Offer the identity form whenever Git has no author, even when the repository
                // already has a baseline: a missing identity later blocks every Work Items write
                // and the desktop needs one place to set it.
                self.needs_identity = match WorkItems::identity_available(&self.root) {
                    Ok(available) => !available,
                    Err(error) if git_version_block(&error) => {
                        self.set_preview_error(&error);
                        return;
                    }
                    Err(_) => true,
                };
                self.plan = Some(plan);
                self.error = None;
            }
            Err(error) => {
                self.set_preview_error(&error);
            }
        }
    }

    fn set_preview_error(&mut self, error: &StoreError) -> PageError {
        self.plan = None;
        self.needs_identity = false;
        self.git_too_old = match error {
            StoreError::Git(GitError::TooOld { found, .. }) => Some(*found),
            _ => None,
        };
        self.preview_details_open = false;
        let error = PageError::of_store_read(error);
        self.git_missing = error.situation() == Situation::GitMissing;
        self.error = Some(error.clone());
        error
    }

    /// Whether the plan itself would create a repository or a baseline commit.
    fn plan_has_work(&self) -> bool {
        self.plan.as_ref().is_some_and(|plan| plan.create_repository || plan.create_baseline)
    }

    /// Whether confirming would create a repository or a baseline commit. The identity-only
    /// form never does, even when the plan finds pending project files.
    pub fn has_work(&self) -> bool {
        !self.identity_mode && self.plan_has_work()
    }

    /// Whether the only action is writing the repository-local identity.
    pub fn identity_only(&self) -> bool {
        self.plan.is_some() && self.needs_identity && (self.identity_mode || !self.plan_has_work())
    }

    /// A project-files commit needs a branch to advance; a detached HEAD cannot name one.
    pub fn branch_required(&self) -> bool {
        !self.identity_mode
            && self.plan.as_ref().is_some_and(|plan| plan.project_files_commit() && plan.target_ref.is_none())
    }

    fn identity_valid(&self) -> bool {
        let name = self.name.trim();
        let email = self.email.trim();
        let email_shape = match email.split_once('@') {
            Some((local, domain)) => !local.is_empty() && !domain.is_empty() && !domain.contains('@'),
            None => false,
        };
        !name.is_empty()
            && email_shape
            && !name.chars().any(char::is_control)
            && !email.chars().any(char::is_control)
    }

    /// Whether the confirm action may run with what was typed.
    pub fn ready(&self) -> bool {
        if self.applied.is_some() || self.error.is_some() || self.plan.is_none() {
            return false;
        }
        // Past the point where a write may have happened, only a successful re-read may produce
        // a fresh plan or the applied state. Never confirm a stale preview.
        if matches!(self.confirm_state, ConfirmState::MayHaveWritten | ConfirmState::AppliedUnread) {
            return false;
        }
        if self.identity_mode {
            return self.needs_identity
                && self.plan.as_ref().is_some_and(|plan| !plan.create_repository)
                && self.identity_valid();
        }
        (self.plan_has_work() || self.needs_identity)
            && !self.branch_required()
            && (!self.needs_identity || self.identity_valid())
    }

    /// Apply the previewed initialization. A missing identity is written with
    /// `git config --local` only; the global configuration is never changed. With an existing
    /// baseline and no pending project files, this only writes the identity.
    pub fn confirm(&mut self) -> Result<Applied, intcad_project::work_items::PageError> {
        if self.applied.is_some() {
            return Ok(self.applied.clone().expect("checked above"));
        }
        if matches!(self.confirm_state, ConfirmState::MayHaveWritten | ConfirmState::AppliedUnread) {
            return Err(PageError::incomplete(
                "the last attempt may have written; check again before another write",
            ));
        }
        self.check_outcome = CheckOutcome::NotRun;
        let Some(plan) = self.plan.clone() else {
            return Err(self.error.clone().unwrap_or_else(|| {
                PageError::refused(
                    intcad_project::work_items::RefusalReason::ProjectUnavailable,
                    "the baseline preview is unavailable",
                )
            }));
        };
        if !self.identity_valid() && self.needs_identity {
            return Err(intcad_project::work_items::PageError::refused(
                intcad_project::work_items::RefusalReason::InvalidInput,
                "a Git name and email must not contain control characters or line breaks",
            ));
        }
        self.attempted_project_files = false;
        self.attempted_identity = self.identity_only();
        if self.attempted_identity {
            if plan.create_repository {
                return Err(intcad_project::work_items::PageError::refused(
                    intcad_project::work_items::RefusalReason::ProjectUnavailable,
                    "this project has no Git repository yet; set up version history first",
                ));
            }
            if let Err(error) = WorkItems::identity_available(&self.root)
                && git_version_block(&error)
            {
                return Err(self.set_preview_error(&error));
            }
            // An identity save never reads HEAD or the current branch, so it works on a detached
            // HEAD. The normal and identity-only forms share this path.
            let name = self.name.trim().to_string();
            let email = self.email.trim().to_string();
            WorkItems::set_local_identity(&self.root, &name, &email).map_err(|error| {
                // The store checks Git in open, before it can acquire the lock or set identity.
                if git_version_block(&error) {
                    return self.set_preview_error(&error);
                }
                self.confirm_state = ConfirmState::MayHaveWritten;
                self.reload();
                intcad_project::work_items::PageError::of_store(&error)
            })?;
            self.needs_identity = false;
            self.confirm_error = None;
            self.confirm_state = ConfirmState::None;
            self.check_outcome = CheckOutcome::NotRun;
            let applied = Applied {
                branch: String::new(),
                commit: String::new(),
                identity_saved: true,
            };
            self.applied = Some(applied.clone());
            return Ok(applied);
        }
        if self.identity_mode {
            return Err(intcad_project::work_items::PageError::refused(
                intcad_project::work_items::RefusalReason::PersonOnly,
                "this action only sets a Git name and email; it never creates a project-files commit",
            ));
        }
        if self.branch_required() {
            return Err(intcad_project::work_items::PageError::refused(
                intcad_project::work_items::RefusalReason::CheckoutChanged,
                "check out a branch before committing the project files; a detached HEAD has no branch to advance",
            ));
        }
        if !plan.create_repository && !plan.create_baseline && !self.needs_identity {
            return Err(intcad_project::work_items::PageError::refused(
                intcad_project::work_items::RefusalReason::AlreadyDone,
                "this project already has version history",
            ));
        }
        let identity = if self.needs_identity {
            Some((self.name.trim().to_string(), self.email.trim().to_string()))
        } else {
            None
        };
        // Keep what was attempted: Check again replaces the plan, which no longer says whether
        // this was a first version or project files added to existing history.
        self.attempted_project_files = plan.project_files_commit();
        // This inline setup writes Git configuration and/or the baseline without creating
        // a Work Items journal. Its page hand-off re-reads setup; it cannot admit recovery
        // of a different operation's journal.
        let store = WorkItems::apply_init_with_identity(
            &plan,
            identity.as_ref().map(|(name, email)| (name.as_str(), email.as_str())),
        )
        .map_err(|error| {
            // These variants are produced by the version check/revalidation, before a write.
            if git_version_block(&error) {
                return self.set_preview_error(&error);
            }
            // The repository may now exist with no baseline; show its current state so a retry
            // works instead of repeating the stale preview.
            self.confirm_state = ConfirmState::MayHaveWritten;
            self.reload();
            intcad_project::work_items::PageError::of_store(&error)
        })?;
        // The initialization was applied. From here a failure is about reading the result, not
        // about whether it happened; never let the preview be confirmed again until it is checked.
        self.confirm_state = ConfirmState::AppliedUnread;
        let branch = store.git().branch().map_err(|error| {
            // The repository and its baseline are written: say what is known and offer the
            // readback. Never read as a reason nothing changed.
            self.reload();
            PageError::incomplete(format!("the initialization was applied, but reading its branch failed: {error}"))
        })?;
        let commit = store.git().resolve("HEAD").map_err(|error| {
            self.reload();
            PageError::incomplete(format!("the initialization was applied, but reading its commit failed: {error}"))
        })?;
        self.needs_identity = false;
        self.confirm_error = None;
        self.confirm_state = ConfirmState::None;
        self.check_outcome = CheckOutcome::NotRun;
        self.preview_details_open = false;
        let applied = Applied { branch, commit, identity_saved: false };
        self.applied = Some(applied.clone());
        Ok(applied)
    }

    /// Read the project after a failure whose write may have happened. This only reads: it never
    /// writes again. The three outcomes are distinct: the write was found, the read succeeded and
    /// found no write, or the project still could not be read.
    fn check_again(&mut self) {
        self.reload();
        self.scroll_to_confirm_error = false;
        if self.error.is_some() {
            self.check_outcome = CheckOutcome::Unreadable;
            return;
        }
        if self.attempted_identity {
            self.confirm_error = None;
            self.confirm_state = ConfirmState::None;
            if self.plan.as_ref().is_some_and(|plan| plan.create_repository) {
                self.check_outcome = if self.identity_mode {
                    CheckOutcome::NotFoundIdentity
                } else {
                    CheckOutcome::NotFoundBaseline
                };
            } else if self.needs_identity {
                self.check_outcome = CheckOutcome::NotFoundIdentity;
            } else {
                self.check_outcome = CheckOutcome::Found;
                self.applied = Some(Applied { branch: String::new(), commit: String::new(), identity_saved: true });
                self.identity_saved_pending = true;
            }
            self.setup_success_pending = true;
            return;
        }
        if self.plan.as_ref().is_some_and(|plan| plan.create_repository || plan.create_baseline) {
            self.confirm_error = None;
            self.confirm_state = ConfirmState::None;
            self.check_outcome = CheckOutcome::NotFoundBaseline;
            self.setup_success_pending = true;
            return;
        }
        if self.needs_identity {
            self.confirm_error = None;
            self.confirm_state = ConfirmState::None;
            self.check_outcome = CheckOutcome::NotFoundIdentity;
            self.setup_success_pending = true;
            return;
        }
        let store = match WorkItems::open(&self.root) {
            Ok(store) => store,
            Err(error) => {
                if git_version_block(&error) || matches!(error, StoreError::Git(GitError::Unavailable(_))) {
                    self.set_preview_error(&error);
                }
                self.check_outcome = CheckOutcome::Unreadable;
                return;
            }
        };
        let (Ok(branch), Ok(commit)) = (store.git().branch(), store.git().resolve("HEAD")) else {
            self.check_outcome = CheckOutcome::Unreadable;
            return;
        };
        self.confirm_error = None;
        self.confirm_state = ConfirmState::None;
        self.check_outcome = CheckOutcome::Found;
        self.applied = Some(Applied { branch, commit, identity_saved: false });
        self.setup_success_pending = true;
        self.scroll_to_top = true;
    }
}

/// Open the baseline step for a project folder, replacing any earlier one.
pub fn open(app: &mut SolveApp, root: &Path) {
    app.new_project_baseline = Some(Baseline::new(root));
}

/// Open the same step as the "Set Git name and email" action: when the repository already has a
/// baseline, it shows only the identity fields and writes `user.name` / `user.email` locally.
///
/// This is what the Work Items view calls through the `ticket_work_items_identity` IPC after a
/// write or record is refused for a missing identity. It is the same form as the baseline step,
/// so there is one place where a person learns what the values are used for. When it was opened
/// for a failed save record, the record is tried again after the identity is written.
pub fn open_identity(app: &mut SolveApp, root: &Path) {
    app.new_project_baseline = Some(Baseline::new_identity(root));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_from_tickets(app: &mut SolveApp, root: &Path, identity: bool) {
    let activation = crate::tickets::page_activation(app);
    if identity {
        open_identity(app, root);
    } else {
        open(app, root);
    }
    if let Some(baseline) = app.new_project_baseline.as_mut() {
        baseline.ticket_activation = Some(activation);
    }
}

/// The Tickets facts that decide whether this form may still act. Computed where the step is
/// selected so no other sentence or button can stay beside them.
#[derive(Clone, Debug, PartialEq, Eq)]
enum TicketGate {
    None,
    SignedOut,
    Stale,
    Owned(String),
}

#[cfg(not(target_arch = "wasm32"))]
fn ticket_gate(app: &mut SolveApp, baseline: &Baseline) -> TicketGate {
    let Some(activation) = baseline.ticket_activation else { return TicketGate::None };
    if !crate::save_job::signed_in_writer(app) {
        return TicketGate::SignedOut;
    }
    if baseline.ticket_stale || crate::tickets::page_activation(app) != activation {
        return TicketGate::Stale;
    }
    match owner_reason_for(app, &baseline.root) {
        Some(reason) => TicketGate::Owned(reason),
        None => TicketGate::None,
    }
}

/// The same owner fact the page shows (`workItemsOwnerReason`), read through its public parts:
/// unsettled writes name their reason; the running Inspect, record and publication workers use
/// the shared owner sentence.
#[cfg(not(target_arch = "wasm32"))]
fn owner_reason_for(app: &mut SolveApp, root: &Path) -> Option<String> {
    let checkout = crate::tickets::WorkItemsRootKey::new(root);
    if let Some(reason) = crate::tickets::work_items_checkout_owner_reason(app, &checkout) {
        return Some(reason);
    }
    let owner_here = |operation: &str| {
        let operation = crate::i18n::tr_reading(operation);
        crate::i18n::format_reading("ui.work_items_owner_here", &[("operation", operation)])
    };
    if crate::save_job::recording_checkout(app) == Some(&checkout) {
        return Some(owner_here("ui.work_items_owner_recording"));
    }
    if crate::tickets::work_items_publication_busy(app) {
        return Some(owner_here("ui.work_items_owner_delivery"));
    }
    if crate::tickets::work_items_recovery_busy(app) {
        return Some(owner_here("ui.work_items_owner_recovery"));
    }
    None
}

#[cfg(target_arch = "wasm32")]
fn ticket_gate(_app: &mut SolveApp, _baseline: &Baseline) -> TicketGate { TicketGate::None }

#[derive(Clone, Copy)]
enum ReadAction {
    CheckWrite,
    RefreshPreview,
}

impl ReadAction {
    fn label(self) -> &'static str {
        tr("ui.work_items_baseline_check_again")
    }

    fn handle(self) -> &'static str {
        match self {
            Self::CheckWrite => "dialog:check_again",
            Self::RefreshPreview => "dialog:refresh_preview",
        }
    }
}

struct DialogStep {
    // The footer slots are Confirm and Close. There is at most one in-body action.
    primary: &'static str,
    primary_enabled: bool,
    cancel: &'static str,
    read: Option<ReadAction>,
    summary: Option<(&'static str, String)>,
    summary_warning: bool,
    next: Option<(&'static str, String)>,
    git_versions: Option<String>,
    git_website: Option<&'static str>,
    name: &'static str,
    email: &'static str,
}

/// Select the one instruction and all its controls from the same snapshot. Git installation
/// failures always need a restart; the summary still puts an unresolved write first.
fn dialog_step(baseline: &Baseline, windows: bool, gate: &TicketGate) -> DialogStep {
    let unresolved = baseline.confirm_state != ConfirmState::None;
    let identity_without_history = baseline.identity_mode
        && baseline.plan.as_ref().is_some_and(|plan| plan.create_repository);
    let mut step = DialogStep {
        primary: "",
        primary_enabled: baseline.ready(),
        cancel: tr("ui.close"),
        read: None,
        summary: None,
        summary_warning: true,
        next: None,
        git_versions: None,
        git_website: None,
        name: tr("ui.work_items_baseline_name"),
        email: tr("ui.work_items_baseline_email"),
    };
    // The Tickets gate owns the step: one sentence and no other action. The owner wait keeps a
    // disabled Confirm and clears when the owner is gone; the other two keep Close only.
    match gate {
        TicketGate::SignedOut => {
            step.primary = "";
            step.primary_enabled = false;
            step.cancel = tr("ui.close");
            step.read = None;
            step.summary = None;
            step.next = Some(("baseline_next", tr("ui.tickets_sign_in_to_change").to_owned()));
            step.git_versions = None;
            step.git_website = None;
            return step;
        }
        TicketGate::Stale => {
            step.primary = "";
            step.primary_enabled = false;
            step.cancel = tr("ui.close");
            step.read = None;
            step.summary = None;
            step.next = Some(("baseline_next", tr("ui.tickets_project_changed").to_owned()));
            step.git_versions = None;
            step.git_website = None;
            return step;
        }
        TicketGate::Owned(reason) => {
            if baseline.applied.is_none() && !identity_without_history
                && (unresolved || baseline.has_work() || baseline.needs_identity)
            {
                let identity = if unresolved { baseline.attempted_identity } else { baseline.identity_only() };
                step.primary = if identity {
                    tr("ui.work_items_baseline_identity_save")
                } else {
                    tr("ui.work_items_baseline_start")
                };
                step.cancel = tr("ui.work_items_baseline_later");
            }
            step.primary_enabled = false;
            step.read = None;
            step.summary = None;
            step.next = Some(("baseline_next", reason.clone()));
            step.git_versions = None;
            step.git_website = None;
            return step;
        }
        TicketGate::None => {}
    }
    let cause = if baseline.git_missing {
        Some(tr("ui.work_items_baseline_git_absent").to_owned())
    } else if let Some(found) = baseline.git_too_old {
        Some(localize("ui.work_items_baseline_git_upgrade_cause", &[("version", &found.to_string())]))
    } else if baseline.error.as_ref().is_some_and(|error| error.situation() == Situation::GitVersionUnknown) {
        Some(tr("ui.work_items_baseline_git_version_unknown").to_owned())
    } else {
        None
    };
    if let Some(cause) = cause {
        let install = tr(if windows {
            "ui.work_items_baseline_git_install_windows"
        } else {
            "ui.work_items_baseline_git_install_system"
        });
        let (summary, next) = if unresolved {
            (
                localize("ui.work_items_baseline_git_write_unverified", &[("cause", &cause)]),
                localize("ui.work_items_baseline_git_install_reopen_outcome", &[("install", install)]),
            )
        } else {
            let summary = localize("ui.work_items_baseline_git_write_refused", &[("cause", &cause)]);
            (summary, install.to_owned())
        };
        let floor = |version: Version| {
            let text = version.to_string();
            text.strip_suffix(".0").unwrap_or(&text).to_owned()
        };
        let key = if unresolved { "baseline_confirm_error" } else { "baseline_error" };
        step.summary = Some((key, summary));
        step.next = Some(("baseline_install", next));
        step.git_versions = Some(localize("ui.work_items_baseline_git_versions", &[
            ("history", &floor(WORK_ITEMS_GIT)),
            ("recording", &floor(MIN_TRANSACTION_GIT)),
        ]));
        step.git_website = windows.then(|| tr("ui.work_items_baseline_install_link"));
        return step;
    }
    if baseline.applied.is_none() && !identity_without_history
        && (unresolved || baseline.has_work() || baseline.needs_identity)
    {
        let identity = if unresolved { baseline.attempted_identity } else { baseline.identity_only() };
        step.primary = if identity {
            tr("ui.work_items_baseline_identity_save")
        } else {
            tr("ui.work_items_baseline_start")
        };
        step.cancel = tr("ui.work_items_baseline_later");
    }
    if let Some(error) = baseline.confirm_error.as_ref().filter(|_| unresolved) {
        let summary = if baseline.confirm_state == ConfirmState::AppliedUnread {
            tr("ui.work_items_baseline_applied_unread_summary").to_owned()
        } else {
            error.localized(language_is_zh()).0
        };
        let read = ReadAction::CheckWrite;
        let check = read.label();
        let next = if baseline.check_outcome == CheckOutcome::Unreadable {
            localize("ui.work_items_baseline_still_unreadable", &[("check", check)])
        } else if baseline.confirm_state == ConfirmState::AppliedUnread {
            localize("ui.work_items_baseline_applied_unread_next", &[("check", check)])
        } else {
            localize("ui.work_items_baseline_maybe_written_next", &[("check", check)])
        };
        step.summary = Some(("baseline_confirm_error", summary));
        step.next = Some(("baseline_confirm_error_next", next));
        step.read = Some(read);
    } else if let Some(error) = &baseline.error {
        step.summary = Some(("baseline_error", error.localized(language_is_zh()).0));
        step.next = Some(("baseline_error_next", localize("ui.work_items_baseline_preview_next", &[("cancel", step.cancel)])));
    } else if let Some(applied) = &baseline.applied {
        let (key, label) = if applied.identity_saved {
            ("baseline_identity_applied", "ui.work_items_baseline_identity_applied")
        } else {
            ("baseline_applied", "ui.work_items_baseline_applied")
        };
        step.summary = Some((key, tr(label).to_owned()));
        step.summary_warning = false;
        step.next = Some(("baseline_next", localize("ui.work_items_baseline_close_next", &[("cancel", step.cancel)])));
    } else if identity_without_history {
        step.summary = Some(("identity_needs_history", tr("ui.work_items_baseline_identity_needs_history").to_owned()));
        step.next = Some(("baseline_next", localize("ui.work_items_baseline_set_up_history_next", &[("cancel", step.cancel)])));
    } else if baseline.plan.is_some() && !baseline.has_work() && !baseline.needs_identity {
        let (key, label) = if baseline.identity_mode {
            ("baseline_identity_applied", "ui.work_items_baseline_identity_already_set")
        } else {
            ("baseline_applied", "ui.work_items_baseline_applied")
        };
        step.summary = Some((key, tr(label).to_owned()));
        step.summary_warning = false;
        step.next = Some(("baseline_next", localize("ui.work_items_baseline_close_next", &[("cancel", step.cancel)])));
    } else {
        let not_found = match baseline.check_outcome {
            CheckOutcome::NotFoundBaseline => Some(if baseline.plan.as_ref().is_some_and(InitPlan::project_files_commit) {
                ("ui.work_items_baseline_project_files_not_saved", "ui.work_items_baseline_retry_project_files")
            } else {
                ("ui.work_items_baseline_history_not_created", "ui.work_items_baseline_not_found")
            }),
            CheckOutcome::NotFoundIdentity => Some(("ui.work_items_baseline_identity_not_saved", "ui.work_items_baseline_not_saved")),
            _ => None,
        };
        if baseline.branch_required() {
            let read = ReadAction::RefreshPreview;
            step.next = Some(("baseline_checkout_branch_next", localize("ui.work_items_baseline_not_on_normal_line", &[("check", read.label())])));
            step.read = Some(read);
        } else if baseline.needs_identity && !baseline.identity_valid() {
            let key = if baseline.name.trim().is_empty() || baseline.email.trim().is_empty() {
                "ui.work_items_baseline_identity_fields_next"
            } else {
                "ui.work_items_baseline_identity_email_next"
            };
            step.next = Some(("baseline_identity_fields_next", localize(
                key, &[("name", step.name), ("email", step.email)],
            )));
        } else if let Some((_, next)) = not_found.filter(|_| step.primary_enabled) {
            step.next = Some(("baseline_check_result", localize(next, &[("action", step.primary)])));
            return step;
        } else if step.primary_enabled
            && !baseline.identity_mode
            && baseline.plan.as_ref().is_some_and(|plan| {
                plan.create_baseline && !plan.create_repository && !plan.project_files_commit()
            })
        {
            step.summary = Some(("baseline_started", tr("ui.work_items_baseline_started_summary").to_owned()));
            step.summary_warning = false;
            step.next = Some(("baseline_next", localize("ui.work_items_baseline_finish_next", &[("action", step.primary)])));
        }
        if let Some((summary, _)) = not_found {
            step.summary = Some(("baseline_check_summary", tr(summary).to_owned()));
        }
    }
    step
}

/// Draw the step when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut baseline) = app.new_project_baseline.take() else { return };
    let gate = ticket_gate(app, &baseline);
    let step = dialog_step(&baseline, ctx.os() == egui::os::OperatingSystem::Windows, &gate);
    let title = if baseline.identity_mode {
        crate::i18n::tr("ui.work_items_baseline_identity_title")
    } else {
        crate::i18n::tr("ui.work_items_baseline_title")
    };
    let mut read = None;
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_new_project_baseline"), "new", title)
        .cards(2.0)
        .actions(step.primary, step.cancel, None)
        .fields()
        .show(ctx, step.primary_enabled, |ui| read = draw(&mut baseline, ui, &step));
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    match read {
        Some(ReadAction::CheckWrite) => baseline.check_again(),
        Some(ReadAction::RefreshPreview) => {
            baseline.check_outcome = CheckOutcome::NotRun;
            baseline.reload();
        }
        None => {}
    }
    // A check found the write landed or found nothing written: the page's setup failure is no
    // longer current, so clear it through the existing public hand-off.
    if baseline.setup_success_pending {
        baseline.setup_success_pending = false;
        crate::tickets::work_items_setup_changed(app, None);
    }
    if baseline.identity_saved_pending {
        baseline.identity_saved_pending = false;
        crate::tickets::work_items_identity_saved(app, &baseline.root);
        crate::save_job::after_identity(app);
        crate::tickets::work_items_record_read_again(app);
    }
    if read.is_none() && action == ui_kit::Action::Ok && step.primary_enabled && baseline.ready() {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(activation) = baseline.ticket_activation {
            // Confirm checks the same gate the window drew with: a sign-out, a stale session or
            // another write that appeared since the last frame never writes silently.
            if ticket_gate(app, &baseline) != TicketGate::None {
                app.new_project_baseline = Some(baseline);
                ctx.request_repaint();
                return;
            }
            if !crate::tickets::verify_page_activation(app, activation) {
                baseline.ticket_stale = true;
                app.new_project_baseline = Some(baseline);
                ctx.request_repaint();
                return;
            }
        }
        match baseline.confirm() {
            Ok(applied) => {
                if applied.identity_saved {
                    // The form's OK wrote the repository's own identity. A save record that was
                    // refused only for that identity retries now, without another click, and the
                    // page's record status is refreshed. Nothing about the repository or its
                    // baseline changed, so the panel keeps an open comparison, goal review,
                    // contribution or delivery.
                    crate::tickets::work_items_identity_saved(app, &baseline.root);
                    crate::save_job::after_identity(app);
                    crate::tickets::work_items_record_read_again(app);
                    return;
                }
                crate::tickets::work_items_setup_changed(app, None);
                // A fresh result opens at its first line, not where the preview was scrolled.
                baseline.scroll_to_top = true;
            }
            Err(error) => {
                if baseline.confirm_state != ConfirmState::None {
                    baseline.confirm_error = Some(error.clone());
                }
                baseline.confirm_details_open = false;
                baseline.scroll_to_confirm_error = true;
                match baseline.confirm_state {
                    // The baseline is written: the page is not failed, only the dialog's read of
                    // it still has to be confirmed.
                    ConfirmState::AppliedUnread => crate::tickets::work_items_setup_changed(app, None),
                    // A write may have happened. Re-read the page state so it keeps its setup
                    // banner and shows a disabled New Work Item instead of the pre-attempt view.
                    // An identity-only failure wrote no repository or baseline state.
                    ConfirmState::MayHaveWritten
                        if !baseline.attempted_identity =>
                    {
                        crate::tickets::work_items_setup_changed(app, Some(error));
                    }
                    _ => {}
                }
            }
        }
    }
    app.new_project_baseline = Some(baseline);
}

/// The preview body: what would be created, the exact files and exclusions, and the identity
/// fields when Git has none.
fn draw(baseline: &mut Baseline, ui: &mut egui::Ui, step: &DialogStep) -> Option<ReadAction> {
    let mut first_line = None;
    if step.next.is_none() {
        let intro = if baseline.identity_mode {
            tr("ui.work_items_baseline_identity_intro")
        } else {
            tr("ui.work_items_baseline_intro")
        };
        first_line = Some(ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro")));
    }
    if let Some((key, summary)) = &step.summary {
        let response = ui_kit::text(ui, summary, ui_kit::Text::Report(key, step.summary_warning));
        if first_line.is_none() {
            first_line = Some(response.clone());
        }
        if baseline.scroll_to_confirm_error {
            response.scroll_to_me(Some(egui::Align::TOP));
            baseline.scroll_to_confirm_error = false;
        }
    }
    if let Some((key, sentence)) = &step.next {
        failure_note(ui, sentence, key);
    }
    if let Some(label) = step.git_website {
        let link = ui.hyperlink_to(label, GIT_FOR_WINDOWS_URL);
        crate::scenario::publish_target("dialog:baseline:git_for_windows", link.rect);
    }
    if let Some(versions) = &step.git_versions {
        ui_kit::text(ui, versions, ui_kit::Text::Note("baseline_git_versions"));
    }
    let read = step.read.and_then(|read| {
        let button = ui_kit::button(ui, read.label(), ui_kit::Button::Normal);
        crate::scenario::publish_handle(read.handle(), button.rect.center());
        button.clicked().then_some(read)
    });
    // A new step or a fresh result opens at its first line, not where the last body was scrolled.
    if baseline.scroll_to_top
        && let Some(first_line) = first_line
    {
        first_line.scroll_to_me(Some(egui::Align::TOP));
        if !ui.ctx().will_discard() {
            baseline.scroll_to_top = false;
        }
    }
    if let Some(applied) = &baseline.applied
        && !applied.identity_saved
    {
        // The plan was written in the future tense and is done now: the result comes first, then
        // where it lives, the name of the line of work and what was saved. Branch and commit ids
        // stay in the folded details.
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_folder"), |ui| {
            ui_kit::text(ui, &baseline.root.display().to_string(), ui_kit::Text::Note("baseline_folder"));
        });
        ui_kit::row(ui, tr("ui.work_items_baseline_result_line"), |ui| {
            ui_kit::text(ui, &applied.branch, ui_kit::Text::MonoNote("baseline_result_line"));
        });
        // The plan was replaced by Check again; the attempted operation is what is reported.
        let saved = if baseline.attempted_project_files {
            tr("ui.work_items_baseline_result_project_saved")
        } else {
            tr("ui.work_items_baseline_result_first")
        };
        ui_kit::row(ui, tr("ui.work_items_baseline_result_saved"), |ui| {
            ui_kit::text(ui, saved, ui_kit::Text::Note("baseline_result_saved"));
        });
        let raw = format!("{}\n{}", applied.branch, applied.commit);
        technical_details(ui, &raw, "baseline_applied", &mut baseline.preview_details_open);
        return None;
    }
    if let Some(error) = &baseline.confirm_error {
        let raw = match &baseline.error {
            Some(preview) if preview.details() != error.details() => {
                format!("{}\n\n{}", error.details(), preview.details())
            }
            _ => error.details().to_owned(),
        };
        technical_details(ui, &raw, "baseline_confirm_error", &mut baseline.confirm_details_open);
    } else if let Some(error) = &baseline.error {
        technical_details(ui, error.details(), "baseline_error", &mut baseline.preview_details_open);
    }
    // The identity fields come before the plan's file list: they are what Confirm needs, and a
    // window at 1024x720 must show them without scrolling past every baseline file.
    if baseline.needs_identity && !step.primary.is_empty() {
        ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_identity"), ui_kit::Text::Note("baseline_identity"));
        ui_kit::row(ui, step.name, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.name, "");
        });
        ui_kit::row(ui, step.email, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.email, "");
        });
    }
    if !baseline.identity_mode && baseline.confirm_state == ConfirmState::None && baseline.applied.is_none()
        && let Some(plan) = &baseline.plan
    {
        let repository = if plan.create_repository {
            crate::i18n::format("ui.work_items_baseline_history_create", &[("root", &plan.root.display().to_string())])
        } else {
            crate::i18n::tr("ui.work_items_baseline_history_existing").to_string()
        };
        let baseline_line = if plan.project_files_commit() {
            crate::i18n::tr("ui.work_items_baseline_commit_project").to_string()
        } else if plan.create_baseline {
            crate::i18n::tr("ui.work_items_baseline_create").to_string()
        } else {
            crate::i18n::tr("ui.work_items_baseline_existing").to_string()
        };
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_history"), |ui| {
            ui_kit::text(ui, &repository, ui_kit::Text::Note("baseline_repository"));
        });
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_commit_label"), |ui| {
            ui_kit::text(ui, &baseline_line, ui_kit::Text::Note("baseline_commit"));
        });
        if plan.create_baseline {
            ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_files"), ui_kit::Text::Heading("baseline_files"));
            if plan.baseline_files.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_no_files"), ui_kit::Text::Note("baseline_no_files"));
            }
            for path in plan.baseline_files.keys() {
                ui_kit::text(ui, path, ui_kit::Text::MonoNote("baseline_file"));
            }
            if !plan.pending.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_pending"), ui_kit::Text::Heading("baseline_pending"));
                for entry in &plan.pending {
                    let path = entry.get(3..).unwrap_or(entry);
                    ui_kit::text(ui, path, ui_kit::Text::MonoNote("baseline_pending_entry"));
                }
            }
            ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_exclusions"), ui_kit::Text::Heading("baseline_exclusions"));
            ui_kit::text(ui, tr("ui.work_items_baseline_exclusions_note"), ui_kit::Text::Note("baseline_exclusion"));
            let mut technical = Vec::new();
            technical.extend(plan.target_ref.iter().cloned());
            technical.extend(plan.baseline_files.iter().map(|(path, file)| {
                let digest = match &file.old_sha256 {
                    Some(old) => format!("{old} -> {}", file.sha256),
                    None => file.sha256.clone(),
                };
                format!("{path}  {digest}  {}", file.mode)
            }));
            technical.extend(plan.pending.iter().cloned());
            technical.extend(plan.exclusions.iter().cloned());
            if baseline.branch_required()
                && let Some(head) = plan.observed_head()
            {
                technical.push(format!("HEAD {head}"));
            }
            technical_details(ui, &technical.join("\n"), "baseline_plan", &mut baseline.preview_details_open);
        }
    }
    read
}

fn language_is_zh() -> bool {
    crate::i18n::language().starts_with("zh")
}

/// The next-step line in the kit's note typography, published as an accessible label so a
/// screen reader hears the same words.
fn failure_note(ui: &mut egui::Ui, text: &str, key: &str) {
    let t = crate::theme::Tokens::get();
    let response = ui.add(
        egui::Label::new(egui::RichText::new(text).font(egui::FontId::proportional(t.font_small)).color(t.form_dim)).wrap(),
    );
    crate::scenario::publish_rect(&format!("dialog:report:{key}"), response.rect);
}

/// The folded Technical details control: its label is the only text while folded, opening it
/// shows the original text in a selectable read-only field, and Copy puts exactly that text on
/// the clipboard. Enter and Space work the disclosure and the Copy action like a pointer.
pub(crate) fn technical_details(ui: &mut egui::Ui, raw: &str, key: &'static str, open: &mut bool) {
    let toggle = ui_kit::disclosure_label_button(ui, crate::i18n::tr("ui.work_items_technical_details"), *open);
    crate::scenario::publish_handle(&format!("dialog:details:{key}"), toggle.rect.center());
    if toggle.clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    let t = crate::theme::Tokens::get();
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("baseline_details", key))
        .max_height(t.control_height * 5.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut text = ReadOnlyText::new(raw);
            let response = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .id(egui::Id::new(("baseline_details_text", key)))
                    .frame(egui::Frame::NONE)
                    .desired_rows(3)
                    .desired_width(ui.available_width().max(0.0))
                    .font(egui::FontId::monospace(t.font_small))
                    .text_color(t.form_dim),
            );
            crate::scenario::publish_rect(&format!("dialog:details_text:{key}"), response.rect);
        });
    crate::scenario::publish_rect(&format!("dialog:details:{key}:viewport"), scroll.inner_rect);
    crate::scenario::publish_count(&format!("dialog:details:{key}:content_height"), f64::from(scroll.content_size.y));
    let copy = ui_kit::button(ui, crate::i18n::tr("ui.work_items_technical_copy"), ui_kit::Button::Normal);
    crate::scenario::publish_handle(&format!("dialog:copy:{key}"), copy.rect.center());
    if copy.clicked() {
        ui.ctx().copy_text(raw.to_owned());
    }
}

/// Selectable, read-only text for the original diagnostics: it accepts selection and keyboard
/// copy, and ignores edits. The caller owns the source text and rebuilds it each frame.
#[derive(Debug)]
struct ReadOnlyText(String);

impl ReadOnlyText {
    fn new(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl egui::TextBuffer for ReadOnlyText {
    fn is_mutable(&self) -> bool {
        false
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn insert_text(&mut self, _text: &str, _char_index: egui::text::CharIndex) -> usize {
        0
    }

    fn delete_char_range(&mut self, _char_range: std::ops::Range<egui::text::CharIndex>) {}

    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}
