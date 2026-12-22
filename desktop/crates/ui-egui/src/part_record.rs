//! A part's record of what it is made of and what it weighs (BM-6, BM-11): the Part Material
//! window (`component.material.set`: what the part's bodies are made of unless a body has a
//! material of its own) and the Declared Mass window (`component.mass.set`: what one unit of a
//! bought part weighs, as its supplier says, and where that value came from). A component's menu
//! (Component › Part Material, Declared Mass), a body's menu (Part Material) and `ui.start` of
//! either command open them; the Properties window enters a declared mass directly. A
//! programmatic call runs the command and opens nothing.

use serde_json::{Value, json};
use solidcraft_engine::Sel;
use solidcraft_engine::doc::{DEFAULT_MATERIAL, Document};

use crate::i18n::{format, tr};
use crate::material_editor::{self, Choice};
use crate::{SolveApp, ui_kit};

/// The Part Material window, open on one definition.
pub struct PartMaterial {
    pub component: u64,
    /// The material picked, by name; `None` for no part material.
    pub picked: Option<String>,
    /// The person confirmed the picked library grade's reference data.
    pub acknowledged: bool,
    pub error: Option<String>,
}

/// A declared mass being typed: in the Declared Mass window, or in the Properties window.
pub struct MassEntry {
    pub component: u64,
    pub mass: String,
    pub source: String,
    pub error: Option<String>,
}

impl MassEntry {
    /// For `component`, filled with the value it has.
    pub(crate) fn new(doc: &Document, component: u64) -> Self {
        let saved = doc.saved_declared_mass(component);
        Self {
            component,
            mass: saved.as_ref().map(|m| m.mass_g.to_string()).unwrap_or_default(),
            source: saved.map(|m| m.source).unwrap_or_default(),
            error: None,
        }
    }
}

/// The windows' state.
#[derive(Default)]
pub struct State {
    pub material: Option<PartMaterial>,
    pub mass: Option<MassEntry>,
    /// The Properties window's declared-mass fields.
    pub(crate) entry: Option<MassEntry>,
}

/// A definition's name: a component's, or the design's (0).
fn name_of(doc: &Document, component: u64) -> String {
    if component == 0 { doc.name.clone() } else { doc.components.iter().find(|c| c.id == component).map(|c| c.name.clone()).unwrap_or_default() }
}

fn exists(doc: &Document, component: u64) -> bool {
    component == 0 || doc.components.iter().any(|c| c.id == component)
}

/// The component is a linked design, or inside one: its material and mass come from that design.
fn linked(doc: &Document, component: u64) -> bool {
    component != 0 && doc.links.keys().any(|link| doc.component_within(component, *link))
}

/// Why Part Material cannot be set on `component` (a message id), if it cannot.
pub(crate) fn material_refusal(doc: &Document, component: u64) -> Option<&'static str> {
    linked(doc, component).then_some("ui.part_material.linked")
}

/// Why a declared mass cannot be set on `component` (a message id), if it cannot: only a bought
/// part (purchased, or a standard part) of this design takes one.
pub(crate) fn mass_refusal(doc: &Document, component: u64) -> Option<&'static str> {
    if component == 0 {
        Some("ui.declared_mass.root")
    } else if linked(doc, component) {
        Some("ui.declared_mass.linked")
    } else if !doc.bought(component) {
        Some("ui.declared_mass.made")
    } else {
        None
    }
}

/// The definition `bodies` (by name) all belong to, when they belong to one.
pub(crate) fn owner_of(app: &SolveApp, bodies: &[String]) -> Option<u64> {
    let doc = &app.session.doc;
    let state = app.session.model.state();
    let mut owners = state.bodies.iter().filter(|b| bodies.contains(&b.name)).map(|b| doc.model_body_component(b));
    let first = owners.next()?;
    owners.all(|owner| owner == first).then_some(first)
}

/// The bodies of definition `component` that keep a material of their own, as "Body (Steel)".
pub(crate) fn overrides(app: &SolveApp, component: u64) -> Vec<String> {
    let doc = &app.session.doc;
    let state = app.session.model.state();
    let own: std::collections::BTreeMap<&str, String> = state
        .bodies
        .iter()
        .filter(|b| doc.model_body_component(b) == component)
        .filter_map(|b| Some((b.definition_name(), doc.materials.get(b.definition_name()).and_then(|m| doc.usable_material(m))?)))
        .collect();
    own.into_iter().map(|(body, material)| format!("{body} ({material})")).collect()
}

/// Where the one body `name`'s material comes from, when its part has a part material: its own,
/// which overrides the part's, or the part's.
pub(crate) fn body_material_origin(app: &SolveApp, name: &str) -> Option<String> {
    let doc = &app.session.doc;
    let state = app.session.model.state();
    let body = state.bodies.iter().find(|b| b.name == name)?;
    let part = doc.part_material(doc.model_body_component(body))?;
    if doc.materials.get(body.definition_name()).and_then(|m| doc.usable_material(m)).is_some() {
        Some(format("ui.properties.body_overrides", &[("material", part)]))
    } else {
        Some(tr("ui.properties.body_follows").to_string())
    }
}

/// The definition a Properties reply measured: the component asked about, or the placed one.
pub(crate) fn reply_component(app: &SolveApp, v: &Value) -> Option<u64> {
    if v.get("occurrence").and_then(Value::as_u64).is_some() {
        let path: Vec<u64> = v["path"].as_array()?.iter().filter_map(Value::as_u64).collect();
        return app.session.occurrence_placement(&path).ok().map(|p| p.component);
    }
    v.get("component").and_then(Value::as_u64)
}

/// A mass reader's `mass_declared_*` warning in the person's language, naming the parts it names;
/// `None` for any other warning.
pub(crate) fn declared_warning(warning: &str) -> Option<String> {
    let (code, rest) = warning.split_once(": ")?;
    let id = match code {
        "mass_declared_nested" => "ui.properties.mass_declared_nested",
        "mass_declared_mismatch" => "ui.properties.mass_declared_mismatch",
        "mass_declared_on_make" => "ui.properties.mass_declared_on_make",
        _ => return None,
    };
    // The names are in backticks; a mismatch names its body first (then perhaps a file).
    let mut names: Vec<&str> = rest.split('`').skip(1).step_by(2).collect();
    if code == "mass_declared_mismatch" {
        names.truncate(1);
    }
    Some(format(id, &[("names", &names.join(", "))]))
}

/// The definition `ui.start` of a part command is for: the one selected placement's, the one
/// selected body's part, else the active component (at the root, the design itself).
fn selected_component(app: &SolveApp) -> u64 {
    let active = app.session.active_component;
    match app.session.selection.as_slice() {
        [Sel::Occurrence { path }] if !path.is_empty() => app.session.occurrence_placement(path).map_or(active, |p| p.component),
        [Sel::Body { name }] => owner_of(app, std::slice::from_ref(name)).unwrap_or(active),
        _ => active,
    }
}

/// `ui.start` of `component.material.set` or `component.mass.set`: its window, for the selection.
pub fn start(app: &mut SolveApp, command: &str) {
    let component = selected_component(app);
    if command == "component.mass.set" {
        open_mass(app, component);
    } else {
        open_material(app, component);
    }
}

/// Open Part Material on `component`, its part material picked.
pub fn open_material(app: &mut SolveApp, component: u64) {
    let picked = app.session.doc.part_material(component).map(str::to_string);
    app.part_record.material = Some(PartMaterial { component, picked, acknowledged: false, error: None });
}

/// Open Declared Mass on `component`, filled with the value it has.
pub fn open_mass(app: &mut SolveApp, component: u64) {
    app.part_record.mass = Some(MassEntry::new(&app.session.doc, component));
}

/// `component.mass.set`'s parameters for what was typed: a mass above 0 g and where it comes
/// from, both required.
pub(crate) fn mass_params(entry: &MassEntry) -> Result<Value, String> {
    let mass_g = crate::prefs::parse_number(&entry.mass)
        .filter(|m| m.is_finite() && *m > 0.0)
        .ok_or_else(|| tr("ui.declared_mass.mass_required").to_string())?;
    let source = entry.source.trim();
    if source.is_empty() {
        return Err(tr("ui.declared_mass.source_required").to_string());
    }
    Ok(json!({"component": entry.component, "mass_g": mass_g, "source": source}))
}

/// Run `component.mass.set` (a value, or `mass_g: null` to remove it); the status line says what
/// it set and the first thing to know about it, and an open Properties window measures again.
pub(crate) fn set_mass(app: &mut SolveApp, params: Value) -> Result<(), String> {
    let reply = app.run("component.mass.set", params).map_err(|e| crate::i18n::tr_engine_error(&e))?;
    let name = reply["name"].as_str().unwrap_or_default();
    let mut status = match (reply["mass_g"].as_f64(), reply["source"].as_str()) {
        (Some(mass), Some(source)) => format("ui.declared_mass.done", &[("name", name), ("mass", &mass.to_string()), ("source", source)]),
        _ => format("ui.declared_mass.cleared", &[("name", name)]),
    };
    if let Some(warning) = reply["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).find_map(declared_warning) {
        status = format!("{status}. {warning}");
    }
    app.set_status(status, false);
    crate::design_properties::refresh_object(app);
    Ok(())
}

/// Run `component.material.set` with the picked material (`null`: none), confirming a library
/// grade's first use when the person did.
fn set_material(app: &mut SolveApp, w: &PartMaterial, library: bool) -> Result<(), String> {
    let mut params = json!({"component": w.component, "material": w.picked});
    if library && w.acknowledged {
        params["acknowledge_reference"] = json!(true);
    }
    let reply = app.run("component.material.set", params).map_err(|e| crate::i18n::tr_engine_error(&e))?;
    let name = reply["name"].as_str().unwrap_or_default();
    let status = match reply["material"].as_str() {
        Some(material) => format("ui.part_material.done", &[("name", name), ("material", material)]),
        None => format("ui.part_material.cleared", &[("name", name)]),
    };
    app.set_status(status, false);
    crate::design_properties::refresh_object(app);
    Ok(())
}

/// The mass and source fields of a declared mass; `handle` names their scenario handles.
pub(crate) fn mass_fields(ui: &mut egui::Ui, handle: &str, entry: &mut MassEntry) {
    let mass = ui_kit::row(ui, tr("ui.declared_mass.mass"), |ui| ui_kit::cell_editor(ui, egui::Id::new((handle, "mass")), &mut entry.mass, "", false));
    crate::scenario::publish_handle(&format!("{handle}:mass"), mass.rect.center());
    let source = ui_kit::row(ui, tr("ui.declared_mass.source"), |ui| {
        ui_kit::cell_editor(ui, egui::Id::new((handle, "source")), &mut entry.source, tr("ui.declared_mass.source_hint"), false)
    });
    crate::scenario::publish_handle(&format!("{handle}:source"), source.rect.center());
}

/// Draw the open windows. Called once per frame.
pub fn show(app: &mut SolveApp, ctx: &egui::Context) {
    show_material(app, ctx);
    show_mass(app, ctx);
}

fn show_material(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut w) = app.part_record.material.take() else { return };
    let doc = &app.session.doc;
    // The part went away (undo, another design opened): the window goes with it.
    if !exists(doc, w.component) {
        return;
    }
    let title = format("ui.part_material.title", &[("name", &name_of(doc, w.component))]);
    // Default is what clearing means; "No part material" says it.
    let choices: Vec<Choice> = material_editor::choices(doc).into_iter().filter(|c| !c.name.eq_ignore_ascii_case(DEFAULT_MATERIAL)).collect();
    let picked = w.picked.as_deref().and_then(|name| choices.iter().position(|c| c.name.eq_ignore_ascii_case(name)));
    let grade = picked.and_then(|i| choices.get(i)).and_then(|c| c.grade);
    let refusal = material_refusal(doc, w.component);
    let own = overrides(app, w.component);
    let valid = refusal.is_none() && (grade.is_none() || w.acknowledged);
    let (closed, action) =
        ui_kit::Window::new(egui::Id::new("sc_part_material"), "material", &title).fields().actions("OK", "Cancel", None).show(ctx, valid, |ui| {
            ui_kit::text(ui, tr("ui.part_material.note"), ui_kit::Text::Note("part_material_note"));
            let current = picked.and_then(|i| choices.get(i)).map_or_else(|| tr("ui.part_material.none").to_string(), material_editor::picker_label);
            ui_kit::row(ui, "Material", |ui| {
                ui_kit::dropdown_menu(ui, "part_material", &current, |ui| {
                    let none = ui_kit::list_picker(ui, "part_material_none", tr("ui.part_material.none"), w.picked.is_none());
                    crate::scenario::publish_handle("part_material:none", none.rect.center());
                    if none.clicked() {
                        w.picked = None;
                        w.acknowledged = false;
                        ui.close();
                    }
                    if let Some(i) = material_editor::choice_rows(ui, "part_material", "part_material", &choices, picked) {
                        let name = choices.get(i).map(|c| c.name.clone());
                        if name != w.picked {
                            w.acknowledged = false;
                        }
                        w.picked = name;
                        ui.close();
                    }
                });
            });
            if let Some(grade) = grade {
                material_editor::grade_rows(ui, "part_material", grade, &mut w.acknowledged);
            }
            if !own.is_empty() {
                ui_kit::text(ui, &format("ui.part_material.overrides", &[("bodies", &own.join(", "))]), ui_kit::Text::Note("part_material_overrides"));
            }
            if let Some(why) = refusal {
                ui_kit::text(ui, tr(why), ui_kit::Text::Report("part_material_refused", true));
            }
            if let Some(error) = &w.error {
                ui_kit::text(ui, error, ui_kit::Text::Report("part_material_error", true));
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    if action == ui_kit::Action::Ok && valid {
        match set_material(app, &w, grade.is_some()) {
            Ok(()) => return,
            Err(error) => w.error = Some(error),
        }
    }
    app.part_record.material = Some(w);
}

fn show_mass(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(mut w) = app.part_record.mass.take() else { return };
    let doc = &app.session.doc;
    if !exists(doc, w.component) {
        return;
    }
    let title = format("ui.declared_mass.title", &[("name", &name_of(doc, w.component))]);
    let refusal = mass_refusal(doc, w.component);
    let saved = doc.saved_declared_mass(w.component).is_some();
    let standard = doc.parts.contains_key(&w.component);
    let valid = refusal.is_none() && mass_params(&w).is_ok();
    let mut remove = false;
    let (closed, action) =
        ui_kit::Window::new(egui::Id::new("sc_declared_mass"), "measure", &title).fields().actions("OK", "Cancel", None).show(ctx, valid, |ui| {
            ui_kit::text(ui, tr("ui.declared_mass.note"), ui_kit::Text::Note("declared_mass_note"));
            if standard {
                ui_kit::text(ui, tr("ui.declared_mass.standard"), ui_kit::Text::Note("declared_mass_standard"));
            }
            mass_fields(ui, "declared_mass", &mut w);
            if let Some(why) = refusal {
                ui_kit::text(ui, tr(why), ui_kit::Text::Report("declared_mass_refused", true));
            } else if saved {
                let button = ui_kit::button(ui, tr("ui.declared_mass.clear"), ui_kit::Button::Normal);
                crate::scenario::publish_handle("declared_mass:clear", button.rect.center());
                remove = button.clicked();
            }
            // What is still missing, once something was typed.
            if let (Err(missing), true) = (mass_params(&w), !(w.mass.is_empty() && w.source.is_empty())) {
                ui_kit::text(ui, &missing, ui_kit::Text::Hint("declared_mass_missing"));
            }
            if let Some(error) = &w.error {
                ui_kit::text(ui, error, ui_kit::Text::Report("declared_mass_error", true));
            }
        });
    if closed || action == ui_kit::Action::Cancel {
        return;
    }
    let run = if remove {
        Some(Ok(json!({"component": w.component, "mass_g": null})))
    } else if action == ui_kit::Action::Ok && valid {
        Some(mass_params(&w))
    } else {
        None
    };
    if let Some(params) = run {
        match params.and_then(|p| set_mass(app, p)) {
            Ok(()) => return,
            Err(error) => w.error = Some(error),
        }
    }
    app.part_record.mass = Some(w);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::context_menu::{Target, entries, run_item};
    use crate::scenario::Harness;

    fn plate(h: &mut Harness) -> u64 {
        let id = h.app.run("component.create", json!({"name": "Plate"})).unwrap()["component"].as_u64().unwrap();
        h.app.run("solid.box", json!({"length": 40, "width": 20, "height": 3, "body_name": "PlateBody"})).unwrap();
        h.app.run("component.activate", json!({"component": 0})).unwrap();
        id
    }

    /// BM-6 (T24's menu part): Component › Part Material opens the window on the part; a stock
    /// grade of the grade library is set only once its reference data is confirmed, and then in
    /// one undo step with the grade's own material added.
    #[test]
    fn part_material_from_the_menu_sets_a_library_grade_once_confirmed() {
        let mut h = Harness::new();
        let id = plate(&mut h);
        let items = entries(&h.app, &Target::Component { id });
        let item = items.iter().find(|i| i.id == "ui.partMaterial").expect("Part Material in the component's menu");
        assert_eq!(item.label, "Part Material");
        assert!(item.enabled);
        run_item(&mut h.app, item, egui::pos2(0.0, 0.0));
        assert_eq!(h.app.part_record.material.as_ref().map(|w| w.component), Some(id));
        h.frames(2);
        assert!(h.widget("No part material").is_some(), "the part has none yet");
        h.app.part_record.material.as_mut().unwrap().picked = Some("6061-T6".into());
        h.frames(2);
        assert!(h.widget("Add it to this design as reference data").is_some(), "the reference data asks to be confirmed");
        assert!(h.widget("Confirm the stock grade's reference data first.").is_some(), "the disabled OK says why");
        let undo = h.app.session.undo.len();
        // OK is disabled until then: a click either fails or does nothing.
        let _ = h.step(&json!({"widget": "OK"}));
        assert!(h.app.session.doc.part_material(id).is_none(), "OK waits for the confirmation");
        h.app.part_record.material.as_mut().unwrap().acknowledged = true;
        h.frames(2);
        assert!(h.widget("Confirm the stock grade's reference data first.").is_none(), "confirmed: the reason goes");
        h.step(&json!({"widget": "OK"})).unwrap();
        assert_eq!(h.app.session.doc.part_material(id), Some("6061-T6"));
        assert!(h.app.session.doc.user_material("6061-T6").is_some(), "the grade became a design material");
        assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
        assert!(h.app.part_record.material.is_none(), "the window closes");
        let bom = h.app.session.execute("assembly.bom", &json!({})).unwrap();
        assert_eq!(bom["rows"][0]["material"], "6061-T6", "{bom}");
    }

    /// A body's menu offers its part's Part Material next to Physical Material.
    #[test]
    fn a_bodys_menu_offers_its_parts_material() {
        let mut h = Harness::new();
        let id = plate(&mut h);
        let items = entries(&h.app, &Target::Body { name: "PlateBody".into() });
        let at = items.iter().position(|i| i.id == "ui.material").expect("Physical Material");
        let part = items.get(at + 1).expect("an entry after Physical Material");
        assert_eq!((part.id.as_str(), part.params.as_ref().and_then(|p| p["component"].as_u64())), ("ui.partMaterial", Some(id)));
    }

    /// BM-11: Declared Mass is offered for a bought part and disabled, saying why, for a made one;
    /// the window needs a source with the mass, and sets both in one undo step.
    #[test]
    fn declared_mass_is_for_bought_parts_and_needs_a_source() {
        let mut h = Harness::new();
        let id = plate(&mut h);
        let item = |h: &Harness| entries(&h.app, &Target::Component { id }).into_iter().find(|i| i.id == "ui.declaredMass").unwrap();
        let made = item(&h);
        assert!(!made.enabled);
        assert_eq!(made.reason.as_deref(), Some(crate::i18n::tr("ui.declared_mass.made")));
        h.app.run("component.metadata.set", json!({"component": id, "bom_type": "purchased"})).unwrap();
        let bought = item(&h);
        assert!(bought.enabled && bought.reason.is_none());
        run_item(&mut h.app, &bought, egui::pos2(0.0, 0.0));
        h.app.part_record.mass.as_mut().unwrap().mass = "12.5".into();
        h.frames(2);
        assert!(h.widget("Say where the mass comes from.").is_some());
        let _ = h.step(&json!({"widget": "OK"}));
        assert!(h.app.session.doc.saved_declared_mass(id).is_none(), "no source, nothing set");
        h.app.part_record.mass.as_mut().unwrap().source = "Supplier datasheet".into();
        h.frames(2);
        let undo = h.app.session.undo.len();
        h.step(&json!({"widget": "OK"})).unwrap();
        let saved = h.app.session.doc.saved_declared_mass(id).unwrap();
        assert_eq!((saved.mass_g, saved.source.as_str()), (12.5, "Supplier datasheet"));
        assert_eq!(h.app.session.undo.len(), undo + 1);
        let bom = h.app.session.execute("assembly.bom", &json!({})).unwrap();
        assert_eq!((&bom["rows"][0]["mass_g"], &bom["rows"][0]["mass_status"]), (&json!(12.5), &json!("declared")), "{bom}");
    }

    #[test]
    fn mass_declared_warnings_name_their_parts() {
        let nested = super::declared_warning(
            "mass_declared_nested: `Bolt`, `Nut` have a declared mass inside a bought part that has one: only the outer value counts",
        );
        assert!(nested.is_some_and(|t| t.contains("Bolt, Nut")));
        let mismatch = super::declared_warning("mass_declared_mismatch: body `Screw`: M6 is declared at 4 g in `sub.solidcraft` and at 5 g here, so its mass is unknown");
        assert!(mismatch.is_some_and(|t| t.contains("Screw") && !t.contains("sub.solidcraft")));
        // Two links below this design, which declares neither value: not "here".
        let _en = crate::i18n::scope("en");
        let below = super::declared_warning(
            "mass_declared_mismatch: body `Screw`: M6 is declared at 4 g in `sub.solidcraft` and at 5 g in `mid.solidcraft`, so its mass is unknown",
        );
        assert_eq!(below.as_deref(), Some("Mass unknown: linked designs declare Screw at different values."));
        assert!(super::declared_warning("mass_unknown: `Block` has no material").is_none());
    }
}
