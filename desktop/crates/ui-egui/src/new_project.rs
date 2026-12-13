//! The New Project window: a name and the folder to make the project in.
//!
//! Create makes the project folder, saves the open design into it and then shows the Work Items
//! baseline preview. The project functions are called directly on the owner, never through the
//! Engine (`project.create` and `project.attach` are window actions, not Engine commands).
//!
//! A refusal is explained in a short, translated sentence with the next action. The project
//! layer's own text stays behind a collapsed, copyable **Technical details**, and the typed name
//! and folder are kept. The explanation is chosen from the error's variant and from the folder
//! on disk (`Project::locate`, a `.git` at or above it), never from the error's text.

use std::path::{Path, PathBuf};

use intcad_project::project::{Project, ProjectError};
use serde_json::json;

use crate::{SolveApp, new_project_baseline, ui_kit};

/// Whether the window makes a new folder or adds `.intcad/` beside an existing design.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    New,
    Beside { design: String },
}

/// Why the project functions refused, as the window explains it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The folder is inside the IntCAD project rooted here (`Project::locate`, the lookup the
    /// project layer refuses with).
    NestedProject(PathBuf),
    /// The project folder would sit inside a Git repository rooted above it.
    NestedRepository,
    /// A folder with the project's name exists (Create), or unfinished `.intcad` files sit beside
    /// the design (beside a design).
    Exists,
    /// Anything else: a general explanation, with the reason under Technical details.
    Other,
}

/// What is being typed, and the last refusal from the project functions.
pub struct NewProject {
    pub name: String,
    pub folder: String,
    pub mode: Mode,
    /// The project layer's own refusal text, shown only under Technical details.
    pub error: Option<String>,
    /// What that refusal means for the person; the window explains this one.
    pub refusal: Option<Refusal>,
    /// Technical details is expanded. Every new refusal starts collapsed.
    details_open: bool,
}

impl NewProject {
    fn new(name: String, folder: String, mode: Mode) -> Self {
        Self { name, folder, mode, error: None, refusal: None, details_open: false }
    }

    fn refused(&mut self, error: &ProjectError, refusal: Refusal) {
        self.error = Some(error.to_string());
        self.refusal = Some(refusal);
        self.details_open = false;
    }
}

/// Open the window with the active design's name and the last chosen folder (else the home
/// folder).
pub fn open(app: &mut SolveApp) {
    let folder = app.last_project_folder.clone().or_else(home_folder).unwrap_or_default();
    app.new_project = Some(NewProject::new(app.session.doc.name.clone(), folder, Mode::New));
    app.home.open = false;
}

/// Open the same window for a saved design that has no project beside it. The design's folder is
/// fixed; the name is the design's.
pub fn open_beside(app: &mut SolveApp, design: &str) {
    let path = Path::new(design);
    let name = path.file_stem().and_then(|stem| stem.to_str()).unwrap_or("design").to_string();
    let folder = path.parent().map(|parent| parent.display().to_string()).unwrap_or_default();
    app.new_project = Some(NewProject::new(name, folder, Mode::Beside { design: design.to_string() }));
    app.home.open = false;
}

/// Ask the host for a folder. Cancelling leaves the window and its folder as they were.
pub(crate) fn choose_folder(app: &mut SolveApp) {
    app.pick_folder(|app, path| {
        if let Some(path) = path
            && let Some(dialog) = app.new_project.as_mut()
        {
            dialog.folder = path;
            dialog.error = None;
            dialog.refusal = None;
            dialog.details_open = false;
        }
    });
}

/// Make the project and save the open design into it through the normal save path. A failed save
/// removes the folder just made, so a retry never finds half a project.
pub fn create_project(app: &mut SolveApp, name: &str, folder: &str) -> Result<String, String> {
    create(app, name, folder).map_err(|error| error.to_string())
}

fn create(app: &mut SolveApp, name: &str, folder: &str) -> Result<String, ProjectError> {
    // The project layer writes the files, the desktop save command writes the open design, and
    // a failed save removes the folder it made. Both this window and `project.create` share the
    // same helper so their cleanup cannot drift apart.
    let made = intcad_project::project::create_saved(Path::new(folder), name, name, |design| {
        app.run("file.save_as", json!({ "path": design.to_string_lossy(), "overwrite": true }))
            .map(|_| ())
    })?;
    let root = made.project.root().to_string_lossy().into_owned();
    crate::tickets::project_changed(app);
    Ok(root)
}

/// Add `.intcad/` beside a saved design. The design itself is neither moved nor rewritten.
pub fn attach_project(app: &mut SolveApp, design: &str) -> Result<String, String> {
    attach(app, design).map_err(|error| error.to_string())
}

fn attach(app: &mut SolveApp, design: &str) -> Result<String, ProjectError> {
    let made = intcad_project::project::attach(Path::new(design))?;
    let root = made.project.root().to_string_lossy().into_owned();
    crate::tickets::project_changed(app);
    Ok(root)
}

/// Whether `folder` or a folder above it holds `.git`: a repository, or a linked worktree's
/// `.git` file.
fn repository_at_or_above(folder: &Path) -> bool {
    folder.ancestors().any(|at| std::fs::symlink_metadata(at.join(".git")).is_ok())
}

/// Explain a Create refusal from the error's variant and the chosen folder on disk.
///
/// `create` refuses a bad name, an unusable folder spelling, a folder inside a project and a
/// folder inside a repository all as `Invalid` for the project, and checks the name first. The
/// folder is therefore read here: a folder inside a project or a repository is refused even once
/// the name is fixed, so explaining it is never wrong. Anything else is `Other`.
fn classify_create(parent: &Path, error: &ProjectError) -> Refusal {
    match error {
        ProjectError::TargetExists { .. } => Refusal::Exists,
        ProjectError::Invalid { file, .. } if file == "project" => {
            if let Some(project) = Project::locate(parent) {
                Refusal::NestedProject(project)
            } else if repository_at_or_above(parent) {
                Refusal::NestedRepository
            } else {
                Refusal::Other
            }
        }
        _ => Refusal::Other,
    }
}

/// Explain a refusal to add a project beside `design` from the error's variant and the design's
/// folder on disk. A repository rooted at that folder is allowed; one above it is not.
fn classify_attach(design: &Path, error: &ProjectError) -> Refusal {
    let Some(folder) = design.parent() else { return Refusal::Other };
    match error {
        ProjectError::AlreadyInProject { .. } => Project::locate(folder).map_or(Refusal::Other, Refusal::NestedProject),
        ProjectError::TargetExists { .. } => Refusal::Exists,
        ProjectError::Invalid { file, .. }
            if file == "project"
                && std::fs::symlink_metadata(folder.join(".git")).is_err()
                && folder.parent().is_some_and(repository_at_or_above) =>
        {
            Refusal::NestedRepository
        }
        _ => Refusal::Other,
    }
}

/// The short explanation and next action for a refusal.
fn explanation(refusal: &Refusal, beside: bool) -> String {
    let project = |id: &str, root: &Path| crate::i18n::format(id, &[("project", &root.display().to_string())]);
    match (refusal, beside) {
        (Refusal::NestedProject(root), false) => project("ui.work_items_new_project_nested_project", root),
        (Refusal::NestedProject(root), true) => project("ui.work_items_new_project_nested_project_beside", root),
        (Refusal::NestedRepository, false) => crate::i18n::tr("ui.work_items_new_project_nested_repository").to_owned(),
        (Refusal::NestedRepository, true) => crate::i18n::tr("ui.work_items_new_project_nested_repository_beside").to_owned(),
        (Refusal::Exists, false) => crate::i18n::tr("ui.work_items_new_project_exists").to_owned(),
        (Refusal::Exists, true) => crate::i18n::tr("ui.work_items_new_project_exists_beside").to_owned(),
        (Refusal::Other, false) => crate::i18n::tr("ui.work_items_new_project_failed").to_owned(),
        (Refusal::Other, true) => crate::i18n::tr("ui.work_items_new_project_failed_beside").to_owned(),
    }
}

/// Draw the window when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut dialog) = app.new_project.take() else { return };
    let mut choose = false;
    let title = crate::i18n::tr("new_project.title");
    let beside = matches!(dialog.mode, Mode::Beside { .. });
    let valid = beside || (!dialog.name.trim().is_empty() && !dialog.folder.trim().is_empty());
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_new_project"), "new", title)
        .actions(crate::i18n::tr("ui.create"), crate::i18n::tr("ui.cancel"), None)
        .fields()
        .show(ctx, valid, |ui| {
            let name = crate::i18n::tr("new_project.name");
            ui_kit::row(ui, name, |ui| {
                let _ = ui_kit::text_field(ui, &mut dialog.name, "");
            });
            let location = crate::i18n::tr("new_project.location");
            ui_kit::row(ui, location, |ui| {
                if !beside && ui_kit::button(ui, crate::i18n::tr("new_project.choose"), ui_kit::Button::Normal).clicked() {
                    choose = true;
                }
                ui_kit::text(ui, &dialog.folder, ui_kit::Text::Note("folder"));
            });
            if let Mode::Beside { design } = &dialog.mode {
                let hint = crate::i18n::format("new_project.beside_hint", &[("design", design)]);
                ui_kit::text(ui, &hint, ui_kit::Text::Note("beside"));
            }
            if let Some(error) = &dialog.error {
                let refusal = dialog.refusal.clone().unwrap_or(Refusal::Other);
                ui_kit::text(ui, &explanation(&refusal, beside), ui_kit::Text::Report("error", true));
                new_project_baseline::technical_details(ui, "new_project", &mut dialog.details_open, error);
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok {
        let folder = dialog.folder.trim().to_string();
        let result = match &dialog.mode {
            Mode::New => create(app, dialog.name.trim(), &folder).map_err(|error| {
                let refusal = classify_create(Path::new(&folder), &error);
                (error, refusal)
            }),
            Mode::Beside { design } => attach(app, design).map_err(|error| {
                let refusal = classify_attach(Path::new(design), &error);
                (error, refusal)
            }),
        };
        match result {
            Ok(root) => {
                // A new project saved the open design into it; its tab is this design. The
                // baseline step follows the project files and, for Create, the saved design.
                app.last_project_folder = Some(folder);
                new_project_baseline::open(app, Path::new(&root));
                return;
            }
            // The name and folder stay as typed; only the refusal is recorded.
            Err((error, refusal)) => dialog.refused(&error, refusal),
        }
    }
    app.new_project = Some(dialog);
    if choose {
        choose_folder(app);
    }
}

/// The home folder a new project starts in.
fn home_folder() -> Option<String> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(|home| home.to_string_lossy().into_owned())
}
