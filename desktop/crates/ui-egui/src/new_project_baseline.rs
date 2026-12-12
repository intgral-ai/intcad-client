//! The Work Items baseline step after a project is made.
//!
//! It shows exactly what `WorkItems::plan_init` would create: the repository, the baseline files
//! and the exclusions, or the project files that need one commit when the repository already has
//! history. Nothing is written until the person confirms. When Git has no identity, the name and
//! email typed here are written into the repository's own configuration only; the same form is
//! opened as "Set Git name and email" from the Work Items view, including when a baseline exists.

use std::path::{Path, PathBuf};

use intcad_project::work_items::{WorkItems, store::InitPlan};

use crate::{SolveApp, ui_kit};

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
    /// Why the preview was refused (a nested repository, or Git that cannot run).
    pub error: Option<String>,
    /// Git could not be run, so the step offers installation guidance instead of a confirm.
    pub git_missing: bool,
    /// Git has no author identity here: the step asks for a name and email.
    pub needs_identity: bool,
    pub name: String,
    pub email: String,
    /// The baseline that was created, and the branch and commit it wrote.
    pub applied: Option<Applied>,
    /// Why a confirmed baseline was not written; the preview stays for another try.
    pub confirm_error: Option<String>,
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
            git_missing: false,
            needs_identity: false,
            name: String::new(),
            email: String::new(),
            applied: None,
            confirm_error: None,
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
            }
            Err(error) => {
                let text = error.to_string();
                self.git_missing = matches!(error, intcad_project::work_items::StoreError::GitMissing(_));
                self.error = Some(text);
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
        let Some(plan) = self.plan.clone() else {
            return Err(intcad_project::work_items::PageError::refused(
                intcad_project::work_items::RefusalReason::ProjectUnavailable,
                self.error.clone().unwrap_or_else(|| "the baseline preview is unavailable".into()),
            ));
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
                self.reload();
                intcad_project::work_items::PageError::of_store(&error)
            })?;
            self.needs_identity = false;
            self.confirm_error = None;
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
            self.reload();
            intcad_project::work_items::PageError::of_store(&error)
        })?;
        let branch = store.git().branch().map_err(|error| intcad_project::work_items::PageError::of_git(&error))?;
        let commit = store.git().resolve("HEAD").map_err(|error| intcad_project::work_items::PageError::of_git(&error))?;
        self.needs_identity = false;
        self.confirm_error = None;
        let applied = Applied { branch, commit, identity_saved: false };
        self.applied = Some(applied.clone());
        Ok(applied)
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
    let actionable = if baseline.identity_mode {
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
        .show(ctx, baseline.ready(), |ui| draw(&mut baseline, ui));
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
                baseline.confirm_error = Some(error.details().to_string());
                baseline.scroll_to_confirm_error = true;
                // An identity-only failure wrote nothing into the repository or its baseline,
                // so the panel state stays as it was. Any other attempt may have made a
                // repository before it failed: re-read the state so the page keeps its setup
                // banner and shows a disabled New Work Item instead of the pre-attempt view.
                if !baseline.identity_mode && !baseline.identity_only() {
                    crate::tickets::work_items_setup_changed(app, Some(error));
                }
            }
        }
    }
    app.new_project_baseline = Some(baseline);
}

/// The preview body: what would be created, the exact files and exclusions, and the identity
/// fields when Git has none.
fn draw(baseline: &mut Baseline, ui: &mut egui::Ui) {
    let intro = if baseline.identity_mode {
        crate::i18n::tr("ui.work_items_baseline_identity_intro")
    } else {
        crate::i18n::tr("ui.work_items_baseline_intro")
    };
    ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro"));
    if let Some(error) = &baseline.error {
        if baseline.git_missing {
            let install = crate::i18n::tr("ui.work_items_baseline_install");
            ui_kit::text(ui, install, ui_kit::Text::Report("baseline_install", true));
        }
        ui_kit::text(ui, error, ui_kit::Text::Report("baseline_error", true));
    }
    if let Some(error) = &baseline.confirm_error {
        // The failure stays at the top of the scrolling body: at a 1024x720 window the bottom
        // of a long baseline list is out of view, and a person who pressed Confirm must see why
        // nothing happened. A fresh failure scrolls this first line into view.
        let response = ui_kit::text(ui, error, ui_kit::Text::Report("baseline_confirm_error", true));
        if baseline.scroll_to_confirm_error {
            response.scroll_to_me(Some(egui::Align::TOP));
            baseline.scroll_to_confirm_error = false;
        }
    }
    if baseline.identity_mode
        && baseline.plan.as_ref().is_some_and(|plan| plan.create_repository)
    {
        let note = crate::i18n::tr("ui.work_items_baseline_identity_needs_history");
        ui_kit::text(ui, note, ui_kit::Text::Report("identity_needs_history", true));
    }
    if baseline.branch_required() {
        let note = crate::i18n::tr("ui.work_items_baseline_checkout_branch");
        ui_kit::text(ui, note, ui_kit::Text::Report("baseline_checkout_branch", true));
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
