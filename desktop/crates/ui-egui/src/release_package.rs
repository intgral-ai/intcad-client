//! File › Export Release Package… (BM-8): the folder a shop quotes every made part from, written
//! by `file.export_release` (each made part's STEP file and flat patterns, the bill of materials
//! and a manifest). The menu item asks for the folder first, as other exports ask for a file;
//! programmatic calls (`app.run`, the control channel, MCP, `intcad-cli`) give `path` and open no
//! dialog. The window then says whether the package is ready to send to a shop, each reason it
//! is not in words (a flat pattern a fillet changed names the fillet, its engine words on hover),
//! how many files were written, and offers Show in folder where the host has it. In the desktop
//! app the package is written beside the window, from a copy of the design that keeps its file,
//! so the window shows how far it is and Cancel stops it; headless, in tests and on the web, here.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use egui::RichText;
use serde_json::{Value, json};
use solidcraft_engine::doc::progress::Progress;

use crate::SolveApp;
use crate::i18n::{format, tr};
use crate::theme::Tokens;
use crate::ui_kit::BackingTooltipExt as _;

/// The command the window runs.
const COMMAND: &str = "file.export_release";

/// The Release Package window.
pub struct ReleaseWindow {
    /// The folder picked.
    pub folder: String,
    /// What `file.export_release` answered: the package written, or why nothing was. `None`
    /// while it is written beside the window.
    pub outcome: Option<Result<Value, String>>,
    /// Whether the reply is a cancel asked for here: the folder is as it was.
    pub cancelled: bool,
    /// The package written beside the window.
    working: Option<Working>,
}

/// The package written beside the window: its reply to come, and what stops it.
struct Working {
    rx: Receiver<Result<Value, String>>,
    progress: Arc<Progress>,
}

impl Drop for Working {
    /// A package no longer wanted (the window closed, another one started, the document left)
    /// stops at the engine's next file; its folder stays as it was.
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

/// File › Export Release Package…: ask for the folder, then write the package there. Where the
/// host has no folder dialog (the web), the status line says so.
pub fn start(app: &mut SolveApp) {
    if !crate::toolbar::FileAction::Command(COMMAND).enabled(app) {
        return;
    }
    if app.services.pick_folder.is_none() {
        app.set_status(tr("ui.release.no_folder_dialog").to_string(), true);
        return;
    }
    app.pick_folder(|app, folder| {
        if let Some(folder) = folder {
            export(app, folder);
        }
    });
}

/// Write the release package into `folder` and open the window on it.
pub fn export(app: &mut SolveApp, folder: String) {
    let params = json!({ "path": folder });
    // A package still being written for an earlier pick is no longer wanted.
    app.release = None;
    // The worker runs the engine on a copy and so never passes `SolveApp::run`'s destination
    // check: refuse a folder inside the project's own records here, before it starts.
    let refused = crate::save_job::destination_refusal(&app.session, COMMAND, &params)
        .map(|reason| crate::i18n::format(reason, &[]));
    let working = if refused.is_none() && app.apply_off_thread.is_some() { beside(app, params.clone()) } else { None };
    let outcome = match refused {
        Some(reason) => Some(Err(reason)),
        None if working.is_some() => None,
        None => Some(app.run(COMMAND, params)),
    };
    if matches!(outcome, Some(Err(_))) {
        // The window says why, in words; the status line would say it again in the engine's.
        app.status = None;
    }
    app.release = Some(ReleaseWindow { folder, outcome, cancelled: false, working });
}

/// `file.export_release` with `params` on a copy of the session, on a thread of its own; `None`
/// when no thread starts (the web has none).
fn beside(app: &SolveApp, params: Value) -> Option<Working> {
    let mut copy = app.session.scratch();
    // `scratch` drops the file; the package records the design file it was made from, and
    // whether the design has changes not saved there.
    copy.path = app.session.path.clone();
    copy.unassigned_material_mass = app.preferences.unassigned_material_mass;
    let progress = Arc::new(Progress::default());
    let watched = progress.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("release-package".into())
        .spawn(move || {
            #[cfg(test)]
            let _held = HOLD.lock();
            let reply = solidcraft_engine::doc::progress::watch(watched, || copy.execute(COMMAND, &params));
            let _ = tx.send(reply.map_err(|e| e.to_string()));
        })
        .ok()?;
    Some(Working { rx, progress })
}

/// Where a reason is: its rows by item, as the bill of materials' warnings say it.
fn at(rows: &Value) -> String {
    crate::bom_panel::items_words(rows)
}

/// One line for each reason the package is not ready, in the interface's language, with the
/// engine's own words on hover where it has any: a file not written names its body and why (the
/// feature that changed a sheet metal body, the design it comes from, a mesh body, an open
/// surface); a finish or process missing reads as the bill of materials' warning; a reason the
/// engine adds later shows its code word.
pub(crate) fn reasons(reply: &Value) -> Vec<(String, Option<String>)> {
    let mut lines = Vec::new();
    for r in reply["not_ready"].as_array().into_iter().flatten() {
        let code = r["code"].as_str().unwrap_or_default();
        let details: Vec<&str> = r["details"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let hover = (!details.is_empty()).then(|| details.join("\n"));
        let line = match code {
            "part_number_conflict" => format("ui.release.part_number_conflict", &[("where", &at(&r["rows"])), ("numbers", &details.join(", "))]),
            "material_not_graded" => format("ui.release.material_not_graded", &[("where", &at(&r["rows"]))]),
            "flat_pattern_not_written" | "step_not_written" | "body_not_closed" => {
                let skipped: Vec<&Value> = reply["not_written"].as_array().into_iter().flatten().filter(|s| s["code"] == r["code"]).collect();
                for s in &skipped {
                    // A part without a row (the design itself, say) goes by its file's name.
                    let part = || s["file"].as_str().map(|f| f.strip_suffix(".step").unwrap_or(f).to_string()).unwrap_or_default();
                    let (place, body) = (if s["row"].is_null() { part() } else { at(&json!([s["row"]])) }, s["body"].as_str().unwrap_or_default());
                    let line = match (s["feature"].as_str(), s["design"].as_str()) {
                        _ if code == "step_not_written" => format("ui.release.step_mesh", &[("where", &place), ("body", body)]),
                        _ if code == "body_not_closed" => format("ui.release.body_not_closed", &[("where", &place), ("body", body)]),
                        (Some(feature), _) => format("ui.release.flat_pattern_feature", &[("where", &place), ("body", body), ("feature", feature)]),
                        (None, Some(design)) => format("ui.release.flat_pattern_linked", &[("where", &place), ("body", body), ("design", design)]),
                        (None, None) => format("ui.release.flat_pattern", &[("where", &place), ("body", body)]),
                    };
                    lines.push((line, s["reason"].as_str().map(str::to_string)));
                }
                if !skipped.is_empty() {
                    continue;
                }
                crate::bom_panel::warning_words(r)
            }
            "feature_failed" => format("ui.release.feature_failed", &[("features", &details.join(", "))]),
            "timeline_rolled_back" => format("ui.release.timeline_rolled_back", &[("feature", &details.join(", "))]),
            "design_file_changed" => tr("ui.release.design_file_changed").to_string(),
            "unsaved_changes" => tr("ui.release.unsaved_changes").to_string(),
            "never_saved" => tr("ui.release.never_saved").to_string(),
            "design_file_unreadable" => tr("ui.release.design_file_unreadable").to_string(),
            // `finish_missing`, `process_missing` and any code the engine adds later.
            _ => crate::bom_panel::warning_words(r),
        };
        lines.push((line, hover));
    }
    lines
}

/// Why nothing was written, in words: a folder holding something no package wrote names it.
fn refusal(error: &str) -> String {
    let message = error.replace(&format!("invalid parameters for `{COMMAND}`: "), "").replace(&format!("{COMMAND}: "), "");
    match message.split_once("it holds `").and_then(|(_, rest)| rest.split_once('`')) {
        Some((name, _)) => format("ui.release.foreign", &[("name", name)]),
        None => format("ui.release.failed", &[("error", &message)]),
    }
}

/// Draw the window when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut w) = app.release.take() else { return };
    // The package written beside the window: in yet?
    if let Some(job) = w.working.take() {
        match job.rx.try_recv() {
            Ok(reply) => {
                w.cancelled = reply.is_err() && job.progress.is_cancelled();
                if reply.is_ok() {
                    // Its echo, as when it runs here. A refusal the window says itself.
                    app.finish_command(COMMAND, &reply);
                }
                w.outcome = Some(reply);
            }
            Err(TryRecvError::Empty) => {
                w.working = Some(job);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(TryRecvError::Disconnected) => w.outcome = Some(Err(tr("ui.release.lost").to_string())),
        }
    }
    let t = Tokens::get();
    let show_in_folder = !cfg!(target_arch = "wasm32") && app.services.show_in_folder.is_some();
    let (mut cancel, mut open_folder) = (false, false);
    let title = tr("ui.release.title").to_string();
    let closed = crate::ui_kit::Window::new(egui::Id::new("sc_release_package"), "export", &title).cards(3.0).show_body(ctx, |ui| {
        ui.label(RichText::new(format("ui.release.folder", &[("folder", &w.folder)])).color(t.text_dim));
        if let Some(job) = &w.working {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("ui.release.working"));
            });
            match job.progress.work() {
                Some(("release_files", done, total)) => {
                    ui.label(
                        RichText::new(format("ui.release.making", &[("done", &done.to_string()), ("total", &total.to_string())])).color(t.text_dim),
                    );
                }
                Some(("release_write", done, total)) => {
                    ui.label(
                        RichText::new(format("ui.release.writing", &[("done", &done.to_string()), ("total", &total.to_string())])).color(t.text_dim),
                    );
                }
                _ => {}
            }
            if crate::ui_kit::button(ui, tr("ui.cancel"), crate::ui_kit::Button::Normal).clicked() {
                cancel = true;
            }
            return;
        }
        match &w.outcome {
            Some(Ok(reply)) => {
                if reply["ready"] == true {
                    ui.label(RichText::new(tr("ui.release.ready")).strong());
                } else {
                    ui.label(RichText::new(tr("ui.release.not_ready")).strong().color(t.warning));
                    for (line, hover) in reasons(reply) {
                        let label = ui.label(RichText::new(line).color(t.warning));
                        if let Some(hover) = hover {
                            label.backing_on_hover_text(hover);
                        }
                    }
                }
                ui.separator();
                let count = |key: &str| reply[key].as_array().map_or(0, Vec::len).to_string();
                ui.label(format("ui.release.files", &[("count", &count("files"))]));
                if reply["replaced"].as_array().is_some_and(|r| !r.is_empty()) {
                    ui.label(RichText::new(format("ui.release.replaced", &[("count", &count("replaced"))])).color(t.text_dim));
                }
                if let Some(left) = reply["left_behind"].as_str() {
                    ui.label(RichText::new(format("ui.release.left_behind", &[("folder", left)])).color(t.text_dim));
                }
                if show_in_folder && crate::ui_kit::button(ui, crate::i18n::tr_label("Show in folder"), crate::ui_kit::Button::Normal).clicked() {
                    open_folder = true;
                }
            }
            Some(Err(_)) if w.cancelled => {
                ui.label(tr("ui.release.cancelled"));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(refusal(e)).color(t.error));
            }
            None => {}
        }
    });
    if cancel && let Some(job) = &w.working {
        // The engine stops at its next file; the reply says whether it did before writing.
        job.progress.cancel();
    }
    if open_folder && let Some(show) = &app.services.show_in_folder {
        // The host shows the folder a file is in: the package's own manifest.
        show(&std::path::Path::new(&w.folder).join("manifest.json").to_string_lossy());
    }
    if !closed {
        app.release = Some(w);
    }
}

/// Held by a test to keep the package written beside the window from finishing.
#[cfg(test)]
static HOLD: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::path::{Path, PathBuf};
    use std::rc::Rc;

    use serde_json::{Value, json};

    use crate::scenario::Harness;

    /// A made part, PL-100, without material, finish or process, in a design never saved.
    fn plate(h: &mut Harness) {
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3, "body_name": "PlateBody"})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "part_number": "PL-100"})).unwrap();
    }

    /// The same part ready for a shop: a library grade, a process and a finish, saved.
    fn ready_plate(h: &mut Harness) {
        plate(h);
        h.app.run("component.material.set", json!({"component": "Plate", "material": "6061-T6", "acknowledge_reference": true})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "process": "Laser cutting", "finish": "Anodize, clear"})).unwrap();
        let file = h.dir.join("plate.sc");
        h.app.run("file.save", json!({"path": file})).unwrap();
    }

    /// The host's folder dialog answers `folder` (`None`: cancelled); how often it was asked.
    fn folder_dialog(h: &mut Harness, folder: Option<PathBuf>) -> Rc<Cell<usize>> {
        let asked = Rc::new(Cell::new(0));
        let count = asked.clone();
        h.app.services.pick_folder = Some(Box::new(move || {
            count.set(count.get() + 1);
            Box::pin(std::future::ready(folder.as_ref().map(|f| f.to_string_lossy().into_owned())))
        }));
        asked
    }

    /// The files in `folder`, by name, sorted.
    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|d| d.filter_map(Result::ok).map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Frames until the package written beside the window is in.
    fn wait_for_outcome(h: &mut Harness) {
        for _ in 0..400 {
            h.frames(1);
            if h.app.release.as_ref().is_some_and(|w| w.outcome.is_some()) {
                h.frames(1);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        panic!("the release package never came back");
    }

    /// BM-8: File › Export Release Package… asks for a folder first (other exports ask for a
    /// file), writes the package there, and the window says it is not ready with each reason in
    /// words, how many files were written, and opens the folder with Show in folder.
    #[test]
    fn file_export_asks_for_a_folder_and_the_window_says_why_the_package_is_not_ready() {
        let mut h = Harness::new();
        plate(&mut h);
        h.app.preferences.language = "en".into();
        let folder = h.dir.join("package");
        let asked = folder_dialog(&mut h, Some(folder.clone()));
        let shown: Rc<RefCell<Vec<PathBuf>>> = Rc::default();
        let seen = shown.clone();
        h.app.services.show_in_folder = Some(Box::new(move |path| seen.borrow_mut().push(PathBuf::from(path))));
        h.ctx.data_mut(|d| d.insert_temp(egui::Id::new("sc_file_menu"), true));
        h.frames(2);
        h.step(&json!({"widget": "Export Release Package…"})).unwrap();
        h.frames(2);
        assert_eq!(asked.get(), 1, "the folder is asked for first");
        assert_eq!(names_in(&folder), ["PL-100.step", "bom.csv", "bom.json", "manifest.json"], "the package is in the folder picked");
        assert_eq!(crate::control::open_windows(&h.app), ["file.export_release"], "the window is open");
        for line in [
            "Not ready to send to a shop. The files are written; first settle these:",
            "Item 1: a made part's material has no grade, or a body has no material",
            "Item 1: no finish",
            "Item 1: no process",
            "The design was never saved: save it, then export again.",
            "4 files written.",
        ] {
            assert!(h.widget(line).is_some(), "the window says: {line}");
        }
        h.step(&json!({"widget": "Show in folder"})).unwrap();
        // The service shows the folder a file is in: the package's own manifest.
        assert_eq!(*shown.borrow(), [folder.join("manifest.json")]);
    }

    /// BM-8's fillet case: a sheet metal bracket a fillet changed has no flat pattern in the
    /// package, and the window names the fillet, in English and in Chinese.
    #[test]
    fn a_flat_pattern_a_fillet_changed_is_not_written_and_the_window_names_the_fillet() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Bracket"})).unwrap();
        h.app
            .run(
                "sheet.manage_rules",
                json!({"name": "AL2", "thickness": "2 mm", "k_factor": 0.5, "bend_radius": "1 mm", "gap": "0.5 mm", "active": true}),
            )
            .unwrap();
        h.app.run("sketch.create", json!({"plane": "XY", "name": "Base"})).unwrap();
        h.app.run("sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [30, 20]})).unwrap();
        h.app.run("sketch.finish", json!({})).unwrap();
        h.app.run("sheet.flange", json!({"sketch": "Base", "body_name": "BracketBody"})).unwrap();
        h.app.run("sheet.flange", json!({"edges": [[15, 0, 2]], "height": 15})).unwrap();
        h.app.run("solid.fillet", json!({"edges": [[30, 20, 1]], "radius": 5})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app
            .run(
                "component.metadata.set",
                json!({"component": "Bracket", "part_number": "BR-200", "revision": "A", "process": "Laser cutting and bending", "finish": "None (as cut)"}),
            )
            .unwrap();
        h.app.run("component.material.set", json!({"component": "Bracket", "material": "5052-H32", "acknowledge_reference": true})).unwrap();
        h.app.run("file.save", json!({"path": h.dir.join("bracket.sc")})).unwrap();
        h.app.preferences.language = "en".into();
        let folder = h.dir.join("package");
        super::export(&mut h.app, folder.to_string_lossy().into_owned());
        h.frames(2);
        assert_eq!(names_in(&folder), ["BR-200_A.step", "bom.csv", "bom.json", "manifest.json"], "no flat pattern, the rest as usual");
        let english = "Item 1: the flat pattern of BracketBody was not written, because Fillet1 changed the body after its sheet metal features";
        assert!(h.widget(english).is_some(), "the window names the fillet");
        assert!(h.widget("4 files written.").is_some());
        let reply = h.app.release.as_ref().and_then(|w| w.outcome.clone()).expect("the window keeps what came back").unwrap();
        let lines = super::reasons(&reply);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].1.as_deref().is_some_and(|why| why.contains("Fillet1")), "the engine's words on hover: {lines:?}");
        h.app.preferences.language = "zh".into();
        h.frames(2);
        let chinese = "序号 1：BracketBody 的展开图未写入，因为 Fillet1 在钣金特征之后改动了该实体";
        assert!(h.widget(chinese).is_some(), "in Chinese too");
        assert!(h.widget("还不能发给加工厂。文件已写入，请先处理以下问题：").is_some());
    }

    /// BM-8: a package with nothing missing says it is ready. In the desktop app it is written
    /// beside the window, from a copy of the design that keeps its file, so it is the design as
    /// saved there too.
    #[test]
    fn a_ready_package_says_so_whether_written_here_or_beside_the_window() {
        let mut h = Harness::new();
        ready_plate(&mut h);
        h.app.preferences.language = "en".into();
        for beside in [false, true] {
            h.app.apply_off_thread = beside.then_some(std::time::Duration::ZERO);
            let folder = h.dir.join(if beside { "beside" } else { "here" });
            super::export(&mut h.app, folder.to_string_lossy().into_owned());
            wait_for_outcome(&mut h);
            assert!(h.widget("Ready: a shop can quote every made part from this package.").is_some(), "beside the window: {beside}");
            assert!(h.widget("4 files written.").is_some(), "beside the window: {beside}");
            let manifest: Value = serde_json::from_slice(&std::fs::read(folder.join("manifest.json")).unwrap()).unwrap();
            assert_eq!((&manifest["ready"], &manifest["design"]["file"]), (&json!(true), &json!("plate.sc")), "{manifest}");
            assert!(manifest["design"]["sha256"].is_string(), "{manifest}");
        }
        // An earlier package's folder the command could not remove: the window names it.
        let reply = json!({"ready": true, "not_ready": [], "files": ["bom.csv"], "left_behind": "/tmp/intcad-staging-1"});
        h.app.release = Some(super::ReleaseWindow { folder: "/tmp/shop".into(), outcome: Some(Ok(reply)), cancelled: false, working: None });
        h.frames(2);
        assert!(h.widget("The earlier package's folder could not be removed: /tmp/intcad-staging-1").is_some(), "it names the folder left behind");
    }

    /// Written beside the window, the window says so and Cancel stops it: the folder is as it
    /// was, and the window says that.
    #[test]
    fn cancel_while_the_package_is_written_leaves_the_folder_as_it_was() {
        let mut h = Harness::new();
        ready_plate(&mut h);
        h.app.preferences.language = "en".into();
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        let folder = h.dir.join("package");
        let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        super::export(&mut h.app, folder.to_string_lossy().into_owned());
        h.frames(2);
        assert!(h.widget("Writing the release package…").is_some());
        h.step(&json!({"widget": "Cancel"})).unwrap();
        drop(hold);
        wait_for_outcome(&mut h);
        assert!(h.widget("Cancelled: the folder is as it was.").is_some());
        assert!(!folder.exists(), "nothing was written");
    }

    /// A folder that holds anything but an earlier package is refused before anything is
    /// written; the window names what it holds and what to do.
    #[test]
    fn a_folder_holding_other_files_is_refused_and_left_as_it_was() {
        let mut h = Harness::new();
        plate(&mut h);
        h.app.preferences.language = "en".into();
        let folder = h.dir.join("shared");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("notes.txt"), "mine").unwrap();
        folder_dialog(&mut h, Some(folder.clone()));
        h.step(&json!({"start": "file.export_release"})).unwrap();
        h.frames(2);
        let words = "Nothing was written: the folder holds notes.txt, which no release package wrote. Choose an empty or a new folder.";
        assert!(h.widget(words).is_some(), "the window says why in words");
        assert_eq!(names_in(&folder), ["notes.txt"], "the folder is as it was");
        // The window says it: no second message, in English, in the status line.
        for beside in [false, true] {
            h.app.status = None;
            h.app.apply_off_thread = beside.then_some(std::time::Duration::ZERO);
            super::export(&mut h.app, folder.to_string_lossy().into_owned());
            wait_for_outcome(&mut h);
            assert!(h.widget(words).is_some(), "beside the window: {beside}");
            assert!(h.app.status.as_ref().is_none_or(|s| !s.2), "beside the window: {beside}, {:?}", h.app.status);
        }
    }

    /// A package no longer wanted stops: the window closed, another package started, the tab left
    /// or the design replaced in its tab. The window goes with it, so it never reports on a
    /// design that is not the one shown.
    #[test]
    fn a_package_no_longer_wanted_stops() {
        type Leave = fn(&mut Harness);
        let ways: [(&str, Leave); 4] = [
            ("close", |h| h.step(&json!({"widget": "Close", "near": "Release Package"})).unwrap()),
            ("another", |h| super::export(&mut h.app, h.dir.join("second").to_string_lossy().into_owned())),
            ("tab", |h| crate::documents::new_tab(&mut h.app)),
            ("new", |h| drop(h.app.run("file.new", json!({})).unwrap())),
        ];
        for (way, leave) in ways {
            let mut h = Harness::new();
            ready_plate(&mut h);
            h.app.preferences.language = "en".into();
            h.app.apply_off_thread = Some(std::time::Duration::ZERO);
            let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            super::export(&mut h.app, h.dir.join("package").to_string_lossy().into_owned());
            h.frames(2);
            let first = h.app.release.as_ref().and_then(|w| w.working.as_ref()).map(|j| j.progress.clone()).expect("written beside the window");
            assert!(!first.is_cancelled(), "{way}: still wanted");
            leave(&mut h);
            h.frames(2);
            assert!(first.is_cancelled(), "{way}: the first package stops");
            let still = h.app.release.as_ref().map(|w| w.folder.clone());
            assert_eq!(still.is_some_and(|f| f.ends_with("second")), way == "another", "{way}: its window is gone");
            drop(hold);
            if way == "another" {
                wait_for_outcome(&mut h);
                assert!(h.dir.join("second/manifest.json").is_file());
            }
            assert!(!h.dir.join("package").exists(), "{way}: nothing was written");
        }
    }

    /// The copy a package is written from, beside the window or for an agent's call, is the design
    /// with its file and its unsaved changes: not a design that was never saved.
    #[test]
    fn a_package_from_a_copy_knows_the_design_file_and_unsaved_changes() {
        let mut h = Harness::new();
        ready_plate(&mut h);
        h.app.preferences.language = "en".into();
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        h.app.preferences.agent_off_thread = true;
        for unsaved in [false, true] {
            if unsaved {
                h.app.run("component.metadata.set", json!({"component": "Plate", "description": "Plate, deburred"})).unwrap();
            }
            super::export(&mut h.app, h.dir.join(format!("window-{unsaved}")).to_string_lossy().into_owned());
            wait_for_outcome(&mut h);
            assert_eq!(h.widget("The design has unsaved changes: save it, then export again.").is_some(), unsaved);
            let (req, rx) = crate::control::ControlRequest::trusted_gui(
                "engine.execute",
                json!({"command": "file.export_release", "params": {"path": h.dir.join(format!("agent-{unsaved}"))}}),
            );
            assert!(h.app.offload_control(&h.ctx, req).is_none(), "the agent's call runs on a copy");
            let reply = (0..400)
                .find_map(|_| {
                    h.frames(1);
                    h.app.poll_control_jobs(&h.ctx);
                    std::thread::sleep(std::time::Duration::from_millis(25));
                    rx.try_recv().ok()
                })
                .expect("the agent's call is answered");
            let codes: Vec<&str> = reply["result"]["not_ready"].as_array().unwrap().iter().filter_map(|r| r["code"].as_str()).collect();
            assert_eq!(codes, if unsaved { vec!["unsaved_changes"] } else { Vec::new() }, "{reply}");
            assert_eq!(reply["result"]["design"]["file"], "plate.sc", "{reply}");
        }
    }

    /// Every reason the engine gives has words of its own in every language, never its code word,
    /// and a file not written says which body and why.
    #[test]
    fn every_reason_has_words() {
        let reply = json!({
            "not_ready": [
                {"code": "part_number_conflict", "rows": [1, 2], "details": ["PL-100"]}, {"code": "material_not_graded", "rows": [1]},
                {"code": "step_not_written", "rows": [4]}, {"code": "body_not_closed", "rows": [5]}, {"code": "flat_pattern_not_written", "rows": [3]},
                {"code": "finish_missing", "rows": [1]},
                {"code": "process_missing", "rows": [1]}, {"code": "feature_failed", "rows": [], "details": ["Flange2", "Hole1"]},
                {"code": "timeline_rolled_back", "rows": [], "details": ["Fillet1"]}, {"code": "unsaved_changes", "rows": []},
                {"code": "never_saved", "rows": []}, {"code": "design_file_unreadable", "rows": []}, {"code": "design_file_changed", "rows": []},
            ],
            "not_written": [
                {"code": "step_not_written", "file": "SP-1.step", "row": 4, "body": "SpacerBody", "feature": null, "design": null, "reason": "mesh"},
                {"code": "body_not_closed", "file": "CP-1.step", "row": 5, "body": "CapFace", "feature": null, "design": null, "reason": "surface"},
                {"code": "body_not_closed", "file": "Lid.v2.step", "row": null, "body": "LidSkin", "feature": null, "design": null, "reason": "surface"},
                {"code": "flat_pattern_not_written", "file": "BR.dxf", "row": 3, "body": "BracketBody", "feature": null, "design": "bracket.sc", "reason": "linked"},
            ],
        });
        for language in ["ar", "de", "en", "he", "ja", "ko", "vi", "zh"] {
            let _language = crate::i18n::scope(language);
            let lines: Vec<String> = super::reasons(&reply).into_iter().map(|(line, _)| line).collect();
            assert_eq!(lines.len(), 14, "{language}: {lines:?}");
            assert!(lines.iter().all(|l| !l.contains('_') && !l.contains("ui.") && !l.contains('{')), "{language}: {lines:?}");
            for words in ["PL-100", "SpacerBody", "CapFace", "LidSkin", "BracketBody", "bracket.sc", "Flange2, Hole1", "Fillet1"] {
                assert_eq!(lines.iter().filter(|l| l.contains(words)).count(), 1, "{language} {words}: {lines:?}");
            }
        }
        let _en = crate::i18n::scope("en");
        let lines: Vec<String> = super::reasons(&reply).into_iter().map(|(line, _)| line).collect();
        assert_eq!(lines[2], "Item 4: no STEP file was written, because SpacerBody is a mesh body");
        assert_eq!(lines[3], "Item 5: no STEP file was written, because CapFace is an open surface, not a closed body");
        assert_eq!(lines[4], "Lid.v2: no STEP file was written, because LidSkin is an open surface, not a closed body", "a part without a row");
        assert_eq!(lines[5], "Item 3: the flat pattern of BracketBody was not written, because the body comes from the design bracket.sc");
    }

    /// Where the host has no folder dialog (the web), the File menu's entry is off and says why.
    #[test]
    fn without_a_folder_dialog_the_menu_entry_says_why() {
        let mut h = Harness::new();
        plate(&mut h);
        h.app.preferences.language = "en".into();
        h.app.services.pick_folder = None;
        h.ctx.data_mut(|d| d.insert_temp(egui::Id::new("sc_file_menu"), true));
        h.frames(2);
        let [x, y] = h.widget("Export Release Package…").expect("the entry is listed");
        h.step(&json!({"move": [x, y]})).unwrap();
        h.frames(60);
        assert!(h.widget("A release package is written to a folder on this computer, which this version can't ask for.").is_some(), "it says why");
        h.step(&json!({"widget": "Export Release Package…"})).unwrap();
        assert!(h.app.release.is_none() && h.app.status.as_ref().is_none_or(|s| !s.2), "a click does nothing: {:?}", h.app.status);
    }

    /// A programmatic call writes the package and opens no dialog: neither the folder dialog nor
    /// the window, from the app's own code or the control channel. A cancelled folder dialog
    /// writes nothing.
    #[test]
    fn a_programmatic_call_opens_no_dialog() {
        let mut h = Harness::new();
        plate(&mut h);
        let never = h.dir.join("never");
        let asked = folder_dialog(&mut h, Some(never.clone()));
        let reply = h.app.run("file.export_release", json!({"path": h.dir.join("one")})).unwrap();
        assert_eq!(reply["ready"], false, "{reply}");
        let (v, _) = h.call_queued("engine.execute", json!({"command": "file.export_release", "params": {"path": h.dir.join("two")}}));
        assert_eq!(v["ok"], true, "{v}");
        h.frames(2);
        assert_eq!(asked.get(), 0, "no folder dialog");
        assert!(h.app.release.is_none() && crate::control::open_windows(&h.app).is_empty(), "no window");
        assert!(h.dir.join("one/manifest.json").is_file() && h.dir.join("two/manifest.json").is_file());
        // Started from the menu and cancelled in the dialog: nothing.
        let asked = folder_dialog(&mut h, None);
        h.step(&json!({"start": "file.export_release"})).unwrap();
        h.frames(2);
        assert_eq!(asked.get(), 1);
        assert!(h.app.release.is_none(), "a cancelled dialog opens no window");
        assert!(!never.exists());
    }
}
