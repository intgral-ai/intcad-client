//! Text the app hands to something that lays out bidirectional text itself must be in reading
//! order (#122).
//!
//! egui has no bidirectional layout, so the catalogs give it Hebrew and Arabic lines already in
//! display order (`crate::bidi`). The Assistant page is a web view: a browser that gets
//! display-order text orders it again and shows the words reversed. The same holds for what the
//! app says to the Assistant.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use serde_json::Value;
use solidcraft_engine::Session;
use solidcraft_ui_egui::SolveApp;
use solidcraft_ui_egui::i18n::Locale;

/// The catalogs as the build merged them, in the reading order they are written in.
fn catalog(locale: &str) -> BTreeMap<String, String> {
    let text = match locale {
        "ar" => include_str!(concat!(env!("OUT_DIR"), "/locales/ar.json")),
        "he" => include_str!(concat!(env!("OUT_DIR"), "/locales/he.json")),
        "en" => include_str!(concat!(env!("OUT_DIR"), "/locales/en.json")),
        "zh" => include_str!(concat!(env!("OUT_DIR"), "/locales/zh.json")),
        other => panic!("no merged catalog wired for {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn app(language: &str) -> SolveApp {
    let mut app = SolveApp::new(Session::default(), Default::default());
    app.preferences.language = language.to_string();
    app
}

#[test]
fn the_assistant_page_gets_its_words_in_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::agent_chat::web::state(&mut app(locale))).unwrap();
        let id = "ui.agent_chat_new";
        assert_ne!(Locale::for_language(locale).text(id), catalog[id], "{locale}: {id} reads the same in both orders");
        assert_eq!(state["strings"]["newChat"].as_str(), Some(catalog[id].as_str()), "{locale}: newChat ({id})");
    }
}

/// The scope the web views hold while they word their state: reading order inside, display order
/// again outside, and a nested scope restores its caller's order.
#[test]
fn the_reading_order_scope_covers_everything_worded_inside_it() {
    use solidcraft_ui_egui::i18n::{format, reading_order, scope, tr};
    let catalog = catalog("he");
    let _hebrew = scope("he");
    let id = "ui.agent_chat_queue_full";
    assert_ne!(Locale::for_language("he").text(id), catalog[id], "{id} reads the same in both orders");
    let display = Locale::for_language("he").text(id).to_string();
    assert_eq!(tr(id), display);
    {
        let _words = reading_order();
        assert_eq!(tr(id), catalog[id]);
        assert_eq!(format("ui.agent_chat_refused", &[("reason", "x")]), catalog["ui.agent_chat_refused"].replace("{reason}", "x"));
        {
            let _again = reading_order();
            assert_eq!(tr(id), catalog[id]);
        }
        assert_eq!(tr(id), catalog[id], "an inner scope restores reading order");
    }
    assert_eq!(tr(id), display, "display order again outside the scope");
}

/// Where nothing is written right to left, reading order and display order are the same text,
/// English fallback included, so the reading-order lookup changes nothing for those languages.
#[test]
fn reading_order_is_display_order_where_nothing_is_right_to_left() {
    let english: BTreeMap<String, String> = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/locales/en.json"))).unwrap();
    for language in ["en", "zh", "ja", "de"] {
        let locale = Locale::for_language(language);
        let differ: Vec<&String> = english.keys().filter(|id| locale.reading(id) != locale.text(id)).collect();
        assert!(differ.is_empty(), "{language}: {} message(s) differ: {:?}", differ.len(), &differ[..differ.len().min(5)]);
        assert_eq!(locale.reading("no.such.message"), "no.such.message");
    }
    let hebrew = Locale::for_language("he");
    assert_eq!(hebrew.format_reading("ui.agent_chat_refused", &[("reason", "x")]), catalog("he")["ui.agent_chat_refused"].replace("{reason}", "x"));
}

/// Hebrew and Arabic pages lay out from the right; the other catalogs from the left.
#[test]
fn hebrew_and_arabic_are_written_right_to_left() {
    use solidcraft_ui_egui::i18n::right_to_left;
    for language in ["he", "ar"] {
        assert!(right_to_left(language), "{language}");
    }
    for language in ["en", "zh", "ja", "vi", "de", "en-GB", "zh-TW"] {
        assert!(!right_to_left(language), "{language}");
    }
}

/// A command's label (`tr_label`) follows the reading-order scope as `tr` does: the Assistant page
/// names a tool call's command and a review card's steps with it (#122). Hebrew "Fillet" is two
/// words, so display order reads differently.
#[test]
fn command_labels_follow_the_reading_order_scope() {
    use solidcraft_ui_egui::i18n::{reading_order, scope, tr_label};
    let catalog = catalog("he");
    let id = "ui.fillet";
    let display = Locale::for_language("he").text(id).to_string();
    assert_ne!(display, catalog[id], "{id} reads the same in both orders");
    let _hebrew = scope("he");
    assert_eq!(tr_label("Fillet"), display, "egui: display order");
    let _words = reading_order();
    assert_eq!(tr_label("Fillet"), catalog[id], "a source label in reading order");
    assert_eq!(tr_label(id), catalog[id], "a label id in reading order");
}

/// The Assistant page names a tool call's command and a review card's steps in reading order. The
/// commands chosen have labels of more than one word in that language.
#[test]
fn the_assistant_page_names_commands_in_reading_order() {
    use solidcraft_ui_egui::agent_chat::Item;
    use solidcraft_ui_egui::agent_chat::review::{Card, Outcome, Step};
    for (locale, command, id) in [("he", "solid.fillet", "ui.fillet"), ("ar", "solid.press_pull", "cmd.solid_press_pull")] {
        let catalog = catalog(locale);
        let label = &catalog[id];
        assert_ne!(Locale::for_language(locale).text(id), label, "{locale}: {id} reads the same in both orders");
        let mut app = app(locale);
        app.agent_chat.items.push(Item::Tool {
            id: "call-1".into(),
            title: format!("execute: {command}"),
            kind: "execute".into(),
            status: None,
            input: Some(serde_json::json!({"command": command})),
            output: None,
        });
        let step = Step::new(command, serde_json::json!({}), None);
        let card = Card { id: 1, steps: vec![step], more: 0, made: Vec::new(), changed: Vec::new(), removed: Vec::new(), outcome: Outcome::Waiting };
        app.agent_chat.items.push(Item::Review(card));
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::agent_chat::web::state(&mut app)).unwrap();
        let items = state["items"].as_array().unwrap();
        let tool = items.iter().find(|item| item["kind"] == "tool").unwrap();
        assert_eq!(tool["words"].as_str(), Some(label.as_str()), "{locale}: the tool row");
        let review = items.iter().find(|item| item["kind"] == "review").unwrap();
        assert_eq!(review["steps"][0].as_str(), Some(label.as_str()), "{locale}: the review card's step");
    }
}

/// A permission question the app cancels (the agent stopped, or Stop) says so where it is shown:
/// on the page in reading order, and in the language in force then, not the one it was cancelled in.
#[test]
fn a_cancelled_permission_is_worded_when_shown() {
    use solidcraft_ui_egui::agent_chat::Item;
    let english: BTreeMap<String, String> = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/locales/en.json"))).unwrap();
    let answered = |app: &mut SolveApp| -> Option<String> {
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::agent_chat::web::state(app)).unwrap();
        let permission = state["items"].as_array().unwrap().iter().find(|item| item["kind"] == "permission").unwrap().clone();
        permission["answered"].as_str().map(str::to_string)
    };
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let mut app = app(locale);
        app.agent_chat.items.push(Item::Permission { key: 7, title: "rm -rf build".into(), tool: "rm -rf build".into(), options: Vec::new(), answer: None });
        {
            let _language = solidcraft_ui_egui::i18n::scope(locale);
            solidcraft_ui_egui::agent_chat::cancel(&mut app);
        }
        let expected = catalog["ui.agent_chat_answered"].replace("{option}", &catalog["ui.agent_chat_cancel"]);
        assert_eq!(answered(&mut app), Some(expected), "{locale}: in reading order");
        app.preferences.language = "en".into();
        let expected = english["ui.agent_chat_answered"].replace("{option}", &english["ui.agent_chat_cancel"]);
        assert_eq!(answered(&mut app), Some(expected), "{locale}: shown again in English");
    }
}
