//! The New Project window: a name and the folder to make the project in.
//!
//! Create saves the open design in the project folder. These actions bypass the Engine (`project.create` and `project.attach` are window actions, not Engine commands).
//!
//! A refusal is explained in a short, translated sentence with the next action. The project
//! layer's own text stays behind a collapsed, copyable **Technical details**, beside the typed
//! name and folder. The project layer decides the typed [`Refusal`] where it refuses; the window
//! never re-reads the disk or the text.

use std::path::Path;

use intcad_project::project::{NameRule, ProjectError, Refusal};
use serde_json::json;

use crate::{SolveApp, ui_kit};

/// Whether the window makes a new folder or adds `.intcad/` beside an existing design.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    New,
    Beside { design: String },
}

/// What is being typed, and the last refusal from the project functions.
pub struct NewProject {
    pub name: String,
    pub folder: String,
    pub mode: Mode,
    /// The project layer's own refusal text, shown only under Technical details.
    pub error: Option<String>,
    /// The typed reason for that refusal; the window explains this one.
    pub refusal: Option<Refusal>,
    /// Technical details is expanded. Every new refusal starts collapsed.
    details_open: bool,
}

impl NewProject {
    fn new(name: String, folder: String, mode: Mode) -> Self {
        Self { name, folder, mode, error: None, refusal: None, details_open: false }
    }

    fn refused(&mut self, error: &ProjectError) {
        self.error = Some(error.to_string());
        self.refusal = Some(error.refusal());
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
    Ok(root)
}

/// Add `.intcad/` beside a saved design. The design itself is neither moved nor rewritten.
fn attach(design: &str) -> Result<String, ProjectError> {
    let made = intcad_project::project::attach(Path::new(design))?;
    let root = made.project.root().to_string_lossy().into_owned();
    Ok(root)
}

/// The short explanation and next action for a refusal.
fn explanation(refusal: &Refusal, beside: bool) -> String {
    match (refusal, beside) {
        (Refusal::FolderExists, false) => crate::i18n::tr("new_project.folder_exists").to_owned(),
        (Refusal::FolderExists, true) => crate::i18n::tr("new_project.folder_exists_beside").to_owned(),
        (Refusal::AlreadyInProject { .. }, _) => {
            crate::i18n::tr("new_project.inside_project_beside").to_owned()
        }
        // Only Create reaches this refusal; beside a design finds the project and says so.
        (Refusal::InsideProject { .. }, _) => crate::i18n::tr("new_project.inside_project").to_owned(),
        (Refusal::Name { rule: NameRule::TooLong { max } }, _) => {
            crate::i18n::format("new_project.name_too_long", &[("max", &max.to_string())])
        }
        (Refusal::Name { rule: NameRule::PathSeparator }, _) => {
            crate::i18n::tr("new_project.name_separator").to_owned()
        }
        (Refusal::Name { rule: NameRule::Empty | NameRule::UnusableHere }, _) => {
            crate::i18n::tr("new_project.name_unusable").to_owned()
        }
        (Refusal::Other, false) => crate::i18n::tr("new_project.failed").to_owned(),
        (Refusal::Other, true) => crate::i18n::tr("new_project.failed_beside").to_owned(),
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
                technical_details(ui, error, "new_project", &mut dialog.details_open);
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok {
        let folder = dialog.folder.trim().to_string();
        let result = match &dialog.mode {
            Mode::New => create(app, dialog.name.trim(), &folder),
            Mode::Beside { design } => attach(design),
        };
        match result {
            Ok(_) => {
                app.last_project_folder = Some(folder);
                return;
            }
            // The name and folder stay as typed; only the refusal is recorded.
            Err(error) => dialog.refused(&error),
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

fn technical_details(ui: &mut egui::Ui, raw: &str, key: &'static str, open: &mut bool) {
    let toggle = ui_kit::disclosure_label_button(ui, crate::i18n::tr("ui.technical_details"), *open);
    crate::scenario::publish_handle(&format!("dialog:details:{key}"), toggle.rect.center());
    if toggle.clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    let t = crate::theme::Tokens::get();
    let scroll = egui::ScrollArea::vertical()
        .id_salt(("project_details", key))
        .max_height(t.control_height * 5.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut text = ReadOnlyText::new(raw);
            let response = ui.add(
                egui::TextEdit::multiline(&mut text)
                    .id(egui::Id::new(("project_details_text", key)))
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
    let copy = ui_kit::button(ui, crate::i18n::tr("ui.copy"), ui_kit::Button::Normal);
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
