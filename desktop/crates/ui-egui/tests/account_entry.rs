//! The account entry's integration harness (Client #139).
//!
//! The account button, panel and prompts are drawn by the real app headless, with a
//! [`ScriptPort`] in place of the host's account port. Later tests in this file drive the
//! surfaces by clicking them and reading the recorded explicit actions; these checks prove the
//! harness draws the signed-out desktop window and that the account button stays present, names
//! the account and its credits, and compacts without hiding.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::{Arc, Mutex};
use std::time::Instant;

use intcad_entitlement::Refusal;
use intcad_entitlement::RefusalCode;
use serde_json::json;
use solidcraft_ui_egui::account::{AccountPort, AccountView, Action, DeleteAccountGuide, DeviceCode, OwnModelView, SignInState, State, Timestamp};
use solidcraft_ui_egui::i18n::Locale;
use solidcraft_ui_egui::scenario::{self, Harness};
use solidcraft_ui_egui::theme::Tokens;
use solidcraft_ui_egui::titlebar;

/// A port that shows the view the test shares with it and records every explicit action the UI
/// sends it.
struct ScriptPort {
    view: Arc<Mutex<AccountView>>,
    calls: Arc<Mutex<Vec<&'static str>>>,
    refresh_refusal: Option<RefusalCode>,
}

impl ScriptPort {
    fn new(view: AccountView) -> (Self, Arc<Mutex<AccountView>>, Arc<Mutex<Vec<&'static str>>>) {
        let view = Arc::new(Mutex::new(view));
        let calls = Arc::new(Mutex::new(Vec::new()));
        (Self { view: view.clone(), calls: calls.clone(), refresh_refusal: None }, view, calls)
    }

    /// One explicit action, in the order the UI sent it.
    fn record(&self, call: &'static str) {
        self.calls.lock().unwrap().push(call);
    }
}

impl AccountPort for ScriptPort {
    fn view(&self) -> AccountView {
        self.view.lock().unwrap().clone()
    }

    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        self.record("refresh_status");
        match self.refresh_refusal {
            Some(code) => Err(Refusal::new(code, "scripted status refusal")),
            None => Ok(self.view()),
        }
    }

    fn sign_in(&mut self) -> Result<(), Refusal> {
        self.record("sign_in");
        self.view.lock().unwrap().sign_in_state = SignInState::Starting;
        Ok(())
    }

    fn sign_in_with_browser(&mut self, _pressed_at: Instant) -> Result<(), Refusal> {
        self.record("sign_in_with_browser");
        self.view.lock().unwrap().sign_in_state = SignInState::Starting;
        Ok(())
    }

    fn retry_sign_in(&mut self, pressed_at: Option<Instant>) -> Result<(), Refusal> {
        self.record(if pressed_at.is_some() { "retry_sign_in_with_browser" } else { "retry_sign_in" });
        self.view.lock().unwrap().sign_in_state = SignInState::Starting;
        Ok(())
    }

    fn cancel_sign_in(&mut self) -> Result<(), Refusal> {
        self.record("cancel_sign_in");
        let mut view = self.view.lock().unwrap();
        view.sign_in_state = SignInState::Idle;
        view.sign_in_prompt = None;
        Ok(())
    }

    fn open_sign_in_browser(&mut self) -> Result<(), Refusal> {
        self.record("open_sign_in_browser");
        Ok(())
    }

    fn sign_out(&mut self) -> Result<(), Refusal> {
        self.record("sign_out");
        Ok(())
    }

    fn switch_account(&mut self) -> Result<(), Refusal> {
        self.record("switch_account");
        Ok(())
    }

    fn switch_account_with_browser(&mut self, _pressed_at: Instant) -> Result<(), Refusal> {
        self.record("switch_account_with_browser");
        Ok(())
    }

    fn delete_account_guide(&self) -> DeleteAccountGuide {
        DeleteAccountGuide {
            help_url: "https://intcad.example/help/account",
            steps: &["Open the Intcad account page.", "Delete the account."],
        }
    }

    fn begin_device_code(&self) -> Result<DeviceCode, Refusal> {
        Ok(DeviceCode {
            user_code: "ABCD-1234".into(),
            verification_uri: "https://intcad.example/device".into(),
            verification_uri_complete: None,
            expires_at: Timestamp(0),
        })
    }

    fn own_model_view(&self) -> Option<OwnModelView> {
        None
    }

    fn panel_opened(&mut self) {
        self.record("panel_opened");
    }

    fn refresh_credits(&mut self) {
        self.record("refresh_credits");
    }
}

/// The real app in a headless egui context, its home page closed and its custom title bar drawn
/// at `width`, with the script port installed as the account host. The test shares the port's
/// mutable view, so later checks can move the window between account states.
fn harness(view: AccountView, width: f32) -> (Harness, Arc<Mutex<AccountView>>, Arc<Mutex<Vec<&'static str>>>) {
    let (port, view, calls) = ScriptPort::new(view);
    (harness_with_port(port, width), view, calls)
}

fn harness_with_port(port: ScriptPort, width: f32) -> Harness {
    let mut h = Harness::new();
    h.app.account = State::with_port(Box::new(port));
    h.app.home.open = false;
    h.app.custom_titlebar = true;
    h.call("ui.resize", json!({"width": width, "height": 720}));
    h
}

/// The desktop host's logic tick: draw `frames` frames, then give the account state the chance to
/// poll the port and run queued actions outside a paint pass.
fn tick(h: &mut Harness, frames: usize) {
    h.frames(frames);
    h.app.account.process_actions();
}

/// Replace the scripted view, adopt it outside a frame, then draw the adopted state.
fn set_view(h: &mut Harness, view: &Arc<Mutex<AccountView>>, change: impl FnOnce(&mut AccountView)) {
    change(&mut view.lock().unwrap());
    tick(h, 1);
    h.frames(1);
}

/// Whether the last frame painted `text` (a painter galley, not a widget label).
fn painted(h: &Harness, text: &str) -> bool {
    painted_ink(h, text).is_some()
}

/// The ink of the last frame's painted `text`.
fn painted_ink(h: &Harness, text: &str) -> Option<egui::Color32> {
    h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(drawn) if drawn.galley.text() == text => Some(drawn.fallback_color),
        _ => None,
    })
}

/// The section colour of the last frame's painted `text` (the colour a galley was laid out with).
fn painted_color(h: &Harness, text: &str) -> Option<egui::Color32> {
    h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(drawn) if drawn.galley.text() == text => drawn.galley.job.sections.first().map(|section| section.format.color),
        _ => None,
    })
}

/// The section colour of the painted `text` whose centre is nearest `y`, so a word painted by
/// another surface cannot shadow the panel's own line.
fn painted_color_near(h: &Harness, text: &str, y: f32) -> Option<egui::Color32> {
    h.shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(drawn) if drawn.galley.text() == text => {
                let center = drawn.pos.y + drawn.galley.size().y / 2.0;
                Some((center, drawn.galley.job.sections.first().map(|section| section.format.color)))
            }
            _ => None,
        })
        .min_by(|left, right| (left.0 - y).abs().total_cmp(&(right.0 - y).abs()))
        .and_then(|(_, color)| color)
}

#[test]
fn harness_draws_a_signed_out_window() {
    let (mut h, _view, calls) = harness(AccountView::signed_out(), 1400.0);
    h.frames(3);
    assert!(scenario::rect_of("titlebar:report").is_some(), "the custom title bar is drawn");
    assert!(calls.lock().unwrap().is_empty(), "drawing a window sends the host no action");
}

#[test]
fn account_button_is_present_at_every_width() {
    for width in [520.0, 700.0, 800.0, 1100.0, 1600.0] {
        let (mut h, _view, _calls) = harness(AccountView::signed_out(), width);
        tick(&mut h, 3);
        let account = scenario::rect_of("titlebar:account").unwrap_or_else(|| panic!("no account button at {width} px"));
        let report = scenario::rect_of("titlebar:report").unwrap_or_else(|| panic!("no Report a bug at {width} px"));
        assert!(h.widget("Account: Sign in").is_some(), "at {width} px the button is named for the sign-in action");
        assert!(!account.intersects(report), "at {width} px the account button {account:?} covers Report a bug {report:?}");
        if let Some(version) = scenario::rect_of("titlebar:version") {
            assert!(!account.intersects(version), "at {width} px the account button {account:?} covers the version {version:?}");
        }
        assert!(
            account.right() <= width - titlebar::WIDTH,
            "at {width} px the account button {account:?} runs into the window buttons starting at {}",
            width - titlebar::WIDTH
        );
    }
}

#[test]
fn at_520_px_the_widest_translated_sign_in_compacts() {
    let (mut h, _view, _calls) = harness(AccountView::signed_out(), 1600.0);
    let (language, _, _) = ["en", "ar", "he", "ja", "vi", "zh"]
        .into_iter()
        .map(|language| {
            h.app.preferences.language = language.into();
            tick(&mut h, 3);
            let label = Locale::for_language(language).text("account.sign_in");
            let width = painted_rect(&h, label).expect("the wide entry paints the translated label").width();
            (language, label, width)
        })
        .max_by(|(_, _, left), (_, _, right)| left.total_cmp(right))
        .unwrap();
    h.app.preferences.language = language.into();
    h.call("ui.resize", json!({"width": 520, "height": 720}));
    tick(&mut h, 3);
    let account = scenario::rect_of("titlebar:account").expect("the narrow entry remains available");
    assert_eq!(account.width(), 32.0, "the widest label ({language}) falls back to the compact entry");
    assert!(account.right() <= 520.0 - titlebar::WIDTH, "the account entry overlaps the window controls");
}

#[test]
fn signed_in_button_names_the_account_and_credits() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    });
    assert!(
        h.widget("Account: name@example.com, 128 credits available").is_some(),
        "the button's accessible name states the account and its available credits"
    );
}

#[test]
fn the_button_compacts_to_its_mark_without_hiding() {
    for width in [520.0, 1600.0] {
        let (mut h, view, _calls) = harness(AccountView::signed_out(), width);
        tick(&mut h, 2);
        let account = scenario::rect_of("titlebar:account").unwrap();
        if width < 640.0 {
            assert_eq!(account.width(), 32.0, "the compact entry is one 32 px square");
            assert!(!painted(&h, "Sign in"), "the compact entry does not paint its full label");
        } else {
            assert!(account.width() > 32.0, "the full label fits at {width} px");
            assert!(painted(&h, "Sign in"), "the full entry paints Sign in");
        }
        set_view(&mut h, &view, |view| {
            view.signed_in = true;
            view.sign_in_visible = false;
            view.account_email = Some("name@example.com".into());
            view.available = Some(128);
            view.tool_blocked = None;
        });
        let account = scenario::rect_of("titlebar:account").unwrap();
        if width < 640.0 {
            assert_eq!(account.width(), 32.0, "the signed-in compact entry keeps its 32 px square");
            assert!(painted(&h, "N"), "the initial identifies the signed-in account");
            assert!(!painted(&h, "128"), "the compact entry does not paint the balance");
        } else {
            assert!(painted(&h, "128"), "the full entry paints the available credits");
        }
    }
}

#[test]
fn zero_credits_reads_zero() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(0);
        view.tool_blocked = Some(intcad_entitlement::RefusalCode::CreditsExhausted);
    });
    assert!(h.widget("Account: name@example.com, 0 credits available").is_some());
    assert!(painted(&h, "0"), "the button itself says zero, not just its tooltip");
    assert_eq!(painted_ink(&h, "0"), Some(Tokens::get().form_error), "a fresh zero uses the error ink");
}

#[test]
fn a_stale_zero_keeps_neutral_ink() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(0);
        view.credits_stale = true;
    });
    assert!(h.widget("Account: name@example.com, 0 credits available").is_some());
    assert_eq!(
        painted_ink(&h, "0"),
        Some(Tokens::get().app_bar_text),
        "a stale last-known zero is neutral, not an error"
    );
}

#[test]
fn unknown_credits_are_not_an_error() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = None;
        view.tool_blocked = None;
    });
    assert!(h.widget("Account: name@example.com, credits unknown").is_some());
    assert!(painted(&h, "…"), "an unknown balance reads as an ellipsis, never as zero");
    assert!(h.widget("Account: name@example.com, 0 credits available").is_none());
}

/// Click the control published at `handle`, as a person would.
fn click(h: &mut Harness, handle: &str) {
    let at = scenario::handle_at(handle).unwrap_or_else(|| panic!("`{handle}` is not on screen"));
    h.call("ui.move", json!({"x": at.x, "y": at.y}));
    h.call("ui.click", json!({"x": at.x, "y": at.y}));
}

/// Open the account panel from the title-bar button and settle the new surface.
fn open_panel(h: &mut Harness) {
    click(h, "titlebar:account");
    tick(h, 3);
}

/// Open the Assistant (Chat) panel. The native page has no view headless, so the panel draws
/// its own surface with the host's view marked available: the reserved strip above the page is
/// the Chat prompt the desktop shows.
fn open_chat(h: &mut Harness) {
    h.app.preferences.ai_features = true;
    solidcraft_ui_egui::agent_chat::web::set_host(&mut h.app, true);
    h.app.agent_chat.open = true;
    tick(h, 3);
}

/// Open Review's panel beside the right rail.
fn open_review(h: &mut Harness) {
    // Review is hidden by default. Only these scenarios exercise its account prompts.
    h.app.preferences.unreleased_features = true;
    h.app.preferences.right_rail = true;
    h.app.preferences.right_rail_open = "review".into();
    tick(h, 3);
}

/// The rect of the last frame's painted `text`, when it is a single painter galley.
fn painted_rect(h: &Harness, text: &str) -> Option<egui::Rect> {
    h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(drawn) if drawn.galley.text() == text => Some(drawn.galley.rect.translate(drawn.pos.to_vec2())),
        _ => None,
    })
}

#[test]
fn inaccessible_storage_keeps_a_read_only_account_entry() {
    for language in ["en", "zh", "ar", "he", "ja", "vi"] {
        let view = AccountView { sign_in_state: SignInState::StorageUnavailable, ..AccountView::unavailable() };
        let (mut h, _, calls) = harness(view, 700.0);
        h.app.preferences.language = language.into();
        tick(&mut h, 3);
        open_panel(&mut h);
        let locale = Locale::for_language(language);
        let message = locale.reading("account.storage_unavailable");
        assert_ne!(message, "account.storage_unavailable");
        match language {
            "en" => assert!(message.contains("Unlock") && message.contains("other Intcad") && message.contains("restart")),
            "zh" => assert!(message.contains("解锁") && message.contains("其他 Intcad") && message.contains("重启")),
            _ => assert_ne!(message, Locale::for_language("en").reading("account.storage_unavailable")),
        }
        assert!(h.widget(message).is_some(), "{language}: the panel explains how to restore access");
        if matches!(language, "en" | "zh") {
            assert!(painted(&h, message), "{language}: the recovery guidance is visible");
        }
        assert!(!painted(&h, locale.text("account.unavailable")));
        assert!(scenario::handles("account:").is_empty(), "{language}: no account controls");
        assert!(calls.lock().unwrap().is_empty(), "opening the explanation must not request account work");
    }
}

#[test]
fn unconfigured_and_unfinished_sign_out_remain_distinct_from_inaccessible_storage() {
    let (mut h, _, _) = harness(AccountView::unavailable(), 800.0);
    tick(&mut h, 3);
    assert!(scenario::handle_at("titlebar:account").is_none());

    let view = AccountView { sign_out_recovery: true, ..AccountView::unavailable() };
    let (mut h, _, _) = harness(view, 800.0);
    open_panel(&mut h);
    assert!(scenario::handle_at("account:finish_sign_out").is_some());
    assert!(scenario::handle_at("account:sign_in").is_none());
    assert!(painted(&h, Locale::for_language("en").text("account.sign_out_recovery")));
}

#[test]
fn panel_opening_is_reported_once() {
    let (mut h, _view, calls) = harness(AccountView::signed_out(), 800.0);
    click(&mut h, "titlebar:account");
    tick(&mut h, 3);
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(
        recorded.iter().filter(|call| **call == "panel_opened").count(),
        1,
        "opening the panel once reports it once, not on every frame: {recorded:?}"
    );
    tick(&mut h, 2);
    let recorded = calls.lock().unwrap().clone();
    assert_eq!(recorded.iter().filter(|call| **call == "panel_opened").count(), 1, "the open panel does not keep reporting itself: {recorded:?}");
}

#[test]
fn signed_out_panel_has_one_primary_action() {
    let (mut h, _view, _calls) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    assert!(scenario::handle_at("account:sign_in").is_some(), "the signed-out panel offers sign-in");
    assert!(h.widget("Sign in with browser").is_some(), "the panel names the browser action");
    assert!(scenario::handle_at("account:sign_out").is_none(), "the signed-out panel offers no sign-out");
    assert!(scenario::handle_at("account:switch_account").is_none(), "the signed-out panel offers no account switch");
}

#[test]
fn synthetic_sign_in_press_never_opens_the_browser() {
    // The harness sends synthetic input, so every scenario click is untrusted. A trusted
    // platform gesture is the only thing the UI may turn into a browser intent. A failed
    // attempt's button is the panel's explicit retry, not a fresh start.
    for (state, expected) in [(SignInState::Idle, "sign_in"), (SignInState::Failed, "retry_sign_in")] {
        let mut view = AccountView::signed_out();
        view.sign_in_state = state;
        let (mut h, _view, calls) = harness(view, 800.0);
        open_panel(&mut h);
        click(&mut h, "account:sign_in");
        tick(&mut h, 1);
        let recorded = calls.lock().unwrap().clone();
        assert!(recorded.contains(&expected), "{state:?} sends `{expected}` on a plain press: {recorded:?}");
        for forbidden in ["sign_in_with_browser", "retry_sign_in_with_browser"] {
            assert!(
                !recorded.contains(&forbidden),
                "{state:?} let a synthetic press ask the host to open the browser: {recorded:?}"
            );
        }
    }
}

#[test]
fn synthetic_switch_account_press_never_carries_the_browser_intent() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(128);
    view.tool_blocked = None;
    let (mut h, _view, calls) = harness(view, 800.0);
    open_panel(&mut h);
    click(&mut h, "account:switch_account");
    tick(&mut h, 1);
    let recorded = calls.lock().unwrap().clone();
    assert!(recorded.contains(&"switch_account"), "a synthetic press still switches: {recorded:?}");
    assert!(
        !recorded.contains(&"switch_account_with_browser"),
        "a synthetic switch press must not carry a browser intent: {recorded:?}"
    );
}

#[test]
fn account_panel_sign_in_buttons_use_form_geometry() {
    for (state, label) in [(SignInState::Idle, "Sign in with browser"), (SignInState::Failed, "Try signing in again")] {
        let mut view = AccountView::signed_out();
        view.sign_in_state = state;
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        let primary = scenario::rect_of("account:sign_in").expect("the panel offers a primary action");
        let t = Tokens::get();
        assert!(h.widget(label).is_some(), "the panel offers {label}");
        assert!(
            primary.width() < 320.0 - 2.0 * t.space_16 && primary.height() >= t.control_height,
            "{label} uses content width and standard control height, got {primary:?}"
        );
    }
}

#[test]
fn the_panel_stays_open_when_the_window_loses_focus() {
    let (mut h, _view, _calls) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    assert!(scenario::handle_at("account:sign_in").is_some(), "the panel is open before the browser takes focus");
    h.frame_with(vec![egui::Event::WindowFocused(false)]);
    h.frames(2);
    assert!(scenario::handle_at("account:sign_in").is_some(), "the panel remains while another window has focus");
}

#[test]
fn signed_in_panel_shows_email_and_credits() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    });
    open_panel(&mut h);
    assert!(h.widget("name@example.com").is_some(), "the panel names the signed-in account");
    assert!(h.widget("128 available").is_some(), "the panel states the available credits");
    assert!(scenario::handle_at("account:sign_out").is_some(), "the signed-in panel offers sign-out");
    assert!(scenario::handle_at("account:switch_account").is_some(), "the signed-in panel offers an account switch");
    assert!(scenario::handle_at("account:refresh_credits").is_none(), "fresh credits offer no refresh");
}

#[test]
fn signed_in_panel_explains_server_blocking_reasons_with_the_balance() {
    for (code, message) in [
        (RefusalCode::EmailUnverified, "Verify your email address, then try again."),
        (RefusalCode::AccountDisabled, "This account is disabled."),
    ] {
        let mut view = AccountView::signed_out();
        view.signed_in = true;
        view.sign_in_visible = false;
        view.available = Some(128);
        view.tool_blocked = Some(code);
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        assert!(painted(&h, message), "the signed-in panel explains {code:?}");
        let blocked = scenario::rect_of("dialog:report:account_panel_blocked").expect("the balance status has its own handle");
        let balance = painted_rect(&h, "available").expect("the balance label is visible");
        let action = scenario::rect_of("account:sign_out").unwrap();
        assert!(blocked.top() > balance.bottom() && blocked.bottom() < action.top(), "the reason sits with the balance");
        assert!(
            h.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == message => {
                    text.galley.job.sections.iter().all(|section| section.format.color == Tokens::get().form_error)
                }
                _ => false,
            }),
            "the reason uses error ink"
        );
        assert!(h.widget("Account: 128 credits available").is_some(), "the title-bar account still names its balance");
    }
}

#[test]
fn signed_in_panel_shows_no_extra_blocked_line_for_zero_held_or_unknown_credits() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(0);
    view.tool_blocked = Some(RefusalCode::CreditsExhausted);
    let (mut h, view, _) = harness(view, 800.0);
    open_panel(&mut h);
    assert!(painted(&h, "No credits are available for new billed operations."));
    assert!(scenario::rect_of("dialog:report:account_panel_blocked").is_none());
    set_view(&mut h, &view, |view| {
        view.held = 5;
        view.tool_blocked = Some(RefusalCode::CreditsHeld);
    });
    assert!(painted(&h, "5 held until earlier work settles"));
    assert!(scenario::rect_of("dialog:report:account_panel_blocked").is_none());
    set_view(&mut h, &view, |view| {
        view.available = None;
        view.held = 0;
        view.tool_blocked = None;
    });
    assert!(painted(&h, "Not updated · No snapshot yet"));
    assert!(scenario::rect_of("dialog:report:account_panel_blocked").is_none());
}

#[test]
fn signed_in_panel_shows_a_matching_action_notice_only_in_the_balance_group() {
    let code = RefusalCode::EmailUnverified;
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(128);
    view.tool_blocked = Some(code);
    let (mut port, _, _) = ScriptPort::new(view);
    port.refresh_refusal = Some(code);
    let mut h = harness_with_port(port, 800.0);
    h.app.account.request(Action::RefreshStatus);
    tick(&mut h, 1);
    assert_eq!(h.app.account.notice().map(|notice| notice.code), Some(code));
    open_panel(&mut h);
    let occurrences = h
        .shapes
        .iter()
        .filter(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == "Verify your email address, then try again."))
        .count();
    assert_eq!(occurrences, 1, "the account panel only explains the matching refusal once");
    assert!(scenario::rect_of("dialog:report:account_panel_blocked").is_some(), "the explanation stays with the balance");
    assert!(scenario::rect_of("dialog:report:account_panel_notice").is_none(), "the matching action notice is suppressed");
}

#[test]
fn exhausted_credit_notice_is_suppressed_only_when_the_zero_line_is_visible() {
    let message = "No credits are available for new billed operations.";
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(0);
    view.tool_blocked = Some(RefusalCode::CreditsExhausted);
    let (mut port, view, _) = ScriptPort::new(view);
    port.refresh_refusal = Some(RefusalCode::CreditsExhausted);
    let mut h = harness_with_port(port, 800.0);
    h.app.account.request(Action::RefreshStatus);
    tick(&mut h, 1);
    open_panel(&mut h);

    for (available, stale, held, shows_zero) in [
        (Some(0), false, 0, true),
        (Some(0), true, 0, false),
        (None, false, 0, false),
        (Some(5), false, 0, false),
        (Some(0), false, 5, false),
    ] {
        set_view(&mut h, &view, |view| {
            view.available = available;
            view.credits_stale = stale;
            view.held = held;
        });
        let occurrences = h
            .shapes
            .iter()
            .filter(|shape| matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == message))
            .count();
        assert_eq!(occurrences, 1, "one exhausted explanation with available={available:?}, stale={stale}, held={held}");
        assert_eq!(scenario::rect_of("dialog:report:account_panel_zero").is_some(), shows_zero);
        assert_eq!(scenario::rect_of("dialog:report:account_panel_notice").is_some(), !shows_zero);
    }
}

#[test]
fn held_credit_notice_is_suppressed_only_when_the_held_line_is_visible() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(0);
    view.held = 5;
    view.tool_blocked = Some(RefusalCode::CreditsHeld);
    let (mut port, view, _) = ScriptPort::new(view);
    port.refresh_refusal = Some(RefusalCode::CreditsHeld);
    let mut h = harness_with_port(port, 800.0);
    h.app.account.request(Action::RefreshStatus);
    tick(&mut h, 1);
    open_panel(&mut h);

    for (available, stale, held) in [(Some(0), false, 5), (Some(5), false, 5), (Some(0), true, 5), (Some(0), false, 0), (None, false, 0)] {
        set_view(&mut h, &view, |view| {
            view.available = available;
            view.credits_stale = stale;
            view.held = held;
        });
        let shows_held = held > 0;
        assert_eq!(painted(&h, "5 held until earlier work settles"), shows_held);
        assert_eq!(
            painted(&h, "Credits are held until earlier operations settle."),
            !shows_held,
            "the held notice is needed only when there is no held line: available={available:?}, stale={stale}, held={held}"
        );
        assert_eq!(scenario::rect_of("dialog:report:account_panel_notice").is_some(), !shows_held);
    }
}

#[test]
fn zero_balance_mentions_chat_only_when_available() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(0);
    view.chat_available = true;
    let (mut h, view, _) = harness(view, 800.0);
    open_panel(&mut h);
    let chat = "No credits are available for billed tools. Chat still works.";
    let neutral = "No credits are available for new billed operations.";
    assert!(painted(&h, chat));
    assert!(!painted(&h, neutral));
    set_view(&mut h, &view, |view| view.chat_available = false);
    assert!(!painted(&h, chat), "a fresh zero cannot promise Chat while it is unavailable");
    assert!(painted(&h, neutral));
}

#[test]
fn hebrew_account_button_has_a_reading_order_name() {
    let (mut h, _, _) = harness(AccountView::signed_out(), 800.0);
    h.app.preferences.language = "he".into();
    tick(&mut h, 3);
    let label = Locale::for_language("he").reading("account.a11y_signed_out");
    let [x, y] = h.widget(label).expect("the button exposes the reading-order Hebrew name");
    assert!(scenario::rect_of("titlebar:account").unwrap().contains(egui::pos2(x as f32, y as f32)));
}

#[test]
fn hebrew_panel_places_the_mark_to_the_right_of_the_email() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.account_email = Some("name@example.com".into());
    let (mut h, _, _) = harness(view, 800.0);
    h.app.preferences.language = "he".into();
    tick(&mut h, 3);
    open_panel(&mut h);
    let email = painted_rect(&h, "name@example.com").expect("the signed-in panel paints the email");
    let mark = h
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Circle(circle) if circle.radius == Tokens::get().space_24 / 2.0 && (circle.center.y - email.center().y).abs() < 24.0 => {
                Some(circle.center)
            }
            _ => None,
        })
        .expect("the signed-in panel paints the account mark");
    assert!(mark.x > email.right(), "the Hebrew mark {mark:?} is to the right of the email {email:?}");
}

#[test]
fn chinese_balance_paints_the_label_before_the_number() {
    let mut view = AccountView::signed_out();
    view.signed_in = true;
    view.sign_in_visible = false;
    view.available = Some(128);
    let (mut h, _, _) = harness(view, 800.0);
    h.app.preferences.language = "zh".into();
    tick(&mut h, 3);
    open_panel(&mut h);
    let label = painted_rect(&h, "可用点数：").expect("the balance paints the label in the Chinese catalog pattern");
    let number = h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(drawn) if drawn.galley.text() == "128" && drawn.pos.y >= label.top() - Tokens::get().space_8 => Some(drawn.pos),
        _ => None,
    });
    assert!(number.is_some_and(|number| label.right() <= number.x), "the label precedes the balance on its row");
    assert!(h.widget("可用点数：128").is_some(), "the accessible balance matches the catalog pattern");
}

#[test]
fn stale_credits_offer_refresh() {
    let (mut h, view, calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.credits_stale = true;
        view.credits_at = Some(Timestamp(
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),
        ));
        view.tool_blocked = None;
    });
    open_panel(&mut h);
    assert!(h.widget("128 available").is_some(), "a stale snapshot keeps its last known value");
    assert!(painted(&h, "Not updated · Last checked just now"), "a stale snapshot says when it was last checked");
    click(&mut h, "account:refresh_credits");
    tick(&mut h, 1);
    assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened", "refresh_credits"], "Refresh asks the host for fresh credits");
}

#[test]
fn no_own_model_row() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1600.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.own_model_label = Some("Own model: local".into());
        view.tool_blocked = None;
    });
    open_panel(&mut h);
    assert!(h.widget("Your own model").is_none(), "the panel has no own-model section");
    assert!(h.widget("Own model: local").is_none(), "the panel does not show the own-model label");
}

/// A waiting device sign-in. The shown address carries the code when `code_in_page`.
fn waiting_view(code_in_page: bool) -> AccountView {
    let expires_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
        .saturating_add(272);
    waiting_view_at(code_in_page, Timestamp(expires_at))
}

fn waiting_view_at(code_in_page: bool, expires_at: Timestamp) -> AccountView {
    let mut view = AccountView::signed_out();
    view.sign_in_state = SignInState::Waiting;
    view.sign_in_prompt = Some(DeviceCode {
        user_code: "ABCD-1234".into(),
        verification_uri: "https://intcad.example/device".into(),
        verification_uri_complete: code_in_page.then(|| "https://intcad.example/device?user_code=ABCD-1234".into()),
        expires_at,
    });
    view
}

#[test]
fn waiting_controls_keep_a_group_gap() {
    for code_in_page in [false, true] {
        let (mut h, _view, _calls) = harness(waiting_view(code_in_page), 800.0);
        open_panel(&mut h);
        let space = Tokens::get().space_8;
        let browser = scenario::rect_of("account:sign_in_browser").expect("the waiting panel offers Open sign-in page");
        let cancel = scenario::rect_of("account:sign_in_cancel").expect("the waiting panel offers Cancel");
        assert!(
            cancel.left() - browser.right() >= space - 1.0,
            "Open sign-in page and Cancel are {space_8} px apart (code_in_page={code_in_page}): {browser:?} {cancel:?}",
            space_8 = space
        );
        let instruction_text = if code_in_page {
            "Your browser shows this code. Check that it matches, then confirm there."
        } else {
            "Enter this code on the page"
        };
        let instruction = painted_rect(&h, instruction_text).expect("the waiting panel states the instruction");
        let code = painted_rect(&h, "ABCD-1234").expect("the waiting panel shows the code");
        assert!(
            code.top() - instruction.bottom() >= space - 1.0,
            "the instruction and the code are {space_8} px apart (code_in_page={code_in_page}): {instruction:?} {code:?}",
            space_8 = space
        );
        let countdown = painted_rect(&h, "Code expires in").expect("the waiting panel states the expiry");
        assert!(
            countdown.top() - code.bottom() >= space - 1.0,
            "the code and the countdown are {space_8} px apart (code_in_page={code_in_page}): {code:?} {countdown:?}",
            space_8 = space
        );
        assert!(
            browser.top() - countdown.bottom() >= space - 1.0,
            "the countdown and the actions are {space_8} px apart (code_in_page={code_in_page}): {countdown:?} {browser:?}",
            space_8 = space
        );
    }
}

#[test]
fn waiting_asks_to_compare_when_the_page_carries_the_code() {
    let (mut h, _view, _calls) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    assert!(painted(&h, "ABCD-1234"), "the code stays visible for comparison");
    assert!(
        painted(&h, "Your browser shows this code. Check that it matches, then confirm there."),
        "the panel asks the person to compare the code with the page"
    );
    assert!(painted(&h, "Use another device or browser"), "the manual fallback is a disclosure");
    assert!(
        scenario::handle_at("account:sign_in_browser:copy").is_none(),
        "Copy code is not offered beside a code the page already carries"
    );
    click(&mut h, "account:sign_in_browser:manual");
    tick(&mut h, 2);
    let copy = scenario::rect_of("account:sign_in_browser:copy").expect("the disclosure offers Copy code");
    let address = painted_rect(&h, "https://intcad.example/device").expect("the disclosure shows the page address");
    assert!(painted(&h, "Page address"), "the address is named");
    assert!(copy.top() >= address.bottom(), "Copy code sits inside the disclosure, below the address: {copy:?} {address:?}");
}

#[test]
fn a_new_attempt_closes_the_manual_disclosure() {
    let (mut h, view, _calls) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    click(&mut h, "account:sign_in_browser:manual");
    tick(&mut h, 2);
    assert!(scenario::handle_at("account:sign_in_browser:copy").is_some(), "the disclosure opened");
    set_view(&mut h, &view, |view| {
        view.sign_in_prompt = Some(DeviceCode {
            user_code: "EFGH-5678".into(),
            verification_uri: "https://intcad.example/device".into(),
            verification_uri_complete: Some("https://intcad.example/device?user_code=EFGH-5678".into()),
            expires_at: Timestamp(u64::MAX),
        });
    });
    assert!(painted(&h, "EFGH-5678"), "the replacement code is shown");
    assert!(
        scenario::handle_at("account:sign_in_browser:copy").is_none(),
        "a new attempt starts with the manual disclosure closed"
    );
}

#[test]
fn waiting_asks_to_enter_the_code_otherwise() {
    let (mut h, _view, _calls) = harness(waiting_view(false), 800.0);
    open_panel(&mut h);
    assert!(painted(&h, "Enter this code on the page"), "the panel asks the person to type the code");
    assert!(
        !painted(&h, "Your browser shows this code. Check that it matches, then confirm there."),
        "the compare wording belongs to a code-carrying page only"
    );
    let code = painted_rect(&h, "ABCD-1234").expect("the code stays visible");
    let copy = scenario::rect_of("account:sign_in_browser:copy").expect("the copy fallback sits beside the code");
    assert!(copy.left() >= code.right(), "Copy code is beside the code: {copy:?} {code:?}");
    assert!(
        (copy.center().y - code.center().y).abs() <= Tokens::get().control_height / 2.0,
        "Copy code shares the code's row: {copy:?} {code:?}"
    );
}

#[test]
fn waiting_browser_action_reads_open_page_again_after_an_open() {
    let (mut h, view, _calls) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    assert!(h.widget("Open sign-in page").is_some(), "a page that has not opened yet says Open sign-in page");
    assert!(h.widget("Open page again").is_none());
    assert!(scenario::handle_at("account:sign_in_browser").is_some(), "the stable browser handle is kept");

    set_view(&mut h, &view, |view| view.sign_in_browser_opened = true);
    assert!(h.widget("Open page again").is_some(), "an opened attempt offers Open page again");
    assert!(h.widget("Open sign-in page").is_none());
    assert!(scenario::handle_at("account:sign_in_browser").is_some(), "the stable browser handle stays");
}

#[test]
fn a_switch_attempt_asks_to_sign_out_on_the_page_first() {
    let hint = "If the page signs you in as the same account, sign out on that page first.";
    let mut view = waiting_view(true);
    view.switch_account_pending = true;
    let (mut h, _, _) = harness(view, 800.0);
    open_panel(&mut h);
    assert!(painted(&h, hint), "a switch attempt warns about the browser's provider session");

    let (mut h, _, _) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    assert!(!painted(&h, hint), "a plain attempt shows no switch hint");
}

#[test]
fn waiting_instructions_and_code_are_accessible() {
    for (code_in_page, instruction) in [
        (true, "Your browser shows this code. Check that it matches, then confirm there."),
        (false, "Enter this code on the page"),
    ] {
        let mut view = waiting_view(code_in_page);
        view.switch_account_pending = true;
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        let instruction = h.widget(instruction).expect("waiting instruction has a semantic label");
        let hint = h.widget("If the page signs you in as the same account, sign out on that page first.").expect("switch hint has a label");
        let code = h.widget("ABCD-1234").expect("the code is exposed as a separate value");
        assert!(instruction[1] < hint[1] && hint[1] < code[1]);
    }
}

/// Move a view into the signed-in state the panel shows after a completed sign-in.
fn signed_in(view: &mut AccountView) {
    view.signed_in = true;
    view.sign_in_visible = false;
    view.account_email = Some("name@example.com".into());
    view.available = Some(128);
    view.tool_blocked = None;
}

#[test]
fn steps_follow_the_sign_in_state() {
    for (state, step, name) in [(SignInState::Starting, 1, "Browser"), (SignInState::Waiting, 2, "Confirm")] {
        let mut view = waiting_view(true);
        view.sign_in_state = state;
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        let label = format!("Sign-in steps: step {step} of 3, {name}");
        let at = h.widget(&label).unwrap_or_else(|| panic!("the {state:?} panel exposes {label:?}"));
        let y = at[1] as f32;
        assert_eq!(painted_color_near(&h, name, y), Some(Tokens::get().text), "the current step {name:?} uses the stronger ink");
        let other = if step == 1 { "Confirm" } else { "Browser" };
        assert_eq!(
            painted_color_near(&h, other, y),
            Some(Tokens::get().text_dim),
            "the step that is not current stays dim"
        );
    }

    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, signed_in);
    let at = h.widget("Sign-in steps: step 3 of 3, Done").expect("a completed sign-in marks the Done step");
    assert_eq!(
        painted_color_near(&h, "Done", at[1] as f32),
        Some(Tokens::get().text),
        "Done is the current step"
    );
}

#[test]
fn waiting_panel_shows_a_countdown_in_monospace() {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let (mut h, _, _) = harness(waiting_view_at(true, Timestamp(now + 272)), 800.0);
    open_panel(&mut h);
    assert!(painted(&h, "Code expires in"), "the waiting panel states when the code expires");
    let painted_time = h.shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Text(drawn)
            if drawn.galley.job.sections.iter().any(|section| section.format.font_id.family == egui::FontFamily::Monospace)
                && drawn.galley.text().split_once(':').is_some_and(|(minutes, seconds)| {
                    !minutes.is_empty()
                        && seconds.len() == 2
                        && minutes.chars().all(|c| c.is_ascii_digit())
                        && seconds.chars().all(|c| c.is_ascii_digit())
                }) =>
        {
            Some(drawn.galley.text().to_string())
        }
        _ => None,
    });
    assert!(painted_time.is_some(), "the time left is painted as m:ss in the theme's monospace family");
}

#[test]
fn success_names_the_email() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, signed_in);
    let success = "Signed in as name@example.com";
    assert!(painted(&h, success), "the panel confirms who signed in");
    assert_eq!(painted_color(&h, success), Some(Tokens::get().form_success), "the confirmation uses the success ink");
    assert!(h.widget(success).is_some(), "the confirmation is exposed to accessibility");
}

#[test]
fn a_switch_that_returns_the_same_account_says_still() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, |view| {
        signed_in(view);
        view.same_account_returned = true;
    });
    assert!(painted(&h, "Still signed in as name@example.com"), "a switch that returns the same account says so");
}

#[test]
fn a_switch_that_returns_the_same_account_can_confirm_without_an_email() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, |view| {
        signed_in(view);
        view.same_account_returned = true;
        view.account_email = None;
    });
    assert!(h.widget("Still signed in to the same account.").is_some());
    set_view(&mut h, &view, |view| view.account_email = Some("name@example.com".into()));
    assert!(h.widget("Still signed in as name@example.com").is_some());
}

#[test]
fn a_completion_on_the_escape_frame_confirms_in_status() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    signed_in(&mut view.lock().unwrap());
    h.app.account.process_actions();
    assert!(h.app.account.take_signed_in_event());
    h.call("ui.key", json!({"key": "Escape"}));
    h.frames(2);
    assert!(!painted(&h, "Signed in as name@example.com"));
    assert_eq!(h.app.status.as_ref().map(|status| status.0.as_str()), Some("Signed in to your Intcad account."));
}

#[test]
fn a_completion_with_the_panel_closed_confirms_in_status_without_the_email() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    set_view(&mut h, &view, signed_in);
    assert_eq!(h.app.status.as_ref().map(|status| status.0.as_str()), Some("Signed in to your Intcad account."));
    open_panel(&mut h);
    assert!(!painted(&h, "Signed in as name@example.com"), "the status already confirmed the completed attempt");
}

#[test]
fn a_panel_opened_on_the_completion_frame_shows_done_after_sizing() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    tick(&mut h, 3);
    let pos = scenario::handle_at("titlebar:account").unwrap();
    let pointer = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame_with(vec![egui::Event::PointerMoved(pos), pointer(true)]);
    signed_in(&mut view.lock().unwrap());
    h.app.account.process_actions();
    h.frame_with(vec![pointer(false)]);
    h.frames(2);
    assert!(h.widget("Sign-in steps: step 3 of 3, Done").is_some(), "the first usable panel shows Done");
    assert!(h.widget("Signed in as name@example.com").is_some());
    assert!(h.app.status.is_none(), "the panel confirms the sign-in without a status message");
}

#[test]
fn issue_report_capture_closes_the_account_panel() {
    let (mut h, _, _) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    assert!(painted(&h, "ABCD-1234"));
    let popup = egui::Id::new("titlebar:account").with("popup");
    assert!(egui::Popup::is_id_open(&h.ctx, popup));
    solidcraft_ui_egui::issue_report::begin(&mut h.app, &h.ctx, None, None);
    assert!(!egui::Popup::is_id_open(&h.ctx, popup), "the report closes the popup before requesting the screenshot");
    h.frames(3);
    assert!(!painted(&h, "ABCD-1234"), "the account code cannot appear in the report capture");
}

#[test]
fn control_screenshot_is_refused_while_the_account_panel_is_open() {
    let (mut h, _, _) = harness(waiting_view(true), 800.0);
    let send = install_control(&mut h);
    open_panel(&mut h);
    click(&mut h, "account:sign_in_browser:manual");
    assert!(painted(&h, "https://intcad.example/device"));
    let (request, reply) = solidcraft_ui_egui::control::ControlRequest::trusted_control("ui.screenshot", json!({}));
    send.send(request).unwrap();
    h.frame();
    assert_account_capture_refusal(&reply.try_recv().expect("an open account panel refuses the capture immediately"));
    assert!(painted(&h, "ABCD-1234") && painted(&h, "https://intcad.example/device"));
}

fn install_control(h: &mut Harness) -> std::sync::mpsc::Sender<solidcraft_ui_egui::control::ControlRequest> {
    let (send, recv) = std::sync::mpsc::channel();
    let app = std::mem::replace(&mut h.app, solidcraft_ui_egui::SolveApp::new(Default::default(), Default::default()));
    h.app = app.with_control(recv);
    send
}

fn assert_account_capture_refusal(reply: &serde_json::Value) {
    assert_eq!(reply["ok"], false);
    assert!(reply["error"].as_str().is_some_and(|error| error.contains("account panel is in use")));
    assert!(reply.get("result").is_none(), "the control client did not receive a capture");
}

fn screenshot_frame(token: u64) -> egui::Event {
    egui::Event::Screenshot {
        viewport_id: egui::ViewportId::ROOT,
        user_data: egui::UserData::new(token),
        image: Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::WHITE)),
    }
}

#[test]
fn control_screenshot_still_saves_when_the_account_panel_is_closed() {
    let (mut h, _, _) = harness(AccountView::signed_out(), 800.0);
    let send = install_control(&mut h);
    let path = h.dir.join("control-capture.png");
    let (request, reply) = solidcraft_ui_egui::control::ControlRequest::trusted_control("ui.screenshot", json!({"path": path}));
    send.send(request).unwrap();
    h.frame();
    h.frame_with(vec![screenshot_frame(1)]);
    assert_eq!(reply.try_recv().unwrap()["ok"], true);
    assert!(path.is_file());
}

#[test]
fn synthetic_open_cannot_interrupt_a_pending_control_capture() {
    for origin in [
        "titlebar:account",
        "agent_chat:sign_in",
        "review:sign_in",
        "agent_chat:show_sign_in",
        "review:show_sign_in",
        "agent_chat:account",
        "review:show_account",
    ] {
        let mut view = if origin == "titlebar:account" || origin.ends_with(":show_sign_in") {
            waiting_view(true)
        } else {
            AccountView::signed_out()
        };
        if matches!(origin, "agent_chat:account" | "review:show_account") {
            view.signed_in = true;
            view.sign_in_visible = false;
            view.tool_blocked = Some(RefusalCode::VersionUnsupported);
        }
        let (mut h, _, calls) = harness(view, 1400.0);
        if origin.starts_with("agent_chat:") {
            open_chat(&mut h);
        } else if origin.starts_with("review:") {
            open_review(&mut h);
        } else {
            tick(&mut h, 3);
        }
        let send = install_control(&mut h);
        let path = h.dir.join("synthetic-open-capture.png");
        let (request, reply) = solidcraft_ui_egui::control::ControlRequest::trusted_control("ui.screenshot", json!({"path": path}));
        send.send(request).unwrap();
        h.frame();
        click(&mut h, origin);
        tick(&mut h, 2);
        h.frames(2);
        assert!(scenario::handles("account:").is_empty(), "{origin}: synthetic open cannot show the account panel during a capture");
        assert!(!painted(&h, "ABCD-1234"));
        assert!(calls.lock().unwrap().is_empty(), "{origin}: the ignored activation must not queue a sign-in or panel-open action");
        assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)), "{origin}: the pending capture was not refused");
        h.frame_with(vec![screenshot_frame(1)]);
        assert_eq!(reply.try_recv().unwrap()["ok"], true);
        assert!(path.is_file());
    }
}

#[test]
fn capture_accepted_before_a_deferred_synthetic_open_can_still_finish() {
    use solidcraft_ui_egui::control::{ControlRequest, Outcome, handle};

    let (mut h, _, _) = harness(waiting_view(true), 1400.0);
    open_chat(&mut h);
    let send = install_control(&mut h);
    let pos = scenario::handle_at("agent_chat:show_sign_in").unwrap();
    let (mut click, _) = ControlRequest::trusted_gui("ui.click", json!({"x": pos.x, "y": pos.y}));
    assert!(matches!(handle(&mut h.app, &h.ctx, &mut click), Outcome::Done(value) if value["ok"] == true));
    h.frames(3); // Consume the synthetic move, press and release; Chat opens the panel on the next paint.
    assert!(scenario::handles("account:").is_empty());

    let path = h.dir.join("capture-before-deferred-open.png");
    let (request, reply) = ControlRequest::trusted_control("ui.screenshot", json!({"path": path}));
    send.send(request).unwrap();
    h.frame();
    assert!(scenario::handles("account:").is_empty(), "the deferred synthetic request cannot paint over the newly pending capture");
    h.frame_with(vec![screenshot_frame(1)]);
    assert_eq!(reply.try_recv().unwrap()["ok"], true);
    assert!(path.is_file());
}

#[test]
fn local_account_opens_cancel_overlapping_control_captures_and_discard_frames() {
    for origin in ["titlebar:account", "agent_chat:show_sign_in", "review:sign_in"] {
        let waiting = origin != "review:sign_in";
        let view = if waiting { waiting_view(true) } else { AccountView::signed_out() };
        let (mut h, _, calls) = harness(view, 1400.0);
        match origin {
            "agent_chat:show_sign_in" => open_chat(&mut h),
            "review:sign_in" => open_review(&mut h),
            _ => tick(&mut h, 3),
        }
        let send = install_control(&mut h);
        let path = h.dir.join("cancelled-account-capture.png");
        let queue = |params| {
            let (request, reply) = solidcraft_ui_egui::control::ControlRequest::trusted_control("ui.screenshot", params);
            send.send(request).unwrap();
            reply
        };
        let first = queue(json!({"path": path}));
        let second = queue(json!({}));
        h.frame();
        for reply in [&first, &second] {
            assert!(matches!(reply.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)), "both captures are pending");
        }
        let pos = scenario::handle_at(origin).expect("the local entry button is shown");
        let pointer = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        h.frame_with(vec![egui::Event::PointerMoved(pos), pointer(true)]);
        // A frame may arrive in the same pass as the local click, or after cancellation.
        h.frame_with(vec![pointer(false), screenshot_frame(1)]);
        h.frame_with(vec![screenshot_frame(2)]);
        tick(&mut h, 3);
        h.frames(2);
        for reply in [&first, &second] {
            assert_account_capture_refusal(&reply.try_recv().expect("the local open refused the pending capture"));
            assert!(reply.try_recv().is_err(), "a cancelled capture cannot send another reply");
        }
        assert!(!path.exists(), "an already-issued window frame was not saved");
        assert!(scenario::handle_at("account:sign_in_cancel").is_some(), "{origin} opens the usable panel");
        if waiting {
            assert!(painted(&h, "ABCD-1234") && scenario::handle_at("account:sign_in_browser").is_some());
        }
        click(&mut h, "account:sign_in_cancel");
        tick(&mut h, 2);
        assert!(calls.lock().unwrap().contains(&"cancel_sign_in"));
    }
}

#[test]
fn a_failure_before_a_challenge_keeps_the_browser_step_current() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, |view| view.sign_in_state = SignInState::Failed);
    assert!(h.widget("Sign-in steps: step 1 of 3, Browser").is_some());
}

#[test]
fn failure_and_expiry_after_a_challenge_keep_the_confirm_step_current() {
    for sign_in_state in [SignInState::Failed, SignInState::Expired] {
        let view = AccountView { sign_in_state, sign_in_challenge_received: true, ..AccountView::signed_out() };
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        assert!(h.widget("Sign-in steps: step 2 of 3, Confirm").is_some());
    }
}

#[test]
fn manual_sign_in_discloses_only_the_sanitized_base_address() {
    for complete in ["https://intcad.example/verify/ABCD-1234", "https://intcad.example/verify?user_code=ABCD-1234"] {
        let mut view = waiting_view(true);
        let prompt = view.sign_in_prompt.as_mut().unwrap();
        prompt.verification_uri = "https://intcad.example/manual?source=private#fragment".into();
        prompt.verification_uri_complete = Some(complete.into());
        let (mut h, _, _) = harness(view, 800.0);
        open_panel(&mut h);
        click(&mut h, "account:sign_in_browser:manual");
        assert!(painted(&h, "https://intcad.example/manual"));
        assert!(!painted(&h, "https://intcad.example/verify/ABCD-1234"));
        assert!(!painted(&h, "https://intcad.example/verify"));
        let pos = scenario::handle_at("account:sign_in_browser:copy").unwrap();
        let pointer = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        h.frame_with(vec![egui::Event::PointerMoved(pos), pointer(true)]);
        h.frame_with(vec![pointer(false)]);
        assert!(h.output.commands.contains(&egui::OutputCommand::CopyText("ABCD-1234".into())));
    }
}

#[test]
fn rtl_signed_out_explanation_wraps_the_first_words_onto_the_first_line() {
    for (locale, opening) in [("ar", "تحتاج"), ("he", "צ׳אט")] {
        let (mut h, _, _) = harness(AccountView::signed_out(), 800.0);
        h.app.preferences.language = locale.into();
        tick(&mut h, 3);
        open_panel(&mut h);
        let galley = h.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(drawn) if drawn.galley.text().contains(opening) && drawn.galley.text().contains("Intcad") => Some(&drawn.galley),
            _ => None,
        }).expect("the account explanation was painted");
        assert!(galley.rows.len() > 1);
        assert!(galley.rows[0].text().contains(opening), "{locale}: the explanation starts on the first line");
    }
}

#[test]
fn rtl_account_reasons_and_guides_keep_their_reading_order() {
    fn assert_first_line(h: &Harness, locale: Locale, id: &str) {
        let reading = locale.reading(id);
        let mut words = reading.split_whitespace().map(|word| word.trim_matches(|ch: char| !ch.is_alphanumeric()));
        let first = words.next().unwrap();
        let last = words.last().unwrap();
        let galley = h.shapes.iter().find_map(|shape| match &shape.shape {
            egui::Shape::Text(drawn) if drawn.galley.text().contains(first) && drawn.galley.text().contains(last) => Some(&drawn.galley),
            _ => None,
        }).expect("the account paragraph was painted");
        assert!(galley.rows[0].text().contains(first), "{}: {id} starts on the first line", locale.name());
    }

    for language in ["ar", "he"] {
        let locale = Locale::for_language(language);
        let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
        h.app.preferences.language = language.into();
        tick(&mut h, 3);
        open_panel(&mut h);
        set_view(&mut h, &view, |view| {
            view.sign_in_state = SignInState::Failed;
            view.sign_in_error = Some(RefusalCode::AuthUnavailable);
        });
        assert_first_line(&h, locale, "account.reason_auth_unavailable");
        set_view(&mut h, &view, |view| {
            *view = waiting_view(true);
            view.switch_account_pending = true;
        });
        assert_first_line(&h, locale, "account.switch_same_account_hint");
        set_view(&mut h, &view, |view| {
            *view = AccountView::signed_out();
            signed_in(view);
            view.available = Some(0);
            view.chat_available = true;
            view.tool_blocked = Some(RefusalCode::UnsafeToStart);
        });
        assert_first_line(&h, locale, "account.zero_credits_chat");
        assert_first_line(&h, locale, "account.reason_unsafe_to_start");
        click(&mut h, "account:delete_account");
        assert_first_line(&h, locale, "account.delete_request_safety");
    }
}

#[test]
fn titlebar_keyboard_sign_in_keeps_focus_in_the_panel_as_states_change() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    tick(&mut h, 3);
    h.ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("titlebar:account")));
    h.call("ui.key", json!({"key": "Enter"}));
    tick(&mut h, 2);
    let assert_focus = |h: &Harness, handle| {
        let rect = scenario::rect_of(handle).expect("the panel offers the expected control");
        let focused = h.ctx.memory(|memory| memory.focused()).and_then(|id| h.ctx.read_response(id));
        let focused = focused.map(|response| (response.id, response.rect));
        assert_eq!(focused.map(|(_, rect)| rect), Some(rect), "focus is on {handle} in {:?}: {focused:?}", h.app.account.view().sign_in_state);
    };
    assert_focus(&h, "account:sign_in");
    for end in [SignInState::Failed, SignInState::Waiting] {
        h.call("ui.key", json!({"key": "Space"}));
        tick(&mut h, 1);
        h.frames(2);
        assert_eq!(h.app.account.view().sign_in_state, SignInState::Starting);
        assert_focus(&h, "account:sign_in_cancel");
        set_view(&mut h, &view, |view| {
            *view = if end == SignInState::Waiting { waiting_view(true) } else { AccountView { sign_in_state: end, ..AccountView::signed_out() } };
        });
        h.frames(2);
        assert_focus(&h, if end == SignInState::Waiting { "account:sign_in_cancel" } else { "account:sign_in" });
    }
    set_view(&mut h, &view, signed_in);
    h.frames(2);
    assert_focus(&h, "account:switch_account");
}

#[test]
fn account_state_changes_do_not_take_focus_from_the_titlebar() {
    let (mut h, view, _) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    let titlebar = egui::Id::new("titlebar:account");
    h.ctx.memory_mut(|memory| memory.request_focus(titlebar));
    set_view(&mut h, &view, |view| *view = AccountView { sign_in_state: SignInState::Failed, ..AccountView::signed_out() });
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(titlebar));
}

#[test]
fn account_recovery_transition_keeps_focus_on_the_surviving_sign_out_button() {
    let view = AccountView { sign_in_state: SignInState::Recovering, ..AccountView::signed_out() };
    let (mut h, view, _) = harness(view, 800.0);
    open_panel(&mut h);
    let sign_out = focus_button(&mut h, scenario::rect_of("account:sign_out").unwrap());
    set_view(&mut h, &view, |view| view.sign_in_state = SignInState::PendingVerification);
    h.frames(2);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(sign_out), "Sign out survives the recovery-state change");
}

#[test]
fn opening_a_panel_without_controls_does_not_take_focus_back_later() {
    let view = AccountView { sign_out_pending: true, ..AccountView::unavailable() };
    let (mut h, view, _) = harness(view, 1400.0);
    open_review(&mut h);
    h.ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("titlebar:account")));
    h.call("ui.key", json!({"key": "Enter"}));
    tick(&mut h, 2);
    assert!(egui::Popup::is_id_open(&h.ctx, egui::Id::new("titlebar:account").with("popup")));
    assert!(scenario::handles("account:").is_empty(), "the cleanup view has no available control yet");
    let outside = focus_button(&mut h, scenario::rect_of("review:run").unwrap());
    set_view(&mut h, &view, |view| *view = AccountView::signed_out());
    h.frames(2);
    assert!(scenario::handle_at("account:sign_in").is_some());
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(outside), "the deferred opening can no longer steal focus");
}

#[test]
fn focused_primary_retry_button_paints_a_distinct_focus_ring() {
    let view = AccountView { sign_in_state: SignInState::Failed, ..AccountView::signed_out() };
    let (mut h, _, _) = harness(view, 800.0);
    open_panel(&mut h);
    let retry = scenario::rect_of("account:sign_in").unwrap();
    assert!(primary_focus_ring(&h.shapes, retry).is_none(), "an unfocused primary button has no focus ring");
    focus_button(&mut h, retry);
    h.frames(2);
    let ring = primary_focus_ring(&h.shapes, retry).expect("a focused primary button has a visible stroke outside its fill");
    assert_ne!(ring, Tokens::get().dialog_body);
}

fn primary_focus_ring(shapes: &[egui::epaint::ClippedShape], button: egui::Rect) -> Option<egui::Color32> {
    shapes.iter().find_map(|shape| match &shape.shape {
        egui::Shape::Rect(rect)
            if rect.rect.contains_rect(button.expand(1.0))
                && button.expand(Tokens::get().space_8).contains_rect(rect.rect)
                && rect.stroke.width > 0.0
                && rect.fill == egui::Color32::TRANSPARENT =>
        {
            Some(rect.stroke.color)
        }
        _ => None,
    })
}

#[test]
fn primary_focus_ring_has_three_to_one_surface_contrast_in_every_bundled_theme() {
    use solidcraft_ui_egui::{theme, theme_files, ui_kit};

    let luminance = |color: egui::Color32| {
        let rgba = egui::Rgba::from(color);
        0.2126 * rgba.r() + 0.7152 * rgba.g() + 0.0722 * rgba.b()
    };
    let palettes = theme_files::builtin();
    assert!(!palettes.is_empty());
    let base = [("Light", false, None), ("Dark", true, None)];
    let bundled = palettes.iter().map(|palette| {
        let dark = palette.base.is_dark();
        (palette.name.as_str(), dark, Some(theme::Custom { dark, tokens: theme_files::resolve(palette) }))
    });
    for (palette, dark, custom) in base.into_iter().chain(bundled) {
        // Draw the actual shared widget with the settled palette, without window theme fades.
        let ctx = egui::Context::default();
        theme::set_dark(dark);
        theme::set_custom(custom);
        theme::apply(&ctx);
        let mut rect = egui::Rect::NOTHING;
        let mut draw = |ui: &mut egui::Ui| {
            let button = ui_kit::button(ui, "Primary", ui_kit::Button::Primary);
            button.request_focus();
            rect = button.rect;
        };
        let mut first = ctx.run_ui(egui::RawInput { focused: true, ..Default::default() }, &mut draw);
        first.textures_delta.clear();
        let mut output = ctx.run_ui(egui::RawInput { focused: true, ..Default::default() }, &mut draw);
        output.textures_delta.clear();
        let ring = primary_focus_ring(&output.shapes, rect).unwrap_or_else(|| panic!("{palette} has a focused primary stroke"));
        let t = Tokens::get();
        // Surface::Toast uses the panel fill.
        for (name, surface) in [("dialog body", t.dialog_body), ("dialog footer", t.dialog_footer), ("panel", t.panel), ("toast", t.panel)] {
            let (ink, surround) = (luminance(ring), luminance(surface));
            let ratio = (ink.max(surround) + 0.05) / (ink.min(surround) + 0.05);
            assert!(ratio >= 3.0, "{palette}: ring contrast on {name} is {ratio:.2}:1");
        }
    }
}

#[test]
fn handing_focus_to_retry_requests_a_repaint_without_another_input() {
    let view = AccountView { sign_in_state: SignInState::Starting, ..AccountView::signed_out() };
    let (mut h, view, _) = harness(view, 800.0);
    open_panel(&mut h);
    focus_button(&mut h, scenario::rect_of("account:sign_in_cancel").unwrap());
    h.frames(3);

    view.lock().unwrap().sign_in_state = SignInState::Failed;
    h.app.account.process_actions();
    h.frame();
    let retry = scenario::rect_of("account:sign_in").expect("Retry replaced Cancel");
    let focused = h.ctx.memory(|memory| memory.focused()).and_then(|id| h.ctx.read_response(id));
    // The panel selects focus after laying out the button, so it needs one more paint.
    assert!(focused.is_some());
    assert!(h.ctx.has_requested_repaint(), "the focus hand-off schedules another frame");
    h.frame();
    assert!(
        h.ctx.repaint_causes().iter().any(|cause| std::path::Path::new(cause.file).ends_with("account/panel.rs")),
        "the focus hand-off itself requests the repaint"
    );
    assert!(primary_focus_ring(&h.shapes, retry).is_some(), "the next frame draws the Retry focus ring without input");
}

#[test]
fn retry_waits_until_the_port_reports_expiry() {
    let (mut h, view, calls) = harness(waiting_view_at(true, Timestamp(0)), 800.0);
    open_panel(&mut h);
    assert!(scenario::handle_at("account:sign_in").is_none(), "the worker is still waiting and would refuse retry");
    set_view(&mut h, &view, |view| {
        view.sign_in_state = SignInState::Expired;
        view.sign_in_prompt = None;
    });
    click(&mut h, "account:sign_in");
    tick(&mut h, 2);
    assert!(calls.lock().unwrap().contains(&"retry_sign_in"));
    assert_eq!(h.app.account.view().sign_in_state, SignInState::Starting);
}

fn focus_button(h: &mut Harness, rect: egui::Rect) -> egui::Id {
    let target_node = h
        .output
        .accesskit_update
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find_map(|(id, node)| {
            let bounds = node.bounds()?;
            (node.role() == egui::accesskit::Role::Button
                && (bounds.x0 + bounds.x1) as f32 / 2.0 == rect.center().x
                && (bounds.y0 + bounds.y1) as f32 / 2.0 == rect.center().y)
                .then_some(*id)
        })
        .expect("the button has an accessibility node");
    h.frame_with(vec![egui::Event::AccessKitActionRequest(egui::accesskit::ActionRequest {
        action: egui::accesskit::Action::Focus,
        target_node,
        target_tree: egui::accesskit::TreeId::ROOT,
        data: None,
    })]);
    let id = h.ctx.memory(|memory| memory.focused()).expect("the button is focused");
    assert_eq!(h.ctx.read_response(id).unwrap().rect, rect);
    id
}

#[test]
fn holding_enter_does_not_reopen_the_browser() {
    let (mut h, _, calls) = harness(waiting_view(true), 800.0);
    open_panel(&mut h);
    focus_button(&mut h, scenario::rect_of("account:sign_in_browser").unwrap());
    let press = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    };
    h.frame_with(vec![press.clone()]);
    h.app.account.process_actions();
    h.frame_with(vec![press]); // A second key-down with no intervening release is auto-repeat.
    h.app.account.process_actions();
    assert_eq!(calls.lock().unwrap().iter().filter(|&&call| call == "open_sign_in_browser").count(), 1);
}

#[test]
fn contextual_keyboard_open_transfers_and_restores_focus() {
    for (context, open) in [("agent_chat", open_chat as fn(&mut Harness)), ("review", open_review)] {
        for pending in [false, true] {
            let view = if pending { waiting_view(true) } else { AccountView::signed_out() };
            let (mut h, view, _) = harness(view, 1400.0);
            open(&mut h);
            let action = if pending { "show_sign_in" } else { "sign_in" };
            let origin = scenario::rect_of(&format!("{context}:{action}")).expect("the contextual button is shown");
            let focused = |h: &Harness| h.ctx.memory(|memory| memory.focused()).and_then(|id| h.ctx.read_response(id));
            let origin_id = focus_button(&mut h, origin);
            h.call("ui.key", json!({"key": "Enter"}));
            for _ in 0..3 {
                tick(&mut h, 1);
            }
            let control = if pending { "account:sign_in_browser" } else { "account:sign_in_cancel" };
            let rect = scenario::rect_of(control).unwrap_or_else(|| panic!("{context}:{action} opens the panel with {control}"));
            assert!(focused(&h).is_some_and(|response| response.rect == rect), "{context}:{action} transfers focus to {control}");
            if !pending {
                let starting_cancel = focused(&h).unwrap().id;
                assert_eq!(h.app.account.view().sign_in_state, SignInState::Starting);
                set_view(&mut h, &view, |view| *view = waiting_view(true));
                assert!(scenario::handle_at("account:sign_in_browser").is_some(), "the challenge's browser action appeared");
                assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(starting_cancel), "{context} keeps focus as the challenge arrives");
                h.frame(); // egui reads interaction rectangles from the previous pass.
                let cancel = scenario::rect_of(control).expect("Cancel remains available while waiting");
                let response = focused(&h).map(|response| (response.id, response.rect));
                assert_eq!(response, Some((starting_cancel, cancel)), "{context} keeps focus on Cancel after the challenge arrives");
            }
            h.call("ui.key", json!({"key": "Escape"}));
            tick(&mut h, 2);
            assert!(scenario::handle_at(control).is_none());
            let returned = if pending { origin } else { scenario::rect_of(&format!("{context}:show_sign_in")).unwrap() };
            if pending {
                assert_eq!(focused(&h).map(|response| response.id), Some(origin_id));
            }
            assert!(focused(&h).is_some_and(|response| response.rect == returned), "Escape returns to {context}");
        }
    }
}

#[test]
fn the_success_confirmation_clears_when_the_panel_closes() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 800.0);
    open_panel(&mut h);
    set_view(&mut h, &view, signed_in);
    assert!(painted(&h, "Signed in as name@example.com"));
    h.call("ui.key", json!({"key": "Escape"}));
    tick(&mut h, 2);
    open_panel(&mut h);
    assert!(!painted(&h, "Signed in as name@example.com"), "reopening the panel does not repeat the confirmation");
    assert!(painted(&h, "name@example.com"), "the signed-in panel still names the account");
}

#[test]
fn hebrew_waiting_rows_mirror() {
    let (mut h, _, _) = harness(waiting_view(false), 800.0);
    h.app.preferences.language = "he".into();
    tick(&mut h, 3);
    open_panel(&mut h);
    let browser = scenario::rect_of("account:sign_in_browser").expect("the Hebrew panel offers the browser action");
    let cancel = scenario::rect_of("account:sign_in_cancel").expect("the Hebrew panel offers Cancel");
    let same_row = (browser.center().y - cancel.center().y).abs() < 2.0;
    if same_row {
        assert!(browser.left() >= cancel.right(), "the leading browser action is to the right of Cancel: {browser:?} {cancel:?}");
    } else {
        assert!(
            browser.right() >= cancel.right() - 1.0 && browser.left() <= cancel.left(),
            "each wrapped Hebrew row starts at the right: {browser:?} {cancel:?}"
        );
    }
    let code = painted_rect(&h, "ABCD-1234").expect("the Hebrew panel paints the code");
    let copy = scenario::rect_of("account:sign_in_browser:copy").expect("the Hebrew panel offers Copy code");
    assert!(copy.center().x < code.center().x, "Copy code is at the left of the Hebrew code row: {copy:?} {code:?}");

    let (mut h, _, _) = harness(waiting_view(true), 800.0);
    h.app.preferences.language = "he".into();
    tick(&mut h, 3);
    open_panel(&mut h);
    let browser = scenario::rect_of("account:sign_in_browser").expect("the Hebrew panel offers the browser action");
    let cancel = scenario::rect_of("account:sign_in_cancel").expect("the Hebrew panel offers Cancel");
    let same_row = (browser.center().y - cancel.center().y).abs() < 2.0;
    if same_row {
        assert!(browser.left() >= cancel.right(), "the compare row mirrors too: {browser:?} {cancel:?}");
    } else {
        assert!(
            browser.right() >= cancel.right() - 1.0 && browser.left() <= cancel.left(),
            "the wrapped compare row still starts at the right: {browser:?} {cancel:?}"
        );
    }
}

#[test]
fn recovery_failed_keeps_an_attention_entry_and_offers_only_retry_and_sign_out() {
    for width in [700.0, 800.0, 1100.0, 1600.0] {
        let view = AccountView { sign_in_state: SignInState::RecoveryFailed, ..AccountView::unavailable() };
        let (mut h, _, calls) = harness(view, width);
        tick(&mut h, 3);
        assert!(h.widget("Account: Needs attention").is_some(), "{width}: no attention entry");
        let entry = scenario::rect_of("titlebar:account").unwrap();
        assert!(entry.right() <= width - titlebar::WIDTH);
        open_panel(&mut h);
        assert!(painted(&h, "We couldn’t confirm your saved sign-in."));
        assert_eq!(scenario::handles("account:").len(), 2);
        assert!(scenario::handle_at("account:identity_retry").is_some());
        assert!(scenario::handle_at("account:sign_out").is_some());
        let (handle, action) = if width < 1000.0 { ("account:identity_retry", "refresh_status") } else { ("account:sign_out", "sign_out") };
        click(&mut h, handle);
        tick(&mut h, 2);
        assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened", action]);
    }
}

/// The secure store refused a request earlier in this run: retrying cannot help, so the panel
/// says to restart and still offers Sign out.
#[test]
fn recovery_failed_by_a_refused_store_says_to_restart_and_keeps_sign_out() {
    for language in ["en", "zh"] {
        let view = AccountView { sign_in_state: SignInState::RecoveryFailed, storage_refused: true, ..AccountView::unavailable() };
        let (mut h, _, calls) = harness(view, 1100.0);
        h.app.preferences.language = language.into();
        tick(&mut h, 3);
        assert!(scenario::handle_at("titlebar:account").is_some());
        open_panel(&mut h);
        let locale = Locale::for_language(language);
        let message = locale.reading("account.storage_unavailable");
        assert!(painted(&h, message), "{language}: the panel does not say to restart");
        assert!(!painted(&h, locale.reading("account.identity_recovery_failed")), "{language}: the generic line is replaced");
        assert!(scenario::handle_at("account:sign_out").is_some());
        click(&mut h, "account:sign_out");
        tick(&mut h, 2);
        assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened", "sign_out"]);
    }
}

#[test]
fn version_denial_keeps_upgrade_and_sign_out_instead_of_retry() {
    for state in [SignInState::RecoveryFailed, SignInState::Idle] {
        let view = AccountView {
            account_label: (state == SignInState::Idle).then(|| "acct_saved".to_owned()),
            sign_in_state: state,
            tool_blocked: Some(RefusalCode::VersionUnsupported),
            ..AccountView::unavailable()
        };
        let (mut h, _, calls) = harness(view, 700.0);
        open_panel(&mut h);
        assert!(scenario::handle_at("account:upgrade").is_some());
        assert!(scenario::handle_at("account:identity_retry").is_none());
        assert!(scenario::handle_at("account:sign_out").is_some());
        click(&mut h, "account:sign_out");
        tick(&mut h, 2);
        assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened", "sign_out"]);
    }
}

#[test]
fn recovering_controls_keep_a_group_gap() {
    let mut view = AccountView::signed_out();
    view.sign_in_visible = false;
    view.sign_in_state = SignInState::Recovering;
    let (mut h, _view, _calls) = harness(view, 800.0);
    open_panel(&mut h);
    let retry = scenario::rect_of("account:identity_retry").expect("the recovery panel offers Try again");
    let sign_out = scenario::rect_of("account:sign_out").expect("the recovery panel offers Sign out");
    let gap = sign_out.top() - retry.bottom();
    assert!(
        gap >= Tokens::get().space_8 - 1.0,
        "Try again and Sign out are {gap} px apart, less than the panel's 8 px group gap: {retry:?} {sign_out:?}"
    );
}

#[test]
fn start_page_has_no_account_controls() {
    let (mut h, _view, _calls) = harness(AccountView::signed_out(), 1400.0);
    h.app.home.open = true;
    tick(&mut h, 3);
    assert!(
        scenario::handles("account:").is_empty(),
        "the Start page shows no account controls: {:?}",
        scenario::handles("account:")
    );
}

/// The prompt row is one line: the message and its action share a row, and the message is not
/// wrapped. The old full sign-in controls published `:browser`, `:cancel` and `:copy` handles.
fn assert_one_line_prompt(h: &Harness, handle: &str, message: &str, action: &str) {
    let button = scenario::rect_of(handle).unwrap_or_else(|| panic!("`{handle}` is not on screen"));
    assert!(painted(h, message), "the prompt says {message:?}");
    let text = painted_rect(h, message).unwrap_or_else(|| panic!("{message:?} is not painted"));
    let drawn = h
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Text(galley) if galley.galley.text() == message => Some(galley),
            _ => None,
        })
        .unwrap();
    assert_eq!(drawn.galley.rows.len(), 1, "the prompt message stays on one line: {message:?}");
    assert!(!drawn.galley.elided, "the whole message is visible: {message:?}, width budget {} and action {button:?}", drawn.galley.job.wrap.max_width);
    assert!(
        h.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Text(drawn) if drawn.galley.text() == action => {
                let bounds = drawn.galley.rect.translate(drawn.pos.to_vec2());
                !drawn.galley.elided && button.contains_rect(bounds) && shape.clip_rect.contains_rect(bounds)
            }
            _ => false,
        }),
        "the full action label fits within the button: {action:?}"
    );
    assert!(text.center().y >= button.top() && text.center().y <= button.bottom(), "the message {text:?} and its action {button:?} share one row");
    let (prefix, _) = handle.rsplit_once(':').unwrap();
    for suffix in [":browser", ":cancel", ":copy"] {
        assert!(
            scenario::handles(&format!("{prefix}:sign_in{suffix}")).is_empty(),
            "the prompt repeats no sign-in control `{prefix}:sign_in{suffix}`"
        );
    }
}

#[test]
fn chat_prompt_is_one_line() {
    let (mut h, _view, _calls) = harness(AccountView::signed_out(), 1400.0);
    open_chat(&mut h);
    assert_one_line_prompt(&h, "agent_chat:sign_in", Locale::for_language("en").text("account.chat_prompt"), "Sign in");
}

#[test]
fn centred_chat_sign_in_is_above_the_native_box_and_returns_focus() {
    let (mut h, view, calls) = harness(AccountView::signed_out(), 1400.0);
    h.app.preferences.agent_chat_centre = true;
    open_chat(&mut h);
    let panel = scenario::rect_of("agent_chat:panel").expect("the centred Chat box has a rectangle");
    let grip = scenario::rect_of("agent_chat:centre_top").expect("the Chat box has a top resize edge");
    let prompt = scenario::rect_of("agent_chat:sign_in").expect("the centred Chat box offers product sign-in");
    assert_one_line_prompt(&h, "agent_chat:sign_in", "Sign in to use Chat.", "Sign in");
    assert!(prompt.bottom() < grip.top() && !prompt.intersects(panel), "the prompt is above the box and its drag edge");
    assert!(prompt.left() >= panel.left() && prompt.right() <= panel.right(), "the prompt aligns with the box");
    click(&mut h, "agent_chat:sign_in");
    tick(&mut h, 3);
    let recorded = calls.lock().unwrap().clone();
    assert!(recorded.contains(&"sign_in") && recorded.contains(&"panel_opened"), "{recorded:?}");
    assert!(scenario::rect_of("agent_chat:show_sign_in").is_some());
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.sign_in_state = SignInState::Idle;
        view.tool_blocked = None;
    });
    tick(&mut h, 2);
    assert!(scenario::rect_of("agent_chat:sign_in").is_none());
    assert!(scenario::rect_of("agent_chat:show_sign_in").is_none());
    assert_eq!(scenario::rect_of("agent_chat:panel"), Some(panel), "normal-height Chat keeps its position");
    let anchor = egui::Id::new("agent_chat:panel");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(anchor));
    assert_eq!(h.ctx.read_response(anchor).map(|response| response.rect), Some(panel));
}

#[test]
fn centred_chat_keeps_the_input_beside_a_tall_navigation_bar() {
    // The remaining viewport beside the side panel at 150% scaling, in logical points.
    let (mut h, _, _) = harness(AccountView::signed_out(), 540.0);
    h.app.preferences.agent_chat_centre = true;
    h.app.ui.show_navigation_bar = true;
    h.call("ui.resize", json!({"width": 540, "height": 580}));
    open_chat(&mut h);
    let panel = scenario::rect_of("agent_chat:panel").unwrap();
    assert!(panel.height() >= 140.0, "the input cannot fit: {panel:?}");
    assert!(panel.width() >= 280.0);
}

#[test]
fn centred_chat_reserves_prompt_room_only_above_its_minimum_height() {
    let (mut h, view, _) = harness(AccountView::signed_out(), 1400.0);
    h.app.preferences.agent_chat_centre = true;
    h.app.preferences.agent_chat_centre_height = 10_000.0;
    solidcraft_ui_egui::agent_chat::web::set_clips(&mut h.app, true);
    open_chat(&mut h);
    let prompt = scenario::rect_of("agent_chat:sign_in").expect("a tall Chat box leaves room for sign-in");
    let compact = scenario::rect_of("agent_chat:panel").unwrap();
    let native = scenario::rect_of("agent_chat:web").unwrap();
    assert!(prompt.bottom() < native.top(), "the prompt is outside the full native rectangle, even on a host that clips");
    assert!(compact.height() >= 140.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.tool_blocked = None;
    });
    let expanded = scenario::rect_of("agent_chat:panel").unwrap();
    assert_eq!(compact.bottom(), expanded.bottom());
    assert!(compact.height() < expanded.height(), "only a visible prompt reserves room");

    // Reduce the window by the space above the minimum box. The existing window chrome stays put.
    h.call("ui.resize", json!({"width": 1400, "height": 720.0 - (expanded.height() - 140.0)}));
    tick(&mut h, 3);
    let short = scenario::rect_of("agent_chat:panel").unwrap();
    assert!(short.height() <= 140.0 + Tokens::get().control_height);
    set_view(&mut h, &view, |view| {
        view.signed_in = false;
        view.sign_in_visible = true;
    });
    assert!(scenario::rect_of("agent_chat:sign_in").is_none(), "no prompt when the box and its grip use the available room");
    assert_eq!(scenario::rect_of("agent_chat:panel"), Some(short), "the prompt never shrinks a minimum-height box");
}

#[test]
fn review_prompt_is_one_line() {
    for (state, handle, message, action) in [
        (SignInState::Idle, "review:sign_in", "account.review_prompt", "account.prompt_sign_in"),
        (SignInState::Starting, "review:show_sign_in", "account.prompt_sign_in_pending", "account.show_sign_in"),
        (SignInState::Waiting, "review:show_sign_in", "account.prompt_sign_in_pending", "account.show_sign_in"),
    ] {
        let mut view = AccountView::signed_out();
        view.sign_in_state = state;
        let (mut h, _, _) = harness(view, 1400.0);
        for language in ["en", "ar", "he", "ja", "vi", "zh"] {
            h.app.preferences.language = language.into();
            open_review(&mut h);
            let locale = Locale::for_language(language);
            assert_one_line_prompt(&h, handle, locale.text(message), locale.text(action));
        }
    }
}

#[test]
fn hebrew_review_prompt_places_the_action_to_the_left_of_the_message() {
    let (mut h, _, _) = harness(AccountView::signed_out(), 1400.0);
    h.app.preferences.language = "he".into();
    open_review(&mut h);
    let message = Locale::for_language("he").text("account.review_prompt");
    let text = painted_rect(&h, message).expect("the prompt paints its Hebrew message");
    let action = scenario::rect_of("review:sign_in").unwrap();
    assert!(action.right() <= text.left(), "the action is at the reading end of the Hebrew prompt");
}

#[test]
fn contextual_upgrade_prompts_only_open_the_account_panel() {
    for (open, prefix, handle, centred) in [
        (open_chat as fn(&mut Harness), "agent_chat", "agent_chat:account", false),
        (open_chat, "agent_chat", "agent_chat:account", true),
        (open_review, "review", "review:show_account", false),
    ] {
        let mut view = AccountView::signed_out();
        view.signed_in = true;
        view.sign_in_visible = false;
        view.tool_blocked = Some(RefusalCode::VersionUnsupported);
        let (mut h, _, calls) = harness(view, 1400.0);
        h.app.preferences.agent_chat_centre = centred;
        open(&mut h);
        assert!(scenario::handles(prefix).iter().all(|(name, _)| !name.ends_with(":upgrade")), "{prefix} offers no upgrade action");
        assert!(h.widget("Get the latest version").is_none());
        assert_one_line_prompt(&h, handle, "Update required", "Account");
        click(&mut h, handle);
        tick(&mut h, 3);
        assert!(scenario::handle_at("account:upgrade").is_some(), "the account panel owns the upgrade action");
        assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened"]);
    }
}

#[test]
fn prompt_sign_in_opens_the_panel() {
    let (mut h, _view, calls) = harness(AccountView::signed_out(), 1400.0);
    open_review(&mut h);
    click(&mut h, "review:sign_in");
    tick(&mut h, 3);
    let recorded = calls.lock().unwrap().clone();
    assert!(recorded.contains(&"sign_in"), "Sign in starts the attempt: {recorded:?}");
    for forbidden in ["sign_in_with_browser", "retry_sign_in", "retry_sign_in_with_browser"] {
        assert!(!recorded.contains(&forbidden), "a synthetic prompt press never sends `{forbidden}`: {recorded:?}");
    }
    assert!(
        scenario::handle_at("account:sign_in").is_some() || scenario::handle_at("account:sign_in_browser").is_some(),
        "the same press opens the account panel"
    );
}

#[test]
fn pending_prompt_offers_show_sign_in() {
    let mut view = AccountView::signed_out();
    view.sign_in_state = SignInState::Waiting;
    view.sign_in_prompt = Some(DeviceCode {
        user_code: "ABCD-1234".into(),
        verification_uri: "https://intcad.example/device".into(),
        verification_uri_complete: None,
        expires_at: Timestamp(u64::MAX),
    });
    let (mut h, _view, calls) = harness(view, 1400.0);
    open_review(&mut h);
    assert!(painted(&h, "Sign-in in progress"), "the pending prompt describes progress before the browser opens");
    assert!(scenario::handle_at("review:sign_in").is_none(), "a pending prompt does not start a second attempt");
    for suffix in [":sign_in:browser", ":sign_in:cancel", ":sign_in:browser:copy"] {
        assert!(scenario::handles(&format!("review{suffix}")).is_empty(), "the pending prompt has no `review{suffix}` control");
    }
    let show = scenario::handle_at("review:show_sign_in").expect("the pending prompt offers Show sign-in");
    h.call("ui.move", json!({"x": show.x, "y": show.y}));
    h.call("ui.click", json!({"x": show.x, "y": show.y}));
    tick(&mut h, 3);
    assert_eq!(
        calls.lock().unwrap().as_slice(),
        ["panel_opened"],
        "Show sign-in only opens the panel; it does not start another attempt"
    );
    assert!(scenario::handle_at("account:sign_in_browser").is_some(), "the opened panel holds the waiting controls");
}

#[test]
fn chat_prompt_completion_returns_focus_to_the_panel() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1400.0);
    open_chat(&mut h);
    click(&mut h, "agent_chat:sign_in");
    tick(&mut h, 2);
    set_view(&mut h, &view, |view| view.sign_in_state = SignInState::Waiting);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.sign_in_state = SignInState::Idle;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    });
    tick(&mut h, 2);
    assert!(scenario::handle_at("agent_chat:sign_in").is_none(), "the prompt disappears after sign-in");
    assert_eq!(
        h.ctx.memory(|memory| memory.focused()),
        Some(egui::Id::new("agent_chat:panel")),
        "focus returns to the Chat panel the prompt disappeared from"
    );
}

#[test]
fn review_prompt_completion_returns_focus_to_its_first_control() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 1400.0);
    open_review(&mut h);
    click(&mut h, "review:sign_in");
    tick(&mut h, 2);
    set_view(&mut h, &view, |view| view.sign_in_state = SignInState::Waiting);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.sign_in_state = SignInState::Idle;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    });
    tick(&mut h, 2);
    assert!(scenario::handle_at("review:sign_in").is_none(), "the prompt disappears after sign-in");
    let focused = h.ctx.memory(|memory| memory.focused()).expect("focus returns to the Review panel");
    let rect = h.ctx.read_response(focused).map(|response| response.rect);
    let run = scenario::rect_of("review:run").expect("the Review panel's first control is on screen");
    assert!(
        rect.is_some_and(|rect| rect.intersects(run)),
        "focus returns to the Review panel's first control {run:?}, not {focused:?}"
    );
}

#[test]
fn escape_returns_focus_to_the_account_button() {
    let (mut h, view, _calls) = harness(AccountView::signed_out(), 800.0);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.account_email = Some("name@example.com".into());
        view.available = Some(128);
        view.tool_blocked = None;
    });
    open_panel(&mut h);
    click(&mut h, "account:delete_account");
    tick(&mut h, 1);
    let account = egui::Id::new("titlebar:account");
    let focused = h.ctx.memory(|memory| memory.focused());
    assert!(focused.is_some() && focused != Some(account), "focus moved into the panel: {focused:?}");
    h.call("ui.key", json!({"key": "Escape"}));
    tick(&mut h, 2);
    assert!(scenario::handle_at("account:delete_account").is_none(), "Escape closes the panel");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(account), "Escape returns focus to the account button");
}

#[test]
fn a_cancelled_review_attempt_cannot_move_focus_on_a_later_sign_in() {
    let (mut h, view, calls) = harness(AccountView::signed_out(), 1400.0);
    open_review(&mut h);
    click(&mut h, "review:sign_in");
    tick(&mut h, 3);
    set_view(&mut h, &view, |view| view.sign_in_state = SignInState::Waiting);
    click(&mut h, "account:sign_in_cancel");
    tick(&mut h, 3);
    assert!(calls.lock().unwrap().contains(&"cancel_sign_in"));
    assert_eq!(h.app.account.view().sign_in_state, SignInState::Idle);
    h.call("ui.key", json!({"key": "Escape"}));
    tick(&mut h, 2);
    open_panel(&mut h);
    click(&mut h, "account:sign_in");
    tick(&mut h, 3);
    h.call("ui.key", json!({"key": "Escape"}));
    tick(&mut h, 2);
    let titlebar = Some(egui::Id::new("titlebar:account"));
    assert_eq!(h.ctx.memory(|memory| memory.focused()), titlebar);
    set_view(&mut h, &view, |view| {
        view.signed_in = true;
        view.sign_in_visible = false;
        view.sign_in_state = SignInState::Idle;
    });
    tick(&mut h, 2);
    assert_eq!(h.ctx.memory(|memory| memory.focused()), titlebar, "the old attempt no longer owns focus");
}

#[test]
fn titlebar_account_paints_an_outline_when_focused() {
    let (mut h, _, _) = harness(AccountView::signed_out(), 800.0);
    tick(&mut h, 3);
    h.ctx.memory_mut(|memory| memory.request_focus(egui::Id::new("titlebar:account")));
    tick(&mut h, 2);
    let account = scenario::rect_of("titlebar:account").unwrap();
    assert!(
        h.shapes.iter().any(|shape| match &shape.shape {
            egui::Shape::Rect(rect) => account.contains_rect(rect.rect) && rect.rect.center() == account.center() && rect.stroke.width > 0.0,
            _ => false,
        }),
        "keyboard focus paints a distinct account outline"
    );
}

#[test]
fn keyboard_opens_the_panel_activates_sign_in_and_escapes() {
    let (mut h, _, calls) = harness(AccountView::signed_out(), 800.0);
    tick(&mut h, 3);
    let titlebar = egui::Id::new("titlebar:account");
    h.ctx.memory_mut(|memory| memory.request_focus(titlebar));
    h.call("ui.key", json!({"key": "Enter"}));
    tick(&mut h, 2);
    let sign_in = scenario::rect_of("account:sign_in").expect("Enter opens the account panel");
    let focused_action = |h: &Harness| h.ctx.memory(|memory| memory.focused()).and_then(|id| h.ctx.read_response(id));
    let after_open = focused_action(&h).map(|response| (response.id, response.rect));
    if !focused_action(&h).is_some_and(|response| response.rect == sign_in) {
        h.call("ui.key", json!({"key": "Tab"}));
    }
    assert!(
        focused_action(&h).is_some_and(|response| response.rect == sign_in),
        "the keyboard reaches Sign in with browser at {sign_in:?}; after opening: {after_open:?}; after Tab: {:?}",
        focused_action(&h).map(|response| (response.id, response.rect))
    );
    h.call("ui.key", json!({"key": "Space"}));
    tick(&mut h, 2);
    assert_eq!(calls.lock().unwrap().as_slice(), ["panel_opened", "sign_in"]);
    h.call("ui.key", json!({"key": "Escape"}));
    tick(&mut h, 2);
    assert!(scenario::handles("account:").is_empty(), "Escape closes the panel");
    assert_eq!(h.ctx.memory(|memory| memory.focused()), Some(titlebar), "Escape returns focus to the account button");
}
