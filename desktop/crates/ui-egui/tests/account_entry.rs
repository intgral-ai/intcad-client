//! The account entry's integration harness (Client #139).
//!
//! The account button, panel and prompts are drawn by the real app headless, with a
//! [`ScriptPort`] in place of the host's account port. Later tests in this file drive the
//! surfaces by clicking them and reading the recorded explicit actions; this file proves the
//! harness draws the signed-out desktop window.
#![cfg(not(target_arch = "wasm32"))]

use std::sync::{Arc, Mutex};

use intcad_entitlement::Refusal;
use serde_json::json;
use solidcraft_ui_egui::account::{AccountPort, AccountView, DeleteAccountGuide, DeviceCode, OwnModelView, State, Timestamp};
use solidcraft_ui_egui::scenario::{self, Harness};

/// A port that shows one fixed view and records every explicit action the UI sends it.
struct ScriptPort {
    view: AccountView,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl ScriptPort {
    fn new(view: AccountView) -> (Self, Arc<Mutex<Vec<&'static str>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (Self { view, calls: calls.clone() }, calls)
    }

    /// One explicit action, in the order the UI sent it.
    fn record(&self, call: &'static str) {
        self.calls.lock().unwrap().push(call);
    }
}

impl AccountPort for ScriptPort {
    fn view(&self) -> AccountView {
        self.view.clone()
    }

    fn refresh_status(&mut self) -> Result<AccountView, Refusal> {
        Ok(self.view.clone())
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
/// at `width`, with the script port installed as the account host.
fn harness(view: AccountView, width: f32) -> (Harness, Arc<Mutex<Vec<&'static str>>>) {
    let (port, calls) = ScriptPort::new(view);
    let mut h = Harness::new();
    h.app.account = State::with_port(Box::new(port));
    h.app.home.open = false;
    h.app.custom_titlebar = true;
    h.call("ui.resize", json!({"width": width, "height": 720}));
    (h, calls)
}

#[test]
fn harness_draws_a_signed_out_window() {
    let (mut h, calls) = harness(AccountView::signed_out(), 1400.0);
    h.frames(3);
    assert!(scenario::rect_of("titlebar:report").is_some(), "the custom title bar is drawn");
    assert!(calls.lock().unwrap().is_empty(), "drawing a window sends the host no action");
}
