//! The Review panel: run a sheet-metal DFM check by hand, read its report, and hand one report
//! to the Assistant.
//!
//! The check is the host's own manual entry (`dfm.check`), so it runs without the Assistant being
//! open and without a model connection. The report is the project's stored run: this panel reads
//! it with `inspect.dfm` and shows the run id, the outcome, the rule rows and every finding with
//! its measured and required value. Selecting a row locates the finding in the viewport, and a
//! label picked in the viewport selects the same row, because both sides read the one selection
//! the viewport keeps.
//!
//! The card can be dragged onto the Assistant, where it becomes a draft attachment of the next
//! message. The attachment names the run it came from, and the message reads that run at send
//! time, so a newer check does not replace what the person chose to send.

#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

use egui::{Color32, Rect, RichText, Sense, Stroke, pos2, vec2};
use serde_json::Value;
use intcad_entitlement::RefusalCode;
#[cfg(not(target_arch = "wasm32"))]
use intcad_entitlement::{Capability, EntryCategory, UpperBound};

use crate::SolveApp;
use crate::dfm_chat::Card;
use crate::i18n::{format as trf, tr};
use crate::theme::Tokens;

/// How often a running check asks for its report, in seconds.
const POLL_SECONDS: f64 = 0.4;
/// How many findings the list shows; the rest are counted under it, so a huge report stays cheap.
const MAX_ROWS: usize = 200;
/// The finding states in the order the list groups them; any other state is listed last as not
/// covered, so a finding no rule could judge is never dropped from the report.
const GROUPS: [&str; 4] = ["failed", "advisory", "checked", "passed"];

/// What the Review panel keeps between frames.
#[derive(Default)]
pub struct State {
    /// The report on show, if a check has finished for this project.
    pub card: Option<Card>,
    /// The run the card shows.
    pub run: Option<String>,
    /// A check this panel started is still running or being stopped.
    pub running: bool,
    /// The person asked to stop the exact run; its report still decides commit versus release.
    pub cancelling: bool,
    /// Why the check could not run or did not finish.
    pub error: Option<String>,
    /// When the panel last asked for the report, in the frame clock's seconds.
    polled: f64,
    /// The run id of the card being dragged towards the Assistant.
    pub dragging: Option<String>,
    /// Where the pointer last was while the report was dragged: the release frame may not carry a
    /// position when the drop lands on the Assistant's web view.
    drag_at: Option<egui::Pos2>,
    /// The design whose report the panel has looked for, so opening it again does not.
    document: Option<String>,
    /// Polls in a row where the service was idle and no new run had appeared yet: the worker may
    /// not have picked the job up, and a check that never records is told as a failure later.
    quiet: u8,
    /// The "what was not checked" list is unfolded.
    pub not_checked_open: bool,
    /// The run this panel started and is polling, while one runs.
    pub(crate) mapped_run: Option<String>,
}

impl State {
    /// Forget the report: a new design, a new project or a closed panel has nothing to show.
    /// A check that is still running keeps its run id so polling can finish it.
    pub fn clear(&mut self) {
        let mapped_run = self.mapped_run.take();
        let running = self.running;
        let cancelling = self.cancelling;
        *self = Self { mapped_run, running, cancelling, ..Self::default() };
    }
}

/// Whether this panel can run a check here: the desktop build has the background worker, the
/// browser build has neither a project store nor a worker.
pub fn available() -> bool {
    !cfg!(target_arch = "wasm32")
}

fn refusal_name(code: RefusalCode) -> &'static str {
    match code {
        RefusalCode::AuthRequired => "AUTH_REQUIRED",
        RefusalCode::EmailUnverified => "EMAIL_UNVERIFIED",
        RefusalCode::AccountDisabled => "ACCOUNT_DISABLED",
        RefusalCode::CapabilityDenied => "CAPABILITY_DENIED",
        RefusalCode::VersionUnsupported => "VERSION_UNSUPPORTED",
        RefusalCode::ProtocolUnsupported => "PROTOCOL_UNSUPPORTED",
        RefusalCode::UnsafeToStart => "UNSAFE_TO_START",
        RefusalCode::AuthUnavailable => "AUTH_UNAVAILABLE",
    }
}

fn coded(code: RefusalCode, message: impl std::fmt::Display) -> String {
    format!("{}: {message}", refusal_name(code))
}

#[cfg(not(target_arch = "wasm32"))]
fn verified_review_bound(app: &SolveApp) -> Result<Duration, String> {
    match app.budget.bound(Capability::Review, EntryCategory::ReviewPanel) {
        UpperBound::Verified(bound) => Ok(bound),
        UpperBound::Unverified => Err(coded(RefusalCode::UnsafeToStart, "this Review path has no verified safe-stop bound")),
    }
}

/// The persisted stop deadline for one Review run: the earlier of the measured
/// safe-stop window and what is left of the server's execution grant.
///
/// `Reservation.stop_at_ms` is a wall-clock absolute millisecond value that the
/// host persists and the DFM service compares against `now_ms()`, so the
/// grant's monotonic remaining time is passed in already converted. Passing
/// `None` means no monotonic clock is installed, and only the measured window
/// applies — the same shape as `control.rs::authorization_bound`.
#[cfg(not(target_arch = "wasm32"))]
fn review_stop_at_ms(now_ms: u64, bound: Duration, grant_remaining: Option<Duration>) -> u64 {
    let window = u64::try_from(bound.as_millis()).unwrap_or(u64::MAX);
    let allowed = match grant_remaining {
        Some(remaining) => u64::try_from(remaining.as_millis()).unwrap_or(u64::MAX).min(window),
        None => window,
    };
    now_ms.saturating_add(allowed)
}

/// Prepare one local Review run: check the measured safe-stop bound and reserve the run id and
/// its local stop deadline. No account, server grant or durable billing row is involved.
#[cfg(not(target_arch = "wasm32"))]
fn prepare_review(app: &mut SolveApp) -> Result<(String, u64), String> {
    let bound = verified_review_bound(app)?;
    let now = solidcraft_engine::validation::now_ms();
    let stop_at_ms = review_stop_at_ms(now, bound, None);
    let run = solidcraft_engine::validation::generate_run_id(now);
    app.dfm_review.mapped_run = Some(run.clone());
    app.dfm_review.cancelling = false;
    Ok((run, stop_at_ms))
}

/// Start one check from the panel and keep it on show while it runs. Nothing of the Assistant is
/// needed: the entry is the host's own, and a refusal is the panel's error, not a chat notice.
pub fn start(app: &mut SolveApp) {
    app.dfm_review.error = None;
    app.dfm_review.dragging = None;
    if !available() {
        app.dfm_review.error = Some(tr("ui.dfm_review_unavailable").to_string());
        return;
    }
    if app.dfm_review.running {
        // A second click while it runs starts nothing.
        return;
    }
    if let Err(error) = start_local(app) {
        app.dfm_review.error = Some(error);
    }
}

/// Prepare the local run and dispatch exactly the reserved run. A service failure before dispatch
/// changed nothing and leaves the panel ready for another press.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_local(app: &mut SolveApp) -> Result<(), String> {
    let (run, stop_at_ms) = prepare_review(app)?;
    let reservation = intcad_client_dfm::dfm::run::Reservation { run_id: run.clone(), operation_id: format!("local-{run}"), stop_at_ms };
    match intcad_client_dfm::dfm::service::start_reserved(&mut app.session, reservation) {
        Ok(_) => {
            app.dfm_review.running = true;
            app.dfm_review.cancelling = false;
            app.dfm_review.polled = 0.0;
            app.dfm_review.quiet = 0;
            Ok(())
        }
        Err(error) => {
            app.dfm_review.mapped_run = None;
            Err(coded(RefusalCode::UnsafeToStart, format!("the Review check did not start: {error}")))
        }
    }
}

/// Stop the live check. A worker that already finished may have produced a report, so the exact
/// run's terminal evidence decides whether its report is shown.
pub fn cancel(app: &mut SolveApp) {
    if available() {
        crate::agent_chat::cancel_dfm(app);
    }
    if app.dfm_review.running {
        app.dfm_review.cancelling = true;
    }
}

/// Read the project's newest report into the panel, without running anything. A project with no
/// finished check leaves the panel empty, ready for its Run button.
pub fn reload(app: &mut SolveApp) {
    if !available() {
        return;
    }
    let card = crate::dfm_chat::refresh_run(app, None);
    if card.available {
        adopt(app, card);
    }
}

/// While a check this panel started runs, read its report until it finishes. A frame that finds
/// it finished shows the new run, or the reason it failed. The panel asks every [`POLL_SECONDS`],
/// not every frame: the worker writes its record once, and each ask is a project read.
pub fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.dfm_review.running || !available() {
        return;
    }
    let now = ctx.input(|i| i.time);
    let waited = now - app.dfm_review.polled;
    if (0.0..POLL_SECONDS).contains(&waited) {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(POLL_SECONDS - waited));
        return;
    }
    app.dfm_review.polled = now;
    ctx.request_repaint();
    let Some(run) = app.dfm_review.mapped_run.clone() else {
        app.dfm_review.running = false;
        app.dfm_review.error = Some(tr("ui.dfm_review_did_not_finish").to_string());
        return;
    };
    // Read only the exact reserved run. The service's `last_run` and `active_run` are diagnostics,
    // never this run's identity.
    let card = crate::dfm_chat::refresh_run(app, Some(&run));
    match card.outcome.as_deref() {
        _ if card.report_produced => {
            app.dfm_review.running = false;
            app.dfm_review.cancelling = false;
            app.dfm_review.error = None;
            adopt(app, card);
        }
        Some("cancelled" | "failed") if !card.report_produced => {
            app.dfm_review.running = false;
            app.dfm_review.cancelling = false;
            app.dfm_review.error = Some(tr("ui.dfm_review_did_not_finish").to_string());
        }
        _ => {
            // No terminal evidence yet. While the service runs or the person has asked to stop,
            // keep waiting for that exact run.
            let status = crate::agent_chat::dfm_state();
            if status.running || app.dfm_review.cancelling {
                app.dfm_review.quiet = 0;
                return;
            }
            app.dfm_review.quiet = app.dfm_review.quiet.saturating_add(1);
            if app.dfm_review.quiet < 5 {
                return;
            }
            app.dfm_review.running = false;
            app.dfm_review.cancelling = false;
            app.dfm_review.error = Some(tr("ui.dfm_review_did_not_finish").to_string());
        }
    }
}

/// Show `card` and let the viewport draw its marks, so a row and a label address one finding.
fn adopt(app: &mut SolveApp, card: Card) {
    app.dfm_review.run = Some(card.run_id.clone()).filter(|run| !run.is_empty());
    crate::dfm_chat::show_marks(app, &card);
    app.dfm_chat.card = Some(card.clone());
    app.dfm_review.card = Some(card);
}

/// The report card's run as the Assistant's attachment: the run to read again when the message is
/// sent, and what the chip says.
pub fn attachment(app: &mut SolveApp, run: &str) -> Result<crate::agent_chat::attach::Attachment, crate::i18n::Phrase> {
    // The card on show is the report itself; only a run the panel does not show is read back.
    let card = match app.dfm_review.card.clone().filter(|card| card.run_id == run) {
        Some(card) => card,
        None => crate::dfm_chat::refresh_run(app, Some(run)),
    };
    if card.status == "error" {
        return Err(card.error.map_or_else(|| crate::i18n::Phrase::id("ui.dfm_review_unreadable"), crate::i18n::Phrase::theirs));
    }
    if card.run_id.is_empty() || card.run_id != run {
        return Err(crate::i18n::Phrase::format("ui.dfm_review_no_such_run", &[("run", run)]));
    }
    Ok(crate::agent_chat::attach::Attachment::dfm_report(&card))
}

/// The Assistant's panel takes a dropped report: say so while the card is dragged over it.
pub fn drag_hint(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(_run) = app.dfm_review.dragging.as_deref() else { return };
    // While the pointer is over the Assistant's web view the app may not be told a position on
    // the frame the button comes up, so the drag remembers the last one it was told.
    if let Some(at) = ctx.input(|i| i.pointer.latest_pos()) {
        app.dfm_review.drag_at = Some(at);
    }
    let Some(rect) = app.agent_chat.drop_rect else { return };
    let t = Tokens::get();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("sc_dfm_review_drop_hint")));
    let zone = rect.shrink(6.0);
    painter.rect(zone, t.radius_xl, t.accent.gamma_multiply(0.16), Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    let font = egui::FontId::proportional(t.font_heading);
    let text = painter.layout(tr("ui.dfm_review_drop_hint").to_string(), font, t.text, (zone.width() - 24.0).max(40.0));
    painter.galley(zone.center() - text.size() / 2.0, text, t.text);
    crate::scenario::publish_rect("dfm_review:drop_hint", zone);
}

/// The pointer was released after dragging a report: over the Assistant it becomes an attachment,
/// anywhere else the drag is dropped.
pub fn release(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(run) = app.dfm_review.dragging.clone() else { return };
    let (released, at) = ctx.input(|i| (i.pointer.any_released(), i.pointer.latest_pos()));
    if !released {
        return;
    }
    app.dfm_review.dragging = None;
    let at = at.or(app.dfm_review.drag_at.take());
    if let (Some(at), Some(rect)) = (at, app.agent_chat.drop_rect)
        && rect.contains(at)
    {
        attach_to_assistant(app, &run);
    }
    ctx.request_repaint();
}

/// Put the report on the Assistant's next message, or say why it cannot be.
pub fn attach_to_assistant(app: &mut SolveApp, run: &str) {
    match attachment(app, run) {
        Ok(file) => {
            if let Err(reason) = crate::agent_chat::attach_ready(app, file) {
                crate::agent_chat::notify(app, reason, true);
            }
        }
        Err(reason) => crate::agent_chat::notify(app, reason, true),
    }
}

/// The panel's contents, below the rail's title strip.
pub fn panel(app: &mut SolveApp, ui: &mut egui::Ui, area: Rect) {
    // A design the panel has not seen yet: show the report the project already has, if any. A
    // report of another design is never shown for this one.
    let document = app.session.document_stamp().document_id;
    if app.dfm_review.document.as_deref() != Some(document.as_str()) {
        app.dfm_review.clear();
        app.dfm_review.document = Some(document);
        reload(app);
    }
    let t = Tokens::get();
    // A sign-in that started at Review's prompt returns keyboard focus to the panel's first
    // control when it completes and the prompt disappears.
    let return_focus = crate::account::take_prompt_focus_return(app, ui.ctx(), crate::account::PromptContext::Review);
    let mut child =
        ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(vec2(t.space_12, t.space_8))).layout(egui::Layout::top_down(egui::Align::Min)));
    let ui = &mut child;
    actions(app, ui, return_focus);
    ui.add_space(t.space_8);
    // Product sign-in is a structured account state, independent of the check's refusal.
    if crate::account::show_product_prompt(app, ui, crate::account::PromptContext::Review) {
        ui.add_space(t.space_8);
    }
    if let Some(error) = app.dfm_review.error.clone() {
        crate::ui_kit::text(ui, &error, crate::ui_kit::Text::Error(&error));
        ui.add_space(t.space_8);
    }
    let Some(card) = app.dfm_review.card.clone() else {
        if !app.dfm_review.running {
            crate::ui_kit::text(ui, tr("ui.dfm_review_empty"), crate::ui_kit::Text::Note(tr("ui.dfm_review_empty")));
        }
        return;
    };
    card_header(app, ui, &card);
    ui.add_space(t.space_8);
    // The list takes the room left above the footer; "not checked" is a folded line, because the
    // report's own list of what no rule covered is long and is read when someone looks for it.
    let footer = t.space_16 * 2.0;
    let list_height = (ui.available_height() - footer).max(t.control_height * 2.0);
    findings(app, ui, &card, list_height);
    let missing = card.not_checked.lines().filter(|line| !line.trim().is_empty()).count();
    if missing > 0 {
        ui.add_space(t.space_4);
        let label = trf("ui.dfm_review_not_checked", &[("n", &missing.to_string())]);
        let open = app.dfm_review.not_checked_open;
        let (rect, row) = ui.allocate_exact_size(vec2(ui.available_width(), t.control_height * 0.8), Sense::click());
        let icon = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height())).shrink(t.form_icon_inset);
        let fold = crate::ui_kit::disclosure_button_at(ui, icon, open, &label);
        let galley = ui.painter().layout_no_wrap(label.clone(), egui::FontId::proportional(t.font_caption), t.text_dim);
        ui.painter().galley(pos2(icon.right() + t.space_4, rect.center().y - galley.size().y / 2.0), galley, t.text_dim);
        if row.clicked() || fold.clicked() {
            app.dfm_review.not_checked_open = !open;
        }
        if open {
            ui.label(RichText::new(&card.not_checked).font(egui::FontId::proportional(t.font_caption)).color(t.text_dim));
        }
    }
}

/// Run, cancel and the running state. `return_focus` moves keyboard focus from a completed
/// product sign-in prompt to the panel's first control.
fn actions(app: &mut SolveApp, ui: &mut egui::Ui, return_focus: bool) {
    let t = Tokens::get();
    if app.dfm_review.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(tr("ui.dfm_review_running")).font(egui::FontId::proportional(t.font_small)).color(t.text_dim));
        });
        let cancel_button = crate::ui_kit::button(ui, tr("ui.dfm_review_cancel"), crate::ui_kit::Button::Normal);
        if return_focus {
            cancel_button.request_focus();
        }
        if cancel_button.clicked() {
            cancel(app);
        }
        return;
    }
    let label = if app.dfm_review.card.is_some() { tr("ui.dfm_review_run_again") } else { tr("ui.dfm_review_run") };
    let response = crate::ui_kit::button(ui, label, crate::ui_kit::Button::Primary);
    crate::scenario::publish_target("review:run", response.rect);
    if return_focus {
        response.request_focus();
    }
    if response.clicked() {
        start(app);
    }
}

/// The card's top: its run, outcome and counts, and the grip that drags it to the Assistant.
fn card_header(app: &mut SolveApp, ui: &mut egui::Ui, card: &Card) {
    let t = Tokens::get();
    let run = card.run_id.clone();
    let outcome = card.status.clone();
    let freshness = card.freshness.clone();
    let counts = card.counts();
    let state = match outcome.as_str() {
        "running" => tr("ui.dfm_review_running"),
        "cancelled" => tr("ui.dfm_review_cancelled"),
        _ => tr("ui.dfm_review_done"),
    };
    let summary = trf(
        "ui.dfm_review_counts",
        &[
            ("failed", &count(&counts, "failed")),
            ("advisory", &count(&counts, "advisory")),
            ("checked", &count(&counts, "checked")),
            ("not_covered", &count(&counts, "unsupported")),
        ],
    );
    let drag = format!("{}\n{}", tr("ui.dfm_review_drag"), run);
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), t.control_height * 2.0), Sense::click_and_drag());
    let painter = ui.painter();
    let fill = if response.hovered() || response.dragged() { t.hover } else { t.panel };
    painter.rect_filled(rect, t.radius_md, fill);
    painter.rect_stroke(rect, t.radius_md, t.primary_border(t.border), egui::StrokeKind::Inside);
    let ink = t.text;
    let mut top = rect.top() + t.space_6;
    let title = painter.layout_no_wrap(state.to_string(), egui::FontId::proportional(t.font_label), ink);
    painter.galley(pos2(rect.left() + t.space_8, top), title.clone(), ink);
    top += title.size().y + t.space_2;
    let line = painter.layout_no_wrap(summary, egui::FontId::proportional(t.font_caption), t.text_dim);
    painter.galley(pos2(rect.left() + t.space_8, top), line.clone(), t.text_dim);
    top += line.size().y + t.space_2;
    let stale = matches!(freshness.as_str(), "staleModel" | "staleConfig" | "staleBoth");
    let note = if stale { format!("{} · {}", short_run(&run), tr("ui.dfm_review_stale")) } else { short_run(&run) };
    let ink = if stale { t.warning } else { t.text_dim };
    let g = painter.layout_no_wrap(note, egui::FontId::proportional(t.font_caption), ink);
    painter.galley(pos2(rect.left() + t.space_8, top), g, ink);
    response.clone().on_hover_text(drag);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, tr("ui.dfm_review_card")));
    crate::scenario::publish_target("review:card", rect);
    if response.drag_started() {
        app.dfm_review.dragging = Some(run.clone());
    }
    if response.dragged()
        && let Some(at) = ui.ctx().pointer_latest_pos()
    {
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("sc_dfm_review_ghost")));
        let text = painter.layout_no_wrap(tr("ui.dfm_review_dragging").to_string(), egui::FontId::proportional(t.font_small), t.on_accent);
        let size = text.size() + vec2(t.space_12, t.space_6);
        let at = at + vec2(t.space_12, t.space_12);
        let frame = Rect::from_min_size(at, size);
        painter.rect(frame, t.radius_md, t.form_primary_fill, Stroke::NONE, egui::StrokeKind::Inside);
        painter.galley(at + vec2(t.space_6, t.space_3), text, t.on_accent);
    }
}

fn count(counts: &Value, key: &str) -> String {
    counts.get(key).and_then(Value::as_u64).unwrap_or(0).to_string()
}

fn short_run(run: &str) -> String {
    run.chars().take(24).collect()
}

/// The rule rows, then the findings grouped by what they say: failures first, then advice, then
/// what was checked, and last what passed. A row selects its finding in the viewport.
fn findings(app: &mut SolveApp, ui: &mut egui::Ui, card: &Card, height: f32) {
    let t = Tokens::get();
    let selected = app.viewport.dfm.selected_key().map(|(run, id)| (run.to_string(), id.to_string())).or_else(|| app.dfm_chat.selected.clone());
    egui::ScrollArea::vertical().id_salt("sc_dfm_review_findings").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
        let mut shown = 0;
        let mut states: Vec<&str> = GROUPS.to_vec();
        for finding in &card.findings {
            if !states.contains(&finding.state.as_str()) {
                states.push(finding.state.as_str());
            }
        }
        for state in states {
            let rows: Vec<&crate::dfm_chat::Finding> = card.findings.iter().filter(|finding| finding.state == state).collect();
            if rows.is_empty() {
                continue;
            }
            ui.add_space(t.space_6);
            ui.label(
                RichText::new(format!("{} {}", rows.len(), state_word(state))).font(egui::FontId::proportional(t.font_caption)).color(t.text_dim),
            );
            for finding in rows {
                if shown >= MAX_ROWS {
                    return;
                }
                shown += 1;
                let is_selected = selected.as_ref().is_some_and(|(run, id)| run == &card.run_id && id == &finding.id);
                if row(ui, finding, is_selected) && available() {
                    // The row is this card's own: it never depends on which run the Assistant
                    // happens to show, so a check started from Chat does not stop these rows.
                    app.dfm_chat.selected = Some((card.run_id.clone(), finding.id.clone()));
                    app.viewport.select_dfm_finding(Some(&finding.id));
                }
            }
        }
        if shown == 0 {
            crate::ui_kit::text(ui, tr("ui.dfm_review_no_findings"), crate::ui_kit::Text::Note(tr("ui.dfm_review_no_findings")));
        } else if card.findings.len() > shown {
            let left = (card.findings.len() - shown).to_string();
            let more = trf("ui.dfm_review_more", &[("n", &left)]);
            crate::ui_kit::text(ui, &more, crate::ui_kit::Text::Note(&more));
        }
    });
}

fn state_word(state: &str) -> &'static str {
    match state {
        "failed" => tr("ui.dfm_review_failed"),
        "advisory" => tr("ui.dfm_review_advisory"),
        "checked" => tr("ui.dfm_review_checked"),
        "passed" => tr("ui.dfm_review_passed"),
        _ => tr("ui.dfm_review_not_covered"),
    }
}

fn state_ink(state: &str) -> Color32 {
    let t = Tokens::get();
    match state {
        "failed" => t.error,
        "advisory" => t.warning,
        "passed" | "checked" => t.text_dim,
        _ => t.warning,
    }
}

/// One finding: its state, its rule and what it applies to, and the measured and required values.
fn row(ui: &mut egui::Ui, finding: &crate::dfm_chat::Finding, selected: bool) -> bool {
    let t = Tokens::get();
    let width = ui.available_width();
    let lines: Vec<(String, Color32)> = {
        let mut lines = Vec::new();
        let mut head = format!("{} · {}", finding.rules.join(", "), finding.body);
        if let Some(feature) = &finding.feature
            && !feature.kind.is_empty()
        {
            head.push_str(&format!(" · {}{}", feature.kind, feature.number.map(|n| format!(" {n}")).unwrap_or_default()));
        }
        lines.push((head, t.text));
        if let Some(measured) = &finding.measured {
            let value = format!("{} {}", measured.value, measured.unit);
            let line = match &finding.requirement {
                Some(req) => trf("ui.dfm_review_value", &[("measured", &value), ("required", &format!("{} {}", req.value, req.unit))]),
                None => trf("ui.dfm_review_value_no_requirement", &[("measured", &value)]),
            };
            lines.push((line, t.text_dim));
        } else if let Some(reason) = &finding.reason {
            lines.push((reason.clone(), t.text_dim));
        }
        lines
    };
    let line_height = ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(t.font_caption)));
    let height = t.space_4 * 2.0 + line_height * lines.len() as f32;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, t.radius_sm, t.selected_bg);
    } else if response.hovered() {
        painter.rect_filled(rect, t.radius_sm, t.hover);
    }
    let ink = if selected { t.selected_ink } else { t.text };
    let mut y = rect.top() + t.space_4;
    for (at, (text, tone)) in lines.iter().enumerate() {
        let colour = if selected {
            t.selected_ink
        } else if at == 0 {
            unit_ink(&finding.state, ink)
        } else {
            *tone
        };
        let galley = painter.layout(text.clone(), egui::FontId::proportional(t.font_caption), colour, (rect.width() - t.space_8 * 2.0).max(20.0));
        painter.galley(pos2(rect.left() + t.space_8, y), galley, colour);
        y += line_height;
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, &finding.id));
    crate::scenario::publish_target(&format!("review:finding:{}", finding.id), rect);
    response.clicked()
}

fn unit_ink(state: &str, ink: Color32) -> Color32 {
    match state {
        "failed" | "advisory" => state_ink(state),
        _ => ink,
    }
}

#[cfg(test)]
#[path = "dfm_review_tests.rs"]
pub(crate) mod tests;
