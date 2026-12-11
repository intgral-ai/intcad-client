//! Text the app hands to something that lays out bidirectional text itself must be in reading
//! order (#122).
//!
//! egui has no bidirectional layout, so the catalogs give it Hebrew and Arabic lines already in
//! display order (`crate::bidi`). The Tickets and Assistant pages are web views: a browser that
//! gets display-order text orders it again and shows the words reversed, as a real window showed
//! for `ללא מטרה` ("Without a goal"). The same holds for what the app says to the Assistant.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use serde_json::Value;
use solidcraft_engine::Session;
use solidcraft_ui_egui::SolveApp;

/// The catalogs as the build merged them, in the reading order they are written in.
fn catalog(locale: &str) -> BTreeMap<String, String> {
    let text = match locale {
        "ar" => include_str!(concat!(env!("OUT_DIR"), "/locales/ar.json")),
        "he" => include_str!(concat!(env!("OUT_DIR"), "/locales/he.json")),
        other => panic!("no merged catalog wired for {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn app(language: &str) -> SolveApp {
    let mut app = SolveApp::new(Session::default(), Default::default());
    app.preferences.language = language.to_string();
    app
}

/// Messages of several words, whose display order differs from their reading order.
const TICKETS_WORDS: &[(&str, &str)] =
    &[("standalone", "ui.tickets_standalone"), ("newTicket", "ui.tickets_new"), ("noProject", "ui.tickets_no_project")];

#[test]
fn the_tickets_page_gets_its_words_in_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app(locale))).unwrap();
        for (key, id) in TICKETS_WORDS {
            assert_eq!(state["strings"][key].as_str(), Some(catalog[*id].as_str()), "{locale}: {key} ({id})");
        }
    }
}

#[test]
fn the_assistant_page_gets_its_words_in_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::agent_chat::web::state(&mut app(locale))).unwrap();
        let id = "ui.tickets_show";
        assert_eq!(state["strings"]["ticketShow"].as_str(), Some(catalog[id].as_str()), "{locale}: ticketShow ({id})");
    }
}

/// Everything tickets.rs words goes to the Tickets page or to the Assistant, never to egui, so it
/// must not take the display-order lookup.
#[test]
fn the_tickets_host_words_nothing_in_display_order() {
    let source = include_str!("../src/tickets.rs");
    let imports: Vec<&str> = source.lines().filter(|line| line.trim_start().starts_with("use crate::i18n")).collect();
    assert_eq!(imports, ["use crate::i18n::{format_reading as trf, tr_reading as tr};"], "tickets.rs must word everything in reading order");
    assert!(!source.contains("crate::i18n::tr(") && !source.contains("crate::i18n::format("), "tickets.rs calls the display-order lookup by path");
}

/// Where nothing is written right to left, reading order and display order are the same text,
/// English fallback included, so the reading-order lookup changes nothing for those languages.
#[test]
fn reading_order_is_display_order_where_nothing_is_right_to_left() {
    use solidcraft_ui_egui::i18n::Locale;
    let english: BTreeMap<String, String> = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/locales/en.json"))).unwrap();
    for language in ["en", "zh", "ja", "de"] {
        let locale = Locale::for_language(language);
        let differ: Vec<&String> = english.keys().filter(|id| locale.reading(id) != locale.text(id)).collect();
        assert!(differ.is_empty(), "{language}: {} message(s) differ: {:?}", differ.len(), &differ[..differ.len().min(5)]);
        assert_eq!(locale.reading("no.such.message"), "no.such.message");
    }
    let hebrew = Locale::for_language("he");
    assert_eq!(hebrew.format_reading("ui.tickets_why_busy", &[("id", "T-3")]), catalog("he")["ui.tickets_why_busy"].replace("{id}", "T-3"));
}
