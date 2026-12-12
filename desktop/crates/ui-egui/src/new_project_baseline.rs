//! The Work Items baseline step after a project is made.
//!
//! It shows exactly what `WorkItems::plan_init` would create: the repository, the baseline files
//! and the exclusions, or the project files that need one commit when the repository already has
//! history. Nothing is written until the person confirms. When Git has no identity, the name and
//! email typed here are written into the repository's own configuration only; the same form is
//! opened as "Set Git name and email" from the Work Items view, including when a baseline exists.

use std::path::{Path, PathBuf};

use intcad_project::work_items::{PageError, WorkItems, store::InitPlan};

use crate::{SolveApp, ui_kit};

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
    /// This form was opened as "Set Git name and email" and may never create a repository or
    /// commit project files, even when the preview finds pending files.
    pub identity_mode: bool,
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
            identity_mode: false,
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
        self.needs_identity = false;
        match WorkItems::plan_init(&self.root) {
            Ok(plan) => {
                // Offer the identity form whenever Git has no author, even when the repository
                // already has a baseline: a missing identity later blocks every Work Items write
                // and the desktop needs one place to set it.
                self.needs_identity = !WorkItems::identity_available(&self.root).unwrap_or(false);
                self.plan = Some(plan);
                self.error = None;
            }
            Err(error) => {
                self.git_missing = matches!(error, intcad_project::work_items::StoreError::GitMissing(_));
                // A failed preview is a read that wrote nothing; its typed situation never claims
                // recovery, and the original text waits behind Technical details.
                self.error = Some(PageError::of_store_read(&error));
                self.preview_details_open = false;
            }
        }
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
        !name.is_empty()
            && !email.is_empty()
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
        if self.identity_only() {
            if plan.create_repository {
                return Err(intcad_project::work_items::PageError::refused(
                    intcad_project::work_items::RefusalReason::ProjectUnavailable,
                    "this project has no Git repository yet; set up version history first",
                ));
            }
            // An identity save never reads HEAD or the current branch, so it works on a detached
            // HEAD. The normal and identity-only forms share this path.
            let name = self.name.trim().to_string();
            let email = self.email.trim().to_string();
            WorkItems::set_local_identity(&self.root, &name, &email).map_err(|error| {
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
        let store = WorkItems::apply_init_with_identity(
            &plan,
            identity.as_ref().map(|(name, email)| (name.as_str(), email.as_str())),
        )
        .map_err(|error| {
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
        let applied = Applied { branch, commit, identity_saved: false };
        self.applied = Some(applied.clone());
        Ok(applied)
    }

    /// Read the project after a failure whose write may have happened. This only reads: it never
    /// writes again. The three outcomes are distinct: the write was found, the read succeeded and
    /// found no write, or the project still could not be read.
    fn check_again(&mut self) {
        let identity_check = self.identity_mode || self.identity_only();
        self.reload();
        self.scroll_to_confirm_error = false;
        if self.error.is_some() {
            self.check_outcome = CheckOutcome::Unreadable;
            return;
        }
        if identity_check {
            self.confirm_error = None;
            self.confirm_state = ConfirmState::None;
            if self.needs_identity {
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
        let Ok(store) = WorkItems::open(&self.root) else {
            self.check_outcome = CheckOutcome::Unreadable;
            return;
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

/// Draw the step when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut baseline) = app.new_project_baseline.take() else { return };
    let applied = baseline.applied.is_some();
    // While a write may have happened, keep the primary action on screen but disabled: it must
    // not replay a stale plan, and the person can still see what would be offered once checked.
    let unsettled = matches!(baseline.confirm_state, ConfirmState::MayHaveWritten | ConfirmState::AppliedUnread);
    let actionable = unsettled
        || if baseline.identity_mode {
            baseline.needs_identity
        } else {
            baseline.has_work() || baseline.needs_identity
        };
    let title = if baseline.identity_mode {
        crate::i18n::tr("ui.work_items_baseline_identity_title")
    } else {
        crate::i18n::tr("ui.work_items_baseline_title")
    };
    let (ok, cancel) = if applied || !actionable {
        ("", crate::i18n::tr("ui.close"))
    } else if baseline.identity_only() || baseline.identity_mode {
        (crate::i18n::tr("ui.work_items_baseline_identity_save"), crate::i18n::tr("ui.work_items_baseline_later"))
    } else {
        (crate::i18n::tr("ui.work_items_baseline_confirm"), crate::i18n::tr("ui.work_items_baseline_later"))
    };
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_new_project_baseline"), "new", title)
        .cards(2.0)
        .actions(ok, cancel, None)
        .fields()
        .show(ctx, baseline.ready(), |ui| draw(&mut baseline, ui, ok, cancel));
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
        crate::tickets::work_items_record_changed(app);
    }
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok && baseline.ready() {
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
            }
            Err(error) => {
                baseline.confirm_error = Some(error.clone());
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
                        if !baseline.identity_mode && !baseline.identity_only() =>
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
fn draw(baseline: &mut Baseline, ui: &mut egui::Ui, action_label: &str, cancel_label: &str) {
    let intro = if baseline.identity_mode {
        crate::i18n::tr("ui.work_items_baseline_identity_intro")
    } else {
        crate::i18n::tr("ui.work_items_baseline_intro")
    };
    ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro"));
    draw_preview_failure(baseline, ui, cancel_label);
    draw_confirm_failure(baseline, ui, action_label);
    if baseline.identity_mode
        && baseline.plan.as_ref().is_some_and(|plan| plan.create_repository)
    {
        let note = crate::i18n::tr("ui.work_items_baseline_identity_needs_history");
        ui_kit::text(ui, note, ui_kit::Text::Report("identity_needs_history", true));
    }
    if baseline.branch_required() {
        let check = crate::i18n::tr("ui.work_items_baseline_check_again");
        let note = crate::i18n::format("ui.work_items_baseline_checkout_branch", &[("check", check)]);
        failure_note(ui, &note, "baseline_checkout_branch_next");
        let reread = ui_kit::button(ui, check, ui_kit::Button::Normal);
        crate::scenario::publish_handle("dialog:refresh_preview", reread.rect.center());
        if reread.clicked() {
            baseline.reload();
        }
    }
    // The identity fields come before the plan's file list: they are what Confirm needs, and a
    // window at 1024x720 must show them without scrolling past every baseline file.
    if baseline.needs_identity {
        ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_identity"), ui_kit::Text::Note("baseline_identity"));
        let name_label = crate::i18n::tr("ui.work_items_baseline_name");
        ui_kit::row(ui, name_label, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.name, "");
        });
        let email_label = crate::i18n::tr("ui.work_items_baseline_email");
        ui_kit::row(ui, email_label, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.email, "");
        });
        // Once something is typed but the pair is not valid, the fields and the primary action
        // are the next step. The sentence takes both field labels and the action label from the
        // same place their controls take them.
        if (!baseline.name.is_empty() || !baseline.email.is_empty()) && !baseline.identity_valid() {
            let note = crate::i18n::format(
                "ui.work_items_baseline_identity_fields_next",
                &[("name", name_label), ("email", email_label), ("action", action_label)],
            );
            failure_note(ui, &note, "baseline_identity_fields_next");
        }
    }
    if !baseline.identity_mode
        && let Some(plan) = &baseline.plan
    {
        let repository = if plan.create_repository {
            crate::i18n::format("ui.work_items_baseline_repository_create", &[("root", &plan.root.display().to_string())])
        } else {
            crate::i18n::tr("ui.work_items_baseline_repository_existing").to_string()
        };
        let baseline_line = if plan.project_files_commit() {
            crate::i18n::tr("ui.work_items_baseline_commit_project").to_string()
        } else if plan.create_baseline {
            crate::i18n::tr("ui.work_items_baseline_create").to_string()
        } else {
            crate::i18n::tr("ui.work_items_baseline_existing").to_string()
        };
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_repository"), |ui| {
            ui_kit::text(ui, &repository, ui_kit::Text::Note("baseline_repository"));
        });
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_commit_label"), |ui| {
            ui_kit::text(ui, &baseline_line, ui_kit::Text::Note("baseline_commit"));
        });
        if let Some(target) = &plan.target_ref {
            ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_target"), |ui| {
                ui_kit::text(ui, target, ui_kit::Text::MonoNote("baseline_target"));
            });
        }
        if plan.create_baseline {
            ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_files"), ui_kit::Text::Heading("baseline_files"));
            if plan.baseline_files.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_no_files"), ui_kit::Text::Note("baseline_no_files"));
            }
            for (path, file) in &plan.baseline_files {
                let digests = match &file.old_sha256 {
                    Some(old) => format!("{old} -> {}", file.sha256),
                    None => file.sha256.clone(),
                };
                let line = format!("{path}  {digests}  {}", file.mode);
                ui_kit::text(ui, &line, ui_kit::Text::MonoNote("baseline_file"));
            }
            if !plan.pending.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_pending"), ui_kit::Text::Heading("baseline_pending"));
                for entry in &plan.pending {
                    ui_kit::text(ui, entry, ui_kit::Text::MonoNote("baseline_pending_entry"));
                }
            }
            ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_exclusions"), ui_kit::Text::Heading("baseline_exclusions"));
            for exclusion in &plan.exclusions {
                ui_kit::text(ui, exclusion, ui_kit::Text::Note("baseline_exclusion"));
            }
        }
    }
    if let Some(applied) = &baseline.applied {
        if applied.identity_saved {
            ui_kit::text(
                ui,
                crate::i18n::tr("ui.work_items_baseline_identity_applied"),
                ui_kit::Text::Report("baseline_identity_applied", false),
            );
        } else {
            ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_applied"), ui_kit::Text::Report("baseline_applied", false));
            ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_branch"), |ui| {
                ui_kit::text(ui, &applied.branch, ui_kit::Text::MonoNote("baseline_branch"));
            });
            ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_commit"), |ui| {
                ui_kit::text(ui, &applied.commit, ui_kit::Text::MonoNote("baseline_commit_id"));
            });
        }
    }
}

/// The preview failure: the typed summary, the dedicated Git guidance when Git is missing, and a
/// next step that names the actual cancel control for this state. The original probe is folded.
/// A confirmation failure owns the next step, so this only shows the preview summary then.
fn draw_preview_failure(baseline: &mut Baseline, ui: &mut egui::Ui, cancel_label: &str) {
    let Some(error) = baseline.error.clone() else { return };
    let (typed_summary, _) = error.localized(language_is_zh());
    // A missing Git executable is a known cause: do not show the generic read-failure summary
    // that `of_store_read` gives this store error.
    let summary = if baseline.git_missing {
        crate::i18n::tr("ui.work_items_baseline_git_missing_summary").to_owned()
    } else {
        typed_summary
    };
    ui_kit::text(ui, &summary, ui_kit::Text::Report("baseline_error", true));
    if baseline.confirm_error.is_some() {
        // One next-step sentence at a time: the confirmation failure below owns it.
        draw_details(ui, &error, "baseline_error", &mut baseline.preview_details_open);
        return;
    }
    if baseline.git_missing {
        let install = crate::i18n::format("ui.work_items_baseline_install", &[("cancel", cancel_label)]);
        ui_kit::text(ui, &install, ui_kit::Text::Report("baseline_install", true));
    } else {
        let next = crate::i18n::format("ui.work_items_baseline_preview_next", &[("cancel", cancel_label)]);
        failure_note(ui, &next, "baseline_error_next");
    }
    draw_details(ui, &error, "baseline_error", &mut baseline.preview_details_open);
}

/// The confirmation failure: what is known and what to do next. Every next step is formatted
/// with the labels of the controls this state actually shows: Check again, the primary action,
/// or the cancel action. The original text stays folded.
fn draw_confirm_failure(baseline: &mut Baseline, ui: &mut egui::Ui, action_label: &str) {
    let check_label = crate::i18n::tr("ui.work_items_baseline_check_again");
    if let Some(error) = baseline.confirm_error.clone() {
        // `show` calls `confirm()` only when `ready()` is true, so a stored confirmation error
        // can only be a write-uncertain attempt. Pre-write refusals never reach this function.
        let state = match baseline.confirm_state {
            ConfirmState::MayHaveWritten => ConfirmState::MayHaveWritten,
            ConfirmState::AppliedUnread => ConfirmState::AppliedUnread,
            ConfirmState::None => return,
        };
        let (typed_summary, _) = error.localized(language_is_zh());
        let summary = match state {
            ConfirmState::AppliedUnread => crate::i18n::tr("ui.work_items_baseline_applied_unread_summary").to_owned(),
            _ => typed_summary,
        };
        // The failure stays at the top of the scrolling body: at a 1024x720 window the bottom of
        // a long baseline list is out of view, and a person who pressed Confirm must see why
        // nothing happened. A fresh failure scrolls this first line into view.
        let response = ui_kit::text(ui, &summary, ui_kit::Text::Report("baseline_confirm_error", true));
        if baseline.scroll_to_confirm_error {
            response.scroll_to_me(Some(egui::Align::TOP));
            baseline.scroll_to_confirm_error = false;
        }
        let next = if baseline.check_outcome == CheckOutcome::Unreadable {
            if baseline.git_missing {
                crate::i18n::format("ui.work_items_baseline_still_unreadable_git", &[("check", check_label)])
            } else {
                crate::i18n::format("ui.work_items_baseline_still_unreadable", &[("check", check_label)])
            }
        } else {
            match state {
                ConfirmState::AppliedUnread => {
                    crate::i18n::format("ui.work_items_baseline_applied_unread_next", &[("check", check_label)])
                }
                _ => crate::i18n::format("ui.work_items_baseline_maybe_written_next", &[("check", check_label)]),
            }
        };
        failure_note(ui, &next, "baseline_confirm_error_next");
        // A write may have happened. This reads the project again and moves to a distinct
        // outcome when it can; it never writes.
        let retry = ui_kit::button(ui, check_label, ui_kit::Button::Normal);
        crate::scenario::publish_handle("dialog:check_again", retry.rect.center());
        if retry.clicked() {
            baseline.check_again();
        }
        draw_details(ui, &error, "baseline_confirm_error", &mut baseline.confirm_details_open);
    } else if !action_label.is_empty() {
        let note = match baseline.check_outcome {
            CheckOutcome::NotFoundBaseline => {
                Some(crate::i18n::format("ui.work_items_baseline_not_found", &[("action", action_label)]))
            }
            CheckOutcome::NotFoundIdentity => {
                Some(crate::i18n::format("ui.work_items_baseline_not_saved", &[("action", action_label)]))
            }
            _ => None,
        };
        if let Some(note) = note {
            failure_note(ui, &note, "baseline_check_result");
        }
    }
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
fn draw_details(ui: &mut egui::Ui, error: &PageError, key: &'static str, open: &mut bool) {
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
            let mut text = ReadOnlyText::new(error.details());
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
        ui.ctx().copy_text(error.details().to_owned());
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
