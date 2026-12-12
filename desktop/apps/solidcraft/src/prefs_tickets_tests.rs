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

    // With the panel open, turning the row off also closes it and forgets the stored open item.
    h.app.preferences.right_rail_open = "tickets".into();
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:panel").is_some(), "the open Tickets panel is drawn");
    h.call("ui.prefs", json!({"open":"Layout"}));
    h.app.prefs_window.filter = "Show Tickets in the right rail".into();
    h.frames(5);
    h.step(&json!({"click":{"handle":"prefs:part_tickets"}})).unwrap();
    assert!(!h.app.preferences.part_tickets, "the row turns Tickets off again");
    assert!(h.app.preferences.right_rail_open.is_empty(), "turning the row off clears the stored tickets panel");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_none(), "the rail hides the Tickets item");
    assert!(ui::scenario::handle_at("rail:panel").is_none(), "no Tickets panel stays open");
    h.app.preferences.part_tickets = true;
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:panel").is_none(), "re-enabling does not silently reopen Tickets");

    h.app.preferences.part_tickets = true;
    h.call("ui.prefs", json!({"open":"Layout","button":"defaults"}));
    assert!(!h.app.preferences.part_tickets, "Layout defaults turn Tickets off");
    assert!(h.app.preferences.right_rail_open.is_empty(), "defaults leave no stale tickets panel");
    h.call("ui.prefs", json!({"button":"ok"}));
    h.frames(3);
    assert!(ui::scenario::handle_at("rail:item:tickets").is_none());

    for (language, expected, note) in [
        ("en", "Show Tickets in the right rail", "Adds the project's part tickets to the right rail. Off by default."),
        ("zh", "在右侧栏显示工单", "在右侧栏加入项目的零件工单。默认关闭。"),
    ] {
        let _scope = ui::i18n::scope(language);
        assert_eq!(ui::i18n::tr("prefs.part_tickets.label"), expected);
        assert_eq!(ui::i18n::tr("prefs.part_tickets.note"), note);
    }

    let mut editor = ui::SolveApp::new(solidcraft_engine::Session::default(), ui::Services::default());
    editor.preferences.part_tickets = true;
    editor.preferences.right_rail_open = "tickets".into();
    editor.bind_work_item_editor("/tmp/result.sc".into());
    assert!(!editor.preferences.part_tickets, "the third-result editor forces Tickets off");
    assert!(editor.preferences.right_rail_open.is_empty(), "its forced-off state forgets the open panel too");
}
