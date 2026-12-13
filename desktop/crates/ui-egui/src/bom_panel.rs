//! The Bill of Materials window: `assembly.bom`'s rows (flat or top level, grouped by part
//! number or by definition, a part's sub-parts in its row or not), with Export CSV… and Export
//! JSON…. Picking a row edits its part number, description, revision, process and finish
//! (`metadata::BOM_KEYS`) through one `component.metadata.set` per definition, or
//! `document.metadata.set` for the design's own bodies' row. Rows whose part number other parts
//! use too (`assembly.bom`'s `conflicts`) are marked, and a line above the list names those
//! numbers. Each row shows how it is made (process, material, sheet thickness, finish) and what
//! one weighs: a bought part's declared mass marked so, with its source on hover, an unknown mass
//! as Unknown (BM-10). The toolbar's Bill of Materials (`ui.start` of `assembly.bom`) opens it.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

use egui::RichText;
use serde_json::{Map, Value, json};
use solidcraft_engine::doc::metadata::{self, BOM_KEYS};
use solidcraft_engine::doc::progress::Progress;

use crate::SolveApp;
use crate::theme::Tokens;
use crate::ui_kit::BackingTooltipExt as _;

/// The window's state; the rows come from the engine.
#[derive(Default)]
pub struct BomPanel {
    /// Top level instead of flat.
    pub top: bool,
    /// One row per definition instead of per part number.
    pub by_definition: bool,
    /// A part with a part number keeps its sub-parts (a bolt's washers and nut) in its row.
    pub group_children: bool,
    /// The rows last worked out, for (design revision, top, by_definition, group_children); they
    /// stay on screen while newer ones for the same options are worked out.
    cache: Option<(u64, [bool; 3], Value)>,
    /// The one computation beside the window, as Properties measures (#5203): a large design
    /// takes seconds. Changes to the design made meanwhile wait for it, so computations never
    /// pile up; other options stop it.
    working: Option<Working>,
    /// The picked row, by the definitions it stands for (its `components`): it stays the same
    /// part when the rows re-sort, and is dropped when no row stands for them any more.
    pub picked: Option<Value>,
    /// Its fields as they were when it was picked or last applied (one for each of [`BOM_KEYS`]).
    pub opened: Vec<String>,
    /// Its fields as edited.
    pub fields: Vec<String>,
    /// The last refusal of Apply.
    pub error: Option<String>,
    /// Why the rows could not be worked out; rows worked out later clear it.
    pub failed: Option<String>,
    /// The computations started beside the window.
    #[cfg(test)]
    started: usize,
}

/// A computation of the rows beside the window: for (design revision, top, by_definition,
/// group_children), its reply to come, and what stops it.
struct Working {
    of: (u64, [bool; 3]),
    rx: Receiver<Result<Value, String>>,
    progress: Arc<Progress>,
}

impl Drop for Working {
    /// A computation no longer wanted (other options, the window opened again or closed) stops
    /// at the engine's next row or step, as Properties stops its measuring (#8706).
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

impl BomPanel {
    fn params(&self) -> Value {
        json!({"levels": if self.top { "top" } else { "flat" }, "group_by": [if self.by_definition { "definition" } else { "part_number" }],
            "group_children": self.group_children})
    }

    /// The bill of materials to show, if any, and whether a newer one is being worked out; it is
    /// worked out again only after a change. With threads (the desktop app) it is worked out on a
    /// copy of the session beside the window, one computation at a time: the last rows for the
    /// same options stay on screen meanwhile, and the window waits a moment for the reply only
    /// when it has none of those to show. Headless, in tests and on the web, here.
    fn rows(&mut self, app: &mut SolveApp, ctx: &egui::Context) -> (Option<Value>, bool) {
        let now = (app.session.revision, [self.top, self.by_definition, self.group_children]);
        let failed = || Err(crate::i18n::tr("bom.working_failed").to_string());
        // Rows for other options are no longer wanted: dropping their computation stops it.
        if self.working.as_ref().is_some_and(|w| w.of.1 != now.1) {
            self.working = None;
        }
        // The computation beside the window: in yet? It may be for an older design.
        if let Some(w) = self.working.take() {
            match w.rx.try_recv() {
                Ok(reply) => self.keep(w.of, now, reply),
                Err(TryRecvError::Empty) => self.working = Some(w),
                Err(TryRecvError::Disconnected) => self.keep(w.of, now, failed()),
            }
        }
        if !self.is_current(now) && self.working.is_none() {
            let shown = self.shown(now.1).is_some();
            match app.apply_off_thread.and_then(|wait| Some((wait, self.beside(app.session.scratch(), now)?))) {
                // As with the history's commands, a zero wait always leaves it for a later frame;
                // so does any wait while rows are on screen.
                Some((wait, w)) => match if wait.is_zero() || shown { Err(RecvTimeoutError::Timeout) } else { w.rx.recv_timeout(wait) } {
                    Ok(reply) => self.keep(now, now, reply),
                    Err(RecvTimeoutError::Timeout) => self.working = Some(w),
                    Err(RecvTimeoutError::Disconnected) => self.keep(now, now, failed()),
                },
                None => {
                    let reply = app.session.execute("assembly.bom", &self.params()).map_err(|e| e.to_string());
                    self.keep(now, now, reply);
                }
            }
        }
        let working = !self.is_current(now);
        if working {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        (self.shown(now.1).cloned(), working)
    }

    /// Whether the rows kept are for `now` (design revision, options).
    fn is_current(&self, now: (u64, [bool; 3])) -> bool {
        self.cache.as_ref().is_some_and(|(r, k, _)| (*r, *k) == now)
    }

    /// The rows kept, when they are for `options`.
    fn shown(&self, options: [bool; 3]) -> Option<&Value> {
        self.cache.as_ref().filter(|(_, k, _)| *k == options).map(|(_, _, v)| v)
    }

    /// Keep the reply worked out for `of` (design revision, options): rows for the design as it
    /// is `now`, or rows of an older design with the options of now, shown until newer ones are
    /// in; anything else is dropped.
    fn keep(&mut self, of: (u64, [bool; 3]), now: (u64, [bool; 3]), reply: Result<Value, String>) {
        let rows = match reply {
            Ok(v) if of == now || (of.1 == now.1 && !self.is_current(now)) => v,
            Err(e) if of == now => {
                self.failed = Some(e);
                self.cache = Some((of.0, of.1, json!({"rows": [], "total_occurrences": 0})));
                return;
            }
            _ => return,
        };
        self.failed = None;
        self.cache = Some((of.0, of.1, rows));
    }

    /// Start working out the rows `of` (design revision, options) on `copy` beside the window.
    fn beside(&mut self, copy: solidcraft_engine::Session, of: (u64, [bool; 3])) -> Option<Working> {
        let progress = Arc::new(Progress::default());
        let rx = beside(copy, self.params(), progress.clone())?;
        #[cfg(test)]
        {
            self.started += 1;
        }
        Some(Working { of, rx, progress })
    }

    /// What stops the computation beside the window, while one runs.
    #[cfg(test)]
    fn running(&self) -> Option<Arc<Progress>> {
        self.working.as_ref().map(|w| w.progress.clone())
    }

    /// The fields edited since the row was picked, as the set commands take them (empty text
    /// removes the key). Only these are written, so what the row shows from elsewhere (a free
    /// property of the same name, a revision another tool saved as a number) stays as it is.
    fn changes(&self) -> Map<String, Value> {
        BOM_KEYS
            .iter()
            .zip(self.opened.iter().zip(&self.fields))
            .filter(|(_, (was, now))| was != now)
            .map(|(k, (_, now))| (k.to_string(), json!(now)))
            .collect()
    }
}

/// `assembly.bom` with `params` on `copy`, on a thread of its own, watched by `progress`;
/// `None` when no thread starts (the web has none).
fn beside(mut copy: solidcraft_engine::Session, params: Value, progress: Arc<Progress>) -> Option<Receiver<Result<Value, String>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("bill-of-materials".into())
        .spawn(move || {
            #[cfg(test)]
            let _held = HOLD.lock();
            let reply = solidcraft_engine::doc::progress::watch(progress, || copy.execute("assembly.bom", &params));
            let _ = tx.send(reply.map_err(|e| e.to_string()));
        })
        .ok()?;
    Some(rx)
}

/// Held by a test to keep the computations beside the window from finishing.
#[cfg(test)]
static HOLD: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Open the window.
pub fn open(app: &mut SolveApp) {
    app.bom = Some(BomPanel::default());
}

fn text(row: &Value, k: &str) -> String {
    match &row[k] {
        Value::String(t) => t.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

/// How many columns the grid has.
const COLUMNS: usize = 11;
/// The grid's headers (catalog ids, read with `tr`) and the row key each column shows.
const HEADERS: [&str; COLUMNS] = [
    "bom.column.item",
    "bom.column.part_number",
    "bom.column.description",
    "bom.column.revision",
    "bom.column.count",
    "ui.design_properties.process",
    "Material",
    "ui.thickness",
    "ui.design_properties.finish",
    "Mass",
    "bom.column.definition",
];
const COLUMN_KEYS: [&str; COLUMNS] =
    ["item", "part_number", "description", "revision", "count", "process", "material", "thickness_mm", "finish", "mass_g", "definition"];
/// The column that takes the space the others leave, truncating its text.
const DESCRIPTION: usize = 2;
const COLUMN_SPACING: f32 = 14.0;
/// What follows the part number of a row that shares it with other parts.
const CONFLICT_MARK: &str = "!";

/// The lines (rows and the sub-parts in them, by item) whose part number other parts use too,
/// each with what its mark's hover says: the other lines with that number and what differs
/// (`assembly.bom`'s `conflicts`), in the interface's words.
fn conflict_marks(bom: &Value) -> BTreeMap<String, String> {
    let lines: Vec<&Value> =
        bom["rows"].as_array().into_iter().flatten().flat_map(|r| std::iter::once(r).chain(r["children"].as_array().into_iter().flatten())).collect();
    let mut marks = BTreeMap::new();
    for c in bom["conflicts"].as_array().into_iter().flatten() {
        // A conflict's rows include a row whose sub-part has the number: mark the lines that do.
        let items: Vec<String> = lines.iter().filter(|l| l["part_number"] == c["part_number"]).map(|l| text(l, "item")).collect();
        let differs: Vec<String> = c["differs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(differs_label).collect();
        for item in &items {
            let others: Vec<&str> = items.iter().filter(|i| *i != item).map(String::as_str).collect();
            let hover = crate::i18n::format("bom.conflict_row", &[("rows", &others.join(", ")), ("differs", &differs.join(", "))]);
            marks.insert(item.clone(), hover);
        }
    }
    marks
}

/// What a conflict's `differs` word reads as: a part property's label, the catalog's Material and
/// Mass, or the window's own words; a word the engine adds later shows as it is.
fn differs_label(word: &str) -> String {
    let tr = crate::i18n::tr;
    match word {
        "material" => crate::i18n::tr_label("Material").to_string(),
        "mass" => crate::i18n::tr_label("Mass").to_string(),
        "geometry" => tr("bom.differs.geometry").to_string(),
        "properties" => tr("bom.differs.properties").to_string(),
        "bom_type" => tr("bom.differs.bom_type").to_string(),
        "contents" => tr("bom.differs.contents").to_string(),
        word => field_label(word).to_string(),
    }
}

/// Rows by item, as a warning or a release package's reason names them: "Item 2", "Items 2, 5";
/// empty when it names none.
pub(crate) fn items_words(rows: &Value) -> String {
    let items: Vec<String> = rows.as_array().into_iter().flatten().map(Value::to_string).collect();
    match items.as_slice() {
        [] => String::new(),
        [one] => crate::i18n::format("bom.warning.item", &[("items", one)]),
        _ => crate::i18n::format("bom.warning.items", &[("items", &items.join(", "))]),
    }
}

/// A warning of `assembly.bom` in the interface's language, naming its rows by item (BM-10); a
/// code the engine adds later shows as it is.
pub(crate) fn warning_words(warning: &Value) -> String {
    let code = warning["code"].as_str().unwrap_or_default();
    let id = match code {
        "part_number_conflict" => "bom.warning.part_number_conflict",
        "material_none" => "bom.warning.material_none",
        "material_generic" => "bom.warning.material_generic",
        "material_mixed" => "bom.warning.material_mixed",
        "material_grade_unreviewed" => "bom.warning.material_grade_unreviewed",
        "material_property_mismatch" => "bom.warning.material_property_mismatch",
        "material_process_mismatch" => "bom.warning.material_process_mismatch",
        "finish_missing" => "bom.warning.finish_missing",
        "process_missing" => "bom.warning.process_missing",
        "finish_property_mismatch" => "bom.warning.finish_property_mismatch",
        "process_property_mismatch" => "bom.warning.process_property_mismatch",
        "mass_unknown" => "bom.warning.mass_unknown",
        "mass_assumed" => "bom.warning.mass_assumed",
        "mass_declared_mismatch" => "bom.warning.mass_declared_mismatch",
        "mass_declared_on_make" => "bom.warning.mass_declared_on_make",
        "mass_declared_nested" => "bom.warning.mass_declared_nested",
        _ => "bom.warning.other",
    };
    let place = items_words(&warning["rows"]);
    if place.is_empty() && id == "bom.warning.other" {
        return code.to_string();
    }
    crate::i18n::format(id, &[("where", &place), ("code", code)])
}

/// The line at the top of the window (BM-10): how many warnings the bill of materials has and
/// the first, with every one on hover; `None` without warnings.
fn warning_notice(bom: &Value) -> Option<(String, String)> {
    let every: Vec<String> = bom["warnings"].as_array()?.iter().map(warning_words).collect();
    let first = every.first()?;
    let line = crate::i18n::format("bom.warning_notice", &[("count", &every.len().to_string()), ("warning", first)]);
    Some((line, every.join("\n")))
}

/// What one of the row weighs: grams, marked when declared by its supplier (「填入」) or assumed,
/// Unknown when it is not known, empty when it has no closed body.
fn mass(row: &Value) -> String {
    match (row["mass_g"].as_f64(), row["mass_status"].as_str().unwrap_or_default()) {
        (_, "unknown") => crate::i18n::tr("ui.properties.unknown").to_string(),
        (Some(m), "declared") => format!("{m:.3} g ({})", crate::i18n::tr("ui.properties.declared")),
        (Some(m), "assumed") => format!("{m:.3} g ({})", crate::i18n::tr("ui.properties.assumed")),
        (Some(m), _) => format!("{m:.3} g"),
        (None, _) => String::new(),
    }
}

/// A cell's text: the row's value, the conflict mark after a shared part number, a thickness in
/// mm and a mass as [`mass`] says.
fn shown(row: &Value, key: &str, marks: &BTreeMap<String, String>) -> String {
    let value = text(row, key);
    match key {
        "part_number" if marks.contains_key(&text(row, "item")) => format!("{value} {CONFLICT_MARK}"),
        "thickness_mm" if !value.is_empty() => format!("{value} mm"),
        "mass_g" => mass(row),
        _ => value,
    }
}

/// Each column's width: every column fits its widest cell, Description takes what is left.
fn column_widths(ui: &egui::Ui, rows: &[Value], marks: &BTreeMap<String, String>) -> [f32; COLUMNS] {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let width = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::PLACEHOLDER).size().x.ceil();
    // The item cell is a picker button, padded on both sides.
    let padding = 2.0 * ui.spacing().button_padding.x;
    let mut widths = HEADERS.map(|h| width(crate::i18n::tr(h)));
    for row in rows.iter().flat_map(|r| std::iter::once(r).chain(r["children"].as_array().into_iter().flatten())) {
        for (i, key) in COLUMN_KEYS.iter().enumerate() {
            let w = width(&shown(row, key, marks)) + if i == 0 { padding } else { 0.0 };
            widths[i] = widths[i].max(w);
        }
    }
    let others: f32 = widths.iter().enumerate().filter(|(i, _)| *i != DESCRIPTION).map(|(_, w)| w).sum();
    let left = ui.available_width() - others - COLUMN_SPACING * (HEADERS.len() - 1) as f32;
    widths[DESCRIPTION] = left.max(width(crate::i18n::tr(HEADERS[DESCRIPTION])));
    widths
}

/// One grid cell exactly `width` wide; text wider than that truncates.
fn cell<R>(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.allocate_ui_with_layout(egui::vec2(width, crate::ui_kit::row_height()), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_width(width);
        add(ui)
    })
    .inner
}

/// The label of one of [`BOM_KEYS`].
fn field_label(key: &str) -> &str {
    metadata::key(key).map_or(key, |k| crate::i18n::tr(k.label))
}

/// Apply the picked row's edited fields to each of its definitions (one undo step each): a
/// component's part properties, or the design's own for the row of its own bodies (component 0).
fn apply(app: &mut SolveApp, d: &mut BomPanel, row: &Value) {
    let values = d.changes();
    if values.is_empty() {
        d.error = None;
        return;
    }
    for c in row["components"].as_array().into_iter().flatten() {
        let r = if c.as_u64() == Some(0) {
            app.run("document.metadata.set", json!({ "values": values }))
        } else {
            let mut params = values.clone();
            params.insert("component".into(), c.clone());
            app.run("component.metadata.set", Value::Object(params))
        };
        if let Err(e) = r {
            d.error = Some(e);
            return;
        }
    }
    d.opened = d.fields.clone();
    d.error = None;
}

/// Draw the window when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut d) = app.bom.take() else { return };
    let t = Tokens::get();
    let (bom, working) = d.rows(app, ctx);
    let listed = bom.is_some();
    let bom = bom.unwrap_or_else(|| json!({"rows": [], "total_occurrences": 0}));
    let rows: Vec<Value> = bom["rows"].as_array().cloned().unwrap_or_default();
    let marks = conflict_marks(&bom);
    // The picked row, found by its definitions: the rows may have re-sorted since it was picked.
    let mut picked = d.picked.as_ref().and_then(|p| rows.iter().position(|r| &r["components"] == p));
    if listed && picked.is_none() {
        d.picked = None;
    }
    // Fields not being edited follow the picked row when it changes underneath (an undo, Part
    // Properties, an agent); edited ones stay as typed. Not while newer rows are worked out: the
    // rows on screen may be older than the last Apply.
    if let Some(row) = picked.and_then(|i| rows.get(i)).filter(|_| !working) {
        for ((key, was), field) in BOM_KEYS.iter().zip(d.opened.iter_mut()).zip(d.fields.iter_mut()) {
            let now = text(row, key);
            if *was != now && *field == *was {
                field.clone_from(&now);
                *was = now;
            }
        }
    }
    let (mut export, mut apply_row) = (None, None);
    let closed =
        crate::ui_kit::Window::new(egui::Id::new("sc_bom"), "bom", crate::i18n::tr_label("Bill of Materials")).cards(4.0).show_body(ctx, |ui| {
            // How many warnings, and the first; every one on hover (BM-10).
            if let Some((line, every)) = warning_notice(&bom) {
                ui.label(RichText::new(line).color(t.warning)).backing_on_hover_text(every);
            }
            ui.horizontal_wrapped(|ui| {
                let was = (d.top, d.by_definition, d.group_children);
                let mut levels = usize::from(d.top);
                let levels_width =
                    crate::ui_kit::ContentWidth::button(ui, "Parts only").max(crate::ui_kit::ContentWidth::button(ui, "Top level")) * 2.0;
                ui.allocate_ui(egui::vec2(levels_width, crate::ui_kit::row_height()), |ui| {
                    ui.push_id("bom_levels", |ui| {
                        crate::ui_kit::segmented(ui, &mut levels, &["Parts only", "Top level"], Default::default());
                    });
                });
                d.top = levels == 1;
                ui.separator();
                let mut grouping = usize::from(d.by_definition);
                let grouping_width =
                    crate::ui_kit::ContentWidth::button(ui, "By part number").max(crate::ui_kit::ContentWidth::button(ui, "By definition")) * 2.0;
                ui.allocate_ui(egui::vec2(grouping_width, crate::ui_kit::row_height()), |ui| {
                    ui.push_id("bom_grouping", |ui| {
                        crate::ui_kit::segmented(ui, &mut grouping, &["By part number", "By definition"], Default::default());
                    });
                });
                d.by_definition = grouping == 1;
                ui.separator();
                crate::ui_kit::checkbox(ui, crate::i18n::tr("bom.group_children"), &mut d.group_children);
                if was != (d.top, d.by_definition, d.group_children) {
                    d.picked = None;
                    picked = None;
                }
            });
            ui.separator();
            // One line naming the part numbers different parts share; their rows are marked.
            let shared: Vec<&str> = bom["conflicts"].as_array().into_iter().flatten().filter_map(|c| c["part_number"].as_str()).collect();
            if !shared.is_empty() {
                ui.label(RichText::new(crate::i18n::format("bom.conflict_notice", &[("numbers", &shared.join(", "))])).color(t.warning));
            }
            // While newer rows are worked out, the window says so above the last ones.
            if working {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(crate::i18n::tr("bom.working")).color(t.text_dim));
                });
            }
            if listed {
                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    let widths = column_widths(ui, &rows, &marks);
                    // The item cell (a picker for a row, dim text for a sub-part) is drawn by the caller.
                    let rest = |ui: &mut egui::Ui, row: &Value| {
                        let mark = marks.get(&text(row, "item"));
                        for (i, key) in COLUMN_KEYS.iter().enumerate().skip(1) {
                            let value = RichText::new(shown(row, key, &marks));
                            cell(ui, widths[i], |ui| match (*key, mark) {
                                ("definition", _) => ui.label(value.color(t.text_dim)),
                                ("part_number", Some(hover)) => ui.label(value.color(t.warning)).on_hover_text(hover.as_str()),
                                // Where a declared mass comes from, and an unknown one stands out.
                                ("mass_g", _) if row["mass_status"] == "declared" => ui
                                    .label(value)
                                    .on_hover_text(crate::i18n::format("bom.mass_declared_hover", &[("source", &text(row, "mass_source"))])),
                                ("mass_g", _) if row["mass_status"] == "unknown" => ui.label(value.color(t.warning)),
                                _ => ui.label(value),
                            });
                        }
                        ui.end_row();
                    };
                    // No minimum column width: the widths above add up to the grid's, so padding a
                    // narrow column (Rev, Qty) would push the grid out of the window.
                    egui::Grid::new("sc_bom_grid").num_columns(COLUMNS).striped(true).min_col_width(0.0).spacing([COLUMN_SPACING, 4.0]).show(ui, |ui| {
                        for (h, w) in HEADERS.iter().zip(widths) {
                            cell(ui, w, |ui| ui.label(RichText::new(crate::i18n::tr(h)).strong().color(t.text_dim)));
                        }
                        ui.end_row();
                        for (i, row) in rows.iter().enumerate() {
                            let is_picked = picked == Some(i);
                            if cell(ui, widths[0], |ui| crate::ui_kit::list_picker(ui, &i.to_string(), &text(row, "item"), is_picked)).clicked() {
                                picked = if is_picked { None } else { Some(i) };
                                d.picked = picked.map(|_| row["components"].clone());
                                d.fields = BOM_KEYS.iter().map(|k| text(row, k)).collect();
                                d.opened = d.fields.clone();
                            }
                            rest(ui, row);
                            for c in row["children"].as_array().into_iter().flatten() {
                                cell(ui, widths[0], |ui| ui.label(RichText::new(text(c, "item")).color(t.text_dim)));
                                rest(ui, c);
                            }
                        }
                    });
                });
                let count = crate::i18n::format("bom.footer", &[("rows", &rows.len().to_string()), ("placed", &text(&bom, "total_occurrences"))]);
                ui.label(RichText::new(count).small().color(t.text_dim));
            }
            if let Some(row) = picked.and_then(|i| rows.get(i)) {
                ui.separator();
                egui::Grid::new("sc_bom_edit").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    for (key, field) in BOM_KEYS.iter().zip(d.fields.iter_mut()) {
                        let label = field_label(key);
                        ui.label(label);
                        ui.allocate_ui(egui::vec2(280.0, crate::ui_kit::row_height()), |ui| {
                            crate::ui_kit::cell_editor(ui, ui.make_persistent_id(key), field, label, false);
                        });
                        ui.end_row();
                    }
                });
                // Not while newer rows are worked out: the fields can't follow a change those rows
                // will show (an undo meanwhile), so Apply waits for them.
                if ui.add_enabled_ui(!working, |ui| crate::ui_kit::button(ui, "Apply", crate::ui_kit::Button::Normal).clicked()).inner {
                    apply_row = Some(row.clone());
                }
            }
            for e in [&d.failed, &d.error].into_iter().flatten() {
                ui.label(RichText::new(e).color(t.error));
            }
            ui.separator();
            ui.horizontal(|ui| {
                for (label, ext) in [("Export CSV…", "csv"), ("Export JSON…", "json")] {
                    if crate::ui_kit::button(ui, label, crate::ui_kit::Button::Normal).clicked() {
                        export = Some(ext);
                    }
                }
            });
        });
    if let Some(row) = apply_row {
        apply(app, &mut d, &row);
    }
    if let Some(ext) = export {
        let mut params = d.params();
        params["format"] = json!(ext);
        app.pick_save_command(&format!("bill-of-materials.{ext}"), &[ext], "assembly.bom", params);
    }
    if !closed {
        app.bom = Some(d);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::scenario::Harness;

    #[test]
    fn the_window_lists_counts_and_edits_a_part_number() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        assert!(h.app.bom.is_some(), "ui.start opens the window");
        h.frames(2);
        assert!(h.widget("Export CSV…").is_some());
        assert!(h.widget("1 rows, 2 placed").is_some());
        let undo = h.app.session.undo.len();
        h.step(&json!({"widget": "1"})).unwrap();
        let plate = h.app.session.doc.find_component("Plate").unwrap();
        let d = h.app.bom.as_mut().unwrap();
        assert_eq!(d.picked, Some(json!([plate])), "the row is picked by the definitions it stands for");
        d.fields[0] = "PL-100".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!(m["part_number"], "PL-100");
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
        h.frames(2);
        assert!(h.widget("PL-100").is_some(), "the list follows the change");
    }

    #[test]
    fn a_picked_row_edits_each_bill_of_materials_key_under_its_label() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        // Two placed, so the Qty cell ("2") isn't mistaken for the row's item number ("1").
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "part_number": "PL-100", "revision": "A"})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        // The grid's own column says "Rev"; "Revision" is the edit field's label, from the table.
        assert!(h.widget("Revision").is_none());
        h.step(&json!({"widget": "1"})).unwrap();
        h.frames(2);
        assert!(h.widget("Revision").is_some());
        let d = h.app.bom.as_mut().unwrap();
        assert_eq!(d.fields, ["PL-100", "", "A", "", ""], "the row's fields, in the bill of materials' order");
        d.fields[1] = "Plate, 3 mm".into();
        d.fields[2] = "B".into();
        d.fields[3] = "CNC milling".into();
        d.fields[4] = "anodised".into();
        h.frames(2);
        for label in ["Process", "Finish"] {
            assert!(h.widget(label).is_some(), "BM-2: the window edits {label}");
        }
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!((&m["part_number"], &m["description"], &m["revision"]), (&json!("PL-100"), &json!("Plate, 3 mm"), &json!("B")), "{m}");
        assert_eq!((&m["process"], &m["finish"]), (&json!("CNC milling"), &json!("anodised")), "{m}");
    }

    /// BM-1: rows whose part number another part uses too are marked, and a line above the list
    /// names the number.
    #[test]
    fn rows_sharing_a_part_number_with_another_part_are_marked() {
        let mut h = Harness::new();
        for (name, height) in [("Plate", 3), ("Bracket", 10)] {
            h.app.run("component.create", json!({"name": name})).unwrap();
            h.app.run("solid.box", json!({"length": 40, "width": 20, "height": height})).unwrap();
            h.app.run("component.activate", json!({"component": 0})).unwrap();
            h.app.run("component.metadata.set", json!({"component": name, "part_number": "PL-100"})).unwrap();
        }
        h.app.preferences.language = "en".into();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        assert!(h.widget("2 rows, 2 placed").is_some(), "two parts, two rows");
        assert!(h.widget("Part numbers used by different parts: PL-100. Each part has a row of its own.").is_some());
        assert!(h.widget("PL-100 !").is_some(), "the conflicting rows are marked");
        assert!(h.widget("PL-100").is_none(), "no row is left unmarked");
    }

    /// A conflict mark's hover names what differs in the interface's language, never the
    /// engine's words; sub-parts sharing a number are marked, not the row that holds them.
    #[test]
    fn a_conflicts_hover_names_what_differs_in_the_interfaces_language() {
        let every = ["description", "revision", "material", "finish", "process", "mass", "properties", "contents", "geometry", "bom_type"];
        let bom = json!({
            "rows": [
                {"item": 1, "part_number": "PL-100"},
                {"item": 2, "part_number": "PL-100", "children": [{"item": "2.1", "part_number": "W-1"}, {"item": "2.2", "part_number": "W-1"}]},
                {"item": 3, "part_number": "BK-1", "children": [{"item": "3.1", "part_number": "W-2"}]}
            ],
            "conflicts": [
                {"part_number": "PL-100", "rows": [1, 2], "differs": every},
                {"part_number": "W-1", "rows": [2], "children": ["2.1", "2.2"], "differs": ["geometry"]}
            ]
        });
        let _zh = crate::i18n::scope("zh");
        let marks = super::conflict_marks(&bom);
        assert_eq!(marks.keys().map(String::as_str).collect::<Vec<_>>(), ["1", "2", "2.1", "2.2"]);
        for (item, hover) in &marks {
            assert!(!hover.chars().any(|c| c.is_ascii_alphabetic() || c == '_'), "{item}: {hover}");
        }
        assert!(marks["2.1"].contains("2.2") && marks["1"].contains('2'), "{marks:?}");
    }

    /// BM-2: the row of the design's own bodies edits the design's properties.
    #[test]
    fn the_designs_own_row_edits_the_designs_properties() {
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 60, "width": 30, "height": 4})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        assert!(h.widget("1 rows, 1 placed").is_some(), "a design that is one part is one row");
        // The row's picker by its handle: its Qty cell shows "1" too.
        h.step(&json!({"click": {"handle": "dialog:list:0"}})).unwrap();
        let d = h.app.bom.as_mut().unwrap();
        d.fields[0] = "BR-001".into();
        d.fields[4] = "zinc plated".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = &h.app.session.doc.metadata;
        assert_eq!((m.part_number(), m.text("finish")), (Some("BR-001"), Some("zinc plated")));
        assert!(h.app.bom.as_ref().is_some_and(|d| d.error.is_none()), "{:?}", h.app.bom.as_ref().map(|d| &d.error));
    }

    /// Apply writes only the fields edited since the row was picked: a finish the row shows
    /// from the free property of that name stays a free property.
    #[test]
    fn apply_leaves_a_free_finish_alone_when_only_the_part_number_changes() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        // Two placed, so the Qty cell ("2") isn't mistaken for the row's item number ("1").
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "properties": {"finish": "anodised"}})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        h.step(&json!({"widget": "1"})).unwrap();
        let d = h.app.bom.as_mut().unwrap();
        assert_eq!(d.fields[4], "anodised", "the row shows the free property");
        d.fields[0] = "PL-100".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!(m["part_number"], "PL-100", "{m}");
        assert_eq!(m["finish"], json!(null), "the fixed finish stays absent: {m}");
        assert_eq!(m["properties"]["finish"], "anodised", "the free property is unchanged: {m}");
    }

    /// A revision another tool saved on the design as a number is kept when only the finish is
    /// edited on the design's own row.
    #[test]
    fn apply_on_the_designs_row_keeps_a_revision_saved_as_a_number() {
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 60, "width": 30, "height": 4})).unwrap();
        h.app.session.doc_mut().metadata.0.insert("revision".into(), json!(3));
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        // The row's picker by its handle: its Qty cell shows "1" too.
        h.step(&json!({"click": {"handle": "dialog:list:0"}})).unwrap();
        let d = h.app.bom.as_mut().unwrap();
        d.fields[4] = "zinc plated".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = &h.app.session.doc.metadata;
        assert_eq!(m.text("finish"), Some("zinc plated"));
        assert_eq!(m.get("revision"), Some(&json!(3)), "the number is kept: {:?}", m.0);
        assert!(h.app.bom.as_ref().is_some_and(|d| d.error.is_none()), "{:?}", h.app.bom.as_ref().map(|d| &d.error));
    }

    /// `column_widths` for `rows` in a grid `width` wide, and the measured width of each text.
    fn widths_in(width: f32, rows: &[serde_json::Value], texts: &[&str]) -> ([f32; super::COLUMNS], Vec<f32>) {
        let ctx = egui::Context::default();
        let mut out = ([0.0; super::COLUMNS], Vec::new());
        // The first frame loads the fonts.
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.allocate_ui(egui::vec2(width, 100.0), |ui| {
                ui.set_max_width(width);
                let font = egui::TextStyle::Body.resolve(ui.style());
                let measure = |s: &str| ui.painter().layout_no_wrap(s.to_owned(), font.clone(), egui::Color32::PLACEHOLDER).size().x;
                out = (super::column_widths(ui, rows, &Default::default()), texts.iter().map(|s| measure(s)).collect());
            });
        })
        .textures_delta
        .clear();
        out
    }

    #[test]
    fn columns_fit_their_contents_and_the_description_takes_the_rest() {
        let short =
            [json!({"item": 1, "part_number": "ISO 4762 M5x16", "description": "Bolt", "revision": "A", "count": 12, "definition": "SHCS M5x16"})];
        let (w, text) = widths_in(1200.0, &short, &["ISO 4762 M5x16", "SHCS M5x16"]);
        assert!(w[1] >= text[0] && w[10] >= text[1], "part number and definition are not cut: {w:?} {text:?}");
        let used = w.iter().sum::<f32>() + super::COLUMN_SPACING * (super::COLUMNS - 1) as f32;
        assert!((used - 1200.0).abs() < 0.5, "the description fills the grid: {w:?} uses {used}");

        let long = [json!({"item": 1, "part_number": "P", "description": "Socket head cap screw ".repeat(20), "count": 1})];
        let (w, _) = widths_in(1200.0, &long, &[]);
        assert!(w[2] < 1200.0, "a long description truncates instead of widening the grid: {w:?}");

        let (w, header) = widths_in(10.0, &short, &["Description"]);
        assert!(w.iter().all(|x| x.is_finite() && *x >= 0.0), "{w:?}");
        assert!(w[2] >= header[0], "the description keeps its header in a narrow grid: {w:?}");
    }

    #[test]
    fn the_description_column_takes_the_window_width() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "part_number": "PL-100", "description": "Plate"})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        let (Some(desc), Some(rev)) = (h.widget("Description"), h.widget("Rev")) else { panic!("the grid's headers are drawn") };
        // Before, every column but the last was as narrow as a button and the grid used a third of the window.
        let card = f64::from(crate::theme::Tokens::get().form_card_width);
        assert!(rev[0] - desc[0] > card, "Description spreads out: it starts at {}, Rev at {}", desc[0], rev[0]);
    }

    #[test]
    fn sub_parts_show_under_their_part() {
        let mut h = Harness::new();
        let bolt = h.app.run("parts.insert", json!({"family": "hex_bolt", "size": "M6", "length": 30, "point": [0, 0, 0]})).unwrap();
        h.app.run("component.activate", json!({"component": bolt["component"]})).unwrap();
        h.app.run("parts.insert", json!({"family": "hex_nut", "size": "M6", "point": [0, 0, -4]})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        assert!(h.widget("2 rows, 2 placed").is_some());
        h.step(&json!({"widget": "Sub-parts in their part's row"})).unwrap();
        h.frames(2);
        assert!(h.widget("1 rows, 2 placed").is_some());
        assert!(h.widget("1.1").is_some(), "the nut under its bolt");
    }

    /// The picked row stays its part when Apply re-sorts the rows: a second Apply edits that
    /// part, not the row now in its place.
    #[test]
    fn the_picked_row_follows_its_part_when_the_rows_re_sort() {
        let mut h = Harness::new();
        for (name, height) in [("Bracket", 10), ("Plate", 3)] {
            h.app.run("component.create", json!({"name": name})).unwrap();
            h.app.run("solid.box", json!({"length": 40, "width": 20, "height": height})).unwrap();
            h.app.run("component.activate", json!({"component": 0})).unwrap();
        }
        h.app.run("component.metadata.set", json!({"component": "Bracket", "part_number": "PL-200", "description": "Bracket"})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        assert!(h.widget("2 rows, 2 placed").is_some());
        // The unnumbered Plate is listed after the numbered Bracket; PL-100 moves it first.
        h.step(&json!({"widget": "2"})).unwrap();
        let d = h.app.bom.as_mut().unwrap();
        assert_eq!(d.fields[0], "", "the Plate's row is picked");
        d.fields[0] = "PL-100".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        h.frames(2);
        let d = h.app.bom.as_mut().unwrap();
        d.fields[1] = "Plate, 3 mm".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let metadata = |h: &mut Harness, name: &str| h.app.session.execute("component.metadata", &json!({"component": name})).unwrap();
        let (plate, bracket) = (metadata(&mut h, "Plate"), metadata(&mut h, "Bracket"));
        assert_eq!((&plate["part_number"], &plate["description"]), (&json!("PL-100"), &json!("Plate, 3 mm")), "{plate}");
        assert_eq!((&bracket["part_number"], &bracket["description"]), (&json!("PL-200"), &json!("Bracket")), "{bracket}");
    }

    /// A picked row no longer listed (its part now shares a row with another) is dropped, with
    /// its edit fields.
    #[test]
    fn a_picked_row_no_longer_listed_is_dropped() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        h.step(&json!({"widget": "1"})).unwrap();
        h.frames(2);
        assert!(h.widget("Revision").is_some(), "the edit fields are shown");
        h.app.run("component.delete", json!({"component": "Plate"})).unwrap();
        h.frames(2);
        assert_eq!(h.app.bom.as_ref().map(|d| d.picked.clone()), Some(None));
        assert!(h.widget("Revision").is_none(), "and its edit fields are gone");
    }

    /// With threads (the desktop app), the rows are worked out beside the window, which says so
    /// above the last rows, kept on screen and without waiting for the reply, until the new rows
    /// are in.
    #[test]
    fn the_rows_are_worked_out_beside_the_window() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        assert!(h.widget("1 rows, 2 placed").is_some());
        h.step(&json!({"widget": "1"})).unwrap();
        h.app.apply_off_thread = Some(std::time::Duration::from_secs(5));
        // Held, the computation can't finish, however many passes a frame takes.
        let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [100, 0, 0]})).unwrap();
        let start = std::time::Instant::now();
        h.frames(2);
        assert!(start.elapsed() < std::time::Duration::from_secs(4), "a window with rows on screen doesn't wait for the reply");
        assert!(h.widget("Working out the bill of materials…").is_some(), "the window says it is working");
        assert!(h.widget("1 rows, 2 placed").is_some(), "above the last rows");
        assert!(h.widget("Revision").is_some(), "and the picked row's edit fields");
        drop(hold);
        let mut listed = false;
        for _ in 0..400 {
            h.frames(1);
            if h.widget("1 rows, 3 placed").is_some() {
                listed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(listed, "the rows of the design as it is now");
        assert!(h.widget("Working out the bill of materials…").is_none());
        assert_eq!(h.app.bom.as_ref().map(|d| (d.error.clone(), d.failed.clone())), Some((None, None)));
    }

    /// Changes made while the rows are worked out wait for that computation instead of starting
    /// more; then one works out the design as it is by then.
    #[test]
    fn changes_while_the_rows_are_worked_out_start_no_more_computations() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [50, 0, 0]})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        for x in [100, 150, 200] {
            h.app.run("occurrence.copy", json!({"component": "Plate", "translate": [x, 0, 0]})).unwrap();
            h.frames(2);
        }
        assert_eq!(h.app.bom.as_ref().map(|d| d.started), Some(1), "one computation, however many changes meanwhile");
        drop(hold);
        let mut listed = false;
        for _ in 0..400 {
            h.frames(1);
            if h.widget("1 rows, 5 placed").is_some() {
                listed = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(listed, "the rows of the design as it is now");
        assert_eq!(h.app.bom.as_ref().map(|d| d.started), Some(2), "then one more, for the design as it is now");
    }

    /// Rows worked out after a failure clear its message.
    #[test]
    fn rows_worked_out_after_a_failure_clear_it() {
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 60, "width": 30, "height": 4})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        let d = h.app.bom.as_mut().unwrap();
        let now = (h.app.session.revision, [d.top, d.by_definition, d.group_children]);
        d.keep(now, now, Err("could not".into()));
        assert_eq!(d.failed.as_deref(), Some("could not"));
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        h.frames(2);
        assert_eq!(h.app.bom.as_ref().map(|d| d.failed.clone()), Some(None), "the newer rows clear the message");
        assert!(h.widget("could not").is_none());
    }

    /// The grid's headers and the count under it are in the interface's language.
    #[test]
    fn the_grids_headers_and_count_are_in_the_interfaces_language() {
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 60, "width": 30, "height": 4})).unwrap();
        h.app.preferences.language = "de".into();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        for english in ["Part number", "Description", "Qty", "1 rows, 1 placed"] {
            assert!(h.widget(english).is_none(), "{english} is translated");
        }
        assert!(h.widget("Beschreibung").is_some());
    }

    /// The picked row's fields follow changes made elsewhere (an undo, Part Properties, an
    /// agent), except fields being edited: after Apply and an undo, the part number field is
    /// empty again, and the next Apply doesn't write it back.
    #[test]
    fn a_picked_rows_fields_follow_changes_made_elsewhere_unless_edited() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        // The row's picker by its handle: its Qty cell shows "1" too.
        h.step(&json!({"click": {"handle": "dialog:list:0"}})).unwrap();
        h.app.bom.as_mut().unwrap().fields[0] = "PL-100".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        h.app.run("edit.undo", json!({})).unwrap();
        h.frames(2);
        let d = h.app.bom.as_ref().unwrap();
        assert_eq!((d.fields[0].as_str(), d.opened[0].as_str()), ("", ""), "the field shows the row's part number again");
        // A revision typed but not applied stays while a description is set elsewhere.
        h.app.bom.as_mut().unwrap().fields[2] = "C".into();
        h.app.run("component.metadata.set", json!({"component": "Plate", "description": "Plate, 3 mm"})).unwrap();
        h.frames(2);
        let d = h.app.bom.as_ref().unwrap();
        assert_eq!((d.fields[1].as_str(), d.fields[2].as_str()), ("Plate, 3 mm", "C"));
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!((&m["description"], &m["revision"]), (&json!("Plate, 3 mm"), &json!("C")), "{m}");
        assert!(m["part_number"].is_null(), "the undone part number is not written back: {m}");
    }

    /// A computation no longer wanted is stopped, as Properties stops its measuring: when the
    /// options change (one starts for the new options), when the window is opened again and when
    /// it closes.
    #[test]
    fn computations_no_longer_wanted_are_stopped() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        // Held, no computation can finish before the test has looked at it.
        let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let running = |h: &Harness| h.app.bom.as_ref().and_then(|d| d.running());
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(1);
        let first = running(&h).expect("a computation beside the window");
        h.app.bom.as_mut().unwrap().group_children = true;
        h.frames(1);
        assert!(first.is_cancelled(), "other options stop it");
        assert_eq!(h.app.bom.as_ref().map(|d| d.started), Some(2), "and one starts for them");
        let second = running(&h).unwrap();
        assert!(!second.is_cancelled());
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        assert!(second.is_cancelled(), "opening the window again stops it");
        h.frames(1);
        let third = running(&h).unwrap();
        // What the window's close button leaves.
        h.app.bom = None;
        assert!(third.is_cancelled(), "closing the window stops it");
        drop(hold);
    }

    /// While newer rows are worked out, Apply waits for them: the fields can't follow a change
    /// those rows will show, so an undo meanwhile would leave its part number on screen, unsaved
    /// by the next Apply. Once the rows are in, the field follows the undo and a description typed
    /// meanwhile stays.
    #[test]
    fn apply_waits_for_the_rows_being_worked_out() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        // The row's picker by its handle: its Qty cell shows "1" too.
        h.step(&json!({"click": {"handle": "dialog:list:0"}})).unwrap();
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        // Held, the rows after the first Apply can't come in before the test has looked.
        let hold = super::HOLD.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        h.app.bom.as_mut().unwrap().fields[0] = "PL-100".into();
        h.frames(2);
        h.step(&json!({"widget": "Apply"})).unwrap();
        h.app.run("edit.undo", json!({})).unwrap();
        h.frames(2);
        h.app.bom.as_mut().unwrap().fields[1] = "Plate, 3 mm".into();
        h.frames(1);
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert!(m["description"].is_null(), "Apply waits while newer rows are worked out: {m}");
        drop(hold);
        let mut caught_up = false;
        for _ in 0..400 {
            h.frames(1);
            if h.app.bom.as_ref().is_some_and(|d| d.working.is_none() && d.fields[0].is_empty()) {
                caught_up = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        assert!(caught_up, "once the rows are in, the part number field follows the undo");
        assert_eq!(h.app.bom.as_ref().map(|d| d.fields[1].clone()), Some("Plate, 3 mm".to_string()), "the description typed meanwhile stays");
        h.step(&json!({"widget": "Apply"})).unwrap();
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!(&m["description"], &json!("Plate, 3 mm"), "{m}");
        assert!(m["part_number"].is_null(), "the undone part number is not written back: {m}");
    }

    /// BM-10 (T24, T29): the rows show process, material, sheet thickness, finish and mass; a
    /// declared mass is marked so and an unknown one says Unknown.
    #[test]
    fn rows_show_how_each_part_is_made_and_what_it_weighs() {
        let mut h = Harness::new();
        for (name, height) in [("Plate", 3), ("Bolt", 10)] {
            h.app.run("component.create", json!({"name": name})).unwrap();
            h.app.run("solid.box", json!({"length": 40, "width": 20, "height": height})).unwrap();
            h.app.run("component.activate", json!({"component": 0})).unwrap();
        }
        h.app.run("component.metadata.set", json!({"component": "Plate", "process": "laser cutting", "finish": "anodised"})).unwrap();
        h.app.run("component.material.set", json!({"component": "Plate", "material": "Steel"})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Bolt", "bom_type": "purchased"})).unwrap();
        h.app.preferences.language = "en".into();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        for header in ["Process", "Material", "Thickness", "Finish", "Mass"] {
            assert!(h.widget(header).is_some(), "the {header} column");
        }
        for cell in ["laser cutting", "Steel", "anodised", "Unknown"] {
            assert!(h.widget(cell).is_some(), "the cell {cell}");
        }
        h.app.run("component.mass.set", json!({"component": "Bolt", "mass_g": 12.5, "source": "Supplier datasheet"})).unwrap();
        h.frames(2);
        assert!(h.widget("12.500 g (declared)").is_some(), "the bolt's declared mass");
        assert!(h.widget("Unknown").is_none(), "every mass is known now");
    }

    /// BM-10: the top of the window counts the bill of materials' warnings and names the first,
    /// in the interface's language; a bill without warnings has no such line.
    #[test]
    fn the_top_line_counts_the_warnings_and_names_the_first() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        let bom = h.app.session.execute("assembly.bom", &json!({})).unwrap();
        let count = bom["warnings"].as_array().map_or(0, Vec::len);
        assert!(count >= 3 && bom["warnings"][0]["code"] == "material_none", "no material, finish or process: {bom}");
        h.app.preferences.language = "en".into();
        h.step(&json!({"start": "assembly.bom"})).unwrap();
        h.frames(2);
        let english = format!("Warnings: {count}. First: Item 1: no material");
        assert!(h.widget(&english).is_some(), "{english}");
        h.app.preferences.language = "zh".into();
        h.frames(2);
        let chinese = format!("警告：{count} 条。第一条：序号 1：没有材质");
        assert!(h.widget(&chinese).is_some(), "{chinese}");
        h.app.preferences.language = "en".into();
        h.app.run("component.material.set", json!({"component": "Plate", "material": "6061-T6", "acknowledge_reference": true})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "process": "Laser cutting", "finish": "Anodize, clear"})).unwrap();
        h.frames(2);
        let bom = h.app.session.execute("assembly.bom", &json!({})).unwrap();
        assert_eq!(bom["warnings"], json!([]), "{bom}");
        assert!(h.widget("1 rows, 1 placed").is_some(), "the rows are in");
        assert!(super::warning_notice(&bom).is_none() && h.widget(&english).is_none(), "no warnings, no line");
    }

    /// Each warning reads as words in the interface's language, never the engine's code word,
    /// naming its rows by item; a code the engine adds later shows as it is.
    #[test]
    fn every_warning_reads_in_the_interfaces_language() {
        let codes = [
            "part_number_conflict",
            "material_none",
            "material_generic",
            "material_mixed",
            "material_grade_unreviewed",
            "material_property_mismatch",
            "material_process_mismatch",
            "finish_missing",
            "process_missing",
            "finish_property_mismatch",
            "process_property_mismatch",
            "mass_unknown",
            "mass_assumed",
            "mass_declared_mismatch",
            "mass_declared_on_make",
            "mass_declared_nested",
        ];
        {
            let _zh = crate::i18n::scope("zh");
            for code in codes {
                let words = super::warning_words(&json!({"code": code, "rows": [1, 3]}));
                assert!(words.contains("1, 3") && !words.chars().any(|c| c.is_ascii_alphabetic() || c == '_'), "{code}: {words}");
            }
        }
        let _en = crate::i18n::scope("en");
        assert_eq!(super::warning_words(&json!({"code": "finish_missing", "rows": [2]})), "Item 2: no finish");
        assert_eq!(super::warning_words(&json!({"code": "finish_missing", "rows": [2, 5]})), "Items 2, 5: no finish");
        assert_eq!(super::warning_words(&json!({"code": "a_later_code", "rows": [2]})), "Item 2: a_later_code");
        let mismatch = super::warning_words(&json!({"code": "mass_declared_mismatch", "rows": [2]}));
        assert_eq!(mismatch, "Item 2: linked designs declare different masses", "true of two designs below this one too");
        let bom = json!({"warnings": [{"code": "process_missing", "rows": [4]}, {"code": "mass_unknown", "rows": [4, 6]}]});
        let (line, hover) = super::warning_notice(&bom).expect("two warnings");
        assert_eq!(line, "Warnings: 2. First: Item 4: no process");
        assert_eq!(hover, "Item 4: no process\nItems 4, 6: mass unknown");
    }
}
