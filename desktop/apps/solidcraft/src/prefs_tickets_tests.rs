//! #98 Decision 7: Tickets is reachable from Preferences. A Layout row turns the rail item on
//! and off, the default stays off, the Layout page's Defaults turns it off again, and the
//! third-result editor keeps forcing it off. Headless egui through the real dialog and rail.

use serde_json::json;
use solidcraft_ui_egui::{self as ui, scenario::Harness};

#[test]
fn prefs_tickets_row_shows_the_rail_item_and_layout_defaults_turn_it_off() {
    let mut h = Harness::new();
    h.app.home.open = false;
    h.app.preferences.right_rail = true;
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_none(), "Tickets is off by default");

    h.call("ui.prefs", json!({"language":"en","open":"Layout"}));
    h.app.prefs_window.filter = "Show Tickets in the right rail".into();
    h.frames(5);
    h.step(&json!({"click":{"handle":"prefs:part_tickets"}})).unwrap();
    assert!(h.app.preferences.part_tickets, "the Layout row turns Tickets on");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_some(), "the rail shows the Tickets item");

    h.call("ui.prefs", json!({"open":"Layout"}));
    h.app.prefs_window.filter = "Show Tickets in the right rail".into();
    h.frames(5);
    h.step(&json!({"click":{"handle":"prefs:part_tickets"}})).unwrap();
    assert!(!h.app.preferences.part_tickets, "the row turns Tickets off again");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_none(), "the rail hides the Tickets item");

    h.app.preferences.part_tickets = true;
    h.call("ui.prefs", json!({"open":"Layout","button":"defaults"}));
    assert!(!h.app.preferences.part_tickets, "Layout defaults turn Tickets off");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_none());

    for (language, expected) in [("en", "Show Tickets in the right rail"), ("zh", "在右侧栏显示工单")] {
        let _scope = ui::i18n::scope(language);
        assert_eq!(ui::i18n::tr("prefs.part_tickets.label"), expected);
    }

    let mut editor = ui::SolveApp::new(solidcraft_engine::Session::default(), ui::Services::default());
    editor.preferences.part_tickets = true;
    editor.bind_work_item_editor("/tmp/result.sc".into());
    assert!(!editor.preferences.part_tickets, "the third-result editor forces Tickets off");
}
