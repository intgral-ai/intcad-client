//! The Work Items baseline step after a project is made.
//!
//! It shows exactly what `WorkItems::plan_init` would create: the repository, the baseline files
//! and the exclusions, or the project files that need one commit when the repository already has
//! history. Nothing is written until the person confirms. When Git has no identity, the name and
//! email typed here are written into the repository's own configuration only; the same form is
//! opened as "Set Git name and email" from the Work Items view, including when a baseline exists.
//!
//! A refused preview or a failed confirmation shows a short, translated explanation and the next
//! action. The raw diagnostic stays in a collapsed, copyable **Technical details** section, and
//! the folder and the typed name and email are kept. A confirmation that failed after it could
//! write is never taken to have changed nothing: writes stay disabled until [`Baseline::reload`]
//! reads the project back. When Git cannot run, the step explains how to install it; on Windows
//! it offers the official Git for Windows site as a link that opens only when activated.

use std::path::{Path, PathBuf};

use intcad_project::work_items::{WorkItems, store::InitPlan};

use crate::ui_kit::BackingTooltipExt as _;
use crate::{SolveApp, ui_kit};

/// The official Git for Windows site. Fixed here, never taken from an error or a setting, and
/// opened only when the person activates the link; nothing is downloaded or installed for them.
pub const GIT_FOR_WINDOWS_URL: &str = "https://gitforwindows.org/";

/// Whether a failed confirmation may have left the project changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Readback {
    /// No confirmation failed after it could write.
    #[default]
    NotNeeded,
    /// A confirmation failed after it could have written (a repository, the local identity,
    /// objects or a ref). The preview may be stale: writes stay disabled until `reload`.
    Required,
    /// The project was read back after such a failure; the preview shows its current state.
    Done,
}

/// What the body asked for this frame, applied after the window is drawn.
enum Request {
    /// Read the project again: "Check again" after a refused preview, or the readback after a
    /// confirmation that may have written.
    Reload,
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
    /// Whether the last failed confirmation requires reading the project back before a write.
    pub readback: Readback,
    /// Technical details is expanded. Every new failure starts collapsed.
    details_open: bool,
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
            readback: Readback::NotNeeded,
            details_open: false,
        };
        baseline.reload();
        baseline
    }

    fn new_identity(root: &Path) -> Self {
        let mut baseline = Self::new(root);
        baseline.identity_mode = true;
        baseline
    }

    /// Read the project back without writing: the preview, whether Git has an identity, and
    /// whether Git runs at all. The folder and the typed name and email are kept. After a
    /// confirmation that may have written, a successful read is what allows another write.
    pub fn reload(&mut self) {
        self.plan = None;
        self.error = None;
        self.git_missing = false;
        self.needs_identity = false;
        self.details_open = false;
        match WorkItems::plan_init(&self.root) {
            Ok(plan) => {
                // Offer the identity form whenever Git has no author, even when the repository
                // already has a baseline: a missing identity later blocks every Work Items write
                // and the desktop needs one place to set it.
                self.needs_identity = !WorkItems::identity_available(&self.root).unwrap_or(false);
                self.plan = Some(plan);
                if self.readback == Readback::Required {
                    self.readback = Readback::Done;
                }
            }
            Err(error) => {
                let text = error.to_string();
                self.git_missing = matches!(error, intcad_project::work_items::StoreError::GitMissing(_));
                self.error = Some(text);
            }
        }
    }

    /// A write was attempted and failed: it may have changed the project, so the stale preview
    /// is kept (not re-read behind the person's back) and writes wait for [`Self::reload`].
    fn failed_after_possible_write(&mut self, error: impl ToString) -> String {
        self.readback = Readback::Required;
        error.to_string()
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

    /// Whether the confirm action may run with what was typed. Never while a failed confirmation
    /// waits for the project to be read back.
    pub fn ready(&self) -> bool {
        if self.applied.is_some() || self.error.is_some() || self.plan.is_none() || self.readback == Readback::Required {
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
    ///
    /// The checks before the first Git write refuse without changing anything. Once a write has
    /// been attempted, any failure may have left a repository, the local identity, objects or a
    /// ref behind: the step then requires [`Self::reload`] before it writes again.
    pub fn confirm(&mut self) -> Result<Applied, String> {
        if self.applied.is_some() {
            return Ok(self.applied.clone().expect("checked above"));
        }
        if self.readback == Readback::Required {
            return Err("the last attempt may have changed the project; read the project again before writing".into());
        }
        let Some(plan) = self.plan.clone() else {
            return Err(self.error.clone().unwrap_or_else(|| "the baseline preview is unavailable".into()));
        };
        if !self.identity_valid() && self.needs_identity {
            return Err("a Git name and email must not contain control characters or line breaks".into());
        }
        if self.identity_only() {
            if plan.create_repository {
                return Err("this project has no Git repository yet; set up version history first".into());
            }
            // An identity save never reads HEAD or the current branch, so it works on a detached
            // HEAD. The normal and identity-only forms share this path.
            let name = self.name.trim().to_string();
            let email = self.email.trim().to_string();
            // The name and email are two config writes: a failure may have saved one of them.
            WorkItems::set_local_identity(&self.root, &name, &email)
                .map_err(|error| self.failed_after_possible_write(error))?;
            self.needs_identity = false;
            self.confirm_error = None;
            self.readback = Readback::NotNeeded;
            let applied = Applied {
                branch: String::new(),
                commit: String::new(),
                identity_saved: true,
            };
            self.applied = Some(applied.clone());
            return Ok(applied);
        }
        if self.identity_mode {
            return Err("this action only sets a Git name and email; it never creates a project-files commit".into());
        }
        if self.branch_required() {
            return Err(
                "check out a branch before committing the project files; a detached HEAD has no branch to advance"
                    .into(),
            );
        }
        if !plan.create_repository && !plan.create_baseline && !self.needs_identity {
            return Err("this project already has version history".into());
        }
        let identity = if self.needs_identity {
            Some((self.name.trim().to_string(), self.email.trim().to_string()))
        } else {
            None
        };
        // From here on a failure may follow `git init`, the local identity, written objects or a
        // moved ref; the error does not say which. The stale preview stays until a readback.
        let store = WorkItems::apply_init_with_identity(
            &plan,
            identity.as_ref().map(|(name, email)| (name.as_str(), email.as_str())),
        )
        .map_err(|error| self.failed_after_possible_write(error))?;
        let branch = store.git().branch().map_err(|error| self.failed_after_possible_write(error))?;
        let commit = store.git().resolve("HEAD").map_err(|error| self.failed_after_possible_write(error))?;
        self.needs_identity = false;
        self.confirm_error = None;
        self.readback = Readback::NotNeeded;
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
    let mut request = None;
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_new_project_baseline"), "new", title)
        .cards(2.0)
        .actions(ok, cancel, None)
        .fields()
        .show(ctx, baseline.ready(), |ui| request = draw(&mut baseline, ui));
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if let Some(Request::Reload) = request {
        // A readback after a failure that may have written also re-reads the Work Items view, as
        // the failure did, and keeps the failure reason beside its setup banner. An identity-only
        // form never touched the repository's baseline, so the panel keeps an open comparison or
        // review.
        let refresh = baseline.readback == Readback::Required && !baseline.identity_mode && !baseline.identity_only();
        baseline.reload();
        if refresh {
            crate::tickets::work_items_setup_changed(app, baseline.confirm_error.clone());
        }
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
                    crate::tickets::work_items_record_changed(app);
                    return;
                }
                crate::tickets::work_items_setup_changed(app, None);
            }
            Err(error) => {
                baseline.confirm_error = Some(error.clone());
                baseline.scroll_to_confirm_error = true;
                baseline.details_open = false;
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

/// How to get Git when it cannot run. On Windows: Git for Windows from its official site, on
/// PATH, then a restart, with the site as a link that opens only when activated. Elsewhere: the
/// same steps without the Windows download. Both name the 2.26 floor apart from the operations
/// that need 2.34.
fn git_guidance(ui: &mut egui::Ui) {
    let windows = ui.ctx().os() == egui::os::OperatingSystem::Windows;
    let install = if windows {
        crate::i18n::tr("ui.work_items_baseline_install_windows")
    } else {
        crate::i18n::tr("ui.work_items_baseline_install")
    };
    ui_kit::text(ui, install, ui_kit::Text::Report("baseline_install", true));
    if windows {
        let t = crate::theme::Tokens::get();
        let label = crate::i18n::tr("ui.work_items_baseline_install_link");
        // egui opens the address only on a click or keyboard activation of this link.
        let response = ui
            .hyperlink_to(egui::RichText::new(label).size(t.font_label), GIT_FOR_WINDOWS_URL)
            .backing_on_hover_text(GIT_FOR_WINDOWS_URL);
        crate::scenario::publish_target("dialog:baseline:git_for_windows", response.rect);
    }
    let versions = crate::i18n::tr("ui.work_items_baseline_git_versions");
    ui_kit::text(ui, versions, ui_kit::Text::Note("baseline_git_versions"));
}

/// The raw diagnostics, collapsed until the person opens them, with a Copy action for the exact
/// text.
fn technical_details(ui: &mut egui::Ui, open: &mut bool, raw: &str) {
    let label = crate::i18n::tr("ui.work_items_baseline_details");
    let toggle = ui_kit::disclosure_label_button(ui, label, *open);
    crate::scenario::publish_target("dialog:baseline:details", toggle.rect);
    if toggle.clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    let text = ui_kit::text(ui, raw, ui_kit::Text::MonoNote("baseline_details_text"));
    crate::scenario::publish_rect("dialog:baseline:details_text", text.rect);
    let copy = ui_kit::button(ui, crate::i18n::tr("ui.work_items_baseline_copy_details"), ui_kit::Button::Small);
    crate::scenario::publish_target("dialog:baseline:copy_details", copy.rect);
    if copy.clicked() {
        ui.ctx().copy_text(raw.to_owned());
    }
}

/// The preview body: what would be created, the exact files and exclusions, and the identity
/// fields when Git has none. A failure shows its explanation and next action first.
fn draw(baseline: &mut Baseline, ui: &mut egui::Ui) -> Option<Request> {
    let mut request = None;
    let intro = if baseline.identity_mode {
        crate::i18n::tr("ui.work_items_baseline_identity_intro")
    } else {
        crate::i18n::tr("ui.work_items_baseline_intro")
    };
    ui_kit::text(ui, intro, ui_kit::Text::Note("baseline_intro"));
    if baseline.error.is_some() {
        if baseline.git_missing {
            // Git on PATH is read when Intcad starts, so the next step is a restart, not a retry.
            git_guidance(ui);
        } else {
            let explanation = crate::i18n::tr("ui.work_items_baseline_preview_failed");
            ui_kit::text(ui, explanation, ui_kit::Text::Report("baseline_error", true));
            let again = ui_kit::button(ui, crate::i18n::tr("ui.work_items_baseline_check_again"), ui_kit::Button::Normal);
            crate::scenario::publish_target("dialog:baseline:check_again", again.rect);
            if again.clicked() {
                request = Some(Request::Reload);
            }
        }
    }
    if baseline.confirm_error.is_some() {
        // The failure stays at the top of the scrolling body: at a 1024x720 window the bottom
        // of a long baseline list is out of view, and a person who pressed Confirm must see why
        // nothing happened. A fresh failure scrolls this first line into view.
        let (explanation, alert) = match baseline.readback {
            Readback::Required => (crate::i18n::tr("ui.work_items_baseline_confirm_interrupted"), true),
            Readback::Done => (crate::i18n::tr("ui.work_items_baseline_confirm_read_back"), false),
            Readback::NotNeeded => (crate::i18n::tr("ui.work_items_baseline_confirm_refused"), true),
        };
        let response = ui_kit::text(ui, explanation, ui_kit::Text::Report("baseline_confirm_error", alert));
        if baseline.scroll_to_confirm_error {
            response.scroll_to_me(Some(egui::Align::TOP));
            baseline.scroll_to_confirm_error = false;
        }
        if baseline.readback == Readback::Required {
            let read = ui_kit::button(ui, crate::i18n::tr("ui.work_items_baseline_readback"), ui_kit::Button::Normal);
            crate::scenario::publish_target("dialog:baseline:readback", read.rect);
            if read.clicked() {
                request = Some(Request::Reload);
            }
        }
    }
    let raw: Vec<&str> = [baseline.error.as_deref(), baseline.confirm_error.as_deref()].into_iter().flatten().collect();
    if !raw.is_empty() {
        technical_details(ui, &mut baseline.details_open, &raw.join("\n"));
    }
    // The preview names the folder only when it can be read; a failure still says which folder
    // the step keeps.
    if baseline.error.is_some() || baseline.readback == Readback::Required {
        let folder = baseline.root.display().to_string();
        ui_kit::row(ui, crate::i18n::tr("ui.work_items_baseline_folder"), |ui| {
            ui_kit::text(ui, &folder, ui_kit::Text::MonoNote("baseline_folder"));
        });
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
    // After a failure that may have written, the preview describes the project as it was before
    // the attempt: it stays hidden until the readback replaces it.
    if !baseline.identity_mode
        && baseline.readback != Readback::Required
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
    request
}
