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
        };
        baseline.reload();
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

    /// Whether confirming would create a repository or a baseline commit.
    pub fn has_work(&self) -> bool {
        self.plan.as_ref().is_some_and(|plan| plan.create_repository || plan.create_baseline)
    }

    /// Whether the only action is writing the repository-local identity.
    pub fn identity_only(&self) -> bool {
        self.plan.is_some() && self.needs_identity && !self.has_work()
    }

    /// Whether the confirm action may run with what was typed.
    pub fn ready(&self) -> bool {
        self.applied.is_none()
            && self.error.is_none()
            && (self.has_work() || self.needs_identity)
            && (!self.needs_identity
                || (!self.name.trim().is_empty() && !self.email.trim().is_empty()))
    }

    /// Apply the previewed initialization. A missing identity is written with
    /// `git config --local` only; the global configuration is never changed. With an existing
    /// baseline and no pending project files, this only writes the identity.
    pub fn confirm(&mut self) -> Result<Applied, String> {
        if self.applied.is_some() {
            return Ok(self.applied.clone().expect("checked above"));
        }
        let Some(plan) = self.plan.clone() else {
            return Err(self.error.clone().unwrap_or_else(|| "the baseline preview is unavailable".into()));
        };
        if !plan.create_repository && !plan.create_baseline && !self.needs_identity {
            return Err("this project already has version history".into());
        }
        let identity = if self.needs_identity {
            let name = self.name.trim();
            let email = self.email.trim();
            if name.is_empty() || email.is_empty() {
                return Err("enter a name and email for the first commit".into());
            }
            Some((name.to_string(), email.to_string()))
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
            error.to_string()
        })?;
        let branch = store.git().branch().map_err(|error| error.to_string())?;
        let commit = store.git().resolve("HEAD").map_err(|error| error.to_string())?;
        self.needs_identity = false;
        self.confirm_error = None;
        let applied = Applied { branch, commit };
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
    open(app, root);
}

/// Draw the step when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut baseline) = app.new_project_baseline.take() else { return };
    let applied = baseline.applied.is_some();
    let has_work = baseline.has_work();
    let identity_only = baseline.identity_only();
    let title = crate::i18n::tr("ui.work_items_baseline_title");
    let (ok, cancel) = if applied || (!has_work && !baseline.needs_identity) {
        ("", crate::i18n::tr("ui.close"))
    } else if identity_only {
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
            Ok(_) if baseline.identity_only() => {
                crate::save_job::after_identity(app);
                crate::tickets::work_items_record_changed(app);
                return;
            }
            Ok(_) => crate::tickets::project_changed(app),
            Err(error) => baseline.confirm_error = Some(error),
        }
    }
    app.new_project_baseline = Some(baseline);
}

/// The preview body: what would be created, the exact files and exclusions, and the identity
/// fields when Git has none.
fn draw(baseline: &mut Baseline, ui: &mut egui::Ui) {
    if baseline.identity_only() {
        ui_kit::text(ui, crate::i18n::tr("ui.work_items_record_identity_hint"), ui_kit::Text::Note("identity_intro"));
    } else {
        let intro = crate::i18n::tr("ui.work_items_baseline_intro");
        ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro"));
    }
    if let Some(error) = &baseline.error {
        if baseline.git_missing {
            let install = crate::i18n::tr("ui.work_items_baseline_install");
            ui_kit::text(ui, install, ui_kit::Text::Report("baseline_install", true));
        }
        ui_kit::text(ui, error, ui_kit::Text::Report("baseline_error", true));
    }
    if let Some(plan) = &baseline.plan {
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
                let line = format!("{path}  {}  {}", file.sha256, file.mode);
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
    if let Some(applied) = &baseline.applied {
        ui_kit::text(ui, crate::i18n::tr("ui.work_items_baseline_applied"), ui_kit::Text::Report("baseline_applied", false));
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_branch"), |ui| {
            ui_kit::text(ui, &applied.branch, ui_kit::Text::MonoNote("baseline_branch"));
        });
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_commit"), |ui| {
            ui_kit::text(ui, &applied.commit, ui_kit::Text::MonoNote("baseline_commit_id"));
        });
    }
    if let Some(error) = &baseline.confirm_error {
        ui_kit::text(ui, error, ui_kit::Text::Report("baseline_confirm_error", true));
    }
}
