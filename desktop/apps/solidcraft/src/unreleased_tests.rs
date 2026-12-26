//! The v0.1.4 trial build shows no entry whose function is unaccepted or absent, nor an entry to
//! a feature never accepted in a real window. One stored switch, `unreleased_features` (off by
//! default, with no Preferences control), hides those entries without deleting their code.
//! Headless egui through the real app, dialogs, rail and menus.

use serde_json::{Value, json};
use solidcraft_ui_egui as ui;
use ui::scenario::Harness;

fn fresh() -> Harness {
    let mut h = Harness::new();
    h.app.preferences.right_rail = ui::prefs::Prefs::default().right_rail;
    h.app.preferences.language = "en".into();
    h.app.home.open = false;
    h.call("ui.resize", json!({"width": 1600, "height": 1200}));
    h.frames(4);
    h
}

fn stored(prefs: Value) -> Harness {
    let mut h = Harness::new();
    h.app.load_prefs(&json!({"preferences": prefs}).to_string());
    h.app.preferences.language = "en".into();
    h.app.home.open = false;
    h.call("ui.resize", json!({"width": 1600, "height": 1200}));
    h.frames(4);
    h
}

fn switched(on: bool) -> Harness {
    stored(json!({
        "language": "en",
        "right_rail": true,
        "unreleased_features": on
    }))
}

fn rail_items() -> Vec<String> {
    ui::scenario::handles("rail:item:")
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("rail:item:").to_string())
        .collect()
}

fn workspace_menu_rows(h: &mut Harness) -> Vec<String> {
    h.step(&json!({"click": {"handle": "ribbon:workspace"}})).unwrap();
    h.frames(2);
    ui::scenario::handles("workspace:menu:")
        .into_iter()
        .map(|(name, _)| name.trim_start_matches("workspace:menu:").to_string())
        .collect()
}

fn surface_fillet_search(h: &Harness) -> bool {
    ui::shortcut_box::search(&h.app, "Surface Fillet").iter().any(|row| row.0 == "surface.fillet")
}

#[test]
fn the_unreleased_switch_is_off_by_default_and_stored_without_a_preferences_control() {
    let h = fresh();
    let saved: Value = serde_json::from_str(&h.app.prefs()).unwrap();
    assert_eq!(saved["preferences"]["unreleased_features"], json!(false), "off by default");
}

#[test]
fn rail_lists_only_accepted_items_while_unreleased_features_are_off() {
    let _h = fresh();
    let off_width = ui::scenario::rect_of("rail:strip").expect("the rail is drawn").width();
    assert_eq!(rail_items(), ["files"], "the standalone client only shows Files");

    let _h = switched(true);
    let on_width = ui::scenario::rect_of("rail:strip").expect("the rail is drawn").width();
    assert_eq!(rail_items(), ["files", "review", "simulation", "autocomplete"]);
    assert!(off_width < on_width, "hidden names do not set the rail's width: off {off_width}, on {on_width}");
}

#[test]
fn hidden_rail_panels_stay_closed_and_never_panic() {
    for item in ["review", "simulation", "autocomplete"] {
        let h = stored(json!({
            "language": "en",
            "right_rail": true,
            "right_rail_open": item,
            "unreleased_features": false
        }));
        assert!(ui::scenario::handle_at(&format!("rail:item:{item}")).is_none(), "{item} item hidden while off");
        assert!(ui::scenario::handle_at("rail:panel").is_none(), "{item} panel stays closed while off");
        assert_eq!(h.app.preferences.right_rail_open, item, "stored open item is unchanged while off");

        let h = stored(json!({
            "language": "en",
            "right_rail": true,
            "right_rail_open": item,
            "unreleased_features": true
        }));
        assert!(ui::scenario::handle_at(&format!("rail:item:{item}")).is_some(), "{item} item shown while on");
        assert!(ui::scenario::handle_at("rail:panel").is_some(), "{item} panel opens while on");
        assert_eq!(h.app.preferences.right_rail_open, item);
    }
}

#[test]
fn standalone_preview_reject_accept_undo_and_stale_design() {
    use ui::agent_chat::{review, web};
    let mut h = fresh();
    let app = &mut h.app;
    let ctx = egui::Context::default();
    web::act(app, &ctx, r#"{"type":"preview_changes","on":true}"#).unwrap();
    let before = app.session.doc.features.len();
    let id = review::test_box_preview(app);
    assert_eq!(app.session.doc.features.len(), before);
    assert!(web::act(app, &ctx, r#"{"type":"preview_changes","on":false}"#).is_err());
    review::reject(app, id);
    assert_eq!(app.session.doc.features.len(), before);
    assert!(review::accept(app, id).is_err());
    let id = review::test_box_preview(app);
    assert!(review::accept(app, id).is_ok());
    assert!(app.session.is_dirty());
    assert_eq!(app.session.doc.features.len(), before + 1);
    let page: Value = serde_json::from_str(&web::state(app)).unwrap();
    let changes = page["items"].as_array().unwrap().iter().find(|i| i["kind"] == "changes").unwrap();
    assert_eq!(changes["unsaved"], "Unsaved changes");
    let undo = json!({"type":"undo", "index":changes["index"]}).to_string();
    web::act(app, &ctx, &undo).unwrap();
    assert_eq!(app.session.doc.features.len(), before);
    assert!(web::act(app, &ctx, &undo).is_err());
    let id = review::test_box_preview(app);
    app.run("solid.sphere", json!({"diameter":11})).unwrap();
    assert!(review::accept(app, id).is_err());
    assert_eq!(app.session.doc.features.len(), before + 1);
}

#[test]
fn standalone_save_reopens_with_changes_and_keeps_the_previous_design() {
    let scratch = std::env::temp_dir().join(format!("intcad-standalone-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).unwrap();
    let mut h = fresh();
    h.app.preferences.unreleased_features = false;
    let design = scratch.join("Bracket.sc");
    let original = solidcraft_engine::io::write_design(&h.app.session.doc);
    std::fs::write(&design, &original).unwrap();
    h.app.session.path = Some(design.to_string_lossy().into_owned());
    h.app.session.mark_saved();
    h.frames(2);
    h.app.run("solid.sphere", json!({"diameter": 11})).unwrap();
    assert!(ui::save_job::start(&mut h.app, "file.save", json!({})));
    ui::save_job::tick(&mut h.app, true);
    assert!(!h.app.session.is_dirty());
    assert_ne!(std::fs::read(&design).unwrap(), original);
    assert_eq!(std::fs::read(scratch.join("Bracket.sc.bak")).unwrap(), original);
    let mut reopened = fresh();
    reopened.app.open_path(design.to_str().unwrap()).unwrap();
    assert_eq!(reopened.app.session.doc.features.len(), h.app.session.doc.features.len());
    assert!(!reopened.app.session.is_dirty());
    assert!(!scratch.join(".git").exists());
    assert!(!scratch.join(".intcad").exists());
    let _ = std::fs::remove_dir_all(&scratch);
}

#[test]
fn standalone_external_save_as_waits_for_the_named_design() {
    use ui::documents::{self, GuardAnswer};
    let mut h = fresh();
    let app = &mut h.app;
    app.session.path = Some("Background.sc".into());
    let target = app.session.uid;
    documents::open_tab(app, solidcraft_engine::Session::default()).unwrap();
    app.session.path = Some("Current.sc".into());
    let current = app.session.uid;
    app.services.pick_save = Some(Box::new(|_, _| Box::pin(std::future::pending())));
    ui::agent_chat::test_hold_turn(app);
    ui::agent_chat::test_set_chat_state(app, ui::agent_chat::State::Busy);
    documents::save_as_open(app, "Missing.sc");
    assert!(app.docs.assistant_guard.is_none() && !app.file_picker_busy());
    documents::save_as_open(app, "Background.sc");
    assert_eq!(app.session.uid, current);
    assert!(app.docs.assistant_guard.is_some() && !app.file_picker_busy());
    documents::answer_assistant_guard(app, GuardAnswer::Cancel);
    assert_eq!(app.session.uid, current);
    assert!(app.docs.assistant_guard.is_none() && !app.file_picker_busy());
    documents::save_as_open(app, "Background.sc");
    documents::answer_assistant_guard(app, GuardAnswer::Continue);
    assert_eq!(app.session.uid, target);
    assert!(app.file_picker_busy());
}

#[test]
fn standalone_switch_waits_for_confirmation_and_retires_only_the_old_turn() {
    use ui::documents::{self, GuardAnswer};
    use std::sync::atomic::Ordering;
    let mut h = fresh();
    let app = &mut h.app;
    let original = app.session.uid;
    documents::open_tab(app, solidcraft_engine::Session::default()).unwrap();
    let second = app.session.uid;
    assert_ne!(original, second);
    ui::agent_chat::test_hold_turn(app);
    ui::agent_chat::test_set_chat_state(app, ui::agent_chat::State::Busy);
    let active = ui::agent_chat::test_turn_flag(app).unwrap();
    assert!(documents::open_tab(app, solidcraft_engine::Session::default()).is_err());
    documents::request_quit(app);
    assert!(ui::app_modal_open(app));
    documents::answer_assistant_guard(app, GuardAnswer::Cancel);
    assert!(active.load(Ordering::Acquire));
    documents::switch(app, 0);
    assert_eq!(app.session.uid, second);
    assert!(app.docs.assistant_guard.as_ref().unwrap().risk().busy);
    documents::answer_assistant_guard(app, GuardAnswer::Cancel);
    assert!(active.load(Ordering::Acquire));
    assert_eq!(app.session.uid, second);
    documents::switch(app, 0);
    documents::answer_assistant_guard(app, GuardAnswer::Continue);
    assert!(!active.load(Ordering::Acquire));
    assert_eq!(app.session.uid, original);
    assert!(ui::agent_chat::test_turn_flag(app).is_none());
}


#[test]
fn workspace_menu_lists_only_accepted_workspaces_while_unreleased_features_are_off() {
    let mut h = fresh();
    assert_eq!(workspace_menu_rows(&mut h), ["design", "render"]);

    let mut h = switched(true);
    assert_eq!(workspace_menu_rows(&mut h), ["design", "render", "animation", "simulation", "manufacture", "drawing"]);
}

#[test]
fn next_step_suggestions_are_off_and_undrawn_even_when_their_own_choice_is_stored_on() {
    let mut h = stored(json!({
        "language": "en",
        "right_rail": true,
        "agent_next_step": true,
        "unreleased_features": false
    }));
    assert!(h.app.preferences.agent_next_step, "the stored choice is kept");
    assert!(!ui::agent_chat::predict::enabled(&h.app), "the suggestion predicate is false while the switch is off");
    let next = ui::agent_chat::predict::status(&h.app);
    assert_eq!(next["enabled"], json!(false), "the effective setting is off while the switch is off");
    assert_eq!(next["state"], json!("off"), "suggestions do not run while the switch is off");
    assert!(ui::agent_chat::predict::page(&h.app).is_null(), "no suggestion reaches the Assistant page");
    h.call("ui.prefs", json!({"open": "Assistant"}));
    h.app.prefs_window.filter = "next step".into();
    h.frames(6);
    assert!(ui::scenario::handle_at("prefs:agent_next_step").is_none(), "the Preferences row is not drawn while off");
    assert!(h.app.preferences.agent_next_step, "the stored value is unchanged");

    let mut h = stored(json!({
        "language": "en",
        "right_rail": true,
        "agent_next_step": true,
        "unreleased_features": true
    }));
    let next = ui::agent_chat::predict::status(&h.app);
    assert!(ui::agent_chat::predict::enabled(&h.app), "the suggestion predicate is true while the switch is on");
    assert_eq!(next["enabled"], json!(true), "the effective setting follows the stored choice while on");
    h.call("ui.prefs", json!({"open": "Assistant"}));
    h.app.prefs_window.filter = "next step".into();
    h.frames(6);
    assert!(ui::scenario::handle_at("prefs:agent_next_step").is_some(), "the Preferences row is drawn while on");
    assert!(h.app.preferences.agent_next_step, "the stored value is unchanged while on");
}

#[test]
fn planned_commands_are_listed_nowhere_while_unreleased_features_are_off() {
    let off = switched(false);
    assert!(!surface_fillet_search(&off), "command search omits Surface Fillet while off");
    let on = switched(true);
    assert!(surface_fillet_search(&on), "command search lists Surface Fillet while on");
    let spec = solidcraft_engine::find_command("surface.fillet").expect("surface.fillet is registered");
    assert!(spec.planned.is_some(), "Surface Fillet is still a planned command");
    assert!(!spec.info(&on.app.session).enabled, "the listed planned command is disabled");

    for (listed, on) in [(false, false), (true, true)] {
        let mut h = switched(on);
        h.call("ui.prefs", json!({"open": "Shortcuts"}));
        h.app.prefs_window.filter = "Surface Fillet".into();
        h.frames(6);
        if listed {
            h.step(&json!({"click": {"handle": "prefs:search:shortcuts"}})).unwrap();
            h.frames(4);
        }
        assert_eq!(
            ui::scenario::rect_of("keymap:bindings:surface.fillet").is_some(),
            listed,
            "shortcut list, unreleased_features={on}"
        );
    }

    for (listed, on) in [(false, false), (true, true)] {
        let mut h = switched(on);
        h.app.ui.tab = "SURFACE".into();
        h.frames(3);
        let panel = ["panel:SURFACE:EDIT", "collapsed:SURFACE:EDIT"]
            .into_iter()
            .find(|handle| ui::scenario::handle_at(handle).is_some())
            .expect("the SURFACE EDIT panel or its collapsed menu");
        h.step(&json!({"click": {"handle": panel}})).unwrap();
        h.frames(3);
        assert_eq!(
            ui::scenario::handle_at("toolbar:surface.fillet").is_some() || ui::scenario::handle_at("dropdown:surface.fillet").is_some(),
            listed,
            "SURFACE tab layout, unreleased_features={on}"
        );
    }

    for (listed, on) in [(false, false), (true, true)] {
        let mut h = switched(on);
        h.app.ui.tab = "SURFACE".into();
        h.app.toolbar_custom.customizing = true;
        h.frames(4);
        assert_eq!(
            ui::scenario::handle_at("customize:surface.fillet").is_some(),
            listed,
            "toolbar customization, unreleased_features={on}"
        );
    }
}

#[test]
fn preferences_plugins_page_is_hidden_while_unreleased_features_are_off() {
    let mut h = switched(false);
    h.call("ui.prefs", json!({"open": "General"}));
    h.frames(4);
    assert!(ui::scenario::handle_at("prefs:page:Plugins").is_none(), "no Plugins page in the sidebar while off");
    ui::prefs::open_at(&mut h.app, ui::prefs::PAGE_PLUGINS);
    h.frames(4);
    assert_eq!(
        h.app.prefs_window.section,
        ui::prefs::PAGE_ASSISTANT,
        "the old Plugins index clamps to the last visible page without panicking"
    );
    assert!(ui::scenario::rect_of("prefs:page_body").is_some(), "the Preferences dialog still draws");

    let mut h = switched(true);
    h.call("ui.prefs", json!({"open": "General"}));
    h.frames(4);
    assert!(ui::scenario::handle_at("prefs:page:Plugins").is_some(), "the Plugins page is listed while on");
    ui::prefs::open_at(&mut h.app, ui::prefs::PAGE_PLUGINS);
    h.frames(4);
    assert_eq!(h.app.prefs_window.section, ui::prefs::PAGE_PLUGINS, "the Plugins page opens while on");
    assert!(ui::scenario::rect_of("prefs:page_body").is_some(), "the Plugins page draws");
}

#[test]
fn accepted_rail_items_still_open_their_panels() {
    let mut h = fresh();
    assert_eq!(rail_items(), ["files"]);

    h.step(&json!({"click": {"handle": "rail:item:files"}})).unwrap();
    h.frames(4);
    assert_eq!(h.app.preferences.right_rail_open, "files");
    assert!(ui::scenario::handle_at("rail:panel").is_some(), "Files opens its panel");

    h.step(&json!({"click": {"handle": "rail:item:files"}})).unwrap();
    h.frames(4);
    assert!(h.app.preferences.right_rail_open.is_empty(), "Files closes its panel again");
    assert!(ui::scenario::handle_at("rail:panel").is_none());
}

fn sketch_document(app: &mut ui::SolveApp) -> u64 {
    app.run("sketch.create", json!({"plane": "XY"})).unwrap();
    app.run("sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [40, 30]})).unwrap();
    app.run("sketch.finish", json!({})).unwrap();
    assert!(app.session.active_sketch.is_none());
    app.session.doc.features.last().expect("the sketch feature").id
}

#[test]
fn assistant_undo_leaves_a_sketch_the_assistant_opened_and_restores_the_design() {
    use std::sync::Arc;
    let mut h = fresh();
    let app = &mut h.app;
    let sketch = sketch_document(app);
    let original = app.session.doc.clone();
    ui::agent_chat::test_hold_turn(app);
    app.edit_sketch(sketch);
    assert_eq!(app.session.active_sketch, Some(sketch), "the assistant opens the sketch before its first change");
    app.run("sketch.rectangle.two_point", json!({"p0": [5, 5], "p1": [15, 12]})).unwrap();
    assert!(!Arc::ptr_eq(&app.session.doc, &original), "the change is recorded");
    ui::agent_chat::new_chat(app);
    assert_eq!(app.session.active_sketch, Some(sketch), "the sketch stays open until Undo");
    app.run("edit.undo", json!({})).unwrap();
    assert!(Arc::ptr_eq(&app.session.doc, &original), "one undo restores the design");
    assert_eq!(app.session.active_sketch, None, "undo returns to the ordinary modeling state before the message");
}

#[test]
fn assistant_undo_keeps_a_sketch_the_person_was_already_editing() {
    use std::sync::Arc;
    let mut h = fresh();
    let app = &mut h.app;
    let sketch = sketch_document(app);
    app.edit_sketch(sketch);
    assert_eq!(app.session.active_sketch, Some(sketch));
    let original = app.session.doc.clone();
    ui::agent_chat::test_hold_turn(app);
    app.run("sketch.rectangle.two_point", json!({"p0": [5, 5], "p1": [15, 12]})).unwrap();
    assert!(!Arc::ptr_eq(&app.session.doc, &original));
    ui::agent_chat::new_chat(app);
    app.run("edit.undo", json!({})).unwrap();
    assert!(Arc::ptr_eq(&app.session.doc, &original), "one undo restores the sketch geometry");
    assert_eq!(app.session.active_sketch, Some(sketch), "undo does not leave the sketch the person was editing");
}

#[test]
fn accepted_preview_undo_returns_to_the_sketch_state_before_the_message() {
    use intcad_entitlement::{BudgetTable, Capability, EntryCategory};
    use std::sync::Arc;
    let mut h = fresh();
    let mut budget = BudgetTable::unverified_default();
    budget.set_verified(Capability::Harness, EntryCategory::Mastra, std::time::Duration::from_secs(30));
    h.app.install_budget(budget);
    let app = &mut h.app;
    let sketch = sketch_document(app);
    let original = app.session.doc.clone();
    let (req, reply) = ui::ControlRequest::trusted_mastra(
        "engine.execute",
        json!({"command": "sketch.edit", "params": {"sketch": sketch}}),
    );
    ui::agent_chat::test_preview_hand_over(app, req);
    let answer = reply.try_recv().unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    let (req, reply) = ui::ControlRequest::trusted_mastra(
        "engine.execute",
        json!({"command": "sketch.rectangle.two_point", "params": {"p0": [5, 5], "p1": [15, 12]}}),
    );
    ui::agent_chat::test_preview_hand_over(app, req);
    let answer = reply.try_recv().unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(app.session.doc.features.len(), 1, "the open design is unchanged while the preview runs");
    ui::agent_chat::review::test_preview_end(app);
    let id = ui::agent_chat::review::test_preview_id(&h.app).expect("the preview waits for review");
    ui::agent_chat::review::accept(&mut h.app, id).expect("the preview accepts");
    assert_eq!(h.app.session.active_sketch, Some(sketch), "accept replayed the sketch edit and the change");
    assert!(!Arc::ptr_eq(&h.app.session.doc, &original));
    let index = h
        .app
        .agent_chat
        .items
        .iter()
        .rposition(|item| matches!(item, ui::agent_chat::Item::Changes { .. }))
        .expect("accepted changes are offered for undo");
    ui::agent_chat::undo_changes(&mut h.app, index);
    assert!(Arc::ptr_eq(&h.app.session.doc, &original), "one undo restores the design before the accepted preview");
    assert_eq!(h.app.session.active_sketch, None, "undo returns to the ordinary modeling state before the message");
}
