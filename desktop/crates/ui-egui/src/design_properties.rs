//! The Design Properties window (#1015): the design's project, part number, revision, author,
//! organization, description, process, finish and licence, and a read-only list of the data other
//! tools keep in the design. OK applies the edited fields through one `document.metadata.set` (one
//! undo step); for a component (its menu's Part Properties) the same fields are its part
//! properties, applied through one `component.metadata.set`;
//! Cancel and the close button change nothing. File → Design Properties…, the Browser's
//! Document Settings, the root component's menu and `ui.start` of `document.metadata` or
//! `document.metadata.set` open it. [`show_object`] draws the Properties card (mass, volume, area,
//! centre of mass, bounding box, counts, and for a component its first moments and moment of
//! inertia: #8095) of the body or component a menu or Inspect → Measure → Properties asked
//! about; both are `ui_kit::Window` cards. While the card is open, [`overlay`] marks the centre
//! of mass in the view with the principal axes standing out of it.

use solidcraft_engine::geom::prelude::*;
use std::sync::Arc;

use egui::{Align2, FontId, Stroke};
use serde_json::{Map, Value, json};
use solidcore_record::Vec3;
use solidcraft_engine::doc::metadata::{DESCRIPTION, Metadata, Owner, keys};
use solidcraft_engine::doc::progress::Progress;

use crate::SolveApp;
use crate::ui_kit;
use crate::ui_kit::BackingTooltipExt as _;
use crate::viewport::Proj;

/// Longest preview of another tool's value in the list.
const PREVIEW_CHARS: usize = 80;
/// Rows of other tools' data shown before the list scrolls.
const OTHERS_ROWS: f32 = 6.0;

/// What is being typed; the properties themselves live in the document.
pub struct DesignProperties {
    /// The component whose part properties these are; `None`: the design's own.
    pub component: Option<u64>,
    /// Each of SolidCraft's design (or part) properties' text when the window opened, in
    /// `keys(owner)` order.
    pub opened: Vec<String>,
    /// The fields as edited.
    pub fields: Vec<String>,
    /// The last refusal from `document.metadata.set`.
    pub error: Option<String>,
}

impl DesignProperties {
    pub fn new(app: &SolveApp) -> Self {
        Self::of(app, None)
    }

    /// The window for `component`'s part properties, or (`None`) the design's.
    pub fn of(app: &SolveApp, component: Option<u64>) -> Self {
        let m = metadata_of(app, component);
        let opened: Vec<String> = keys(owner(component)).map(|k| m.and_then(|m| m.text(k.name)).unwrap_or_default().to_string()).collect();
        DesignProperties { component, fields: opened.clone(), opened, error: None }
    }

    /// The fields that differ from what the window opened with, as `document.metadata.set` and
    /// `component.metadata.set` take them (empty text removes the key).
    pub fn changes(&self) -> Map<String, Value> {
        keys(owner(self.component))
            .zip(self.opened.iter().zip(&self.fields))
            .filter(|(_, (was, now))| was != now)
            .map(|(k, (_, now))| (k.name.to_string(), Value::String(now.clone())))
            .collect()
    }
}

/// Whose properties: a component's part properties, or the design's.
fn owner(component: Option<u64>) -> Owner {
    if component.is_some() { Owner::Component } else { Owner::Design }
}

/// The properties as the document keeps them; `None` for a component that is gone.
fn metadata_of(app: &SolveApp, component: Option<u64>) -> Option<&Metadata> {
    match component {
        None => Some(&app.session.doc.metadata),
        Some(id) => app.session.doc.components.iter().find(|c| c.id == id).map(|c| &c.metadata),
    }
}

/// Open the window (a fresh copy of the design's properties).
pub fn open(app: &mut SolveApp) {
    app.design_properties = Some(DesignProperties::new(app));
}

/// Open the window on a component's part properties (finish and process among them: #58).
pub fn open_component(app: &mut SolveApp, component: u64) {
    app.design_properties = Some(DesignProperties::of(app, Some(component)));
}

/// Apply the edits; the window stays open with the reason when they are refused.
fn apply(app: &mut SolveApp, d: &mut DesignProperties) -> bool {
    let values = d.changes();
    if values.is_empty() {
        return true;
    }
    // Under `values`, which takes every part property; the command reads only the bill of
    // materials' keys at the top level.
    let applied = match d.component {
        Some(id) => app.run("component.metadata.set", json!({ "component": id, "values": values })),
        None => app.run("document.metadata.set", json!({ "values": values })),
    };
    match applied {
        Ok(_) => true,
        Err(e) => {
            d.error = Some(e);
            false
        }
    }
}

/// A short one-line view of a value another tool keeps.
fn preview(v: &Value) -> String {
    let text = serde_json::to_string(v).unwrap_or_default();
    if text.chars().count() <= PREVIEW_CHARS { text } else { format!("{}…", text.chars().take(PREVIEW_CHARS).collect::<String>()) }
}

/// Draw the window when it is open. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut d) = app.design_properties.take() else { return };
    // A component deleted while its window was open closes the window.
    let Some(metadata) = metadata_of(app, d.component).cloned() else { return };
    let title = match d.component.and_then(|id| app.session.doc.components.iter().find(|c| c.id == id)) {
        Some(c) => format!("{} — {}", c.name, crate::i18n::tr_label("Part Properties")),
        None => crate::i18n::tr_label("Design Properties").to_string(),
    };
    let design = d.component.is_none();
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_design_properties"), "settings", &title).fields().show(ctx, true, |ui| {
        for (i, k) in keys(owner(d.component)).enumerate() {
            let (key, label) = (k.name, crate::i18n::tr(k.label));
            let Some(field) = d.fields.get_mut(i) else { continue };
            if key == DESCRIPTION {
                ui_kit::multiline_text_field(ui, label, egui::Id::new(("sc_design_properties", key)), field);
            } else {
                ui_kit::row(ui, label, |ui| ui_kit::text_field(ui, field, ""));
            }
            // Saved by another tool as something other than text: kept unless typed over.
            if metadata.get(key).is_some() && metadata.text(key).is_none() && d.opened.get(i).is_some_and(String::is_empty) {
                ui_kit::caption(ui, label, crate::i18n::tr("ui.design_properties.not_text"));
            }
        }
        if design {
            ui_kit::text(ui, crate::i18n::tr("ui.design_properties.exports"), ui_kit::Text::Note("exports"));
        }
        let others: Vec<(&String, &Value)> = metadata.others().collect();
        if !others.is_empty() {
            let heading = format!("{} ({})", crate::i18n::tr("ui.design_properties.others"), others.len());
            ui_kit::section(ui, "sc_design_properties_others", &heading, false, |ui| {
                ui_kit::text(ui, crate::i18n::tr("ui.design_properties.others_note"), ui_kit::Text::Note("others"));
                egui::ScrollArea::vertical().max_height(ui_kit::row_height() * OTHERS_ROWS).show(ui, |ui| {
                    for (key, value) in others {
                        ui_kit::row(ui, key, |ui| ui_kit::text(ui, &preview(value), ui_kit::Text::Cell));
                    }
                });
            });
        }
        if let Some(error) = &d.error {
            ui_kit::text(ui, error, ui_kit::Text::Report("error", true));
        }
    });
    if closed || action == ui_kit::Action::Cancel || (action == ui_kit::Action::Ok && apply(app, &mut d)) {
        return;
    }
    app.design_properties = Some(d);
}

/// Open the Properties window on `command`'s reply (`component.properties`,
/// `occurrence.properties` or `inspect.measure`), titled with the reply's name, else `fallback`.
/// A refusal goes to the status line.
pub fn open_object(app: &mut SolveApp, command: &str, params: &Value, fallback: String) {
    close_object(app);
    // A large assembly takes seconds to measure, which froze the window (#5203): measured on a
    // copy beside it, the card shows when done. Headless and in tests (no wait set), here.
    // The worker reports how many bodies it has measured, and stops when the card closes (#8706).
    let progress = Arc::new(Progress::default());
    // Tests hold the reply until let go (`apply_gate`), so a window thread held up under load
    // cannot find the measurement already in where the card should still be measuring.
    #[cfg(test)]
    let gate = app.apply_gate.clone();
    let hold = move || {
        #[cfg(test)]
        if let Some(gate) = gate
            && let Ok(gate) = gate.lock()
        {
            let _ = gate.recv();
        }
    };
    if let Some(wait) = app.apply_off_thread
        && let Some(rx) = measure_beside(app.session.scratch(), command, params, progress.clone(), hold)
    {
        match rx.recv_timeout(wait) {
            Ok(reply) => opened(app, reply, fallback),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => app.menu.props_measuring = Some(Measuring { fallback, rx, progress }),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => app.set_status(app.tr("ui.properties.measuring_failed").to_string(), true),
        }
        return;
    }
    let reply = app.session.execute(command, params).map_err(|e| e.to_string());
    opened(app, reply, fallback);
}

/// Close the Properties card, and drop a measurement still running for it.
pub fn close_object(app: &mut SolveApp) {
    app.menu.props = None;
    app.menu.props_measuring = None;
    app.part_record.entry = None;
}

/// Measure the Properties card's object again after a change to what it shows (a declared mass,
/// a part material): the same placement, component or bodies. Nothing when it is closed.
pub(crate) fn refresh_object(app: &mut SolveApp) {
    let Some((title, v)) = app.menu.props.clone() else { return };
    let (command, params) = if let Some(occurrence) = v.get("occurrence").filter(|o| o.is_u64()) {
        ("occurrence.properties", json!({"occurrence": occurrence, "path": v["path"]}))
    } else if let Some(component) = v.get("component").filter(|c| c.is_u64()) {
        ("component.properties", json!({"component": component}))
    } else {
        let bodies: Vec<&str> = v["bodies"].as_array().into_iter().flatten().filter_map(|b| b["name"].as_str()).collect();
        ("inspect.measure", json!({"bodies": bodies}))
    };
    open_object(app, command, &params, title);
}

/// A Properties measurement running beside the window (#5203): the card's title when the reply
/// has no name, the reply to come, and how far the worker is (#8706).
pub struct Measuring {
    fallback: String,
    rx: std::sync::mpsc::Receiver<Result<Value, String>>,
    /// The worker's progress; cancelling it stops the measuring at its next body.
    progress: Arc<Progress>,
}

impl Measuring {
    /// Bodies measured so far and how many there are (none before the worker counts them).
    pub fn bodies(&self) -> Option<(usize, usize)> {
        self.progress.work().filter(|(stage, _, _)| *stage == "measuring").map(|(_, done, total)| (done, total))
    }
}

impl Drop for Measuring {
    /// A card closed (or a design switched away from) stops its measuring, which on a large
    /// assembly would otherwise run on for minutes (#8706).
    fn drop(&mut self) {
        self.progress.cancel();
    }
}

/// Show `reply` in the card, titled with its name (else `fallback`); a refusal goes to the
/// status line.
fn opened(app: &mut SolveApp, reply: Result<Value, String>, fallback: String) {
    match reply {
        Ok(v) => {
            let title = v["name"].as_str().map(str::to_string).unwrap_or(fallback);
            app.menu.props = Some((title, v));
        }
        Err(e) => app.set_status(e, true),
    }
}

/// Run `command` on `copy` on a worker, watched by `progress`; the reply comes on the returned
/// channel once `hold` returns (which only tests make wait).
#[cfg(not(target_arch = "wasm32"))]
fn measure_beside(
    mut copy: solidcraft_engine::Session,
    command: &str,
    params: &Value,
    progress: Arc<Progress>,
    hold: impl FnOnce() + Send + 'static,
) -> Option<std::sync::mpsc::Receiver<Result<Value, String>>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let (command, params) = (command.to_string(), params.clone());
    std::thread::Builder::new()
        .name("properties".into())
        .spawn(move || {
            let reply = solidcraft_engine::doc::progress::watch(progress, || copy.execute(&command, &params));
            hold();
            let _ = tx.send(reply.map_err(|e| e.to_string()));
        })
        .ok()?;
    Some(rx)
}

/// No threads on the web: measured here.
#[cfg(target_arch = "wasm32")]
fn measure_beside(
    _copy: solidcraft_engine::Session,
    _command: &str,
    _params: &Value,
    _progress: Arc<Progress>,
    _hold: impl FnOnce() + Send + 'static,
) -> Option<std::sync::mpsc::Receiver<Result<Value, String>>> {
    None
}

/// While a measurement runs beside the window: a card saying so (Close drops it), and the
/// Properties card in its place once the reply is in.
fn show_measuring(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut m) = app.menu.props_measuring.take() else { return };
    match m.rx.try_recv() {
        Ok(reply) => return opened(app, reply, std::mem::take(&mut m.fallback)),
        Err(std::sync::mpsc::TryRecvError::Disconnected) => return app.set_status(app.tr("ui.properties.measuring_failed").to_string(), true),
        Err(std::sync::mpsc::TryRecvError::Empty) => {}
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
    // How far it is, once the worker has counted the bodies (#8706).
    let bodies = m.bodies();
    let heading = app.tr("ui.properties").to_string();
    let text = match bodies {
        Some((done, total)) => crate::i18n::format("ui.properties.measuring_bodies", &[("done", &done.to_string()), ("total", &total.to_string())]),
        None => app.tr("ui.properties.measuring").to_string(),
    };
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_props"), "settings", &heading).actions("", "Close", None).show(ctx, true, |ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui_kit::text(ui, &text, ui_kit::Text::Note("measuring"));
        });
        if let Some((done, total)) = bodies.filter(|(_, total)| *total > 0) {
            ui_kit::progress(ui, "properties_measuring", done as f32 / total as f32);
        }
    });
    if !(closed || action == ui_kit::Action::Cancel) {
        app.menu.props_measuring = Some(m);
    }
}

/// Inspect → Measure → Properties (#8095): the window of the one selected placement, else of the
/// active component (at the root, the whole design).
pub fn open_selected(app: &mut SolveApp) {
    let (command, params) = match app.session.selection.as_slice() {
        [solidcraft_engine::Sel::Occurrence { path }] if !path.is_empty() => {
            ("occurrence.properties", json!({"occurrence": path.last(), "path": path}))
        }
        _ => ("component.properties", json!({})),
    };
    open_object(app, command, &params, String::new());
}

/// A reply's 3 × 3 tensor, row by row.
fn tensor(v: &Value) -> Option<[[f64; 3]; 3]> {
    let row = |r: &Value| -> Option<[f64; 3]> { Some([r.get(0)?.as_f64()?, r.get(1)?.as_f64()?, r.get(2)?.as_f64()?]) };
    Some([row(v.get(0)?)?, row(v.get(1)?)?, row(v.get(2)?)?])
}

fn point(v: &Value) -> Option<Vec3> {
    Some(Vec3::new(v.get(0)?.as_f64()?, v.get(1)?.as_f64()?, v.get(2)?.as_f64()?))
}

/// `x` with the length decimals, or with more where those would leave fewer than three
/// significant digits; never a signed zero.
fn number_text(app: &SolveApp, x: f64) -> String {
    let decimals = i32::from(app.preferences.length_decimals.min(8));
    let lead = if x == 0.0 || !x.is_finite() { 0 } else { x.abs().log10().floor() as i32 };
    let digits = decimals.max(2 - lead).clamp(0, 12);
    let x = if x.abs() < 0.5 * 10f64.powi(-digits) { 0.0 } else { x };
    format!("{x:.*}", digits as usize)
}

/// The tensor the window shows (#8095): in g × the design's length unit squared, with the
/// products of inertia that are round-off against the largest entry as zero.
fn shown_tensor(app: &SolveApp, total: &Value) -> Option<[[f64; 3]; 3]> {
    let k = crate::prefs::unit_scale(&app.session.doc.units).0;
    let i = tensor(&total["inertia_g_mm2"])?.map(|r| r.map(|x| x * k * k));
    let largest = i.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    Some(i.map(|r| r.map(|x| if x.abs() <= 1e-9 * largest { 0.0 } else { x })))
}

/// What Copy matrix puts on the clipboard: the shown tensor's rows at full precision, the values
/// tab-separated, so it pastes as a 3 × 3 grid into a spreadsheet and splits easily in code.
fn tensor_text(t: &[[f64; 3]; 3]) -> String {
    t.iter().map(|r| r.map(|x| x.to_string()).join("\t")).collect::<Vec<_>>().join("\n")
}

/// The rows under Moment of inertia (#8095): label and cells, the tensor's three first.
fn inertia_rows(app: &SolveApp, total: &Value) -> Vec<(String, Vec<String>)> {
    let k = crate::prefs::unit_scale(&app.session.doc.units).0;
    let Some(i) = shown_tensor(app, total) else {
        return Vec::new();
    };
    let mut rows: Vec<(String, Vec<String>)> = ["x", "y", "z"]
        .iter()
        .zip(i)
        .map(|(axis, r)| (app.tr(&format!("ui.properties.inertia_{axis}")).to_string(), r.map(|x| number_text(app, x)).to_vec()))
        .collect();
    if let Some(moments) = total["principal_moments_g_mm2"].as_array() {
        let moments = moments.iter().map(|m| number_text(app, m.as_f64().unwrap_or(f64::NAN) * k * k)).collect();
        rows.push((app.tr("ui.properties.principal_moments").to_string(), moments));
    }
    for (n, axis) in total["principal_axes"].as_array().into_iter().flatten().enumerate() {
        let Some(e) = point(axis) else { continue };
        let label = crate::i18n::format("ui.properties.principal_axis", &[("number", &(n + 1).to_string())]);
        rows.push((label, [e.x, e.y, e.z].map(|x| format!("{:.4}", if x.abs() < 5e-5 { 0.0 } else { x })).to_vec()));
    }
    rows
}

/// The window's title: just Properties for the whole design (its name would only be the
/// file's), else with the name of the component, placement or bodies it measured.
fn window_title(title: &str, v: &Value) -> String {
    if v["component"].as_u64() == Some(0) {
        crate::i18n::tr("ui.properties").to_string()
    } else {
        crate::i18n::format("properties.title", &[("name", title)])
    }
}

/// The centre of mass the window shows, its principal axes when it has them, and how long to
/// draw them: a third of the bounding box's diagonal.
fn centre_and_axes(v: &Value) -> Option<(Vec3, Vec<Vec3>, f64)> {
    let total = &v["total"];
    let bodies = v["bodies"].as_array();
    let geometry = if total["center_of_mass"].is_array() { total } else { bodies.filter(|b| b.len() == 1)?.first()? };
    let centre = point(&geometry["center_of_mass"])?;
    let axes = total["principal_axes"].as_array().into_iter().flatten().filter_map(point).collect();
    let reach = point(&geometry["bbox"]["max"]).zip(point(&geometry["bbox"]["min"])).map(|(a, b)| (a - b).len() / 3.0);
    Some((centre, axes, reach.filter(|r| r.is_finite() && *r > 0.0).unwrap_or(10.0)))
}

/// While the Properties window is open: its centre of mass, with each principal axis standing
/// out of it in the X, Y and Z colours in turn and numbered as the window lists them (#8095).
pub fn overlay(app: &SolveApp, painter: &egui::Painter, proj: &Proj) {
    let Some((centre, axes, reach)) = app.menu.props.as_ref().and_then(|(_, v)| centre_and_axes(v)) else { return };
    let Some(at) = proj.to_screen(centre) else { return };
    let tk = crate::theme::Tokens::view();
    for (n, (axis, colour)) in axes.iter().zip(tk.axes()).enumerate() {
        let Some(tip) = proj.to_screen(centre + *axis * reach) else { continue };
        painter.line_segment([at, tip], Stroke::new(2.0, colour));
        painter.text(tip, Align2::LEFT_BOTTOM, (n + 1).to_string(), FontId::proportional(tk.font_small), colour);
    }
    painter.circle(at, 6.0, tk.panel.gamma_multiply(0.8), Stroke::new(1.6, tk.accent));
    painter.line_segment([at - egui::vec2(10.0, 0.0), at + egui::vec2(10.0, 0.0)], Stroke::new(1.2, tk.accent));
    painter.line_segment([at - egui::vec2(0.0, 10.0), at + egui::vec2(0.0, 10.0)], Stroke::new(1.2, tk.accent));
}

/// Draw the Properties window of the body or component the menu asked about (mass, volume,
/// area, centre of mass, bounding box and counts; a component's first moments and moment of
/// inertia), when it is open. Close dismisses it.
pub fn show_object(app: &mut SolveApp, ctx: &egui::Context) {
    show_measuring(app, ctx);
    let Some((title, v)) = app.menu.props.clone() else { return };
    let number = |x: &Value, k: &str| x.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN);
    let mut rows: Vec<(&str, String)> = Vec::new();
    let total = &v["total"];
    let bodies = v["bodies"].as_array().cloned().unwrap_or_default();
    let skipped = total["open_bodies_skipped"].as_u64().unwrap_or(0);
    // A body without a material has no density or mass to show, and neither has a total that
    // includes it: Unknown, not NaN. Weighed at the default density instead (the old behaviour,
    // `unassigned_material_mass`), the mass says it is assumed.
    let unknown = app.tr("ui.properties.unknown").to_string();
    // BM-11: a declared mass is marked so, with its source when it is this part's own; a total
    // that includes other parts' declared masses says that, and lists them below.
    let component = crate::part_record::reply_component(app, &v);
    let declared: Vec<Value> = v["declared"].as_array().cloned().unwrap_or_default();
    let own_source = match (component, declared.as_slice()) {
        (Some(c), [d]) if d["component"].as_u64() == Some(c) => d["source"].as_str().map(str::to_string),
        _ => None,
    };
    let assumed = |text: String, x: &Value| match x["mass_status"].as_str() {
        Some("assumed") => format!("{text} ({})", app.tr("ui.properties.assumed")),
        Some("declared") => match &own_source {
            Some(source) => crate::i18n::format("ui.properties.declared_from", &[("mass", &text), ("source", source)]),
            None if declared.is_empty() => format!("{text} ({})", app.tr("ui.properties.declared")),
            None => crate::i18n::format("ui.properties.includes_declared", &[("mass", &text)]),
        },
        _ => text,
    };
    // BM-6: a part's material and the bodies that keep their own; for one body, where its
    // material comes from.
    let mut captions: Vec<(&str, String)> = Vec::new();
    if let Some(c) = component {
        let material = app.session.doc.part_material(c).map_or_else(|| app.tr("ui.part_material.none").to_string(), str::to_string);
        rows.push(("ui.properties.part_material", material));
        let own = crate::part_record::overrides(app, c);
        if !own.is_empty() {
            captions.push(("ui.properties.part_material", crate::i18n::format("ui.properties.part_material_overrides", &[("bodies", &own.join(", "))])));
        }
    }
    if let [b] = bodies.as_slice()
        && b["closed"] == true
    {
        let material = b["material"].as_str().filter(|_| b["mass_status"] != "assumed");
        rows.push(("Material", material.map_or_else(|| app.tr("ui.properties.no_material").to_string(), str::to_string)));
        if component.is_none()
            && let Some(origin) = b["name"].as_str().and_then(|name| crate::part_record::body_material_origin(app, name))
        {
            captions.push(("Material", origin));
        }
        rows.push(("Density", b["density_g_cm3"].as_f64().map_or_else(|| unknown.clone(), |d| format!("{d:.3} g/cm³"))));
    }
    if !bodies.is_empty() && skipped == bodies.len() as u64 {
        rows.push(("", crate::i18n::tr_label("Open surface — no volume").to_string()));
    } else {
        rows.push(("Mass", total["mass_g"].as_f64().map_or_else(|| unknown.clone(), |m| assumed(format!("{m:.3} g"), total))));
        if own_source.is_none() && !declared.is_empty() {
            let each: Vec<String> = declared
                .iter()
                .map(|d| format!("{} {:.3} g ({})", d["name"].as_str().unwrap_or_default(), number(d, "mass_g"), d["source"].as_str().unwrap_or_default()))
                .collect();
            rows.push(("ui.properties.declared_masses", each.join("; ")));
        }
        rows.push(("Volume", crate::prefs::show_mm(app, number(total, "volume_mm3"), 3)));
    }
    // The mass readers' `mass_declared_*` warnings, in words; the engine's text on hover.
    let declared_warnings: Vec<(String, String)> = v["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|w| crate::part_record::declared_warning(w).map(|text| (text, w.to_string())))
        .collect();
    // T29: a bought part's declared mass, typed in here.
    let declarable = component.filter(|c| crate::part_record::mass_refusal(&app.session.doc, *c).is_none());
    let mut entry = app.part_record.entry.take().filter(|e| Some(e.component) == declarable);
    if entry.is_none()
        && let Some(c) = declarable
    {
        entry = Some(crate::part_record::MassEntry::new(&app.session.doc, c));
    }
    let has_declared = declarable.is_some_and(|c| app.session.doc.saved_declared_mass(c).is_some());
    let (declared_heading, declare_label, remove_label) =
        (app.tr("ui.properties.declared_heading").to_string(), app.tr("ui.properties.declare").to_string(), app.tr("ui.declared_mass.clear").to_string());
    let (mut declare, mut remove) = (false, false);
    if skipped > 0 && skipped < bodies.len() as u64 {
        rows.push(("Open bodies (no volume)", skipped.to_string()));
    }
    rows.push(("Area", crate::prefs::show_mm(app, number(total, "area_mm2"), 2)));
    let geometry = if total.get("center_of_mass").is_some() { Some(total) } else { bodies.first().filter(|_| bodies.len() == 1) };
    if let Some(b) = geometry {
        let unit = crate::prefs::unit_scale(&app.session.doc.units).1;
        if let Some(c) = b["center_of_mass"].as_array() {
            let c: Vec<String> = c.iter().map(|x| crate::prefs::show_mm_bare(app, x.as_f64().unwrap_or(f64::NAN))).collect();
            rows.push(("Center of mass", format!("({}) {unit}", c.join(", "))));
        }
        let (mn, mx) = (&b["bbox"]["min"], &b["bbox"]["max"]);
        if let (Some(a), Some(z)) = (mn.as_array(), mx.as_array()) {
            let d: Vec<String> =
                a.iter().zip(z).map(|(a, z)| crate::prefs::show_mm_bare(app, z.as_f64().unwrap_or(0.0) - a.as_f64().unwrap_or(0.0))).collect();
            rows.push(("Bounding box", format!("{} {unit}", d.join(" × "))));
        }
    }
    rows.push(("Faces / edges / vertices", format!("{} / {} / {}", total["faces"], total["edges"], total["vertices"])));
    let (k, unit) = crate::prefs::unit_scale(&app.session.doc.units);
    let first = point(&total["first_moment_g_mm"]).filter(|_| number(total, "mass_g") > 0.0).map(|m| {
        let m: Vec<String> = [m.x, m.y, m.z].iter().map(|x| number_text(app, x * k)).collect();
        format!("({}) g·{unit}", m.join(", "))
    });
    let inertia = inertia_rows(app, total);
    let note = crate::i18n::format("ui.properties.inertia_note", &[("unit", unit)]);
    // A component's closed bodies have mass, but a mesh that would not close gave no tensor.
    let unavailable =
        inertia.is_empty() && total["inertia_g_mm2"].is_null() && number(total, "mass_g") > 0.0 && total.get("first_moment_g_mm").is_some();
    let (first_label, section, unavailable_text) = (
        app.tr("ui.properties.first_moments").to_string(),
        app.tr("ui.properties.inertia").to_string(),
        app.tr("ui.properties.inertia_unavailable").to_string(),
    );
    let copy = shown_tensor(app, total).map(|t| tensor_text(&t));
    let copy_label = app.tr("ui.properties.copy_matrix").to_string();
    let heading = window_title(&title, &v);
    let (closed, action) = ui_kit::Window::new(egui::Id::new("sc_props"), "settings", &heading).actions("", "Close", None).show(ctx, true, |ui| {
        for (label, value) in &rows {
            ui_kit::row(ui, crate::i18n::tr_label(label), |ui| ui_kit::text(ui, value, ui_kit::Text::Cell));
            for (_, caption) in captions.iter().filter(|(of, _)| of == label) {
                ui_kit::caption(ui, crate::i18n::tr_label(label), caption);
            }
        }
        for (text, engine) in &declared_warnings {
            ui_kit::text(ui, text, ui_kit::Text::Report("mass_declared", false)).backing_on_hover_text(engine.as_str());
        }
        if let Some(entry) = entry.as_mut() {
            ui_kit::section(ui, "sc_props_declared", &declared_heading, true, |ui| {
                crate::part_record::mass_fields(ui, "properties:declared", entry);
                ui.horizontal_wrapped(|ui| {
                    let ready = crate::part_record::mass_params(entry).is_ok();
                    let button = ui_kit::button(ui, &declare_label, ui_kit::Button::Enabled(ready));
                    crate::scenario::publish_handle("properties:declare", button.rect.center());
                    declare = button.clicked();
                    if has_declared {
                        let button = ui_kit::button(ui, &remove_label, ui_kit::Button::Normal);
                        crate::scenario::publish_handle("properties:declare_remove", button.rect.center());
                        remove = button.clicked();
                    }
                });
                if let Some(error) = &entry.error {
                    ui_kit::text(ui, error, ui_kit::Text::Report("properties_declare_error", true));
                }
            });
        }
        if let Some(first) = &first {
            ui_kit::row(ui, &first_label, |ui| ui_kit::text(ui, first, ui_kit::Text::Cell));
        }
        if !inertia.is_empty() || unavailable {
            ui_kit::section(ui, "sc_props_inertia", &section, true, |ui| {
                if unavailable {
                    ui_kit::text(ui, &unavailable_text, ui_kit::Text::Note("inertia_unavailable"));
                    return;
                }
                ui_kit::text(ui, &note, ui_kit::Text::Note("inertia_note"));
                for (n, (label, cells)) in inertia.iter().enumerate() {
                    ui_kit::row(ui, label, |ui| {
                        ui.columns(cells.len(), |columns| {
                            for (column, cell) in columns.iter_mut().zip(cells) {
                                ui_kit::text(column, cell, ui_kit::Text::MonoCell);
                            }
                        })
                    });
                    // Under the tensor's last row: copy it whole.
                    if n == 2
                        && let Some(text) = &copy
                    {
                        ui_kit::row(ui, "", |ui| {
                            let button = ui_kit::button(ui, &copy_label, ui_kit::Button::Small);
                            crate::scenario::publish_handle("properties:copy_inertia", button.rect.center());
                            if button.clicked() {
                                ui.ctx().copy_text(text.clone());
                            }
                        });
                    }
                }
            });
        }
    });
    if closed || action == ui_kit::Action::Cancel {
        close_object(app);
        return;
    }
    let outcome = match entry.as_ref() {
        Some(e) if remove => Some(crate::part_record::set_mass(app, json!({"component": e.component, "mass_g": null}))),
        Some(e) if declare => Some(crate::part_record::mass_params(e).and_then(|p| crate::part_record::set_mass(app, p))),
        _ => None,
    };
    match outcome {
        // Filled again from the value now saved.
        Some(Ok(())) => entry = None,
        Some(Err(error)) => {
            if let Some(e) = entry.as_mut() {
                e.error = Some(error);
            }
        }
        None => {}
    }
    app.part_record.entry = entry;
}

/// The first time a design opens here with bodies whose mass is unknown because they have no
/// material, what the status line adds: that, and what to do (assign a material, or weigh them
/// at the default density again under Preferences › Design). Once per installation; `None`
/// after that, under the old behaviour, or when every closed body has a material.
pub(crate) fn unknown_mass_hint(app: &mut SolveApp) -> Option<String> {
    use solidcraft_engine::schema::mass_properties::UnassignedMaterialMass;
    if app.preferences.unknown_mass_hint_seen || app.preferences.unassigned_material_mass != UnassignedMaterialMass::Unknown {
        return None;
    }
    let bodies = app.session.bodies_without_material();
    let first = bodies.first()?;
    app.preferences.unknown_mass_hint_seen = true;
    Some(crate::i18n::format("ui.properties.unknown_mass_hint", &[("count", &bodies.len().to_string()), ("body", first)]))
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use solidcraft_engine::geom::prelude::*;

    use crate::scenario::Harness;

    #[test]
    fn open_surface_properties_show_area_without_volume_rows() {
        let mut h = Harness::new();
        for (command, params) in [
            ("sketch.create", json!({"plane": "XY", "name": "Profile"})),
            ("sketch.line", json!({"points": [[30, 0], [30, 40]], "ids": ["side"]})),
            ("sketch.finish", json!({})),
            ("surface.revolve", json!({"sketch": "Profile", "curves": ["side"], "axis": "y", "angle": "270 deg", "body_name": "OpenTube"})),
        ] {
            h.app.run(command, params).unwrap();
        }
        let measured = h.app.run("inspect.measure", json!({"bodies": ["OpenTube"]})).unwrap();
        h.app.menu.props = Some(("OpenTube".into(), measured));
        h.frames(2);
        assert!(h.widget("Open surface — no volume").is_some());
        assert!(h.widget("Area").is_some());
        for label in ["Volume", "Density", "Mass", "Center of mass", "First moments", "Moment of inertia"] {
            assert!(h.widget(label).is_none(), "{label} must not be shown for an open surface");
        }
        assert!(h.widget("Open bodies (no volume)").is_none());
        h.app.run("solid.box", json!({"length": 10, "width": 20, "height": 30, "body_name": "Box"})).unwrap();
        let both = h.app.run("inspect.measure", json!({})).unwrap();
        h.app.menu.props = Some(("2 bodies".into(), both));
        h.frames(2);
        for label in ["Volume", "Mass", "Open bodies (no volume)"] {
            assert!(h.widget(label).is_some(), "{label} is shown for a solid with an open surface");
        }
    }

    #[test]
    fn the_window_edits_properties_in_one_undo_step_and_keeps_other_tools_data() {
        let mut h = Harness::new();
        h.app.run("document.metadata.set", json!({"values": {"author": "Jane", "com.acme.tool": {"id": 7}}})).unwrap();
        // A well-known key another tool saved as a number.
        h.app.session.doc_mut().metadata.0.insert("revision".into(), json!(3));
        let undo = h.app.session.undo.len();
        h.step(&json!({"start": "document.metadata.set"})).unwrap();
        assert!(h.app.design_properties.is_some(), "ui.start opens the window, it doesn't run the command");
        assert!(h.widget("Jane").is_some(), "the author's field");
        assert!(h.widget("Other tools' data (1)").is_some());
        let d = h.app.design_properties.as_mut().unwrap();
        assert_eq!(d.opened[2], "", "a number is not a revision");
        d.fields[0] = "ACME enclosures".into();
        d.fields[3] = String::new();
        h.frames(2);
        h.step(&json!({"widget": "OK"})).unwrap();
        assert!(h.app.design_properties.is_none());
        let m = &h.app.session.doc.metadata;
        assert_eq!(m.project(), Some("ACME enclosures"));
        assert_eq!(m.author(), None, "an emptied field removes the key");
        assert_eq!(m.get("revision"), Some(&json!(3)), "an untouched field keeps what another tool saved");
        assert_eq!(m.get("com.acme.tool"), Some(&json!({"id": 7})));
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");

        // Cancel changes nothing; a refused value keeps the window open with the reason.
        h.step(&json!({"start": "document.metadata"})).unwrap();
        h.app.design_properties.as_mut().unwrap().fields[0] = "Other".into();
        h.frames(2);
        h.step(&json!({"widget": "Cancel"})).unwrap();
        assert!(h.app.design_properties.is_none());
        assert_eq!(h.app.session.doc.metadata.project(), Some("ACME enclosures"));
        h.step(&json!({"start": "document.metadata.set"})).unwrap();
        h.app.design_properties.as_mut().unwrap().fields[1] = "bad\u{7}".into();
        h.frames(2);
        h.step(&json!({"widget": "OK"})).unwrap();
        let d = h.app.design_properties.as_ref().expect("still open");
        assert!(d.error.as_deref().is_some_and(|e| e.contains("control character")), "{:?}", d.error);
        assert_eq!(h.app.session.undo.len(), undo + 1);
    }

    #[test]
    fn each_field_is_labelled_from_the_table_of_keys() {
        use solidcraft_engine::doc::metadata::{KEYS, Owner, keys};
        let english = crate::i18n::Locale::for_language("en");
        for k in KEYS {
            assert_ne!(english.text(k.label), k.label, "`{}`'s label is in the English catalog", k.name);
        }
        let mut h = Harness::new();
        h.app.preferences.language = "en".into();
        // A key a newer SolidCraft might read: kept as another tool's data, never labelled as one of ours.
        h.app.session.doc_mut().metadata.0.insert("future_key".into(), json!("kept"));
        h.step(&json!({"start": "document.metadata"})).unwrap();
        h.frames(2);
        let labels: Vec<&str> = keys(Owner::Design).map(|k| english.text(k.label)).collect();
        assert_eq!(labels, ["Project", "Part number", "Revision", "Author", "Organization", "Description", "Process", "Finish", "License"]);
        for label in &labels {
            assert!(h.widget(label).is_some(), "{label}");
        }
        let d = h.app.design_properties.as_ref().unwrap();
        assert_eq!((d.opened.len(), d.fields.len()), (labels.len(), labels.len()), "a field for each key, none for others");
        assert!(h.widget("Other tools' data (1)").is_some(), "the unknown key is listed with other tools' data");
    }

    /// #8095: Inspect → Measure → Properties opens the window (it used to run the command and
    /// show nothing), with a component's first moments and moment of inertia; the view marks
    /// its centre of mass with three principal axes a third of the box's diagonal long.
    #[test]
    fn the_measure_panels_properties_button_opens_the_window_with_the_moment_of_inertia() {
        use solidcore_record::Vec3;
        let mut h = Harness::new();
        // The bodies have no material: weighed as before, at the default density, they have a
        // moment of inertia (unknown by default).
        h.app.preferences.unassigned_material_mass = solidcraft_engine::schema::mass_properties::UnassignedMaterialMass::DefaultDensity;
        h.app.run("solid.box", json!({"length": 10, "width": 20, "height": 30, "body_name": "Block"})).unwrap();
        h.step(&json!({"start": "component.properties"})).unwrap();
        h.frames(2);
        let (_, v) = h.app.menu.props.clone().expect("the button opens the window");
        assert!(v["total"]["inertia_g_mm2"].is_array(), "{v}");
        for label in ["First moments", "Moment of inertia", "Ixx, Ixy, Ixz", "Izx, Izy, Izz", "Principal moments", "Principal axis 3"] {
            assert!(h.widget(label).is_some(), "{label}");
        }
        let (centre, axes, reach) = super::centre_and_axes(&v).unwrap();
        assert!((centre - Vec3::new(5.0, 10.0, 15.0)).len() < 1e-9, "{centre:?}");
        assert_eq!(axes, [Vec3::Z, Vec3::Y, Vec3::X * -1.0]);
        assert!((reach - 1400f64.sqrt() / 3.0).abs() < 1e-9, "{reach}");
        assert_eq!(super::window_title("Untitled", &v), "Properties", "the whole design's card has no file name in its title");

        // Copy matrix: the shown tensor, three tab-separated rows at full precision.
        // The card settles its size over a few frames: click where the button ends up.
        h.frames(3);
        let [x, y] = h.widget("Copy matrix").expect("the Copy matrix button");
        let (mut request, _reply) = crate::control::ControlRequest::trusted_gui("ui.click", json!({"x": x, "y": y}));
        crate::control::handle(&mut h.app, &h.ctx, &mut request);
        let mut copied = Vec::new();
        for _ in 0..4 {
            h.frame();
            copied.extend(h.output.commands.iter().filter_map(|c| match c {
                egui::OutputCommand::CopyText(text) => Some(text.clone()),
                _ => None,
            }));
        }
        let text = copied.last().expect("Copy matrix puts the tensor on the clipboard");
        let rows: Vec<Vec<f64>> = text.lines().map(|l| l.split('\t').map(|x| x.parse().unwrap()).collect()).collect();
        let want = super::shown_tensor(&h.app, &v["total"]).unwrap();
        assert_eq!(rows, want.map(|r| r.to_vec()).to_vec(), "{text}");
        let m = v["total"]["mass_g"].as_f64().unwrap();
        assert!((rows[0][0] - m * (400.0 + 900.0) / 12.0).abs() < 1e-6 * rows[0][0] && rows[0][1] == 0.0, "{text}");
        h.step(&json!({"widget": "Close"})).unwrap();
        assert!(h.app.menu.props.is_none());

        // One selected placement: its own properties, by its path.
        let c = h.app.run("component.create", json!({"name": "Pin", "grounded": false})).unwrap();
        h.app.run("solid.cylinder", json!({"radius": 4, "height": 10, "base": [50, 0, 0]})).unwrap();
        let occurrence = c["occurrence"].as_u64().unwrap();
        h.app.session.selection = vec![solidcraft_engine::Sel::Occurrence { path: vec![occurrence] }];
        h.step(&json!({"start": "component.properties"})).unwrap();
        let (title, v) = h.app.menu.props.clone().expect("the window opens on the placement");
        assert_eq!((title.as_str(), v["occurrence"].as_u64()), ("Pin:1", Some(occurrence)), "{v}");
        assert_eq!(super::window_title(&title, &v), "Properties: Pin:1", "a placement's card keeps its name");
        let (_, axes, _) = super::centre_and_axes(&v).unwrap();
        for (axis, want) in axes.iter().zip([Vec3::Z, Vec3::X, Vec3::Y]) {
            assert!((*axis - want).len() < 1e-9, "a round pin's axes are the world axes: {axes:?}");
        }
    }

    /// #5203: Properties on a large assembly took seconds on the window thread, which froze it.
    /// Measured on a copy beside the window (here never waited for), the card says it is
    /// measuring and shows the reply once it is in; Close drops a measurement still running.
    #[test]
    fn properties_measure_beside_the_window_and_show_when_done() {
        let mut h = Harness::new();
        // The block has no material: weighed as before, it has a moment of inertia to show.
        h.app.preferences.unassigned_material_mass = solidcraft_engine::schema::mass_properties::UnassignedMaterialMass::DefaultDensity;
        h.app.run("solid.box", json!({"length": 10, "width": 20, "height": 30, "body_name": "Block"})).unwrap();
        let here = h.app.session.execute("component.properties", &json!({})).unwrap();
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        // The worker holds its reply until let go, so a window thread held up under load cannot
        // find it already in.
        let (finish, gate) = std::sync::mpsc::channel();
        h.app.apply_gate = Some(std::sync::Arc::new(std::sync::Mutex::new(gate)));
        super::open_object(&mut h.app, "component.properties", &json!({}), String::new());
        assert!(h.app.menu.props.is_none(), "nothing is waited for on the window thread");
        let m = h.app.menu.props_measuring.take().expect("measuring beside the window");
        finish.send(()).unwrap();
        assert_eq!(m.rx.recv().unwrap().unwrap(), here, "the copy measures what the design here does");

        let (tx, rx) = std::sync::mpsc::channel();
        h.app.menu.props_measuring = Some(super::Measuring { fallback: String::new(), rx, progress: Default::default() });
        h.frames(2);
        assert!(h.widget("Measuring…").is_some() && h.app.menu.props.is_none());
        tx.send(Ok(here.clone())).unwrap();
        h.frames(2);
        assert_eq!(h.app.menu.props.as_ref().map(|(_, v)| v), Some(&here));
        assert!(h.widget("Moment of inertia").is_some());

        // #8706: while it measures, the card says how many bodies are done, and Close stops the
        // worker rather than leaving it to measure on for minutes.
        let (_tx, rx) = std::sync::mpsc::channel::<Result<serde_json::Value, String>>();
        super::close_object(&mut h.app);
        let progress = std::sync::Arc::new(solidcraft_engine::doc::progress::Progress::default());
        h.app.menu.props_measuring = Some(super::Measuring { fallback: String::new(), rx, progress: progress.clone() });
        solidcraft_engine::doc::progress::watch(progress.clone(), || {
            if let Some(w) = solidcraft_engine::kernel::watch::current() {
                w.progress("measuring", 3, 10);
            }
        });
        h.frames(2);
        assert!(h.widget("Measuring… 3 of 10 bodies").is_some());
        h.step(&json!({"widget": "Close"})).unwrap();
        assert!(h.app.menu.props_measuring.is_none() && h.app.menu.props.is_none(), "Close drops the measurement");
        assert!(progress.is_cancelled(), "Close stops the worker");
    }

    /// A body without a material: the window shows its density and mass as Unknown and its
    /// material as No material, not NaN and not Default. Under the old behaviour
    /// (`unassigned_material_mass` at `default_density`) the mass is the default density's,
    /// marked assumed, and the material still reads No material. A material shows by name.
    #[test]
    fn a_body_without_a_material_shows_unknown_mass_and_no_material() {
        use solidcraft_engine::schema::mass_properties::UnassignedMaterialMass;
        let mut h = Harness::new();
        h.app.run("solid.box", json!({"length": 10, "width": 20, "height": 30, "body_name": "Block"})).unwrap();
        let show = |h: &mut Harness| {
            let measured = h.app.run("inspect.measure", json!({"bodies": ["Block"]})).unwrap();
            h.app.menu.props = Some(("Block".into(), measured));
            h.frames(2);
        };
        show(&mut h);
        assert!(h.widget_near("No material", "Material").is_some());
        assert!(h.widget_near("Unknown", "Density").is_some() && h.widget_near("Unknown", "Mass").is_some());
        for text in ["Default", "NaN g", "NaN g/cm³"] {
            assert!(h.widget(text).is_none(), "{text}");
        }
        h.app.preferences.unassigned_material_mass = UnassignedMaterialMass::DefaultDensity;
        show(&mut h);
        assert!(h.widget_near("No material", "Material").is_some());
        assert!(h.widget_near("1.290 g/cm³", "Density").is_some());
        assert!(h.widget_near(&format!("{:.3} g (assumed)", 6000.0 * 1.29 / 1000.0), "Mass").is_some());
        assert!(h.widget("Default").is_none());
        h.app.run("material.assign", json!({"bodies": ["Block"], "material": "Steel"})).unwrap();
        show(&mut h);
        let steel = h.app.session.doc.density("Block");
        assert!(h.widget_near("Steel", "Material").is_some());
        assert!(h.widget_near(&format!("{:.3} g", 6000.0 * steel / 1000.0), "Mass").is_some());
        assert!(h.widget("No material").is_none() && h.widget("Unknown").is_none());
    }

    /// #8706: Properties of an assembly from the Browser's menu returns at once with the card
    /// measuring on a copy, and the result (the same a script gets) fills it in.
    #[test]
    fn assembly_properties_from_the_menu_measure_off_the_window_thread() {
        let mut h = Harness::new();
        let block = h.app.run("component.create", json!({"name": "Block"})).unwrap()["component"].as_u64().unwrap();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        for i in 1..12 {
            h.app.run("occurrence.copy", json!({"component": block, "translate": [20 * i, 0, 0]})).unwrap();
        }
        h.app.apply_off_thread = Some(std::time::Duration::ZERO);
        // Held until checked: under load the worker could otherwise finish before the menu returns.
        let (finish, gate) = std::sync::mpsc::channel();
        h.app.apply_gate = Some(std::sync::Arc::new(std::sync::Mutex::new(gate)));
        let items = crate::context_menu::entries(&h.app, &crate::context_menu::Target::Component { id: 0 });
        let item = items.iter().find(|i| i.label == "Properties").expect("Properties item");
        crate::context_menu::run_item(&mut h.app, item, egui::pos2(0.0, 0.0));
        assert!(h.app.menu.props_measuring.is_some(), "the menu returns at once, the card measuring");
        assert!(h.app.menu.props.is_none());
        finish.send(()).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(300);
        while h.app.menu.props.is_none() {
            assert!(std::time::Instant::now() < deadline, "the measurements never came in");
            assert!(h.app.menu.props_measuring.is_some(), "still measuring until the result is in");
            h.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(h.app.menu.props_measuring.is_none());
        let (title, v) = h.app.menu.props.clone().unwrap();
        assert_eq!(title, h.app.session.doc.name);
        assert_eq!(v["body_count"], 12);
        assert!((v["total"]["volume_mm3"].as_f64().unwrap() - 12_000.0).abs() < 1e-6, "{v}");
        let script = h.app.session.execute("component.properties", &json!({"component": 0})).unwrap();
        assert_eq!(v, script);
    }

    #[test]
    fn moments_keep_three_significant_digits_and_no_signed_zero() {
        let h = Harness::new();
        let decimals = usize::from(h.app.preferences.length_decimals);
        assert_eq!(super::number_text(&h.app, 1234.5678), format!("{:.decimals$}", 1234.5678));
        assert_eq!(super::number_text(&h.app, 0.000_012_34), "0.0000123");
        assert!(!super::number_text(&h.app, -1e-30).starts_with('-'));
        assert_eq!(super::number_text(&h.app, 0.0), format!("{:.decimals$}", 0.0));
    }

    #[test]
    fn the_file_menu_browser_and_root_component_open_the_window() {
        let mut h = Harness::new();
        let items = crate::context_menu::entries(&h.app, &crate::context_menu::Target::Component { id: 0 });
        let item = items.iter().find(|i| i.id == "ui.designProperties").expect("root component menu item");
        assert_eq!(item.label, "Design Properties");
        crate::context_menu::run_item(&mut h.app, item, egui::pos2(0.0, 0.0));
        assert!(h.app.design_properties.is_some());
        h.app.design_properties = None;
        h.ctx.data_mut(|d| d.insert_temp(egui::Id::new("sc_file_menu"), true));
        h.frames(2);
        h.step(&json!({"widget": "Design Properties…"})).unwrap();
        assert!(h.app.design_properties.is_some());
        h.app.design_properties = None;
        // Browser → Document Settings → Design Properties.
        h.step(&json!({"click": {"chevron": "Document Settings"}})).unwrap();
        h.step(&json!({"click": {"browser": "Design Properties"}})).unwrap();
        assert!(h.app.design_properties.is_some());
    }

    /// #58: a component's menu opens its part properties, finish and process among them, and OK
    /// writes the edited ones to the component in one undo step, not to the design.
    #[test]
    fn a_components_part_properties_edit_its_finish_and_process() {
        use solidcraft_engine::doc::metadata::{FINISH, Owner, PROCESS, keys};
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("component.metadata.set", json!({"component": "Plate", "part_number": "PL-100"})).unwrap();
        let id = h.app.session.doc.find_component("Plate").unwrap();
        let items = crate::context_menu::entries(&h.app, &crate::context_menu::Target::Component { id });
        let item = items.iter().find(|i| i.id == "ui.partProperties").expect("the component's Part Properties item");
        crate::context_menu::run_item(&mut h.app, item, egui::pos2(0.0, 0.0));
        let at = |name: &str| keys(Owner::Component).position(|k| k.name == name).unwrap();
        let d = h.app.design_properties.as_mut().expect("the window is open");
        assert_eq!((d.component, d.opened[at("part_number")].as_str()), (Some(id), "PL-100"));
        d.fields[at(FINISH)] = "anodised".into();
        d.fields[at(PROCESS)] = "CNC milling".into();
        let undo = h.app.session.undo.len();
        h.frames(2);
        h.step(&json!({"widget": "OK"})).unwrap();
        assert!(h.app.design_properties.is_none(), "OK closes the window");
        let m = h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap();
        assert_eq!((&m["finish"], &m["process"], &m["part_number"]), (&json!("anodised"), &json!("CNC milling"), &json!("PL-100")), "{m}");
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
        assert!(h.app.session.doc.metadata.get(FINISH).is_none(), "the design's own properties are untouched");
    }

    /// Every part property the window edits reaches the component, not only the bill of
    /// materials' keys: the author alone, then the project, organization and licence with the
    /// finish in one undo step.
    #[test]
    fn a_components_part_properties_save_every_edited_key() {
        use solidcraft_engine::doc::metadata::{AUTHOR, FINISH, LICENSE, ORGANIZATION, Owner, PROJECT, keys};
        fn open(h: &mut Harness, id: u64) {
            let items = crate::context_menu::entries(&h.app, &crate::context_menu::Target::Component { id });
            let item = items.iter().find(|i| i.id == "ui.partProperties").expect("the component's Part Properties item");
            crate::context_menu::run_item(&mut h.app, item, egui::pos2(0.0, 0.0));
        }
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        let id = h.app.session.doc.find_component("Plate").unwrap();
        let at = |name: &str| keys(Owner::Component).position(|k| k.name == name).unwrap();
        let ok = |h: &mut Harness| {
            h.frames(2);
            h.step(&json!({"widget": "OK"})).unwrap();
            assert!(h.app.design_properties.is_none(), "OK closes the window: {:?}", h.app.design_properties.as_ref().map(|d| &d.error));
            h.app.session.execute("component.metadata", &json!({"component": "Plate"})).unwrap()
        };
        open(&mut h, id);
        h.app.design_properties.as_mut().expect("the window is open").fields[at(AUTHOR)] = "Ada".into();
        let m = ok(&mut h);
        assert_eq!(m["metadata"][AUTHOR], "Ada", "{m}");
        open(&mut h, id);
        let d = h.app.design_properties.as_mut().expect("the window is open");
        for (key, value) in [(PROJECT, "Rover"), (ORGANIZATION, "Workshop"), (LICENSE, "CC-BY-4.0"), (FINISH, "anodised")] {
            d.fields[at(key)] = value.into();
        }
        let undo = h.app.session.undo.len();
        let m = ok(&mut h);
        let saved: Vec<&serde_json::Value> = [AUTHOR, PROJECT, ORGANIZATION, LICENSE, FINISH].iter().map(|k| &m["metadata"][*k]).collect();
        assert_eq!(saved, [&json!("Ada"), &json!("Rover"), &json!("Workshop"), &json!("CC-BY-4.0"), &json!("anodised")], "{m}");
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
    }

    /// The control channel names a component's Part Properties `component.metadata`, and the
    /// design's own Design Properties `document.metadata`.
    #[test]
    fn the_control_channel_tells_part_properties_from_design_properties() {
        let mut h = Harness::new();
        h.app.run("component.create", json!({"name": "Plate"})).unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        let id = h.app.session.doc.find_component("Plate").unwrap();
        super::open_component(&mut h.app, id);
        assert_eq!(crate::control::open_windows(&h.app), ["component.metadata"]);
        super::open(&mut h.app);
        assert_eq!(crate::control::open_windows(&h.app), ["document.metadata"]);
    }

    /// T29 (BM-11): a bought part's declared mass is typed in the Properties window, which then
    /// marks the mass declared, with its source; the bill of materials follows.
    #[test]
    fn a_bought_parts_declared_mass_is_typed_in_the_properties_window() {
        let mut h = Harness::new();
        let bolt = h.app.run("component.create", json!({"name": "Bolt"})).unwrap()["component"].as_u64().unwrap();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 30, "body_name": "BoltBody"})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("component.metadata.set", json!({"component": bolt, "bom_type": "purchased"})).unwrap();
        let measured = h.app.run("component.properties", json!({"component": bolt})).unwrap();
        h.app.menu.props = Some(("Bolt".into(), measured));
        h.frames(2);
        assert!(h.widget_near("Unknown", "Mass").is_some(), "no material and nothing declared yet");
        assert!(h.widget("Declared mass (bought part)").is_some());
        let entry = h.app.part_record.entry.as_mut().expect("the fields of a bought part");
        entry.mass = "12.5".into();
        entry.source = "Supplier datasheet".into();
        h.frames(2);
        let undo = h.app.session.undo.len();
        h.step(&json!({"widget": "Set declared mass"})).unwrap();
        h.frames(2);
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
        assert!(h.widget_near("12.500 g (declared: Supplier datasheet)", "Mass").is_some());
        let bom = h.app.session.execute("assembly.bom", &json!({})).unwrap();
        let row = bom["rows"].as_array().unwrap().iter().find(|r| r["definition"] == "Bolt").unwrap().clone();
        assert_eq!((&row["mass_g"], &row["mass_status"], &row["mass_source"]), (&json!(12.5), &json!("declared"), &json!("Supplier datasheet")));
    }

    /// A made part has no declared-mass fields; BM-6: its part material shows, with the bodies
    /// that keep a material of their own.
    #[test]
    fn a_parts_properties_show_its_material_and_the_bodies_that_keep_their_own() {
        let mut h = Harness::new();
        let plate = h.app.run("component.create", json!({"name": "Plate"})).unwrap()["component"].as_u64().unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3, "body_name": "A"})).unwrap();
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10, "body_name": "B"})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        h.app.run("component.material.set", json!({"component": plate, "material": "Steel"})).unwrap();
        h.app.run("material.assign", json!({"bodies": ["B"], "material": "Aluminum"})).unwrap();
        let measured = h.app.run("component.properties", json!({"component": plate})).unwrap();
        h.app.menu.props = Some(("Plate".into(), measured));
        h.frames(2);
        assert!(h.widget_near("Steel", "Part material").is_some());
        // A row's caption is painted text, not a widget.
        let painted: Vec<&str> = h
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                _ => None,
            })
            .collect();
        assert!(painted.contains(&"Overridden by B (Aluminum)"), "the caption names the body with its own material: {painted:?}");
        assert!(h.widget("Declared mass (bought part)").is_none(), "a made part declares no mass");
        assert!(h.app.part_record.entry.is_none());
    }
}
