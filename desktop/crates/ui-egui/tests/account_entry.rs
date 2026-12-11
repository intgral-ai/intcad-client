//! The account entry's integration harness (Client #139).
//!
//! The account button, panel and prompts are drawn by the real app headless, with a
//! [`ScriptPort`] in place of the host's account port. Later tests in this file drive the
//! surfaces by clicking them and reading the recorded explicit actions; these checks prove the
//! harness draws the signed-out desktop window and that the account button stays present, names
//! the account and its credits, and compacts without hiding.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::{Arc, Mutex};

use intcad_entitlement::Refusal;
use serde_json::json;
use solidcraft_ui_egui::account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView, SignInState, State, Timestamp};
use solidcraft_ui_egui::scenario::{self, Harness};
use solidcraft_ui_egui::theme::Tokens;
use solidcraft_ui_egui::titlebar;

/// A port that shows the view the test shares with it and records every explicit action the UI
/// sends it.
struct ScriptPort {
    view: Arc<Mutex<AccountView>>,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl ScriptPort {
    fn new(view: AccountView) -> (Self, Arc<Mutex<AccountView>>, Arc<Mutex<Vec<&'static str>>>) {
        let view = Arc::new(Mutex::new(view));
        let calls = Arc::new(Mutex::new(Vec::new()));
        (Self { view: view.clone(), calls: calls.clone() }, view, calls)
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
        Ok(self.view())
    }

    fn sign_in(&mut self) -> Result<(), Refusal> {
        self.record("sign_in");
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
    let mut h = Harness::new();
    h.app.account = State::with_port(Box::new(port));
    h.app.home.open = false;
    h.app.custom_titlebar = true;
    h.call("ui.resize", json!({"width": width, "height": 720}));
    (h, view, calls)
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
    assert_eq!(
        calls.lock().unwrap().iter().filter(|call| **call == "panel_opened").count(),
        1,
        "the open panel does not keep reporting itself: {:?}",
        calls.lock().unwrap()
    );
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

#[test]
fn waiting_controls_keep_a_group_gap() {
    let mut view = AccountView::signed_out();
    view.sign_in_state = SignInState::Waiting;
    view.sign_in_prompt = Some(DeviceCode {
        user_code: "ABCD-1234".into(),
        verification_uri: "https://intcad.example/device".into(),
        expires_at: Timestamp(u64::MAX),
    });
    let (mut h, _view, _calls) = harness(view, 800.0);
    open_panel(&mut h);
    let space = Tokens::get().space_8;
    let browser = scenario::rect_of("account:sign_in_browser").expect("the waiting panel offers Open sign-in page");
    let copy = scenario::rect_of("account:sign_in_browser:copy").expect("the waiting panel offers Copy code");
    let cancel = scenario::rect_of("account:sign_in_cancel").expect("the waiting panel offers Cancel");
    assert!(
        copy.left() - browser.right() >= space - 1.0,
        "Open sign-in page and Copy code are {space_8} px apart: {browser:?} {copy:?}",
        space_8 = space
    );
    assert!(
        cancel.left() - copy.right() >= space - 1.0,
        "Copy code and Cancel are {space_8} px apart: {copy:?} {cancel:?}",
        space_8 = space
    );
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
