//! The Work Items baseline step after a project is made.
//!
//! It shows exactly what `WorkItems::plan_init` would create: the repository, the baseline files
//! and the exclusions. Nothing is written until the person confirms. When Git has no identity,
//! the name and email typed here are written into the repository's own configuration only.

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
    /// This step only writes the repository's own Git identity (a save could not be recorded).
    pub identity_only: bool,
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
            identity_only: false,
        };
        baseline.reload();
        baseline
    }

    /// A step that writes only the repository's local `user.name` and `user.email`, for a save
    /// that could not be recorded. It never touches the global configuration and creates nothing.
    fn identity_for_record(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            plan: None,
            error: None,
            git_missing: false,
            needs_identity: true,
            name: String::new(),
            email: String::new(),
            applied: None,
            confirm_error: None,
            identity_only: true,
        }
    }

    /// Read the plan again after a failed apply or a changed project, keeping what was typed.
    fn reload(&mut self) {
        self.plan = None;
        self.error = None;
        self.git_missing = false;
        self.needs_identity = false;
        match WorkItems::plan_init(&self.root) {
            Ok(plan) => {
                self.needs_identity = (plan.create_repository || plan.create_baseline)
                    && !WorkItems::identity_available(&self.root).unwrap_or(false);
                self.plan = Some(plan);
            }
            Err(error) => {
                let text = error.to_string();
                self.git_missing = text.contains("could not run `git`");
                self.error = Some(text);
            }
        }
    }

    /// Whether confirming would create a repository or a baseline.
    pub fn has_work(&self) -> bool {
        self.identity_only || self.plan.as_ref().is_some_and(|plan| plan.create_repository || plan.create_baseline)
    }

    /// Whether the confirm action may run with what was typed.
    pub fn ready(&self) -> bool {
        if self.identity_only {
            return self.applied.is_none()
                && !self.name.trim().is_empty()
                && !self.email.trim().is_empty();
        }
        self.applied.is_none()
            && self.error.is_none()
            && self.has_work()
            && (!self.needs_identity
                || (!self.name.trim().is_empty() && !self.email.trim().is_empty()))
    }

    /// Apply the previewed initialization. A missing identity is written with
    /// `git config --local` only; the global configuration is never changed.
    pub fn confirm(&mut self) -> Result<Applied, String> {
        if self.applied.is_some() {
            return Ok(self.applied.clone().expect("checked above"));
        }
        if self.identity_only {
            let name = self.name.trim();
            let email = self.email.trim();
            if name.is_empty() || email.is_empty() {
                return Err("enter a name and email for the repository".into());
            }
            let store = WorkItems::open(&self.root).map_err(|error| error.to_string())?;
            let git = store.git();
            git.set_local_identity(name, email).map_err(|error| error.to_string())?;
            git.identity()
                .map_err(|error| format!("the identity was written but Git still refuses it: {error}"))?;
            let branch = git.branch().map_err(|error| error.to_string())?;
            let commit = git.resolve("HEAD").map_err(|error| error.to_string())?;
            let applied = Applied { branch, commit };
            self.needs_identity = false;
            self.confirm_error = None;
            self.applied = Some(applied.clone());
            return Ok(applied);
        }
        let Some(plan) = self.plan.clone() else {
            return Err(self.error.clone().unwrap_or_else(|| "the baseline preview is unavailable".into()));
        };
        if !plan.create_repository && !plan.create_baseline {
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

/// Open the identity step for a repository whose save could not be recorded. It writes the
/// repository's own `user.name` and `user.email` only; after it succeeds, the failed record is
/// tried again.
pub fn open_identity(app: &mut SolveApp, root: &Path) {
    app.new_project_baseline = Some(Baseline::identity_for_record(root));
}

/// Draw the step when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut baseline) = app.new_project_baseline.take() else { return };
    let applied = baseline.applied.is_some();
    let has_work = baseline.has_work();
    let title = if baseline.identity_only {
        crate::i18n::tr("new_project.baseline_identity_title")
    } else {
        crate::i18n::tr("new_project.baseline_title")
    };
    let (ok, cancel) = if applied || !has_work {
        ("", crate::i18n::tr("ui.close"))
    } else if baseline.identity_only {
        (crate::i18n::tr("ui.work_items_record_identity_save"), crate::i18n::tr("ui.cancel"))
    } else {
        (crate::i18n::tr("new_project.baseline_confirm"), crate::i18n::tr("new_project.baseline_later"))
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
            Ok(_) if baseline.identity_only => {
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
    if baseline.identity_only {
        ui_kit::text(ui, crate::i18n::tr("ui.work_items_record_identity_hint"), ui_kit::Text::Note("identity_intro"));
    }
    let intro = crate::i18n::tr("new_project.baseline_intro");
    if !baseline.identity_only {
        ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro"));
    }
    if let Some(error) = &baseline.error {
        if baseline.git_missing {
            let install = crate::i18n::tr("new_project.baseline_install");
            ui_kit::text(ui, install, ui_kit::Text::Report("baseline_install", true));
        }
        ui_kit::text(ui, error, ui_kit::Text::Report("baseline_error", true));
    }
    if let Some(plan) = &baseline.plan {
        let repository = if plan.create_repository {
            crate::i18n::format("new_project.baseline_repository_create", &[("root", &plan.root.display().to_string())])
        } else {
            crate::i18n::tr("new_project.baseline_repository_existing").to_string()
        };
        let baseline_line = if plan.create_baseline {
            crate::i18n::tr("new_project.baseline_create").to_string()
        } else {
            crate::i18n::tr("new_project.baseline_existing").to_string()
        };
        ui_kit::row(ui, crate::i18n::tr("new_project.baseline_repository"), |ui| {
            ui_kit::text(ui, &repository, ui_kit::Text::Note("baseline_repository"));
        });
        ui_kit::row(ui, crate::i18n::tr("new_project.baseline_commit_label"), |ui| {
            ui_kit::text(ui, &baseline_line, ui_kit::Text::Note("baseline_commit"));
        });
        if let Some(target) = &plan.target_ref {
            ui_kit::row(ui, crate::i18n::tr("new_project.baseline_target"), |ui| {
                ui_kit::text(ui, target, ui_kit::Text::MonoNote("baseline_target"));
            });
        }
        if plan.create_baseline {
            ui_kit::text(ui, crate::i18n::tr("new_project.baseline_files"), ui_kit::Text::Heading("baseline_files"));
            if plan.baseline_files.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("new_project.baseline_no_files"), ui_kit::Text::Note("baseline_no_files"));
            }
            for (path, file) in &plan.baseline_files {
                let digest = file.sha256.get(..12).unwrap_or(&file.sha256);
                let line = format!("{path}  {digest}  {}", file.mode);
                ui_kit::text(ui, &line, ui_kit::Text::MonoNote("baseline_file"));
            }
            if !plan.pending.is_empty() {
                ui_kit::text(ui, crate::i18n::tr("new_project.baseline_pending"), ui_kit::Text::Heading("baseline_pending"));
                for entry in &plan.pending {
                    ui_kit::text(ui, entry, ui_kit::Text::MonoNote("baseline_pending_entry"));
                }
            }
            ui_kit::text(ui, crate::i18n::tr("new_project.baseline_exclusions"), ui_kit::Text::Heading("baseline_exclusions"));
            for exclusion in &plan.exclusions {
                ui_kit::text(ui, exclusion, ui_kit::Text::Note("baseline_exclusion"));
            }
        }
    }
    if baseline.needs_identity {
        ui_kit::text(ui, crate::i18n::tr("new_project.baseline_identity"), ui_kit::Text::Note("baseline_identity"));
        let name_label = crate::i18n::tr("new_project.baseline_name");
        ui_kit::row(ui, name_label, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.name, "");
        });
        let email_label = crate::i18n::tr("new_project.baseline_email");
        ui_kit::row(ui, email_label, |ui| {
            let _ = ui_kit::text_field(ui, &mut baseline.email, "");
        });
    }
    if let Some(applied) = &baseline.applied {
        ui_kit::text(ui, crate::i18n::tr("new_project.baseline_applied"), ui_kit::Text::Report("baseline_applied", false));
        ui_kit::row(ui, crate::i18n::tr("new_project.baseline_branch"), |ui| {
            ui_kit::text(ui, &applied.branch, ui_kit::Text::MonoNote("baseline_branch"));
        });
        ui_kit::row(ui, crate::i18n::tr("new_project.baseline_commit"), |ui| {
            ui_kit::text(ui, &applied.commit, ui_kit::Text::MonoNote("baseline_commit_id"));
        });
    }
    if let Some(error) = &baseline.confirm_error {
        ui_kit::text(ui, error, ui_kit::Text::Report("baseline_confirm_error", true));
    }
}
