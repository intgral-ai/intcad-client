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

/// Messages of several words, whose display order differs from their reading order.
const TICKETS_WORDS: &[(&str, &str)] =
    &[("standalone", "ui.tickets_standalone"), ("newTicket", "ui.tickets_new"), ("noProject", "ui.tickets_no_project")];

#[test]
fn the_tickets_page_gets_its_words_in_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app(locale))).unwrap();
        for (key, id) in TICKETS_WORDS {
            // The display order differs, so the check cannot pass by accident.
            assert_ne!(Locale::for_language(locale).text(id), catalog[*id], "{locale}: {id} reads the same in both orders");
            assert_eq!(state["strings"][key].as_str(), Some(catalog[*id].as_str()), "{locale}: {key} ({id})");
        }
    }
}

/// The Work Items page is the same Tickets web view: the strings #101 adds there go through the
/// reading-order lookup too. They are defined in `en` and `zh` only, so Hebrew and Arabic pages
/// read the English fallback; the translated Tickets words in the same state still show that the
/// two orders differ, so this cannot pass with egui's display order.
const WORK_ITEMS_WORDS: &[(&str, &str)] = &[
    ("workItemsTitle", "ui.work_items_title"),
    ("workItemsNoProject", "ui.work_items_no_project"),
    ("workItemsSnapshotReading", "ui.work_items_snapshot_reading"),
    ("workItemsDeliveryHeading", "ui.work_items_delivery_heading"),
    ("workItemsDeliveryOpenInWindow", "ui.work_items_delivery_open_in_window"),
    ("workItemsDeliveryWindowUpdate", "ui.work_items_delivery_window_update_plain"),
    ("workItemsChangeWindowUpdate", "ui.work_items_change_window_update_plain"),
    ("workItemsGoalReading", "ui.work_items_goal_reading"),
    ("workItemsChangeReading", "ui.work_items_change_reading"),
    ("workItemsResultReading", "ui.work_items_result_reading"),
    // The desktop actions (#101): the saved-changes banner and lock recovery, the copy region,
    // the contribution and requirement forms, and the project setup action. Each is defined in
    // one of this branch's pending overlays, so the page reads it through the same lookup.
    ("workItemsRecordUnrecordedTitle", "ui.work_items_record_unrecorded_title"),
    ("workItemsRecordNow", "ui.work_items_record_now"),
    ("workItemsRecordSignIn", "ui.work_items_record_sign_in"),
    ("workItemsRecordSignInSummary", "ui.work_items_record_sign_in_summary"),
    ("workItemsRecordSignInNext", "ui.work_items_record_sign_in_next"),
    ("workItemsRecoveryRunning", "ui.work_items_recovery_running"),
    ("workItemsRecoveryCompleted", "ui.work_items_recovery_completed"),
    ("workItemsRecoveryUndone", "ui.work_items_recovery_undone"),
    ("workItemsRecoveryWaiting", "ui.work_items_recovery_waiting"),
    ("workItemsRecoveryForce", "ui.work_items_recovery_force"),
    ("workItemsRecoveryForceWarning", "ui.work_items_recovery_force_warning"),
    ("workItemsRecoveryRestore", "ui.work_items_recovery_restore"),
    ("workItemsRecoveryManualOnly", "ui.work_items_recovery_manual_only"),
    ("workItemsRecoveryDiscard", "ui.work_items_recovery_discard"),
    ("workItemsRecoveryDiscardConfirm", "ui.work_items_recovery_discard_confirm"),
    ("workItemsRecoveryDiscardAction", "ui.work_items_recovery_discard_action"),
    ("workItemsRecoveryDiscardCancel", "ui.work_items_recovery_discard_cancel"),
    ("workItemsRecoveryReplace", "ui.work_items_recovery_replace"),
    ("workItemsRecoveryDiffer", "ui.work_items_recovery_differ"),
    ("workItemsRecoveryKeep", "ui.work_items_recovery_keep"),
    ("workItemsLockRecover", "ui.work_items_lock_recover"),
    ("workItemsSessionEditing", "ui.work_items_session_editing"),
    ("workItemsTechnicalDetails", "ui.work_items_technical_details"),
    ("workItemsTechnicalCopy", "ui.work_items_technical_copy"),
    ("workItemsErrorIncomplete", "ui.work_items_error_incomplete"),
    ("workItemsErrorIncompleteNext", "ui.work_items_error_incomplete_next"),
    ("workItemsErrorLegacyWrite", "ui.work_items_error_legacy_write"),
    ("workItemsErrorLegacyWriteNext", "ui.work_items_error_legacy_write_next"),
    ("workItemsRetryRead", "ui.work_items_retry_read"),
    ("workItemsCopyRegion", "ui.work_items_copy_region"),
    ("workItemsCopyDetached", "ui.work_items_copy_detached"),
    ("workItemsContributionHeading", "ui.work_items_contribution_heading"),
    ("workItemsContributionRefused", "ui.work_items_contribution_refused"),
    ("workItemsContributionInWindow", "ui.work_items_contribution_in_window"),
    ("workItemsRequirementHeading", "ui.work_items_requirement_heading"),
    ("workItemsRequirementUncertain", "ui.work_items_requirement_uncertain"),
    ("workItemsSetupAction", "ui.work_items_setup_action"),
    // The terminal write notice (#99 cases 10/11): delivered, delivery undone and file restored,
    // recorded/uncertain/needing recovery, and its one primary action and dismiss control.
    ("workItemsNoticeTitle", "ui.work_items_notice_title"),
    ("workItemsNoticeDelivered", "ui.work_items_notice_delivered"),
    ("workItemsNoticeUndone", "ui.work_items_notice_undone"),
    ("workItemsNoticeRestored", "ui.work_items_notice_restored"),
    ("workItemsNoticeRecorded", "ui.work_items_notice_recorded"),
    ("workItemsNoticeUncertain", "ui.work_items_notice_uncertain"),
    ("workItemsNoticeNeedsRecovery", "ui.work_items_notice_needs_recovery"),
    ("workItemsNoticeBy", "ui.work_items_notice_by"),
    ("workItemsNoticeYou", "ui.work_items_notice_you"),
    ("workItemsNoticeHistory", "ui.work_items_notice_history"),
    ("workItemsNoticeDismiss", "ui.work_items_notice_dismiss"),
    ("workItemsNoticeRecover", "ui.work_items_notice_recover"),
    ("workItemsNoticeProject", "ui.work_items_notice_project"),
];

#[test]
fn the_work_items_page_gets_its_words_in_reading_order() {
    let english = catalog("en");
    for locale in ["he", "ar"] {
        let words = Locale::for_language(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app(locale))).unwrap();
        for (key, id) in WORK_ITEMS_WORDS {
            assert_eq!(state["strings"][key].as_str(), Some(words.reading(id)), "{locale}: {key} ({id})");
            assert_eq!(words.reading(id), english[*id], "{locale}: {id} reads the English fallback");
        }
        // A translated Tickets word in the same page reads differently in display order, so the
        // checks above cannot pass by accident for the view's own strings.
        let catalog = catalog(locale);
        for (key, id) in [("whyOffline", "ui.tickets_why_offline"), ("standalone", "ui.tickets_standalone")] {
            assert_ne!(words.text(id), catalog[id], "{locale}: {id} reads the same in both orders");
            assert_eq!(state["strings"][key].as_str(), Some(catalog[id].as_str()), "{locale}: {key} ({id})");
        }
    }
}

/// The terminal write notice's own words are defined in English and Chinese, and the page gets
/// exactly those texts: the notice never shows a raw message id in either language.
#[test]
fn the_work_items_notice_words_are_defined_in_english_and_chinese() {
    for locale in ["en", "zh"] {
        let catalog = catalog(locale);
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app(locale))).unwrap();
        for key in [
            "workItemsNoticeTitle", "workItemsNoticeDelivered", "workItemsNoticeUndone",
            "workItemsNoticeRestored", "workItemsNoticeRecorded", "workItemsNoticeUncertain",
            "workItemsNoticeNeedsRecovery", "workItemsNoticeBy", "workItemsNoticeYou",
            "workItemsNoticeHistory", "workItemsNoticeDismiss", "workItemsNoticeRecover",
            "workItemsNoticeProject",
        ] {
            let id = WORK_ITEMS_WORDS.iter().find(|(name, _)| *name == key)
                .map(|(_, id)| *id).unwrap_or_else(|| panic!("{key} is not in WORK_ITEMS_WORDS"));
            let shown = state["strings"][key].as_str()
                .unwrap_or_else(|| panic!("{locale}: {key} is missing from the page state: {state}"));
            assert_eq!(shown, catalog[id], "{locale}: {key} ({id})");
            assert!(!shown.trim().is_empty(), "{locale}: {key} is empty");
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
    // Its messages to the Assistant go through `send`, which words the chat's refusal and notices
    // in reading order too.
    assert_eq!(source.matches("agent_chat::send_with(").count(), 1, "tickets.rs hands the Assistant messages only through `send`");
}

/// A refusal the Tickets page shows is in reading order: with no agent connected, "Hand all to the
/// Assistant" leaves the page `ui.tickets_why_offline`.
#[test]
fn a_tickets_refusal_reaches_the_page_in_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let id = "ui.tickets_why_offline";
        assert_ne!(Locale::for_language(locale).text(id), catalog[id], "{locale}: {id} reads the same in both orders");
        let mut app = app(locale);
        {
            // The app words a step in its language, as its own frame does.
            let _language = solidcraft_ui_egui::i18n::scope(locale);
            solidcraft_ui_egui::tickets::run_all(&mut app, &egui::Context::default());
        }
        let state: Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app)).unwrap();
        assert_eq!(state["error"].as_str(), Some(catalog[id].as_str()), "{locale}");
    }
}

/// The scope the web views hold while they word their state: reading order inside, display order
/// again outside, and a nested scope restores its caller's order.
#[test]
fn the_reading_order_scope_covers_everything_worded_inside_it() {
    use solidcraft_ui_egui::i18n::{format, reading_order, scope, tr};
    let catalog = catalog("he");
    let _hebrew = scope("he");
    let id = "ui.tickets_standalone";
    let display = Locale::for_language("he").text(id).to_string();
    assert_eq!(tr(id), display);
    {
        let _words = reading_order();
        assert_eq!(tr(id), catalog[id]);
        assert_eq!(format("ui.tickets_why_busy", &[("id", "T-3")]), catalog["ui.tickets_why_busy"].replace("{id}", "T-3"));
        {
            let _again = reading_order();
            assert_eq!(tr(id), catalog[id]);
        }
        assert_eq!(tr(id), catalog[id], "an inner scope restores reading order");
    }
    assert_eq!(tr(id), display, "display order again outside the scope");
}

/// The four messages the app sends the Assistant in the person's voice, in reading order.
#[test]
fn the_messages_to_the_assistant_keep_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        let words = Locale::for_language(locale);
        for (id, args) in [
            ("ui.tickets_start_message", &[("id", "T-1"), ("title", "Plate")][..]),
            ("ui.tickets_run_all_message", &[][..]),
            ("ui.tickets_ask_draft_message", &[][..]),
            ("ui.tickets_round_message", &[("n", "2"), ("id", "G-1"), ("words", "thinner")][..]),
        ] {
            let mut expected = catalog[id].clone();
            for (name, value) in args {
                expected = expected.replace(&format!("{{{name}}}"), value);
            }
            assert_eq!(words.format_reading(id, args), expected, "{locale}: {id}");
        }
    }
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
    assert_eq!(hebrew.format_reading("ui.tickets_why_busy", &[("id", "T-3")]), catalog("he")["ui.tickets_why_busy"].replace("{id}", "T-3"));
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

/// An agent that keeps what it is asked, to check what a message to the Assistant says.
struct Recorder(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl solidcraft_ui_egui::agent_chat::backend::ChatBackend for Recorder {
    fn poll(&mut self) -> Vec<solidcraft_ui_egui::agent_chat::backend::Event> {
        Vec::new()
    }
    fn prompt(&mut self, parts: &[solidcraft_ui_egui::agent_chat::backend::PromptPart]) {
        for part in parts {
            if let solidcraft_ui_egui::agent_chat::backend::PromptPart::Text(text) = part {
                self.0.lock().unwrap().push(text.clone());
            }
        }
    }
    fn cancel(&mut self) {}
    fn new_session(&mut self) {}
    fn answer_permission(&mut self, _key: u64, _option: Option<&str>) {}
    fn authenticate(&mut self, _method: &str) {}
    fn shutdown(&mut self, _wait: bool) {}
}

/// What the Tickets view's actions really send the Assistant is in reading order: "Hand all to the
/// Assistant" and "Ask the Assistant to draft", from egui and from the page.
#[test]
fn the_tickets_actions_send_the_assistant_reading_order() {
    for locale in ["he", "ar"] {
        let catalog = catalog(locale);
        for id in ["ui.tickets_run_all_message", "ui.tickets_ask_draft_message"] {
            assert_ne!(Locale::for_language(locale).text(id), catalog[id], "{locale}: {id} reads the same in both orders");
        }
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut app = app(locale);
        solidcraft_ui_egui::agent_chat::install_test_backend(&mut app, Box::new(Recorder(asked.clone())));
        let ctx = egui::Context::default();
        {
            // From egui, as the rail's button does.
            let _language = solidcraft_ui_egui::i18n::scope(locale);
            solidcraft_ui_egui::tickets::run_all(&mut app, &ctx);
        }
        let sent = asked.lock().unwrap().clone();
        assert!(sent.iter().any(|text| text.contains(&catalog["ui.tickets_run_all_message"])), "{locale}: run all sent {sent:?}");
        // From the page, once the first message is answered.
        let mut app = self::app(locale);
        let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        solidcraft_ui_egui::agent_chat::install_test_backend(&mut app, Box::new(Recorder(asked.clone())));
        let state: serde_json::Value = serde_json::from_str(&solidcraft_ui_egui::tickets::page_state(&mut app)).unwrap();
        let action = serde_json::json!({"type": "ticket_ask_draft", "activation": state["ticketActivation"]});
        solidcraft_ui_egui::tickets::receive(&mut app, &ctx, &action.to_string()).unwrap();
        let sent = asked.lock().unwrap().clone();
        assert!(sent.iter().any(|text| text.contains(&catalog["ui.tickets_ask_draft_message"])), "{locale}: ask draft sent {sent:?}");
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
