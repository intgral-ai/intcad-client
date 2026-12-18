//! The home-page account summary, the permanent application-bar account button and the account
//! panel.

use std::time::{SystemTime, UNIX_EPOCH};

use egui::{Align, Align2, FontId, Id, Layout, Rect, Sense, Ui, pos2, vec2};
use intcad_entitlement::RefusalCode;

use crate::SolveApp;
use crate::theme::Tokens;
use crate::ui_kit::{BackingTooltipExt as _, Button, Container, FileView, Menu, Surface, Text, button, text};
use web_time::Instant;

use super::{AccountView, Action, ConfirmationFrame, SignInState, countdown};

const ACCOUNT_BUTTON: &str = "titlebar:account";
const PANEL_REQUEST: &str = "account_panel_requested";
const PANEL_ORIGIN: &str = "account_panel_keyboard_origin";
const RESTORE_PROMPT: &str = "account_panel_restore_prompt";
const ENTER_FOCUS: &str = "account_panel_enter_focus";
const PANEL_SIGN_IN_STATE: &str = "account_panel_sign_in_state";
const PANEL_FOCUS_PASS: &str = "account_panel_focus_pass";

#[derive(Clone, Copy)]
enum FocusRequest {
    Opening(Id),
    Transfer(Id),
}

impl FocusRequest {
    fn origin(self) -> Id {
        match self {
            Self::Opening(id) | Self::Transfer(id) => id,
        }
    }
}

#[derive(Clone, Copy)]
struct FocusPass {
    previous: Id,
    survived: bool,
    target: Option<Id>,
}

#[derive(Clone, Copy, Default)]
struct PanelRequest {
    keyboard_origin: Option<(PromptContext, Id)>,
    trusted: bool,
}

/// The product-account context an in-place prompt belongs to. Model authentication is a separate
/// provider concern and never uses this prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PromptContext {
    #[default]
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

    fn show_handle(self) -> &'static str {
        match self {
            Self::Chat => "agent_chat:show_sign_in",
            Self::Review => "review:show_sign_in",
        }
    }

    fn account_handle(self) -> &'static str {
        match self {
            Self::Chat => "agent_chat:account",
            Self::Review => "review:show_account",
        }
    }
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

/// Whether a queued action starts an explicit device sign-in.
fn starts_sign_in(action: Option<Action>) -> bool {
    matches!(action, Some(Action::SignIn | Action::SignInWithBrowser { .. } | Action::RetrySignIn { .. }))
}

/// The permanent account entry also explains why a configured account cannot be used.
fn account_state(app: &SolveApp, view: &AccountView) -> Option<AccountButton> {
    if !app.account.is_installed() {
        return None;
    }
    if view.sign_in_state.recovering() {
        return Some(AccountButton::Checking);
    }
    if matches!(view.sign_in_state, SignInState::StorageUnavailable | SignInState::RecoveryFailed)
        || needs_sign_out_attention(view)
        || upgrade_required(view, app.account.notice().map(|refusal| refusal.code))
    {
        return Some(AccountButton::Attention);
    }
    if view.signed_in {
        return Some(AccountButton::Credits { email: view.account_email.clone(), credits: view.available, stale: view.credits_stale });
    }
    if !view.sign_in_visible {
        return None;
    }
    if matches!(view.sign_in_state, SignInState::Starting | SignInState::Waiting | SignInState::Expired | SignInState::Failed)
        || starts_sign_in(app.account.pending_action())
        || app.account.pending_action() == Some(Action::OpenSignInBrowser)
    {
        return Some(AccountButton::SigningIn);
    }
    Some(AccountButton::SignIn)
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

/// The button's name for accessibility and its tooltip, in the order required by each surface.
fn account_label(state: &AccountButton) -> String {
    use crate::i18n::{format, tr};

    match state {
        AccountButton::SignIn => tr("account.a11y_signed_out").to_string(),
        AccountButton::SigningIn => tr("account.a11y_signing_in").to_string(),
        AccountButton::Checking => tr("account.a11y_checking").to_string(),
        AccountButton::Attention => tr("account.a11y_attention").to_string(),
        AccountButton::Credits { email: Some(email), credits: Some(credits), .. } => {
            format("account.a11y_credits", &[("email", email), ("credits", &credits.to_string())])
        }
        AccountButton::Credits { email: Some(email), credits: None, .. } => format("account.a11y_credits_unknown", &[("email", email)]),
        AccountButton::Credits { email: None, credits: Some(credits), .. } => {
            format("account.a11y_credits_no_email", &[("credits", &credits.to_string())])
        }
        AccountButton::Credits { email: None, credits: None, .. } => tr("account.a11y_credits_unknown_no_email").to_string(),
    }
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
    let Some(state) = account_state(app, app.account.view()) else {
        return;
    };
    let t = Tokens::get();
    let response = ui.interact(slot, Id::new(ACCOUNT_BUTTON), Sense::click());
    let highlight = slot.shrink(t.space_6 / 2.0);
    if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(highlight, t.radius_sm, t.app_bar_hover_button);
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if response.has_focus() {
        ui.painter().rect_stroke(highlight, t.radius_sm, egui::Stroke::new(t.space_2, t.app_bar_text), egui::StrokeKind::Inside);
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
    response.widget_info(|| {
        let _reading = crate::i18n::reading_order();
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), account_label(&state))
    });
    crate::scenario::publish_handle("titlebar:account", slot.center());
    crate::scenario::publish_rect("titlebar:account", slot);
    let report_capture = crate::issue_report::pending(app);
    let control_capture = !app.pending_shots.is_empty();
    let capturing = report_capture || control_capture;
    let response = if capturing { response } else { response.backing_on_hover_text(account_label(&state)) };
    // The panel hosts the shared challenge's copy feedback and manual disclosure. Clicking inside
    // must not dismiss it, or those secondary controls would close the surface they act on.
    let reported = Id::new("account_panel_opened");
    let enter_focus = Id::new(ENTER_FOCUS);
    let was_open = ui.ctx().data(|data| data.get_temp::<bool>(reported).unwrap_or(false));
    // A feature prompt asked for the panel in the same press that started sign-in. The popup is
    // opened through its remembered state, so it opens without a second press on the button.
    let requested = ui
        .data_mut(|data| data.remove_temp::<PanelRequest>(Id::new(PANEL_REQUEST)))
        .filter(|request| !control_capture || request.trusted);
    let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
    let closed_by_button = response.clicked() && was_open;
    let popup_id = egui::Popup::default_response_id(&response);
    let titlebar_open = response.clicked()
        && !egui::Popup::is_id_open(ui.ctx(), popup_id)
        && (!control_capture || app.trusted_press(&response).is_some());
    let blocked_by_control_capture = control_capture && requested.is_none() && !titlebar_open;
    let suppressed = report_capture || escape && was_open || blocked_by_control_capture;
    // Only a trusted activation can take priority over an accepted control capture.
    if !suppressed && control_capture {
        app.refuse_account_control_captures();
    }
    let popup = Container::new(ui.ctx(), Surface::Popup)
        .toggle_popup(&response)
        .frame(Menu::frame().inner_margin(egui::Margin::symmetric(t.space_16 as i8, t.space_16 as i8)))
        .close_behavior(crate::ui_kit::KEEP_OPEN_ON_CLICK);
    let popup = if suppressed {
        popup.open_memory(Some(egui::SetOpenCommand::Bool(false)))
    } else if let Some(requested) = requested {
        if let Some((origin, opener)) = requested.keyboard_origin {
            ui.data_mut(|data| {
                data.insert_temp(Id::new(PANEL_ORIGIN), origin);
                data.insert_temp(enter_focus, FocusRequest::Opening(opener));
            });
        }
        popup.open_memory(Some(egui::SetOpenCommand::Bool(true)))
    } else {
        if titlebar_open && !response.clicked_by(egui::PointerButton::Primary) {
            ui.data_mut(|data| data.insert_temp(enter_focus, FocusRequest::Opening(response.id)));
        }
        popup
    };
    popup.show(|ui| {
        let request = panel_focus_request(app, ui);
        if let Some(request) = request {
            ui.data_mut(|data| {
                data.insert_temp(Id::new(PANEL_FOCUS_PASS), FocusPass { previous: request.origin(), survived: false, target: None });
            });
        }
        crate::ui_kit::scope(ui, |ui| account_panel(app, ui, request));
        if let Some(request) = request {
            finish_panel_focus(ui, request);
        }
    });
    if egui::Popup::is_id_open(ui.ctx(), popup_id) {
        if !was_open {
            ui.data_mut(|data| data.insert_temp(reported, true));
            if app.account.view().sign_in_state != SignInState::StorageUnavailable {
                app.account.request(Action::PanelOpened);
            }
        }
        return;
    }
    app.account.confirmation_frame = ConfirmationFrame::NotShown;
    let origin = ui.data_mut(|data| {
        data.remove_temp::<bool>(reported);
        data.remove::<FocusRequest>(enter_focus);
        data.remove_temp::<(SignInState, bool, bool)>(Id::new(PANEL_SIGN_IN_STATE));
        data.remove_temp::<PromptContext>(Id::new(PANEL_ORIGIN))
    });
    // Pointer dismissal leaves focus on the clicked control. Escape returns to the contextual
    // keyboard entry if it still exists, or to the title bar.
    if closed_by_button || (escape && was_open) {
        response.request_focus();
        ui.ctx().request_repaint();
    }
    if escape && was_open && let Some(origin) = origin {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|data| data.insert_temp(Id::new(RESTORE_PROMPT), (pass, origin)));
    }
}

fn panel_focus_request(app: &SolveApp, ui: &Ui) -> Option<FocusRequest> {
    // The first popup pass sizes disabled widgets; wait for a usable panel.
    if ui.is_sizing_pass() {
        return None;
    }
    let view = app.account.view();
    let state = (view.sign_in_state, view.signed_in, starts_sign_in(app.account.pending_action()));
    let focused = ui.memory(|memory| memory.focused());
    let inside = focused.and_then(|id| ui.ctx().read_response(id)).is_some_and(|response| response.layer_id == ui.layer_id());
    let (request, changed) = ui.data_mut(|data| {
        let state_id = Id::new(PANEL_SIGN_IN_STATE);
        let previous = data.get_temp::<(SignInState, bool, bool)>(state_id);
        data.insert_temp(state_id, state);
        let entry = Id::new(ENTER_FOCUS);
        let request = data.get_temp::<FocusRequest>(entry);
        data.remove::<FocusRequest>(entry);
        (request, previous.is_some_and(|previous| previous != state))
    });
    if inside && changed && let Some(id) = focused {
        return Some(FocusRequest::Transfer(id));
    }
    request.filter(|request| focused.is_none_or(|id| id == request.origin()))
}

fn finish_panel_focus(ui: &Ui, request: FocusRequest) {
    let pass = ui.data_mut(|data| {
        let id = Id::new(PANEL_FOCUS_PASS);
        let pass = data.get_temp::<FocusPass>(id);
        data.remove::<FocusPass>(id);
        pass
    });
    let Some(pass) = pass else { return };
    if matches!(request, FocusRequest::Transfer(_)) && pass.survived {
        return;
    }
    if let Some(target) = pass.target {
        let moved = ui.memory_mut(|memory| {
            let focused = memory.focused();
            if focused != Some(target) && focused.is_none_or(|id| id == request.origin()) {
                memory.request_focus(target);
                true
            } else {
                false
            }
        });
        if moved {
            // The new control was drawn before the focus move. Paint its focus ring next.
            ui.ctx().request_repaint();
        }
    } else {
        ui.data_mut(|data| {
            let entry = Id::new(ENTER_FOCUS);
            if data.get_temp::<FocusRequest>(entry).is_none() {
                data.insert_temp(entry, request);
            }
        });
    }
}

/// Whether this build shows the permanent account entry in the title bar. A page-originated
/// Sign in action may lead there only when it exists.
pub(crate) fn account_entry_shown(app: &SolveApp) -> bool {
    account_state(app, &app.account.view()).is_some()
}

/// Bring the permanent account entry into view for a page-originated action. This opens the
/// same panel the title-bar control opens and starts no sign-in: only the panel's own trusted
/// press may do that.
pub(crate) fn request_account_panel(ctx: &egui::Context) {
    if let Some(response) = ctx.read_response(Id::new(ACCOUNT_BUTTON)) {
        response.request_focus();
    }
    ctx.data_mut(|data| {
        data.insert_temp(Id::new(PANEL_REQUEST), PanelRequest { keyboard_origin: None, trusted: false });
    });
    ctx.request_repaint();
}

pub(crate) fn account_panel_open(ctx: &egui::Context) -> bool {
    ctx.read_response(Id::new(ACCOUNT_BUTTON))
        .is_some_and(|response| egui::Popup::is_id_open(ctx, egui::Popup::default_response_id(&response)))
}

/// Close the sensitive account popup before an issue-report screenshot is queued.
pub(crate) fn close_account_panel(ctx: &egui::Context) {
    if let Some(response) = ctx.read_response(Id::new(ACCOUNT_BUTTON)) {
        egui::Popup::close_id(ctx, egui::Popup::default_response_id(&response));
    }
    ctx.data_mut(|data| data.remove_temp::<PanelRequest>(Id::new(PANEL_REQUEST)));
}

/// The account panel's fixed width, borders and inner padding included.
const ACCOUNT_PANEL_WIDTH: f32 = 320.0;

/// The permanent account panel: who is signed in, the available credits, and the one primary
/// action for the current state. Returns whether an explicit action was taken.
///
/// The panel shows one state at a time: signed out, starting, waiting, expired or failed, saved
/// sign-in recovery, signed in, sign-out pending/recovery/failed, and upgrade. The waiting state
/// shows the provider code for comparison, the page address and copy fallback behind its
/// disclosure, and the trusted browser action; every state follows the approved account-entry
/// design.
fn account_panel(app: &mut SolveApp, ui: &mut Ui, focus: Option<FocusRequest>) -> bool {
    let t = Tokens::get();
    let view = app.account.view().clone();
    let confirmation = app.account.signed_in_confirmation();
    let mut notice = app.account.notice().map(|refusal| refusal.code);
    let upgrade_required = upgrade_required(&view, notice);
    let pending = app.account.pending_action();
    // Opening the panel and a credit refresh have their own quiet pending states; the generic
    // "waiting for the action" line is for sign-in, sign-out and account switching only.
    let busy = pending.filter(|action| !matches!(action, Action::PanelOpened | Action::RefreshCredits));
    ui.set_width((ACCOUNT_PANEL_WIDTH - t.space_16 * 2.0).max(t.space_24 * 4.0));
    ui.spacing_mut().item_spacing = egui::vec2(0.0, 0.0);
    let mut action = false;
    let focus_on_open = focus.is_some();
    let title = app.tr("account.panel_title").to_string();
    text(ui, &title, Text::Heading("account_panel_title"));
    if view.sign_in_state == SignInState::StorageUnavailable {
        ui.add_space(t.space_16);
        panel_paragraph(ui, crate::i18n::tr_reading("account.storage_unavailable"), Text::Hint("account_panel_storage_unavailable"));
        return false;
    }
    if upgrade_required {
        ui.add_space(t.space_16);
        upgrade_controls(app, ui, focus_on_open);
        let saved_login = view.account_label.is_some() || view.sign_in_state.recovering() || view.sign_in_state == SignInState::RecoveryFailed;
        if saved_login && !needs_sign_out_attention(&view) {
            ui.add_space(t.space_8);
            let sign_out = ui.add_enabled_ui(pending.is_none(), |ui| button(ui, app.tr("account.sign_out"), Button::Small)).inner;
            publish("account:sign_out", &sign_out);
            if sign_out.clicked() {
                app.account.request(Action::SignOut);
                action = true;
            }
        }
    } else if view.sign_in_state.recovering() || view.sign_in_state == SignInState::RecoveryFailed {
        ui.add_space(t.space_16);
        let (retry, sign_out) = identity_recovery_controls(app, ui, &view, focus_on_open);
        if retry {
            app.account.request(Action::RefreshStatus);
        }
        if sign_out {
            app.account.request(Action::SignOut);
            action = true;
        }
    } else if needs_sign_out_attention(&view) {
        ui.add_space(t.space_16);
        if sign_out_controls(app, ui, &view, focus_on_open) {
            app.account.request(Action::SignOut);
            action = true;
        }
    } else if view.signed_in {
        (action, notice) = signed_in_panel(app, ui, &view, notice, busy, focus_on_open, confirmation);
    } else if view.sign_in_visible {
        action |= signed_out_panel(app, ui, &view, busy, focus);
    } else {
        ui.add_space(t.space_16);
        panel_paragraph(ui, crate::i18n::tr_reading("account.unavailable"), Text::Hint("account_panel_unavailable"));
    }
    if let Some(code) = notice.filter(|code| *code != RefusalCode::VersionUnsupported) {
        ui.add_space(t.space_16);
        panel_paragraph(ui, crate::i18n::tr_reading(refusal_id(code)), Text::Error("account_panel_notice"));
    }
    if busy.is_some() {
        ui.add_space(t.space_8);
        panel_paragraph(ui, crate::i18n::tr_reading("account.action_pending"), Text::Note("account_panel_pending"));
    }
    action
}

/// Signed out: why an account matters and the one primary browser sign-in action. Starting,
/// waiting, expired and failed attempts share the code, browser and retry controls below.
fn signed_out_panel(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, pending: Option<Action>, focus: Option<FocusRequest>) -> bool {
    let t = Tokens::get();
    ui.add_space(t.space_16);
    if view.sign_in_state == SignInState::Idle && !starts_sign_in(pending) {
        panel_paragraph(ui, crate::i18n::tr_reading("account.panel_signed_out"), Text::Hint("account_panel_signed_out"));
        ui.add_space(t.space_24);
        let label = app.tr("account.sign_in_with_browser").to_string();
        let response = button(ui, label, Button::Primary);
        publish("account:sign_in", &response);
        focus_on_entry(&response, focus.is_some());
        if response.clicked() {
            preserve_sign_in_focus(&response);
            start_panel_sign_in(app, ui.ctx(), app.trusted_press(&response), false);
            return true;
        }
        return false;
    }
    sign_in_controls(app, ui, view, focus)
}

/// Signed in: the account mark and email, the balance with any account or credits status,
/// the two secondary actions, and the deletion guide behind its disclosure.
fn signed_in_panel(
    app: &mut SolveApp,
    ui: &mut Ui,
    view: &AccountView,
    notice: Option<RefusalCode>,
    pending: Option<Action>,
    mut focus_on_open: bool,
    confirmation: bool,
) -> (bool, Option<RefusalCode>) {
    let t = Tokens::get();
    let mut action = false;
    ui.add_space(t.space_8);
    if confirmation {
        sign_in_steps(app, ui, 2);
        ui.add_space(t.space_8);
        sign_in_confirmation(ui, view);
        app.account.confirmation_frame = if ui.is_sizing_pass() { ConfirmationFrame::Sizing } else { ConfirmationFrame::Drawn };
        ui.add_space(t.space_16);
    }
    account_row(app, ui, view);
    ui.add_space(t.space_16);
    let heading = app.tr("account.credits").to_string();
    text(ui, &heading, Text::Heading("account_panel_credits"));
    ui.add_space(t.space_4);
    balance_row(app, ui, view);
    let balance_reason = if view.held > 0 {
        let held = crate::i18n::format_reading("account.panel_held", &[("held", &view.held.to_string())]);
        panel_paragraph(ui, &held, Text::Note("account_panel_held"));
        Some(RefusalCode::CreditsHeld)
    } else if view.available == Some(0) && !view.credits_stale {
        let zero = crate::i18n::tr_reading(if view.chat_available { "account.zero_credits_chat" } else { "account.zero_credits" });
        panel_paragraph(ui, zero, Text::Error("account_panel_zero"));
        Some(RefusalCode::CreditsExhausted)
    } else {
        None
    };
    let blocked = view.tool_blocked.filter(|code| {
        !matches!(code, RefusalCode::CreditsExhausted | RefusalCode::CreditsHeld | RefusalCode::VersionUnsupported)
    });
    if let Some(code) = blocked {
        ui.add_space(t.space_8);
        panel_paragraph(ui, crate::i18n::tr_reading(refusal_id(code)), Text::Error("account_panel_blocked"));
    }
    let unknown = view.available.is_none();
    if view.credits_stale || view.credits_refreshing || unknown {
        ui.add_space(t.space_8);
        if view.credits_stale || unknown {
            let status = credits_status(view);
            panel_paragraph(ui, &status, Text::Note("account_panel_status"));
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
        if focus_on_entry(&response, focus_on_open) {
            focus_on_open = false;
        }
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
        focus_on_entry(&switch, focus_on_open && enabled);
        if switch.clicked() {
            app.account.request(if let Some(pressed_at) = app.trusted_press(&switch) {
                Action::SwitchAccountWithBrowser { pressed_at }
            } else {
                Action::SwitchAccount
            });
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
    let notice = notice.filter(|&code| Some(code) != balance_reason && Some(code) != blocked);
    (action, notice)
}

/// The three sign-in steps in reading order: Browser, Confirm, Done.
const SIGN_IN_STEPS: [&str; 3] = ["account.steps_browser", "account.steps_confirm", "account.steps_done"];

/// Draw the step indicator with `current` (0-based) marked by weight, ink, a filled dot and an
/// underline, so the state is readable without colour. Completed steps carry a check mark. The
/// whole row is one accessible label: "Sign-in steps: step 2 of 3, Confirm".
fn sign_in_steps(app: &SolveApp, ui: &mut Ui, current: usize) {
    let t = Tokens::get();
    let height = t.space_24;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let rtl = crate::i18n::right_to_left(crate::i18n::language());
    let cell_width = rect.width() / SIGN_IN_STEPS.len() as f32;
    for (index, id) in SIGN_IN_STEPS.iter().enumerate() {
        let column = if rtl { SIGN_IN_STEPS.len() - 1 - index } else { index };
        let cell = Rect::from_min_size(pos2(rect.left() + cell_width * column as f32, rect.top()), vec2(cell_width, height));
        let is_current = index == current;
        let completed = index < current;
        let ink = if is_current { t.text } else { t.text_dim };
        let dot_radius = t.space_16 / 2.0;
        let dot_x = if rtl { cell.right() - t.space_8 } else { cell.left() + t.space_8 };
        let dot = Rect::from_center_size(pos2(dot_x, cell.center().y), vec2(t.space_16, t.space_16));
        if is_current {
            ui.painter().circle_filled(dot.center(), dot_radius, t.accent_soft);
        } else {
            ui.painter().circle_stroke(dot.center(), dot_radius, egui::Stroke::new(1.0, t.text_dim));
        }
        let glyph = if completed { "✓".to_string() } else { (index + 1).to_string() };
        let glyph_font = if is_current { crate::fonts::semibold(t.font_small) } else { FontId::proportional(t.font_small) };
        ui.painter().text(dot.center(), Align2::CENTER_CENTER, glyph, glyph_font, ink);
        let font = if is_current { crate::fonts::semibold(t.font_body) } else { FontId::proportional(t.font_body) };
        let galley = ui.painter().layout_no_wrap(app.tr(id).to_string(), font, ink);
        let text_x = if rtl { dot.left() - t.space_4 - galley.size().x } else { dot.right() + t.space_4 };
        let text_y = cell.center().y - galley.size().y / 2.0;
        ui.painter().galley(pos2(text_x, text_y), galley.clone(), ink);
        if is_current {
            let line_y = cell.bottom() - 2.0;
            ui.painter().line_segment([pos2(text_x, line_y), pos2(text_x + galley.size().x, line_y)], egui::Stroke::new(2.0, t.accent));
        }
    }
    let label = {
        let _reading = crate::i18n::reading_order();
        let name = crate::i18n::tr_reading(SIGN_IN_STEPS.get(current).copied().unwrap_or(SIGN_IN_STEPS[0]));
        crate::i18n::format("account.steps_a11y", &[("step", &(current + 1).to_string()), ("name", name)])
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &label));
}

/// **Signed in as …** or **Still signed in as …** with the email, in the success ink. The generic
/// wording stands in when the host knows no email.
fn sign_in_confirmation(ui: &mut Ui, view: &AccountView) {
    let t = Tokens::get();
    let label = if let Some(email) = view.account_email.as_deref() {
        let id = if view.same_account_returned { "account.still_signed_in_as" } else { "account.signed_in_as" };
        crate::i18n::format_reading(id, &[("email", email)])
    } else {
        let id = if view.same_account_returned { "account.still_signed_in" } else { "account.signed_in_confirmation" };
        crate::i18n::tr_reading(id).to_string()
    };
    let shown = wrap_panel_rtl(ui, &label, t.font_body, 0.0);
    let response = ui.add(egui::Label::new(egui::RichText::new(shown.as_ref()).font(FontId::proportional(t.font_body)).color(t.form_success)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &label));
}

/// The account mark, email and product name. With no known email, the product name stands in and
/// the Server account ID (when known) explains which account it is.
fn account_row(app: &SolveApp, ui: &mut Ui, view: &AccountView) {
    let t = Tokens::get();
    let mark = t.space_24;
    let rtl = crate::i18n::right_to_left(crate::i18n::language());
    let layout = if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), mark), layout, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(mark, mark), Sense::hover());
        ui.painter().circle_filled(rect.center(), mark / 2.0, t.accent_soft);
        if let Some(email) = &view.account_email {
            let initial = email.chars().next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
            ui.painter().text(rect.center(), Align2::CENTER_CENTER, initial, crate::fonts::semibold(t.font_label), t.text);
        } else {
            crate::icons::paint_ink(ui.painter(), rect.shrink(t.space_4), "account", t.text);
        }
        ui.add_space(t.space_8);
        let align = if rtl { Align::Max } else { Align::Min };
        ui.with_layout(Layout::top_down(align), |ui| {
            let name = view.account_email.as_deref().unwrap_or_else(|| crate::i18n::tr_reading("account.panel_title"));
            let display = crate::bidi::visual(name);
            let response = ui.add(egui::Label::new(egui::RichText::new(display.as_ref()).font(FontId::proportional(t.font_body)).color(t.text)));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), name));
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

/// Style the balance's number separately while following the localized pattern's visual order.
/// A fresh zero uses the semantic error ink; an unknown or stale balance stays neutral.
fn balance_row(app: &SolveApp, ui: &mut Ui, view: &AccountView) {
    let t = Tokens::get();
    let height = t.font_title + t.space_8;
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let value = view.available.map(|credits| credits.to_string()).unwrap_or_else(|| "…".to_string());
    let zero = view.available == Some(0) && !view.credits_stale;
    let ink = if zero { t.form_error } else { t.text };
    let pattern = app.tr("account.panel_balance");
    let (before, after) = pattern.split_once("{credits}").unwrap_or(("", ""));
    let body = FontId::proportional(t.font_body);
    let runs = [
        (before.trim().to_string(), body.clone(), t.text_dim, if before.ends_with(' ') { t.space_8 } else { 0.0 }),
        (value.clone(), FontId::monospace(t.font_title), ink, if after.starts_with(' ') { t.space_8 } else { 0.0 }),
        (after.trim().to_string(), body, t.text_dim, 0.0),
    ];
    let runs = runs.map(|(text, font, ink, gap)| (ui.painter().layout_no_wrap(text, font, ink), ink, gap));
    let width = runs.iter().map(|(galley, _, gap)| galley.size().x + gap).sum::<f32>();
    let rtl = crate::i18n::right_to_left(crate::i18n::language());
    let mut x = if rtl { (rect.right() - width).max(rect.left()) } else { rect.left() };
    for (galley, ink, gap) in runs {
        let size = galley.size();
        ui.painter().galley(pos2(x, rect.center().y - size.y / 2.0), galley, ink);
        x += size.x + gap;
    }
    let label = crate::i18n::format_reading("account.panel_balance", &[("credits", &value)]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &label));
}

/// "Not updated · …" with the snapshot's age, or that there is no snapshot yet.
fn credits_status(view: &AccountView) -> String {
    let Some(at) = view.credits_at else {
        return crate::i18n::tr_reading("account.credits_not_updated").to_string();
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    let age = now.saturating_sub(at.0);
    let when = if age < 60 {
        crate::i18n::tr_reading("account.checked_just_now").to_string()
    } else if age < 3_600 {
        crate::i18n::format_reading("account.checked_minutes_ago", &[("count", &(age / 60).to_string())])
    } else if age < 86_400 {
        crate::i18n::format_reading("account.checked_hours_ago", &[("count", &(age / 3_600).to_string())])
    } else {
        crate::i18n::format_reading("account.checked_days_ago", &[("count", &(age / 86_400).to_string())])
    };
    crate::i18n::format_reading("account.credits_checked", &[("when", &when)])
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
            let help = crate::i18n::format_reading("account.delete_guide_help", &[("url", guide.help_url)]);
            panel_paragraph(ui, &help, Text::Note("account_panel_delete_help"));
        }
        for step in guide.steps {
            // The host may pass a catalog id (localized here) or host-authored text.
            panel_paragraph(ui, crate::i18n::tr_reading(step), Text::Note("account_panel_delete_step"));
        }
    }
    panel_paragraph(ui, crate::i18n::tr_reading("account.delete_request_safety"), Text::Note("account_panel_delete_safety"));
}

fn needs_sign_out_attention(view: &AccountView) -> bool {
    view.sign_out_pending || view.sign_out_recovery || view.sign_out_error.is_some()
}

fn identity_recovery_controls(app: &SolveApp, ui: &mut Ui, view: &AccountView, focus_on_open: bool) -> (bool, bool) {
    let t = Tokens::get();
    let message = match view.sign_in_state {
        // Retrying cannot help until Intcad restarts; say so, with the store's own guidance.
        SignInState::RecoveryFailed if view.storage_refused => "account.storage_unavailable",
        SignInState::RecoveryFailed => "account.identity_recovery_failed",
        SignInState::PendingVerification => "account.identity_pending",
        _ => "account.identity_recovering",
    };
    if message == "account.storage_unavailable" {
        // A paragraph, as where the same guidance stands alone: it is too long for a detail line.
        panel_paragraph(ui, crate::i18n::tr_reading(message), Text::Hint("account_panel_storage_unavailable"));
    } else {
        panel_detail(ui, crate::i18n::tr_reading(message));
    }
    if let Some(label) = &view.account_label {
        panel_detail(ui, label);
    }
    ui.add_space(t.space_8);
    ui.add_enabled_ui(app.account.pending_action().is_none(), |ui| {
        let retry = button(ui, app.tr("account.identity_retry"), Button::Small);
        publish("account:identity_retry", &retry);
        focus_on_entry(&retry, focus_on_open);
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

fn upgrade_controls(app: &SolveApp, ui: &mut Ui, focus_on_open: bool) {
    let t = Tokens::get();
    panel_paragraph(ui, crate::i18n::tr_reading(refusal_id(RefusalCode::VersionUnsupported)), Text::Error("account_panel_upgrade"));
    ui.add_space(t.space_8);
    let response = button(ui, app.tr("account.upgrade"), Button::Small);
    publish("account:upgrade", &response);
    focus_on_entry(&response, focus_on_open);
    if app.trusted_click(&response) {
        crate::help::open_url(ui.ctx(), crate::update::RELEASES_PAGE);
    }
}

fn sign_out_controls(app: &SolveApp, ui: &mut Ui, view: &AccountView, focus_on_open: bool) -> bool {
    let t = Tokens::get();
    if view.sign_out_pending {
        panel_detail(ui, crate::i18n::tr_reading("account.signing_out"));
        return false;
    }
    let (label, handle) = if view.sign_out_recovery {
        panel_detail(ui, crate::i18n::tr_reading("account.sign_out_recovery"));
        ("account.finish_sign_out", "account:finish_sign_out")
    } else if let Some(code) = view.sign_out_error {
        panel_paragraph(ui, crate::i18n::tr_reading(refusal_id(code)), Text::Error("account_sign_out_error"));
        ("account.retry_sign_out", "account:retry_sign_out")
    } else {
        return false;
    };
    ui.add_space(t.space_8);
    let response = ui.add_enabled_ui(app.account.pending_action().is_none(), |ui| button(ui, app.tr(label), Button::Primary)).inner;
    publish(handle, &response);
    focus_on_entry(&response, focus_on_open);
    response.clicked()
}

enum ProductPrompt {
    Upgrade,
    Pending,
    SignIn,
}

fn product_prompt(app: &SolveApp) -> Option<ProductPrompt> {
    if !app.account.is_installed() {
        return None;
    }
    let view = app.account.view();
    if upgrade_required(view, app.account.notice().map(|refusal| refusal.code)) {
        Some(ProductPrompt::Upgrade)
    } else if !view.product_sign_in_required() {
        None
    } else if view.sign_in_state.pending() || starts_sign_in(app.account.pending_action()) {
        Some(ProductPrompt::Pending)
    } else {
        Some(ProductPrompt::SignIn)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn has_product_prompt(app: &SolveApp) -> bool {
    product_prompt(app).is_some()
}

/// An in-place product-account prompt for AI Chat or Review. It never replaces or speaks for the
/// selected agent/model's own authentication. The prompt is one line and holds no sign-in code,
/// copy, cancel or browser control: it leads to the account panel, where the flow continues.
pub fn show_product_prompt(app: &mut SolveApp, ui: &mut Ui, context: PromptContext) -> bool {
    let (message, action, handle, start) = match product_prompt(app) {
        Some(ProductPrompt::Upgrade) => ("account.prompt_upgrade_required", "account.title", context.account_handle(), false),
        Some(ProductPrompt::Pending) => ("account.prompt_sign_in_pending", "account.show_sign_in", context.show_handle(), false),
        Some(ProductPrompt::SignIn) => (context.message(), "account.prompt_sign_in", context.handle(), true),
        None => return false,
    };
    let response = prompt_line(app, ui, message, action, handle);
    let restore = Id::new(RESTORE_PROMPT);
    let pass = ui.ctx().cumulative_pass_nr();
    if ui.data(|data| data.get_temp::<(u64, PromptContext)>(restore)) == Some((pass, context)) {
        response.request_focus();
        ui.ctx().request_repaint();
        ui.data_mut(|data| data.remove_temp::<(u64, PromptContext)>(restore));
    }
    if response.clicked() {
        let pressed_at = app.trusted_press(&response);
        if !app.pending_shots.is_empty() && pressed_at.is_none() {
            return true;
        }
        app.refuse_account_control_captures();
        let keyboard_origin = (!response.clicked_by(egui::PointerButton::Primary)).then_some((context, response.id));
        ui.data_mut(|data| data.insert_temp(Id::new(PANEL_REQUEST), PanelRequest { keyboard_origin, trusted: pressed_at.is_some() }));
        ui.ctx().request_repaint();
        if start {
            start_prompt_sign_in(ui.ctx(), context);
            app.account.request(match pressed_at {
                Some(pressed_at) => Action::SignInWithBrowser { pressed_at },
                None => Action::SignIn,
            });
        }
    }
    true
}

/// The code shown large for comparison and the explicit actions, with the page address and copy
/// fallback behind **Use another device or browser**. When the opened address already carries the
/// code, copy moves into that disclosure; otherwise it sits beside the code the person must type.
/// The account panel is the one surface that finishes a device-code sign-in, so Chat and Review
/// prompts only lead here. The browser action is requested only on the platform gesture that
/// activated this button; an app-injected press, a mixed gesture, or a replayed synthetic key
/// cannot launch it.
fn waiting_sign_in_controls(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, focus: Option<FocusRequest>) -> bool {
    let t = Tokens::get();
    let prompt = view.sign_in_prompt.as_ref();
    let prompt_id = prompt.map(|code| {
        egui::Id::new((&code.user_code, &code.verification_uri, &code.verification_uri_complete, code.expires_at.0))
    });
    // Copy feedback and the manual disclosure belong to one surface and this exact challenge. A
    // replacement attempt starts collapsed and uncopied, even when the prior prompt is still cached.
    let state_id = ui.make_persistent_id("sign_in_controls");
    let (mut copied, mut manual) = ui.data(|data| {
        data.get_temp::<(Option<Id>, bool, bool)>(state_id)
            .filter(|(prior, _, _)| *prior == prompt_id)
            .map_or((false, false), |(_, copied, manual)| (copied, manual))
    });
    if let Some(code) = prompt {
        ui.add_space(t.space_8);
        let rtl = crate::i18n::right_to_left(crate::i18n::language());
        let layout = if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        ui.allocate_ui_with_layout(vec2(ui.available_width(), t.control_height), layout, |ui| {
            let response = ui.add(egui::Label::new(
                egui::RichText::new(&code.user_code).font(FontId::monospace(t.font_heading)).color(t.form_ink),
            ));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &code.user_code));
            if code.verification_uri_complete.is_none() {
                ui.add_space(t.space_8);
                copy_device_code(app, ui, code, &mut copied);
            }
        });
        ui.add_space(t.space_8);
        countdown_row(app, ui, code);
    }
    ui.add_space(t.space_8);
    let expired = prompt.is_some_and(device_code_expired);
    let action = ui
        .add_enabled_ui(app.account.pending_action().is_none(), |ui| {
            let rtl = crate::i18n::right_to_left(crate::i18n::language());
            let layout = if rtl {
                Layout::right_to_left(Align::Center).with_main_wrap(true)
            } else {
                Layout::left_to_right(Align::Center).with_main_wrap(true)
            };
            ui.allocate_ui_with_layout(vec2(ui.available_width(), t.control_height), layout, |ui| {
                let mut action = None;
                if prompt.is_some() {
                    let label = if view.sign_in_browser_opened { "account.open_page_again" } else { "account.sign_in_browser" };
                    let response = ui.add_enabled_ui(!expired, |ui| button(ui, app.tr(label), Button::Normal)).inner;
                    publish("account:sign_in_browser", &response);
                    focus_on_entry(&response, matches!(focus, Some(FocusRequest::Opening(_))));
                    if app.trusted_press(&response).is_some() && !expired {
                        action = Some(Action::OpenSignInBrowser);
                    }
                    ui.add_space(t.space_8);
                }
                // The challenge inserts other widgets ahead of Cancel. Keep its focus across
                // that layout change by giving its scope an ID independent of widget order.
                let response = ui
                    .scope_builder(egui::UiBuilder::new().id(Id::new("account:sign_in_cancel")), |ui| {
                        button(ui, app.tr("account.sign_in_cancel"), Button::Normal)
                    })
                    .inner;
                publish("account:sign_in_cancel", &response);
                focus_on_entry(&response, matches!(focus, Some(FocusRequest::Transfer(_))) || focus.is_some() && (prompt.is_none() || expired));
                if response.clicked() { Some(Action::CancelSignIn) } else { action }
            })
            .inner
        })
        .inner;
    if let Some(address) = prompt.and_then(|code| manual_address(&code.verification_uri)) {
        ui.add_space(t.space_8);
        let response = crate::ui_kit::disclosure_label_button(ui, app.tr("account.use_another_device"), manual);
        publish("account:sign_in_browser:manual", &response);
        if response.clicked() {
            manual = !manual;
        }
        if manual {
            ui.add_space(t.space_8);
            let label = app.tr("account.page_address").to_string();
            text(ui, &label, Text::Note("account_panel_page_address"));
            text(ui, address, Text::MonoNote("account_panel_page_address_value"));
            if let Some(code) = prompt.filter(|code| code.verification_uri_complete.is_some()) {
                ui.add_space(t.space_8);
                copy_device_code(app, ui, code, &mut copied);
            }
        }
    }
    ui.data_mut(|data| data.insert_temp(state_id, (prompt_id, copied, manual)));
    if let Some(action) = action {
        app.account.request(action);
    }
    action.is_some()
}

/// The copy fallback for the visible code. The clipboard write is local, but it stays disabled
/// while another action is pending, like every other waiting control.
fn copy_device_code(app: &SolveApp, ui: &mut Ui, code: &super::DeviceCode, copied: &mut bool) {
    let enabled = app.account.pending_action().is_none() && !device_code_expired(code);
    let label = if *copied { "account.device_code_copied" } else { "account.copy_device_code" };
    let response = ui.add_enabled_ui(enabled, |ui| button(ui, app.tr(label), Button::Normal)).inner;
    publish("account:sign_in_browser:copy", &response);
    if app.trusted_click(&response) && enabled {
        ui.ctx().copy_text(code.user_code.clone());
        *copied = true;
    }
}

/// **Code expires in** with the time left in the theme's monospace family, so the digits stay in
/// place while the countdown ticks. The pattern keeps the time where the translation puts it.
fn countdown_row(app: &SolveApp, ui: &mut Ui, code: &super::DeviceCode) {
    let t = Tokens::get();
    let time = countdown(code.expires_at, unix_now());
    let pattern = app.tr("account.code_expires");
    let (before, after) = pattern.split_once("{time}").unwrap_or((pattern, ""));
    let body = FontId::proportional(t.font_body);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), t.control_height), Sense::hover());
    let runs = [
        (before.trim().to_string(), body.clone(), t.text_dim),
        (time.clone(), FontId::monospace(t.font_body), t.text),
        (after.trim().to_string(), body, t.text_dim),
    ];
    let runs: Vec<_> = runs
        .into_iter()
        .filter(|(words, _, _)| !words.is_empty())
        .map(|(words, font, ink)| {
            let galley = ui.painter().layout_no_wrap(words, font, ink);
            (galley, ink)
        })
        .collect();
    let gap = t.space_4;
    let width = runs.iter().map(|(galley, _)| galley.size().x).sum::<f32>() + gap * runs.len().saturating_sub(1) as f32;
    let rtl = crate::i18n::right_to_left(crate::i18n::language());
    let mut x = if rtl { (rect.right() - width).max(rect.left()) } else { rect.left() };
    for (galley, ink) in runs {
        let size = galley.size();
        ui.painter().galley(pos2(x, rect.center().y - size.y / 2.0), galley, ink);
        x += size.x + gap;
    }
    let label = crate::i18n::format_reading("account.code_expires", &[("time", &time)]);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), &label));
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

/// The prompt's single row: a lock mark, the context message from the catalogs, and the one
/// action at the row's reading end. The decorative mark yields space to the message and action.
fn prompt_line(app: &SolveApp, ui: &mut Ui, message_id: &str, action_id: &str, handle: &str) -> egui::Response {
    let t = Tokens::get();
    let rtl = crate::i18n::right_to_left(crate::i18n::language());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), t.control_height), Sense::hover());
    let action = app.tr(action_id);
    let message = app.tr(message_id);
    let font = FontId::proportional(t.font_button);
    let message_font = FontId::proportional(t.font_body);
    let action_width = ui.painter().layout_no_wrap(action.to_string(), font.clone(), t.form_ink).size().x + t.space_8 * 2.0;
    let message_width = ui.painter().layout_no_wrap(message.to_string(), message_font.clone(), t.text).size().x;
    let mark_space = t.space_16 * 2.0;
    let leading = if action_width + message_width + mark_space + t.space_8 <= rect.width() {
        let mark_x = if rtl { rect.right() - t.space_16 } else { rect.left() + t.space_16 };
        let mark = Rect::from_center_size(pos2(mark_x, rect.center().y), vec2(t.space_16, t.space_16));
        crate::icons::glyphs::badge(ui.painter(), mark, "lock", t.text_dim);
        mark_space
    } else {
        0.0
    };
    let width = action_width.min(rect.width());
    let button_x = if rtl { rect.left() } else { rect.right() - width };
    let button_rect = Rect::from_min_size(pos2(button_x, rect.top()), vec2(width, rect.height()));
    let response = crate::ui_kit::button_at(ui, handle, button_rect, egui::RichText::new(action).font(font), Button::Small);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), crate::i18n::tr_reading(action_id)));
    publish(handle, &response);
    let (text_left, text_right) =
        if rtl { (button_rect.right() + t.space_8, rect.right() - leading) } else { (rect.left() + leading, button_rect.left() - t.space_8) };
    if text_left < text_right {
        let text_rect = Rect::from_min_max(pos2(text_left, rect.top()), pos2(text_right, rect.bottom()));
        let layout = if rtl { Layout::right_to_left(Align::Center) } else { Layout::left_to_right(Align::Center) };
        let label = ui
            .scope_builder(egui::UiBuilder::new().max_rect(text_rect).layout(layout), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(message).font(message_font).color(t.text)).truncate())
            })
            .inner;
        label.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), crate::i18n::tr_reading(message_id)));
        label.backing_on_hover_text(message);
    }
    response
}

/// Remember that the person started sign-in from a feature prompt, so that completing it returns
/// keyboard focus to that surface.
fn start_prompt_sign_in(ctx: &egui::Context, context: PromptContext) {
    ctx.data_mut(|data| data.insert_temp(Id::new("account_prompt_started"), context));
}

fn start_panel_sign_in(app: &mut SolveApp, ctx: &egui::Context, pressed_at: Option<Instant>, retry: bool) {
    // A new attempt from the account panel has no feature that should reclaim focus.
    ctx.data_mut(|data| data.remove_temp::<PromptContext>(Id::new("account_prompt_started")));
    let action = match (retry, pressed_at) {
        (true, pressed_at) => Action::RetrySignIn { pressed_at },
        (false, Some(pressed_at)) => Action::SignInWithBrowser { pressed_at },
        (false, None) => Action::SignIn,
    };
    app.account.request(action);
}

/// Whether the sign-in this prompt started has just completed, once. The Chat and Review panels
/// call it every frame, including after the prompt disappears, and move keyboard focus back into
/// their own surface. An attempt no longer queued or in progress stops tracking here.
pub(crate) fn take_prompt_focus_return(app: &SolveApp, ctx: &egui::Context, context: PromptContext) -> bool {
    let started = Id::new("account_prompt_started");
    if ctx.data(|data| data.get_temp::<PromptContext>(started)) != Some(context) {
        return false;
    }
    let view = app.account.view();
    if view.signed_in {
        ctx.data_mut(|data| data.remove_temp::<PromptContext>(started));
        ctx.request_repaint();
        return true;
    }
    if !view.sign_in_state.pending() && !starts_sign_in(app.account.pending_action()) {
        ctx.data_mut(|data| data.remove_temp::<PromptContext>(started));
    }
    false
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}

fn device_code_expired(code: &super::DeviceCode) -> bool {
    code.expires_at.0 <= unix_now()
}

fn sign_in_controls(app: &mut SolveApp, ui: &mut Ui, view: &AccountView, focus: Option<FocusRequest>) -> bool {
    let pending = app.account.pending_action();
    let t = Tokens::get();
    let step = match view.sign_in_state {
        SignInState::Waiting => Some(1),
        SignInState::Expired | SignInState::Failed => Some(usize::from(view.sign_in_challenge_received)),
        SignInState::Starting | SignInState::IdentityExpired => Some(0),
        SignInState::Idle if starts_sign_in(pending) => Some(0),
        SignInState::Idle | SignInState::Recovering | SignInState::PendingVerification
        | SignInState::RecoveryFailed | SignInState::StorageUnavailable => None,
    };
    if let Some(step) = step {
        sign_in_steps(app, ui, step);
        ui.add_space(t.space_8);
    }
    let mut described = false;
    let mut retry = false;
    let label = match view.sign_in_state {
        SignInState::Recovering | SignInState::PendingVerification | SignInState::RecoveryFailed | SignInState::StorageUnavailable => return false,
        SignInState::IdentityExpired => {
            panel_detail(ui, crate::i18n::tr_reading("account.identity_expired"));
            described = true;
            "account.sign_in"
        }
        SignInState::Starting => {
            panel_detail(ui, crate::i18n::tr_reading("account.sign_in_starting"));
            return waiting_sign_in_controls(app, ui, view, focus);
        }
        SignInState::Waiting => {
            let message = if view.sign_in_prompt.as_ref().is_some_and(|code| code.verification_uri_complete.is_some()) {
                "account.sign_in_compare"
            } else {
                "account.sign_in_enter"
            };
            panel_detail(ui, crate::i18n::tr_reading(message));
            if view.switch_account_pending {
                let hint = "account.switch_same_account_hint";
                panel_detail(ui, crate::i18n::tr_reading(hint));
            }
            return waiting_sign_in_controls(app, ui, view, focus);
        }
        SignInState::Expired | SignInState::Failed => {
            let id = if view.sign_in_state == SignInState::Failed {
                view.sign_in_error.map_or("account.sign_in_failed", refusal_id)
            } else {
                "account.sign_in_expired"
            };
            panel_detail(ui, crate::i18n::tr_reading(id));
            described = true;
            retry = true;
            "account.sign_in_retry"
        }
        SignInState::Idle if starts_sign_in(pending) => "account.signing_in",
        SignInState::Idle => "account.sign_in",
    };
    if described {
        ui.add_space(Tokens::get().space_24);
    }
    let response = ui.add_enabled_ui(pending.is_none(), |ui| button(ui, app.tr(label), Button::Primary)).inner;
    publish("account:sign_in", &response);
    focus_on_entry(&response, focus.is_some());
    if response.clicked() {
        preserve_sign_in_focus(&response);
        start_panel_sign_in(app, ui.ctx(), app.trusted_press(&response), retry);
    }
    response.clicked()
}

fn panel_detail(ui: &mut Ui, reading: &str) {
    let shown = wrap_panel_rtl(ui, reading, Tokens::get().font_label, 0.0);
    FileView::detail(ui, &shown)
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), reading));
}

fn panel_paragraph(ui: &mut Ui, reading: &str, style: Text<'_>) {
    let t = Tokens::get();
    let (size, inset) = match style {
        Text::Error(_) => (t.font_body, t.form_inset),
        Text::Note(_) => (t.font_small, 0.0),
        _ => (t.font_body, 0.0),
    };
    let shown = wrap_panel_rtl(ui, reading, size, inset);
    text(ui, &shown, style).widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), reading));
}

/// Break paragraphs in logical order, then put each fitted line in egui's visual order.
/// Reordering the whole paragraph first sends its opening words to the last wrapped line.
fn wrap_panel_rtl<'a>(ui: &Ui, reading: &'a str, font_size: f32, inset: f32) -> std::borrow::Cow<'a, str> {
    if !crate::bidi::has_rtl(reading) {
        return std::borrow::Cow::Borrowed(reading);
    }
    let width = ui.available_width() - 2.0 * inset;
    let font = FontId::proportional(font_size);
    let visual_line = |line: &str| {
        if crate::bidi::has_rtl(line) {
            // Keep the paragraph's direction when a later line begins with a Latin word.
            crate::bidi::visual(&format!("\u{200f}{line}")).into_owned()
        } else {
            line.to_owned()
        }
    };
    let mut shown = String::new();
    for (index, paragraph) in reading.split('\n').enumerate() {
        if index > 0 {
            shown.push('\n');
        }
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() {
                let candidate = format!("{line} {word}");
                if ui.painter().layout_no_wrap(visual_line(&candidate), font.clone(), egui::Color32::PLACEHOLDER).size().x <= width {
                    line = candidate;
                    continue;
                }
                shown.push_str(&visual_line(&line));
                shown.push('\n');
                line.clear();
            }
            line.push_str(word);
        }
        shown.push_str(&visual_line(&line));
    }
    std::borrow::Cow::Owned(shown)
}

fn focus_on_entry(response: &egui::Response, focus_on_open: bool) -> bool {
    if !focus_on_open || !response.enabled() {
        return false;
    }
    response.ctx.data_mut(|data| {
        let id = Id::new(PANEL_FOCUS_PASS);
        if let Some(mut pass) = data.get_temp::<FocusPass>(id) {
            pass.target.get_or_insert(response.id);
            data.insert_temp(id, pass);
        }
    });
    true
}

/// The focused button may disappear in the queued-start view before the host exposes Cancel.
fn preserve_sign_in_focus(response: &egui::Response) {
    if response.has_focus() {
        response.ctx.data_mut(|data| data.insert_temp(Id::new(ENTER_FOCUS), FocusRequest::Transfer(response.id)));
    }
}

fn publish(name: &str, response: &egui::Response) {
    response.ctx.data_mut(|data| {
        let id = Id::new(PANEL_FOCUS_PASS);
        // A disabled replacement (for example, Retry while its action is queued) cannot keep focus.
        if let Some(mut pass) = data.get_temp::<FocusPass>(id) && pass.previous == response.id && response.enabled() {
            pass.survived = true;
            data.insert_temp(id, pass);
        }
    });
    crate::scenario::publish_handle(name, response.rect.center());
    crate::scenario::publish_rect(name, response.rect);
}

/// The message ID for a refusal, for wording at the display surface (#122).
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
