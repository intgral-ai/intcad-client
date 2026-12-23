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
        "part_tickets": true,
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
    assert_eq!(rail_items(), ["files", "tickets"], "default rail shows Files and Tickets only");

    let _h = switched(true);
    let on_width = ui::scenario::rect_of("rail:strip").expect("the rail is drawn").width();
    assert_eq!(rail_items(), ["files", "tickets", "review", "simulation", "autocomplete"]);
    assert!(off_width < on_width, "hidden names do not set the rail's width: off {off_width}, on {on_width}");
}

#[test]
fn hidden_rail_panels_stay_closed_and_never_panic() {
    for item in ["review", "simulation", "autocomplete"] {
        let h = stored(json!({
            "language": "en",
            "right_rail": true,
            "part_tickets": true,
            "right_rail_open": item,
            "unreleased_features": false
        }));
        assert!(ui::scenario::handle_at(&format!("rail:item:{item}")).is_none(), "{item} item hidden while off");
        assert!(ui::scenario::handle_at("rail:panel").is_none(), "{item} panel stays closed while off");
        assert_eq!(h.app.preferences.right_rail_open, item, "stored open item is unchanged while off");

        let h = stored(json!({
            "language": "en",
            "right_rail": true,
            "part_tickets": true,
            "right_rail_open": item,
            "unreleased_features": true
        }));
        assert!(ui::scenario::handle_at(&format!("rail:item:{item}")).is_some(), "{item} item shown while on");
        assert!(ui::scenario::handle_at("rail:panel").is_some(), "{item} panel opens while on");
        assert_eq!(h.app.preferences.right_rail_open, item);
    }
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
        "part_tickets": true,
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
        "part_tickets": true,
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
    assert_eq!(rail_items(), ["files", "tickets"]);

    h.step(&json!({"click": {"handle": "rail:item:files"}})).unwrap();
    h.frames(4);
    assert_eq!(h.app.preferences.right_rail_open, "files");
    assert!(ui::scenario::handle_at("rail:panel").is_some(), "Files opens its panel");

    h.step(&json!({"click": {"handle": "rail:item:files"}})).unwrap();
    h.frames(4);
    assert!(h.app.preferences.right_rail_open.is_empty(), "Files closes its panel again");
    assert!(ui::scenario::handle_at("rail:panel").is_none());

    h.step(&json!({"click": {"handle": "rail:item:tickets"}})).unwrap();
    h.frames(4);
    assert_eq!(h.app.preferences.right_rail_open, "tickets");
    assert!(ui::scenario::handle_at("rail:panel").is_some(), "Tickets opens its panel");
}
