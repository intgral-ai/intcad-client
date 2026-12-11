//! The conversation's notices keep their message id and arguments and are worded when shown, so
//! each surface gets them in the order it lays text out in (#122): egui in display order, the
//! Assistant's web page in reading order. A notice worded when it happened kept whichever order
//! was in force then, and the page showed the words of an egui-time notice reversed.
#![cfg(not(target_arch = "wasm32"))]

use std::collections::BTreeMap;

use serde_json::Value;
use solidcraft_engine::Session;
use solidcraft_ui_egui::SolveApp;
use solidcraft_ui_egui::i18n::{Locale, Phrase, reading_order, scope};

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

/// The page's notices, as its state gives them.
fn page_notices(app: &mut SolveApp) -> Vec<String> {
    let state: Value = serde_json::from_str(&solidcraft_ui_egui::agent_chat::web::state(app)).unwrap();
    state["items"].as_array().unwrap().iter().filter(|item| item["kind"] == "notice").map(|item| item["text"].as_str().unwrap().to_string()).collect()
}

/// A notice added while egui draws reaches the page in reading order.
#[test]
fn a_notice_added_in_display_order_reaches_the_page_in_reading_order() {
    let id = "ui.agent_chat_queue_full";
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        assert_ne!(Locale::for_language(locale).text(id), catalog[id], "{locale}: {id} reads the same in both orders");
        let mut app = app(locale);
        {
            let _language = scope(locale);
            solidcraft_ui_egui::agent_chat::notify(&mut app, Phrase::id(id), true);
        }
        assert_eq!(page_notices(&mut app), [catalog[id].clone()], "{locale}");
    }
}

/// A phrase is worded where it is shown: display order for egui, reading order under the web
/// views' scope, its arguments (phrases too) in the same order, and in the language in force then.
#[test]
fn a_phrase_is_worded_in_the_order_and_language_in_force_when_shown() {
    let catalog = catalog("he");
    let hebrew = Locale::for_language("he");
    let phrase = Phrase::with("ui.agent_chat_refused", [("reason", Phrase::id("ui.agent_chat_exited"))]);
    let display = hebrew.format("ui.agent_chat_refused", &[("reason", hebrew.text("ui.agent_chat_exited"))]);
    let reading = catalog["ui.agent_chat_refused"].replace("{reason}", &catalog["ui.agent_chat_exited"]);
    assert_ne!(display, reading, "the check cannot pass by accident");
    {
        let _hebrew = scope("he");
        assert_eq!(phrase.words(), display, "egui: display order");
        let _words = reading_order();
        assert_eq!(phrase.words(), reading, "web view: reading order");
    }
    // Shown again after a language change, it reads in the new language.
    let _english = scope("en");
    assert_eq!(phrase.words(), Locale::for_language("en").format("ui.agent_chat_refused", &[("reason", "The agent stopped.")]));
    assert_eq!(Locale::for_language("en").text("ui.agent_chat_exited"), "The agent stopped.");
}

/// Words that are not the app's own, an agent's or the system's, stay as they came; plain
/// arguments are put in as given.
#[test]
fn their_words_stay_as_they_came() {
    let catalog = catalog("he");
    let _hebrew = scope("he");
    assert_eq!(Phrase::theirs("authentication failed upstream").words(), "authentication failed upstream");
    let _words = reading_order();
    let phrase = Phrase::format("ui.agent_chat_limit", &[("limit", "12")]);
    assert_eq!(phrase.words(), catalog["ui.agent_chat_limit"].replace("{limit}", "12"));
    let joined = Phrase::joined([Phrase::id("ui.agent_chat_exited"), Phrase::theirs("\nexit 1")]);
    assert_eq!(joined.words(), format!("{}\nexit 1", catalog["ui.agent_chat_exited"]));
}

/// The app's notices are phrases: nothing in the conversation's code words a notice before it is
/// shown. A message worded at the call (`tr(` or `trf(` inside `notice(`/`notify(`) would freeze
/// the order and language in force then.
#[test]
fn no_notice_is_worded_before_it_is_shown() {
    for (name, source) in [
        ("agent_chat/mod.rs", include_str!("../src/agent_chat/mod.rs")),
        ("agent_chat/acp_client.rs", include_str!("../src/agent_chat/acp_client.rs")),
        ("agent_chat/api_client.rs", include_str!("../src/agent_chat/api_client.rs")),
        ("agent_chat/mastra_backend.rs", include_str!("../src/agent_chat/mastra_backend.rs")),
        ("agent_chat/web.rs", include_str!("../src/agent_chat/web.rs")),
        ("agent_chat/review.rs", include_str!("../src/agent_chat/review.rs")),
        ("agent_chat/settings.rs", include_str!("../src/agent_chat/settings.rs")),
        ("agent_chat/panel.rs", include_str!("../src/agent_chat/panel.rs")),
        ("dfm_review.rs", include_str!("../src/dfm_review.rs")),
        ("tickets.rs", include_str!("../src/tickets.rs")),
    ] {
        for (n, line) in source.lines().enumerate() {
            let worded = [
                "notice(tr(",
                "notice(trf(",
                "notify(app, tr(",
                "notify(app, trf(",
                "Notice { text: tr",
                "models_note = Some(tr",
                "finish_exit(vec![crate::i18n::tr(",
                "Event::Error(crate::i18n::tr(",
                "Event::Error(crate::i18n::format(",
            ];
            assert!(!worded.iter().any(|w| line.contains(w)), "{name}:{}: a notice worded before it is shown: {}", n + 1, line.trim());
        }
    }
}
