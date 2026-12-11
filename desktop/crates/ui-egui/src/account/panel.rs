//! The home-page account summary, the permanent application-bar account button and the account
//! panel.

use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align2, FontId, Id, Rect, Sense, Ui, pos2, vec2};
use intcad_entitlement::RefusalCode;

use crate::SolveApp;
use crate::theme::Tokens;
use crate::ui_kit::{BackingTooltipExt as _, Button, Container, FileView, Menu, Surface, Text, button, text};

use super::{AccountView, Action, SignInState};

/// The product-account context an in-place prompt belongs to. Model authentication is a separate
/// provider concern and never uses this prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptContext {
    Chat,
    Review,
}

impl PromptContext {
    fn message(self) -> &'static str {
        match self {
            Self::Chat => "account.chat_prompt",
            Self::Review => "account.review_prompt",
        }
    }

    fn handle(self) -> &'static str {
        match self {
            Self::Chat => "agent_chat:sign_in",
            Self::Review => "review:sign_in",
        }
    }
}

/// Draw the product account and available credits on the start page.
///
/// Returns whether anything was drawn, so the caller can keep the page spacing unchanged when
/// no account port is installed (the default, and the browser build).
pub fn show_summary(app: &mut SolveApp, ui: &mut Ui) -> bool {
    if !app.account.is_installed() {
        return false;
    }
    let t = Tokens::get();
    let view = app.account.view().clone();
    let notice = app.account.notice().map(|refusal| refusal.code);
    let upgrade_required = upgrade_required(&view, notice);
    let guide = app.account.delete_account_guide();
    let pending = app.account.pending_action();
    let title = app.tr("account.title").to_string();
    let signed_in = app.tr("account.signed_in").to_string();
    let unknown = app.tr("account.credits_unknown").to_string();
    let zero = app.tr("account.zero_credits").to_string();
    let zero_chat = app.tr("account.zero_credits_chat").to_string();
    let held = app.tr("account.credits_held").to_string();
    let chat_unavailable = app.tr("account.chat_unavailable").to_string();
    let unavailable = app.tr("account.unavailable").to_string();
    let sign_out_label = app.tr("account.sign_out").to_string();
    let switch_label = app.tr("account.switch_account").to_string();
    let signing_out = app.tr("account.signing_out").to_string();
    let switching = app.tr("account.switching").to_string();
    let action_pending = app.tr("account.action_pending").to_string();
    let chat_review_sign_in = app.tr("account.chat_review_sign_in").to_string();
    let blocked = view
        .tool_blocked
        .filter(|code| !matches!(code, RefusalCode::CreditsExhausted | RefusalCode::CreditsHeld | RefusalCode::VersionUnsupported))
        .map(|code| refusal_text(app, code));
    let mut retry_sign_out_clicked = false;
    let mut sign_out_clicked = false;
    let mut switch_clicked = false;

    FileView::section(ui, &title, t.space_10, |ui| {
        if view.sign_in_state.recovering() {
            let (retry, sign_out) = identity_recovery_controls(app, ui, &view);
            if retry {
                app.account.request(Action::RefreshStatus);
            }
            sign_out_clicked = sign_out;
        } else if view.signed_in {
            match view.account_label.as_deref() {
                Some(label) => FileView::detail(ui, &crate::i18n::format("account.signed_in_as", &[("account", label)])),
                None => FileView::detail(ui, &signed_in),
            }
            match view.available {
                Some(credits) if credits > 0 => FileView::detail(ui, &crate::i18n::format("account.available", &[("credits", &credits.to_string())])),
                Some(_) => {}
                None => FileView::detail(ui, &unknown),
            }
            // Settling is only reported while credits are actually held, and then it is the one
            // explanation for the missing available amount.
            if view.held > 0 {
                FileView::detail(ui, &crate::i18n::format("account.settling", &[("held", &view.held.to_string())]));
            } else if matches!(view.tool_blocked, Some(RefusalCode::CreditsHeld)) {
                FileView::detail(ui, &held);
            }
            if view.no_credits() && view.held == 0 && !matches!(view.tool_blocked, Some(RefusalCode::CreditsHeld)) {
                FileView::detail(ui, if view.chat_available { &zero_chat } else { &zero });
            }
            if let Some(blocked) = &blocked {
                FileView::detail(ui, blocked);
            }
            if !view.chat_available {
                FileView::detail(ui, &chat_unavailable);
            }
            ui.add_space(t.space_8);
            let enabled = pending.is_none();
            ui.horizontal(|ui| {
                let label = if pending == Some(Action::SignOut) { &signing_out } else { &sign_out_label };
                let response = ui.add_enabled_ui(enabled, |ui| button(ui, label, Button::Small)).inner;
                publish("account:sign_out", &response);
                sign_out_clicked = response.clicked();
                ui.add_space(t.space_8);
                let label = if pending == Some(Action::SwitchAccount) { &switching } else { &switch_label };
                let response = ui.add_enabled_ui(enabled, |ui| button(ui, label, Button::Small)).inner;
                publish("account:switch_account", &response);
                switch_clicked = response.clicked();
            });
            if pending.is_some() {
                FileView::detail(ui, &action_pending);
            }
            if let Some(guide) = &guide {
                if !guide.help_url.is_empty() {
                    FileView::detail(ui, &crate::i18n::format("account.delete_guide_help", &[("url", guide.help_url)]));
                }
                for step in guide.steps {
                    // The host may pass a catalog id (localized here) or host-authored text.
                    FileView::detail(ui, app.tr(step));
                }
            }
        } else if needs_sign_out_attention(&view) {
            retry_sign_out_clicked = sign_out_controls(app, ui, &view);
        } else if view.sign_in_visible && !upgrade_required {
            if view.sign_in_state == SignInState::Idle && pending.is_none() {
                FileView::detail(ui, &chat_review_sign_in);
            }
            sign_in_controls(app, ui, &view, "account:start", "account:sign_in", "account:sign_in_browser", "account:sign_in_cancel");
            if pending.is_some() {
                FileView::detail(ui, &action_pending);
            }
        } else if !upgrade_required {
            FileView::detail(ui, &unavailable);
        }
        if upgrade_required {
            show_upgrade_prompt(app, ui, "account_upgrade", "account:upgrade");
        }
        if let Some(code) = notice.filter(|code| *code != RefusalCode::VersionUnsupported) {
            text(ui, &refusal_text(app, code), Text::Error("account_notice"));
        }
    });

    if let Some(label) = &view.own_model_label {
        let own_title = app.tr("account.own_model_title").to_string();
        FileView::section(ui, &own_title, t.space_10, |ui| {
            FileView::detail(ui, label);
        });
    }

    if retry_sign_out_clicked {
        app.account.request(Action::SignOut);
    }
    if sign_out_clicked {
        app.account.request(Action::SignOut);
    }
    if switch_clicked {
        app.account.request(Action::SwitchAccount);
    }
    true
}

/// What the permanent account button shows. Text carries the meaning; colour only reinforces it.
/// It deliberately has no `Debug`: the credits form holds the display email, which must never be
/// printed, and the account view's own redacted `Debug` is the only place that describes it.
#[derive(Clone, PartialEq, Eq)]
enum AccountButton {
    SignIn,
    SigningIn,
    Checking,
    Attention,
    Credits { email: Option<String>, credits: Option<u64>, stale: bool },
}

/// The account button's compact square and app-bar height: the same size and hover as Settings.
const ACCOUNT_COMPACT_WIDTH: f32 = 32.0;
const ACCOUNT_MARK: f32 = 22.0;
const ACCOUNT_ICON: f32 = 20.0;
const ACCOUNT_GAP: f32 = 6.0;
const ACCOUNT_PADDING: f32 = 8.0;

/// The state the permanent account entry is in, or `None` when this build offers no entry (no
/// installed port, or no sign-in action to offer).
fn account_state(app: &SolveApp, view: &AccountView) -> Option<AccountButton> {
    if !menu_available(app) {
        return None;
    }
    if view.sign_in_state.recovering() {
        return Some(AccountButton::Checking);
    }
    if needs_sign_out_attention(view) || upgrade_required(view, app.account.notice().map(|refusal| refusal.code)) {
        return Some(AccountButton::Attention);
    }
    if view.signed_in {
        return Some(AccountButton::Credits { email: view.account_email.clone(), credits: view.available, stale: view.credits_stale });
    }
    if matches!(view.sign_in_state, SignInState::Starting | SignInState::Waiting | SignInState::Expired | SignInState::Failed)
        || matches!(app.account.pending_action(), Some(Action::SignIn | Action::OpenSignInBrowser))
    {
        return Some(AccountButton::SigningIn);
    }
    view.sign_in_visible.then_some(AccountButton::SignIn)
}

fn account_email(state: &AccountButton) -> Option<&str> {
    match state {
        AccountButton::Credits { email, .. } => email.as_deref(),
        _ => None,
    }
}

/// The button's short visible text: the sign-in action, its progress, or the available number.
fn account_text(app: &SolveApp, state: &AccountButton) -> String {
    match state {
        AccountButton::SignIn => app.tr("account.sign_in").to_string(),
        AccountButton::SigningIn => app.tr("account.signing_in").to_string(),
        AccountButton::Checking => app.tr("account.checking").to_string(),
        AccountButton::Attention => app.tr("account.title").to_string(),
        AccountButton::Credits { credits: Some(credits), .. } => credits.to_string(),
        AccountButton::Credits { credits: None, .. } => "…".to_string(),
    }
}

/// The label's font: the available number is monospace with tabular figures, so a refreshed
/// balance does not move the controls beside it.
fn account_font(t: &Tokens, state: &AccountButton) -> FontId {
    match state {
        AccountButton::Credits { .. } => FontId::monospace(t.font_button),
        _ => FontId::proportional(t.font_button),
    }
}

/// The account button's accessible name: it states the account and its credits, and the same text
/// is the button's tooltip.
pub(crate) fn account_label(app: &SolveApp, view: &AccountView) -> Option<String> {
    Some(match account_state(app, view)? {
        AccountButton::SignIn => app.tr("account.a11y_signed_out").to_string(),
        AccountButton::SigningIn => app.tr("account.a11y_signing_in").to_string(),
        AccountButton::Checking => app.tr("account.a11y_checking").to_string(),
        AccountButton::Attention => app.tr("account.a11y_attention").to_string(),
        AccountButton::Credits { email: Some(email), credits: Some(credits), .. } => {
            crate::i18n::format("account.a11y_credits", &[("email", &email), ("credits", &credits.to_string())])
        }
        AccountButton::Credits { email: Some(email), credits: None, .. } => {
            crate::i18n::format("account.a11y_credits_unknown", &[("email", &email)])
        }
        AccountButton::Credits { email: None, credits: Some(credits), .. } => {
            crate::i18n::format("account.a11y_credits_no_email", &[("credits", &credits.to_string())])
        }
        AccountButton::Credits { email: None, credits: None, .. } => app.tr("account.a11y_credits_unknown_no_email").to_string(),
    })
}

/// The width the account button needs for the bar's right-cluster reservation: its compact square
/// (32 px) or the full label's measured width.
pub(crate) fn account_button_width(ui: &Ui, app: &SolveApp, compact: bool) -> Option<f32> {
    let state = account_state(app, app.account.view())?;
    if compact {
        return Some(ACCOUNT_COMPACT_WIDTH);
    }
    let t = Tokens::get();
    let text = account_text(app, &state);
    let galley = ui.painter().layout_no_wrap(text, account_font(&t, &state), t.app_bar_text);
    let mark = if account_email(&state).is_some() { ACCOUNT_MARK } else { ACCOUNT_ICON };
    Some(ACCOUNT_PADDING * 2.0 + mark + ACCOUNT_GAP + galley.size().x)
}

/// The permanent desktop account entry at `slot`: the same 32 px height and hover treatment as
/// Settings and Help. Signed out it shows the account icon and **Sign in**; signed in it shows the
/// email's initial and the available credits. It shrinks to the icon or initial when the full
/// label does not fit, and never disappears. A click opens the shared account menu; no paint pass
/// calls the port and no browser opens without a queued explicit action.
pub(crate) fn account_button(app: &mut SolveApp, ui: &Ui, slot: Rect, compact: bool) {
    if slot.width() <= 0.0 {
        return;
    }
    let view = app.account.view().clone();
    let Some(state) = account_state(app, &view) else { return };
    let Some(label) = crate::account::account_label(app, &view) else { return };
    let t = Tokens::get();
    let response = ui.interact(slot, Id::new("titlebar:account"), Sense::click());
    let hot = response.hovered() || response.has_focus();
    if hot {
        ui.painter().rect_filled(slot.shrink(3.0), t.radius_sm, t.app_bar_hover_button);
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let mark_size = if account_email(&state).is_some() { ACCOUNT_MARK } else { ACCOUNT_ICON };
    let mark_x = if compact { slot.center().x } else { slot.left() + ACCOUNT_PADDING + mark_size / 2.0 };
    let mark = Rect::from_center_size(pos2(mark_x, slot.center().y), vec2(mark_size, mark_size));
    if let Some(email) = account_email(&state) {
        ui.painter().circle_filled(mark.center(), ACCOUNT_MARK / 2.0, t.accent_soft);
        let initial = email.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
        ui.painter().text(mark.center(), Align2::CENTER_CENTER, initial, crate::fonts::semibold(t.font_label), t.text);
    } else {
        crate::icons::paint_app_bar(ui.painter(), mark, "account", 1.0);
    }
    if state == AccountButton::Attention {
        ui.painter().circle_filled(pos2(mark.right() - 1.0, mark.top() + 2.0), 4.0, t.warning);
    }
    if !compact {
        let text = account_text(app, &state);
        let zero = matches!(state, AccountButton::Credits { credits: Some(0), stale: false, .. });
        let ink = if zero { t.form_error } else { t.app_bar_text };
        let galley = ui.painter().layout_no_wrap(text, account_font(&t, &state), ink);
        let at = pos2(mark.right() + ACCOUNT_GAP, slot.center().y - galley.size().y / 2.0);
        if zero {
            ui.painter().rect_filled(Rect::from_min_size(at, galley.size()).expand2(vec2(4.0, 2.0)), t.radius_sm, t.dialog_body);
        }
        ui.painter().galley(at, galley, ink);
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), &label));
    crate::scenario::publish_handle("titlebar:account", slot.center());
    crate::scenario::publish_rect("titlebar:account", slot);
    let response = response.backing_on_hover_text(&label);
    // The panel hosts the shared challenge's copy feedback and manual disclosure. Clicking inside
    // must not dismiss it, or those secondary controls would close the surface they act on.
    let reported = Id::new("account_panel_opened");
    let restore_focus = Id::new("account_panel_restore_focus");
    let was_open = ui.ctx().data(|data| data.get_temp::<bool>(reported).unwrap_or(false));
    let panel = Container::new(ui.ctx(), Surface::Popup)
        .menu(&response)
        .frame(Menu::frame().inner_margin(egui::Margin::symmetric(t.space_16 as i8, t.space_16 as i8)))
        .close_behavior(crate::ui_kit::KEEP_OPEN_ON_CLICK)
        .show(|ui| super::account_panel(app, ui));
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    // A click on the open button toggles the popup closed; an outside click is left to the control
    // the person clicked. Escape and the toggle return focus to the account button, so a keyboard
    // user does not lose their place when the panel's focused control disappears.
    let closed_by_button = response.clicked() && was_open;
    if panel.is_some() {
        if !was_open {
            ui.ctx().data_mut(|data| data.insert_temp(reported, true));
            app.account.request(Action::PanelOpened);
        }
        if escape || closed_by_button {
            ui.ctx().data_mut(|data| data.insert_temp(restore_focus, true));
        }
    }
    if panel.is_none() || closed_by_button {
        let restore = closed_by_button
            || (escape && was_open)
            || ui.ctx().data(|data| data.get_temp::<bool>(restore_focus).unwrap_or(false));
        if restore {
            response.request_focus();
        }
        ui.ctx().data_mut(|data| {
            data.remove_temp::<bool>(reported);
            data.remove_temp::<bool>(restore_focus);
        });
    }
}

/// Whether this build offers the permanent account entry at all: an installed port and either a
/// signed-in account, an explicit sign-in action or sign-out cleanup.
pub(crate) fn menu_available(app: &SolveApp) -> bool {
    if !app.account.is_installed() {
        return false;
    }
    let view = app.account.view();
    view.signed_in
        || view.sign_in_visible
        || view.sign_in_state.recovering()
        || needs_sign_out_attention(view)
        || upgrade_required(view, app.account.notice().map(|refusal| refusal.code))
}

/// The account panel's fixed width, borders and inner padding included.
const ACCOUNT_PANEL_WIDTH: f32 = 320.0;

/// The permanent account panel: who is signed in, the available credits, and the one primary
/// action for the current state. Returns whether an explicit action was taken.
///
/// The panel shows one state at a time: signed out, starting, waiting, expired or failed, saved
/// sign-in recovery, signed in, sign-out pending/recovery/failed, and upgrade. Waiting keeps the
/// existing code and browser controls until the sign-in-step redesign (#140); every other state
/// follows the approved account-entry design.
pub(crate) fn account_panel(app: &mut SolveApp, ui: &mut Ui) -> bool {
    let t = Tokens::get();
    let view = app.account.view().clone();
    let notice = app.account.notice().map(|refusal| refusal.code);
    let upgrade_required = upgrade_required(&view, notice);
    let pending = app.account.pending_action();
    // Opening the panel and a credit refresh have their own quiet pending states; the generic
    // "waiting for the action" line is for sign-in, sign-out and account switching only.
    let busy = pending.filter(|action| !matches!(action, Action::PanelOpened | Action::RefreshCredits));
    ui.set_width((ACCOUNT_PANEL_WIDTH - t.space_16 * 2.0).max(t.space_24 * 4.0));
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    let mut action = false;
    let title = app.tr("account.panel_title").to_string();
    text(ui, &title, Text::Heading("account_panel_title"));
    if upgrade_required {
        ui.add_space(t.space_16);
        show_upgrade_prompt(app, ui, "account_panel_upgrade", "account:upgrade");
    } else if view.sign_in_state.recovering() {
        ui.add_space(t.space_16);
        let (retry, sign_out) = identity_recovery_controls(app, ui, &view);
        if retry {
            app.account.request(Action::RefreshStatus);
        }
        if sign_out {
            app.account.request(Action::SignOut);
            action = true;
        }
    } else if needs_sign_out_attention(&view) {
        ui.add_space(t.space_16);
        if sign_out_controls(app, ui, &view) {
            app.account.request(Action::SignOut);
            action = true;
        }
    } else if view.signed_in {
        action |= signed_in_panel(app, ui, &view, busy);
    } else if view.sign_in_visible {
        action |= signed_out_panel(app, ui, &view, busy);
    } else {
        ui.add_space(t.space_16);
        let unavailable = app.tr("account.unavailable").to_string();
        text(ui, &unavailable, Text::Hint("account_panel_unavailable"));
    }
    if let Some(code) = notice.filter(|code| *code != RefusalCode::VersionUnsupported) {
        ui.add_space(t.space_16);
        text(ui, &refusal_text(app, code), Text::Error("account_panel_notice"));
    }
    if busy.is_some() {
        ui.add_space(t.space_8);
        let waiting = app.tr("account.action_pending").to_string();
        text(ui, &waiting, Text::Note("account_panel_pending"));
    }
    action
}

/// Signed out: why an account matters and the one primary browser sign-in action. While an
/// attempt is starting, waiting, expired or failed, the existing shared sign-in controls keep it
/// moving; `#140` replaces them with the step indicator, countdown and fallback disclosure.
fn signed_out_panel(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, pending: Option<Action>) -> bool {
    let t = Tokens::get();
    ui.add_space(t.space_16);
    if view.sign_in_state == SignInState::Idle && pending != Some(Action::SignIn) {
        let why = app.tr("account.panel_signed_out").to_string();
        text(ui, &why, Text::Hint("account_panel_signed_out"));
        ui.add_space(t.space_16);
        let label = app.tr("account.sign_in_with_browser").to_string();
        let response = button(ui, label, Button::Primary);
        publish("account:sign_in", &response);
        if response.clicked() {
            app.account.request(Action::SignIn);
            return true;
        }
        return false;
    }
    sign_in_controls(app, ui, view, "account:panel", "account:sign_in", "account:sign_in_browser", "account:sign_in_cancel")
}

/// Signed in: the account mark and email, the available credits with held and freshness lines,
/// the two secondary actions, and the deletion guide behind its disclosure.
fn signed_in_panel(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, pending: Option<Action>) -> bool {
    let t = Tokens::get();
    let mut action = false;
    ui.add_space(t.space_8);
    account_row(app, ui, view);
    ui.add_space(t.space_16);
    let heading = app.tr("account.credits").to_string();
    text(ui, &heading, Text::Heading("account_panel_credits"));
    ui.add_space(t.space_4);
    balance_row(app, ui, view);
    if view.held > 0 {
        let held = crate::i18n::format("account.panel_held", &[("held", &view.held.to_string())]);
        text(ui, &held, Text::Note("account_panel_held"));
    } else if view.available == Some(0) && !view.credits_stale {
        let zero = app.tr("account.zero_credits_chat").to_string();
        text(ui, &zero, Text::Error("account_panel_zero"));
    }
    let unknown = view.available.is_none();
    if view.credits_stale || view.credits_refreshing || unknown {
        ui.add_space(t.space_8);
        if view.credits_stale || unknown {
            let status = credits_status(app, view);
            text(ui, &status, Text::Note("account_panel_status"));
            ui.add_space(t.space_8);
        }
        let label = if view.credits_refreshing {
            app.tr("account.refreshing_credits").to_string()
        } else {
            app.tr("account.refresh_credits").to_string()
        };
        let enabled = pending.is_none() && !view.credits_refreshing;
        let response = ui.add_enabled_ui(enabled, |ui| button(ui, label, Button::Small)).inner;
        publish("account:refresh_credits", &response);
        if response.clicked() {
            app.account.request(Action::RefreshCredits);
            action = true;
        }
    }
    ui.add_space(t.space_24);
    let enabled = pending.is_none();
    let options = if enabled { Button::Small } else { Button::Enabled(false) };
    ui.horizontal(|ui| {
        let switch = button(ui, app.tr("account.switch_account"), options);
        publish("account:switch_account", &switch);
        if switch.clicked() {
            app.account.request(Action::SwitchAccount);
            action = true;
        }
        ui.add_space(t.space_8);
        let sign_out = button(ui, app.tr("account.sign_out"), options);
        publish("account:sign_out", &sign_out);
        if sign_out.clicked() {
            app.account.request(Action::SignOut);
            action = true;
        }
    });
    ui.add_space(t.space_16);
    delete_account_disclosure(app, ui);
    action
}

/// The account mark, email and product name. With no known email, the product name stands in and
/// the Server account ID (when known) explains which account it is.
fn account_row(app: &SolveApp, ui: &mut Ui, view: &AccountView) {
    let t = Tokens::get();
    let mark = t.space_24;
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(mark, mark), Sense::hover());
        ui.painter().circle_filled(rect.center(), mark / 2.0, t.accent_soft);
        if let Some(email) = &view.account_email {
            let initial = email.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, crate::fonts::semibold(t.font_label), t.text);
        } else {
            crate::icons::paint_ink(ui.painter(), rect.shrink(t.space_4), "account", t.text);
        }
        ui.add_space(t.space_8);
        ui.vertical(|ui| {
            let name = view.account_email.clone().unwrap_or_else(|| app.tr("account.panel_title").to_string());
            let response = ui.add(egui::Label::new(egui::RichText::new(name).font(FontId::proportional(t.font_body)).color(t.text)));
            if let Some(account) = &view.account_label {
                response.backing_on_hover_text(account);
            }
            if view.account_email.is_some() {
                let product = app.tr("account.panel_title").to_string();
                text(ui, &product, Text::Note("account_panel_product"));
            }
        });
    });
}

/// The available balance: monospace digits so a refreshed number does not move the label beside
/// it. A fresh zero uses the semantic error ink with its word in the zero message below; an
/// unknown or stale balance stays neutral.
fn balance_row(app: &SolveApp, ui: &mut Ui, view: &AccountView) {
    let t = Tokens::get();
    let height = t.font_title + t.space_8;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let value = view.available.map(|credits| credits.to_string()).unwrap_or_else(|| "…".to_string());
    let zero = view.available == Some(0) && !view.credits_stale;
    let ink = if zero { t.form_error } else { t.text };
    let number = ui.painter().layout_no_wrap(value.clone(), FontId::monospace(t.font_title), ink);
    let word = ui.painter().layout_no_wrap(app.tr("account.available_word").to_string(), FontId::proportional(t.font_body), t.text_dim);
    let number_at = pos2(rect.left(), rect.center().y - number.size().y / 2.0);
    ui.painter().galley(number_at, number.clone(), ink);
    let word_at = pos2(number_at.x + number.size().x + t.space_8, rect.center().y - word.size().y / 2.0);
    ui.painter().galley(word_at, word, t.text_dim);
    let label = crate::i18n::format("account.panel_balance", &[("credits", &value)]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &label));
}

/// "Not updated · …" with the snapshot's age, or that there is no snapshot yet.
fn credits_status(app: &SolveApp, view: &AccountView) -> String {
    let Some(at) = view.credits_at else {
        return app.tr("account.credits_not_updated").to_string();
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let age = now.saturating_sub(at.0);
    let when = if age < 60 {
        app.tr("account.checked_just_now").to_string()
    } else if age < 3_600 {
        crate::i18n::format("account.checked_minutes_ago", &[("count", &(age / 60).to_string())])
    } else if age < 86_400 {
        crate::i18n::format("account.checked_hours_ago", &[("count", &(age / 3_600).to_string())])
    } else {
        crate::i18n::format("account.checked_days_ago", &[("count", &(age / 86_400).to_string())])
    };
    crate::i18n::format("account.credits_checked", &[("when", &when)])
}

/// The account deletion guide, behind the panel's last quiet disclosure.
fn delete_account_disclosure(app: &SolveApp, ui: &mut Ui) {
    let t = Tokens::get();
    let state = ui.make_persistent_id("account_panel_delete");
    let mut expanded = ui.data(|data| data.get_temp::<bool>(state).unwrap_or(false));
    let label = app.tr("account.delete_account").to_string();
    let response = crate::ui_kit::disclosure_label_button(ui, &label, expanded);
    publish("account:delete_account", &response);
    if response.clicked() {
        expanded = !expanded;
    }
    ui.data_mut(|data| data.insert_temp(state, expanded));
    if !expanded {
        return;
    }
    ui.add_space(t.space_8);
    if let Some(guide) = app.account.delete_account_guide() {
        if !guide.help_url.is_empty() {
            let help = crate::i18n::format("account.delete_guide_help", &[("url", guide.help_url)]);
            text(ui, &help, Text::Note("account_panel_delete_help"));
        }
        for step in guide.steps {
            // The host may pass a catalog id (localized here) or host-authored text.
            let step = app.tr(step).to_string();
            text(ui, &step, Text::Note("account_panel_delete_step"));
        }
    }
    let safety = app.tr("account.delete_request_safety").to_string();
    text(ui, &safety, Text::Note("account_panel_delete_safety"));
}

fn needs_sign_out_attention(view: &AccountView) -> bool {
    view.sign_out_pending || view.sign_out_recovery || view.sign_out_error.is_some()
}

fn identity_recovery_controls(app: &SolveApp, ui: &mut Ui, view: &AccountView) -> (bool, bool) {
    let t = Tokens::get();
    let message = if view.sign_in_state == SignInState::PendingVerification { "account.identity_pending" } else { "account.identity_recovering" };
    FileView::detail(ui, app.tr(message));
    if let Some(label) = &view.account_label {
        FileView::detail(ui, label);
    }
    ui.add_space(t.space_8);
    ui.add_enabled_ui(app.account.pending_action().is_none(), |ui| {
        let retry = button(ui, app.tr("account.identity_retry"), Button::Small);
        publish("account:identity_retry", &retry);
        ui.add_space(t.space_8);
        let sign_out = button(ui, app.tr("account.sign_out"), Button::Small);
        publish("account:sign_out", &sign_out);
        (retry.clicked(), sign_out.clicked())
    })
    .inner
}

fn upgrade_required(view: &AccountView, notice: Option<RefusalCode>) -> bool {
    [view.tool_blocked, view.sign_in_error, notice].contains(&Some(RefusalCode::VersionUnsupported))
}

fn show_upgrade_prompt(app: &SolveApp, ui: &mut Ui, text_id: &str, handle: &str) {
    let t = Tokens::get();
    text(ui, &refusal_text(app, RefusalCode::VersionUnsupported), Text::Error(text_id));
    ui.add_space(t.space_8);
    let response = button(ui, app.tr("account.upgrade"), Button::Small);
    publish(handle, &response);
    if app.trusted_click(&response) {
        crate::help::open_url(ui.ctx(), crate::update::RELEASES_PAGE);
    }
}

fn sign_out_controls(app: &SolveApp, ui: &mut Ui, view: &AccountView) -> bool {
    let t = Tokens::get();
    if view.sign_out_pending {
        FileView::detail(ui, app.tr("account.signing_out"));
        return false;
    }
    let (label, handle) = if view.sign_out_recovery {
        FileView::detail(ui, app.tr("account.sign_out_recovery"));
        ("account.finish_sign_out", "account:finish_sign_out")
    } else if let Some(code) = view.sign_out_error {
        text(ui, &refusal_text(app, code), Text::Error("account_sign_out_error"));
        ("account.retry_sign_out", "account:retry_sign_out")
    } else {
        return false;
    };
    ui.add_space(t.space_8);
    let response = ui.add_enabled_ui(app.account.pending_action().is_none(), |ui| button(ui, app.tr(label), Button::Primary)).inner;
    publish(handle, &response);
    response.clicked()
}

/// An in-place product-account prompt for AI Chat or Review. It never replaces or speaks for the
/// selected agent/model's own authentication.
pub fn show_product_prompt(app: &mut SolveApp, ui: &mut Ui, context: PromptContext) -> bool {
    show_inline_sign_in(app, ui, context.message(), context.handle())
}

/// The short code and explicit actions, with a manual address behind a disclosure. Shared by the
/// account menu and the Chat/Review inline prompts so both surfaces can finish the same flow.
/// The browser action is requested only on the platform gesture that activated this button; an
/// app-injected press, a mixed gesture, or a replayed synthetic key cannot launch it.
fn waiting_sign_in_controls(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, surface: &str, browser_handle: &str, cancel_handle: &str) -> bool {
    let t = Tokens::get();
    let prompt = view.sign_in_prompt.as_ref();
    let prompt_id = prompt.map(|code| egui::Id::new((&code.user_code, &code.verification_uri, code.expires_at.0)));
    // Copy feedback and the manual disclosure belong to one surface and this exact challenge. A
    // replacement attempt starts collapsed and uncopied, even when the prior prompt is still cached.
    let state_id = ui.make_persistent_id(("sign_in_controls", surface));
    let (mut copied, mut manual) = ui.data(|data| {
        data.get_temp::<(Option<Id>, bool, bool)>(state_id)
            .filter(|(prior, _, _)| *prior == prompt_id)
            .map_or((false, false), |(_, copied, manual)| (copied, manual))
    });
    if let Some(code) = prompt {
        FileView::detail(ui, &crate::i18n::format("account.sign_in_code", &[("code", &code.user_code)]));
    }
    ui.add_space(t.space_8);
    let action = ui
        .add_enabled_ui(app.account.pending_action().is_none(), |ui| {
            ui.horizontal_wrapped(|ui| {
                let mut action = None;
                if let Some(code) = prompt {
                    let response = button(ui, app.tr("account.sign_in_browser"), Button::Primary);
                    publish(browser_handle, &response);
                    if app.trusted_click(&response) && !device_code_expired(code) {
                        action = Some(Action::OpenSignInBrowser);
                    }
                    ui.add_space(t.space_8);
                    let label = if copied { "account.device_code_copied" } else { "account.copy_device_code" };
                    let copy = button(ui, app.tr(label), Button::Normal);
                    publish(&format!("{browser_handle}:copy"), &copy);
                    if app.trusted_click(&copy) && !device_code_expired(code) {
                        ui.ctx().copy_text(code.user_code.clone());
                        copied = true;
                    }
                    ui.add_space(t.space_8);
                }
                let response = button(ui, app.tr("account.sign_in_cancel"), Button::Normal);
                publish(cancel_handle, &response);
                if response.clicked() { Some(Action::CancelSignIn) } else { action }
            })
            .inner
        })
        .inner;
    if let Some(address) = prompt.and_then(|code| manual_address(&code.verification_uri)) {
        ui.add_space(t.space_8);
        let response = crate::ui_kit::disclosure_label_button(ui, app.tr("account.sign_in_manually"), manual);
        publish(&format!("{browser_handle}:manual"), &response);
        if response.clicked() {
            manual = !manual;
        }
        if manual {
            ui.add_space(t.space_8);
            FileView::detail(ui, &crate::i18n::format("account.sign_in_address", &[("url", address)]));
        }
    }
    ui.data_mut(|data| data.insert_temp(state_id, (prompt_id, copied, manual)));
    if let Some(action) = action {
        app.account.request(action);
    }
    action.is_some()
}

/// The manual fallback shows only a safe HTTPS origin and path. Query and fragment can carry the
/// provider's one-time code or other account data, so the disclosure never reveals them.
pub(super) fn manual_address(uri: &str) -> Option<&str> {
    let address = uri.split(['?', '#']).next().unwrap_or_default();
    let rest = address.strip_prefix("https://")?;
    let authority = rest.split('/').next().unwrap_or_default();
    let host = authority.split(':').next().unwrap_or_default();
    (!host.is_empty() && !rest.bytes().any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace() || byte == b'\\' || byte == b'@'))
        .then_some(address)
}

/// A local, in-place sign-in prompt for a refusal surface such as Chat or Review. It only
/// enqueues the same explicit action the account menu uses; it never opens a browser itself.
/// While a login waits it shows the same code, copy, browser and cancel controls
/// as the account menu, so the surface that refused the operation can complete the flow.
/// `handle` must be unique on the surface so scripted UI checks can address the button.
pub fn show_inline_sign_in(app: &mut SolveApp, ui: &mut Ui, message_id: &str, handle: &str) -> bool {
    if !app.account.is_installed() {
        return false;
    }
    if upgrade_required(app.account.view(), app.account.notice().map(|refusal| refusal.code)) {
        show_upgrade_prompt(app, ui, "account_context_upgrade", &format!("{handle}:upgrade"));
        ui.add_space(Tokens::get().space_4);
        return true;
    }
    if !app.account.view().product_sign_in_required() {
        return false;
    }
    let view = app.account.view().clone();
    if view.sign_in_state == SignInState::Idle {
        FileView::detail(ui, app.tr(message_id));
    }
    sign_in_controls(app, ui, &view, handle, handle, &format!("{handle}:browser"), &format!("{handle}:cancel"));
    if let Some(notice) = app.account.notice() {
        text(ui, &refusal_text(app, notice.code), Text::Error("account_context_notice"));
    }
    ui.add_space(Tokens::get().space_4);
    true
}

fn device_code_expired(code: &super::DeviceCode) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    code.expires_at.0 <= now
}

fn sign_in_controls(
    app: &mut SolveApp,
    ui: &mut Ui,
    view: &AccountView,
    surface: &str,
    handle: &str,
    browser_handle: &str,
    cancel_handle: &str,
) -> bool {
    let pending = app.account.pending_action();
    let mut described = false;
    let label = match view.sign_in_state {
        SignInState::Recovering | SignInState::PendingVerification => return false,
        SignInState::IdentityExpired => {
            FileView::detail(ui, app.tr("account.identity_expired"));
            described = true;
            "account.sign_in"
        }
        SignInState::Starting => {
            FileView::detail(ui, app.tr("account.sign_in_starting"));
            return false;
        }
        SignInState::Waiting if !view.sign_in_prompt.as_ref().is_some_and(device_code_expired) => {
            FileView::detail(ui, app.tr("account.sign_in_waiting"));
            return waiting_sign_in_controls(app, ui, view, surface, browser_handle, cancel_handle);
        }
        SignInState::Waiting | SignInState::Expired | SignInState::Failed => {
            let text = if view.sign_in_state != SignInState::Failed {
                app.tr("account.sign_in_expired").to_string()
            } else {
                view.sign_in_error.map(|code| refusal_text(app, code)).unwrap_or_else(|| app.tr("account.sign_in_failed").to_string())
            };
            FileView::detail(ui, &text);
            described = true;
            "account.sign_in_retry"
        }
        SignInState::Idle if pending == Some(Action::SignIn) => "account.signing_in",
        SignInState::Idle => "account.sign_in",
    };
    if described {
        ui.add_space(Tokens::get().space_8);
    }
    let response = ui.add_enabled_ui(pending.is_none(), |ui| button(ui, app.tr(label), Button::Primary)).inner;
    publish(handle, &response);
    if response.clicked() {
        app.account.request(Action::SignIn);
    }
    response.clicked()
}

fn publish(name: &str, response: &egui::Response) {
    crate::scenario::publish_handle(name, response.rect.center());
    crate::scenario::publish_rect(name, response.rect);
}

pub(crate) fn refusal_text(app: &SolveApp, code: RefusalCode) -> String {
    app.tr(refusal_id(code)).to_string()
}

/// The message id of [`refusal_text`], for words shown later (#122).
pub(crate) fn refusal_id(code: RefusalCode) -> &'static str {
    match code {
        RefusalCode::AuthRequired => "account.reason_auth_required",
        RefusalCode::AuthUnavailable => "account.reason_auth_unavailable",
        RefusalCode::EmailUnverified => "account.reason_email_unverified",
        RefusalCode::AccountDisabled => "account.reason_account_disabled",
        RefusalCode::CapabilityDenied => "account.reason_capability_denied",
        RefusalCode::VersionUnsupported => "account.reason_version_unsupported",
        RefusalCode::ProtocolUnsupported => "account.reason_protocol_unsupported",
        RefusalCode::UnsafeToStart => "account.reason_unsafe_to_start",
        RefusalCode::CreditsExhausted => "account.zero_credits",
        RefusalCode::CreditsHeld => "account.credits_held",
        RefusalCode::OperationConflict | RefusalCode::OperationFinalized | RefusalCode::OperationOwnedElsewhere => "account.reason_operation",
    }
}
