//! Several open designs, as tabs in the application bar. The active design lives in the app as
//! always (`app.session`, `app.cam`…); the others wait here with their own session (undo,
//! selection), camera, agent conversation and per-design view state, and are swapped in when
//! their tab is picked.
//! Switching tabs or opening another design keeps every unsaved edit and its tab marker, without
//! asking: the design waits in its tab until it is saved, closed or the app quits. Closing a
//! design with unsaved changes asks first, and so does quitting: one "save changes?" per design
//! with unsaved changes ([`request_quit`]).

use crate::ui_kit::BackingTooltipExt as _;
use crate::ui_kit::{Container, Surface};
use egui::{FontId, Rect, Sense, pos2, vec2};
use serde_json::{Value, json};
use solidcraft_engine::Session;
use solidcraft_engine::render::Camera;

use crate::SolveApp;
use crate::theme::Tokens;
use crate::ui_kit;

/// Continue transient shot queues without adopting their document or view into the active tab.
pub(crate) fn advance_render_batches(app: &mut SolveApp, ctx: &egui::Context) {
    let mut error = None;
    for slot in app.docs.slots.iter_mut().flatten() {
        if let Err(failure) = slot.session.advance_render_batch() {
            error = Some(failure.to_string());
        }
        let queue = slot.session.render_queue_state();
        if queue.running != 0 || queue.waiting != 0 {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    if let Some(error) = error {
        app.set_status(error, true);
    }
}

/// Most designs open at once.
pub const MAX_OPEN: usize = 32;

/// Carry the host's optional render source, including its absence, onto a session made for a
/// tab or for a design that is about to be adopted into one.
///
/// The private render pack is attached per `Session`, not process-wide. New tabs, imported
/// designs and sample copies attach the host provider if present; otherwise the input session
/// is returned unchanged. The import and sample paths pass provider-free input sessions.
/// `with_render_provider` changes only the source and its parsed cache, not design or history.
pub(crate) fn inherit_render_provider(host: &Session, session: Session) -> Session {
    match host.render_provider() {
        Some(provider) => session.with_render_provider(provider.clone()),
        None => session,
    }
}

/// A fresh design session that mirrors the host's optional render source, including its absence.
pub(crate) fn fresh_session(host: &Session) -> Session {
    inherit_render_provider(host, Session::default())
}

/// What a tab's name needs beyond the design's own name: whether its saved path is in a Work
/// Items copy checkout. Checked only when the saved path changes, never per frame; a branch
/// switch inside an already-open checkout keeps the previous answer until the path changes.
#[derive(Default)]
struct TabCopy {
    path: Option<String>,
    copy: bool,
}

impl TabCopy {
    fn is_copy(&mut self, path: Option<&str>) -> bool {
        if self.path.as_deref() != path {
            self.path = path.map(str::to_owned);
            self.copy = path.is_some_and(|path| crate::work_items_session::is_copy_checkout(std::path::Path::new(path)));
        }
        self.copy
    }
}

/// A design that is not the active one: everything that belongs to it alone.
pub struct DocSlot {
    pub(crate) session: Session,
    pub(crate) autosave: Option<solidcraft_engine::recovery::Autosaver>,
    pub(crate) big_operation: bool,
    cam: Camera,
    pub(crate) pending_feature_edit: Option<crate::feature_edit::PendingFeatureEdit>,
    pre_sketch_cam: Option<crate::PreSketchView>,
    pre_sketch_component: Option<crate::PreSketchComponent>,
    view: DocView,
    occurrence_move: Option<crate::browser::OccMove>,
    reveals: crate::browser::PendingReveals,
    agent_chat: crate::agent_chat::AgentChat,
    /// Its linked design files as the design last read them (`Documents::link_stamps`).
    link_stamps: Vec<(u64, crate::linked_source::Stamp)>,
    edit_in_place: Option<crate::edit_in_place::PartContext>,
    /// The dialog or tool it had open and its toolbar tab, kept while another design is shown.
    work: DocWork,
    /// What it has computing off the window thread or waiting its turn.
    jobs: crate::deferred::DocJobs,
    /// Cached copy-checkout answer for this design's saved path.
    tab_copy: std::cell::RefCell<TabCopy>,
}

/// What a design was doing when its tab was left, with the "Keep dialogs and tools open when
/// switching designs" preference (`keep_work_on_tab_switch`, #9360): the open dialog with its
/// picks and values, the tool, and the toolbar tab. They act on that design's session, which
/// waits in the same slot, so showing the tab again picks up exactly where it was left.
#[derive(Default)]
struct DocWork {
    dialog: Option<crate::dialogs::Dialog>,
    editing_state: Option<crate::dialogs::EditingState>,
    tool: Option<crate::tools::Tool>,
    /// The toolbar tab shown, its contextual tab and the tab a sketch returns to (`None`: the
    /// design was left without the preference, and comes back on MODEL as before).
    tab: Option<(String, Option<String>, Option<String>)>,
}

/// Take the active design's dialog, tool and toolbar tab, to keep with its tab. A feature still
/// computing after OK can't wait (its result belongs to the window thread): that dialog is
/// cancelled, as without the preference.
fn take_work(app: &mut SolveApp) -> DocWork {
    if !app.preferences.keep_work_on_tab_switch || app.applying.is_some() {
        crate::dialogs::cancel(app);
        app.tool = None;
        return DocWork::default();
    }
    DocWork {
        dialog: app.dialog.take(),
        editing_state: app.editing_state.take(),
        tool: app.tool.take(),
        tab: Some((app.ui.tab.clone(), app.ui.ribbon_context.clone(), app.ui.sketch_return_tab.clone())),
    }
}

/// Give the incoming design back what [`take_work`] kept of it, after its session is in the app.
/// Kept work comes back even when the preference was turned off since: the dialog may hold the
/// design's history rolled back for an edit, and only the dialog's Cancel or OK puts it back.
/// `before`: the session's revision before the switch moved it on to refresh the views.
fn put_work(app: &mut SolveApp, mut work: DocWork, before: u64) {
    // That refresh is not a change to the design: the edit's Cancel must still see the design
    // it left (`Session::restore_editor` compares revisions), as `PendingFeatureEdit` does.
    if let Some(state) = &mut work.editing_state {
        state.source.revision = state.source.revision.saturating_add(app.session.revision.saturating_sub(before));
    }
    app.dialog = work.dialog;
    app.editing_state = work.editing_state;
    app.tool = work.tool;
    match work.tab {
        Some((tab, context, back)) => {
            app.ui.tab = tab;
            app.ui.ribbon_context = context;
            app.ui.sketch_return_tab = back;
        }
        None => {
            app.ui.ribbon_context = None;
            app.ui.tab = "MODEL".into();
        }
    }
    crate::workspace::sync_context(app);
}

/// The per-design part of the UI state the session doesn't keep (what is hidden, shown or locked
/// is in the session's `visibility`, saved with the design).
#[derive(Clone, Debug, Default)]
struct DocView {
    render: crate::render_workspace::ViewState,
    /// Bodies, components and features copied or cut in this design: their names and paths mean nothing
    /// in another one (copied features stay with the session the same way). Another design
    /// pastes them from `SolveApp::foreign_copy`.
    copied_bodies: Vec<String>,
    copied_placements: Vec<Vec<u64>>,
    cut: crate::edit_clipboard::CutSet,
    /// `SolveApp::own_clipboard_stamp`.
    own_clipboard_stamp: u64,
}

impl DocSlot {
    fn new(session: Session) -> DocSlot {
        DocSlot {
            session,
            autosave: None,
            big_operation: false,
            cam: Camera::default(),
            pending_feature_edit: None,
            pre_sketch_cam: None,
            pre_sketch_component: None,
            view: DocView::default(),
            occurrence_move: None,
            reveals: Default::default(),
            agent_chat: Default::default(),
            link_stamps: Vec::new(),
            edit_in_place: None,
            work: DocWork::default(),
            jobs: Default::default(),
            tab_copy: std::cell::RefCell::new(TabCopy::default()),
        }
    }
}

/// What the Assistant may still be doing that a manual tab switch or closing the shown design
/// would interrupt. Any of these asks the person first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssistantRisk {
    /// A message is running (including changes computing on a preview copy).
    pub busy: bool,
    /// A request waits for Allow/Deny, or the agent waits for a permission answer.
    pub approval: bool,
    /// A preview waits for the person's Accept or Reject (or its card is being made).
    pub preview: bool,
}

impl AssistantRisk {
    pub fn any(self) -> bool {
        self.busy || self.approval || self.preview
    }
}

/// A manual tab switch or close held until the person answers the Assistant risk prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssistantGuard {
    action: GuardAction,
    risk: AssistantRisk,
}

impl AssistantGuard {
    /// Which Assistant states the person is being warned about.
    pub fn risk(&self) -> AssistantRisk {
        self.risk
    }

    /// The tab index this prompt is about (`None`: closing several tabs).
    pub fn target(&self) -> Option<usize> {
        match &self.action {
            GuardAction::Switch { to, .. } => Some(*to),
            GuardAction::Close { index, .. } => Some(*index),
            GuardAction::CloseMany(_) | GuardAction::Quit => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum GuardAction {
    Switch { to: usize, save_as: Option<String> },
    Close { index: usize, force: bool },
    CloseMany(Vec<usize>),
    Quit,
}

/// The open designs: one slot per tab; the active tab's slot is empty (its design is in the app).
#[derive(Default)]
pub struct Documents {
    slots: Vec<Option<DocSlot>>,
    pub active: usize,
    /// A manual tab switch or close waiting for the Assistant risk answer.
    pub assistant_guard: Option<AssistantGuard>,
    /// A tab waiting for the answer to "save changes?".
    pub closing: Option<usize>,
    /// Quitting: the tabs answered so far with Don't Save (`None`: not quitting).
    pub quitting: Option<Vec<usize>>,
    /// The "save changes?" button the arrow keys have picked; Enter gives it.
    pub choice: Answer,
    /// Save As is answering a Close/Quit prompt.
    saving: bool,
    /// Close Other Tabs / Close All Tabs: the tabs still to close, in increasing order (the last
    /// is closed first, so the ones before it keep their places). One with unsaved changes asks
    /// first; Cancel stops the rest (#3055).
    pub batch: Option<Vec<usize>>,
    /// The shown design's linked design files as it last read them: their modification time and
    /// size when Update Links last read each without an error, or when the design first showed
    /// the link (opened, adopted in place, the link just made).
    /// Coming back to its tab reads again those that differ (`linked_source::update_changed`).
    pub(crate) link_stamps: Vec<(u64, crate::linked_source::Stamp)>,
    /// Cached copy-checkout answer for the active design's saved path.
    tab_copy: std::cell::RefCell<TabCopy>,
}

impl Documents {
    pub(crate) fn background_mut(&mut self) -> impl Iterator<Item = &mut DocSlot> {
        self.slots.iter_mut().filter_map(Option::as_mut)
    }

    /// The designs in the tabs not shown.
    pub(crate) fn background(&self) -> impl Iterator<Item = &Session> {
        self.slots.iter().filter_map(Option::as_ref).map(|slot| &slot.session)
    }

    /// Whether the chat of a background tab has this conversation is idle; `None` when no open
    /// tab's chat has it (the active tab's chat is checked by its caller).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn background_chat_idle(&self, conversation: &std::sync::Arc<()>) -> Option<bool> {
        self.slots.iter().flatten().find_map(|slot| {
            std::sync::Arc::ptr_eq(&slot.agent_chat.conversation, conversation)
                .then(|| crate::agent_chat::handoff_idle(&slot.agent_chat))
        })
    }

    /// Number of open designs (at least the active one).
    pub fn count(&self) -> usize {
        self.slots.len().max(1)
    }
}

fn take_view(app: &mut SolveApp) -> DocView {
    DocView {
        render: std::mem::take(&mut app.render_workspace.view),
        copied_bodies: std::mem::take(&mut app.copied_bodies),
        copied_placements: std::mem::take(&mut app.copied_placements),
        cut: std::mem::take(&mut app.cut),
        own_clipboard_stamp: app.own_clipboard_stamp,
    }
}

fn put_view(app: &mut SolveApp, v: DocView) {
    app.render_workspace.view = v.render;
    crate::render_workspace::invalidate_images(app);
    crate::render_workspace::invalidate_scene(app);
    crate::render_workspace::sync_backend(app);
    app.copied_bodies = v.copied_bodies;
    app.copied_placements = v.copied_placements;
    app.cut = v.cut;
    app.own_clipboard_stamp = v.own_clipboard_stamp;
    crate::edit_clipboard::drop_stale(app);
}

/// Put `slot` into the app and return what was there.
fn swap_in(app: &mut SolveApp, mut slot: DocSlot) -> DocSlot {
    crate::execution_guard::invalidate_context(app);
    let reveals = crate::browser::take_reveals(app);
    crate::semantic_content::leave_document(app);
    if crate::render_workspace::active(app) {
        let _ = crate::render_workspace::enter(app, false);
    }
    // Whatever was going on in the design leaves with it: cancelled, or kept with its tab
    // (`take_work`).
    crate::timeline::stop_playback(app);
    crate::sketch_text_move::cancel_drag(app);
    let work = take_work(app);
    crate::dim_view::cancel();
    app.params = None;
    app.design_properties = None;
    app.bom = None;
    // A part's material or declared-mass window names a component by id only; ids repeat across
    // designs (the root is 0 in each), so an open one must not follow the person to another tab.
    app.part_record = crate::part_record::State::default();
    // A package still being written was for the design left; dropping it stops it.
    app.release = None;
    app.cancel_view_animation();
    app.viewport.orbit_free = None;
    app.preview.reset();
    app.viewport.hover = None;
    crate::design_properties::close_object(app);
    crate::sketch_attachment_ui::clear(app);
    #[cfg(not(target_arch = "wasm32"))]
    if app.session.path != slot.session.path {
        crate::agent_chat::record_departing_work_approval(app);
    }
    crate::agent_chat::leave_document(app);
    app.agent_chat.swap_document(&mut slot.agent_chat);
    let out_rev = app.session.revision;
    // A click's point means nothing in the other design.
    app.edit_anchor_hint = None;
    let outgoing_copy = std::mem::replace(&mut app.docs.tab_copy, slot.tab_copy);
    let mut out = DocSlot {
        session: std::mem::replace(&mut app.session, slot.session),
        autosave: app.autosave.as_mut().and_then(|a| std::mem::replace(&mut a.active, slot.autosave)),
        big_operation: std::mem::replace(&mut app.big_operation, slot.big_operation),
        cam: std::mem::replace(&mut app.cam, slot.cam),
        pending_feature_edit: std::mem::replace(&mut app.pending_feature_edit, slot.pending_feature_edit),
        pre_sketch_cam: std::mem::replace(&mut app.pre_sketch_cam, slot.pre_sketch_cam),
        pre_sketch_component: std::mem::replace(&mut app.pre_sketch_component, slot.pre_sketch_component),
        view: take_view(app),
        occurrence_move: std::mem::replace(&mut app.tree.occurrence_move, slot.occurrence_move),
        reveals,
        agent_chat: slot.agent_chat,
        link_stamps: std::mem::replace(&mut app.docs.link_stamps, slot.link_stamps),
        edit_in_place: std::mem::replace(&mut app.edit_in_place.active, slot.edit_in_place),
        work,
        jobs: app.swap_jobs(slot.jobs),
        tab_copy: outgoing_copy,
    };
    crate::browser::restore_reveals(app, slot.reveals);
    // Only the displayed design owns the process-wide crash replay journal.
    app.session.crash_journal = out.session.crash_journal;
    out.session.crash_journal = false;
    put_view(app, slot.view);
    // Components picked in the browser are the outgoing design's: Copy must not copy them here.
    app.tree.picked_components.clear();
    // Preferences the session holds go with the user, not the tab (#680).
    app.session.auto_project = out.session.auto_project;
    app.session.set_validation(out.session.validation());
    // So does the host's pre-command check: every tab is held to it.
    app.session.set_command_check(out.session.command_check());
    app.session.set_single_surface_analysis(app.preferences.single_surface_analysis);
    // Views cache by revision: the incoming design must not look unchanged.
    let before = app.session.revision;
    app.session.invalidate_view(out_rev);
    if let Some(pending) = &mut app.pending_feature_edit {
        pending.view_changed(before, app.session.revision);
    }
    app.jobs_view_changed(before, app.session.revision);
    crate::browser::forget_found(app);
    put_work(app, slot.work, before);
    out
}

/// Move tab `from` to place `to`, the tabs between shifting over (#3187); each design keeps its
/// state and the active one stays active. Not while a "save changes?" prompt is open or tabs are
/// being closed one after another (their tab numbers would change under them).
pub fn move_tab(app: &mut SolveApp, from: usize, to: usize) {
    let n = app.docs.slots.len();
    if from >= n
        || to >= n
        || from == to
        || app.docs.closing.is_some()
        || app.docs.quitting.is_some()
        || app.docs.batch.is_some()
        || app.docs.assistant_guard.is_some()
    {
        return;
    }
    let slot = app.docs.slots.remove(from);
    app.docs.slots.insert(to, slot);
    app.docs.active = moved_index(app.docs.active, from, to);
}

/// Where the tab at `i` ends up when the tab at `from` moves to `to`.
pub fn moved_index(i: usize, from: usize, to: usize) -> usize {
    if i == from {
        to
    } else if from < i && i <= to {
        i - 1
    } else if to <= i && i < from {
        i + 1
    } else {
        i
    }
}

/// What the shown design's Assistant is doing that a manual tab switch or close would interrupt.
pub fn assistant_risk(app: &SolveApp) -> Option<AssistantRisk> {
    let chat = &app.agent_chat;
    let busy = chat.state() == crate::agent_chat::State::Busy || crate::agent_chat::review::running(chat);
    let approval = chat.waiting() > 0
        || chat.items.iter().any(|item| matches!(item, crate::agent_chat::Item::Approval { answer: None, .. }));
    let preview = crate::agent_chat::review::waiting(chat);
    let risk = AssistantRisk { busy, approval, preview };
    risk.any().then_some(risk)
}

fn hold_for_assistant(app: &mut SolveApp, action: GuardAction) -> bool {
    let Some(risk) = assistant_risk(app) else { return false };
    app.docs.assistant_guard = Some(AssistantGuard { action, risk });
    true
}

/// Stop the shown design's Assistant before leaving or closing it. Any changes it already made
/// to this design stay (they are this design's history); a request waiting for approval is
/// declined and a pending preview is dropped without ever touching another design.
fn stop_assistant_for_document_change(app: &mut SolveApp) {
    // A command computing on a worker or preview copy is answered as stopped and applies nothing.
    app.stop_agent_command();
    let _ = crate::agent_chat::review::stop(&mut app.agent_chat);
    crate::agent_chat::cancel(app);
    crate::agent_chat::review::forget(&mut app.agent_chat);
    for item in &mut app.agent_chat.items {
        if let crate::agent_chat::Item::Approval { answer: a @ None, .. } = item {
            *a = Some(false);
        }
    }
}

/// Make tab `i` the active design, after the person confirms when the Assistant is active.
pub fn switch(app: &mut SolveApp, i: usize) {
    request_switch(app, i, None);
}

/// An external-change warning belongs to one open design, not whichever tab is active
/// when the person answers. A stale warning must never open another design's picker.
pub fn save_as_open(app: &mut SolveApp, path: &str) {
    if let Some(i) = index_at(app, path) {
        request_switch(app, i, Some(path));
    }
}

fn request_switch(app: &mut SolveApp, i: usize, save_as: Option<&str>) {
    if app.file_picker_busy() || app.docs.assistant_guard.is_some() {
        return;
    }
    if i != app.docs.active
        && i < app.docs.slots.len()
        && !app.agent_chat.following_document
        && hold_for_assistant(app, GuardAction::Switch { to: i, save_as: save_as.map(str::to_owned) })
    {
        return;
    }
    finish_switch(app, i, save_as);
}

fn finish_switch(app: &mut SolveApp, i: usize, save_as: Option<&str>) {
    switch_now(app, i);
    if let Some(path) = save_as
        && app.docs.active == i
        && index_at(app, path) == Some(i)
    {
        crate::toolbar::save_as(app);
    }
}

/// Switch as part of an operation already checked (opening a tab, closing, quitting, or after
/// the Assistant guard was answered).
fn switch_now(app: &mut SolveApp, i: usize) {
    if app.file_picker_busy() {
        return;
    }
    switch_unchecked(app, i);
}

#[cfg(feature = "test-support")]
pub fn test_switch(app: &mut SolveApp, i: usize) {
    switch_unchecked(app, i);
}

fn switch_unchecked(app: &mut SolveApp, i: usize) {
    app.home.open = false;
    if i == app.docs.active || i >= app.docs.slots.len() {
        return;
    }
    let Some(incoming) = app.docs.slots.get_mut(i).and_then(Option::take) else { return };
    crate::linked_source::note_unread(app);
    let out = swap_in(app, incoming);
    let a = app.docs.active;
    if let Some(s) = app.docs.slots.get_mut(a) {
        *s = Some(out);
    }
    app.docs.active = i;
    // Closing several tabs, quitting, or a "save changes?" for this tab goes through them, and a
    // save then must not wait for a read: what they missed waits for their return.
    // An assembly reading its links for a part edited in place takes them all up once it is done.
    if app.docs.batch.is_none()
        && app.docs.quitting.is_none()
        && app.docs.closing.is_none()
        && crate::edit_in_place::refreshing_assembly(app).is_none()
    {
        crate::linked_source::update_changed(app);
    }
    crate::edit_in_place::attach(app);
}

/// Show the next design tab (`forward`) or the previous one, going round from the last to the
/// first (Ctrl+Tab and Ctrl+Shift+Tab, #8565). Not while tabs are being closed one after another
/// or a "save changes?" prompt is open, as for `move_tab`.
pub fn cycle(app: &mut SolveApp, forward: bool) {
    let n = app.docs.slots.len();
    if n < 2
        || app.docs.closing.is_some()
        || app.docs.quitting.is_some()
        || app.docs.batch.is_some()
        || app.docs.assistant_guard.is_some()
    {
        return;
    }
    let a = app.docs.active;
    switch(app, if forward { (a + 1) % n } else { (a + n - 1) % n });
}

/// The open design saved at `path`, shown or in the background.
pub(crate) fn session_at<'a>(app: &'a SolveApp, path: &str) -> Option<&'a Session> {
    let saved_at = |s: &Session| s.path.as_deref().is_some_and(|p| same_path(p, path));
    if saved_at(&app.session) {
        return Some(&app.session);
    }
    app.docs.slots.iter().flatten().map(|s| &s.session).find(|s| saved_at(s))
}

/// Every edit in place: of the tab shown, and of the tabs in the background.
pub(crate) fn edits_mut(app: &mut SolveApp) -> Vec<&mut crate::edit_in_place::PartContext> {
    let mut edits: Vec<_> = app.docs.slots.iter_mut().flatten().filter_map(|s| s.edit_in_place.as_mut()).collect();
    edits.extend(app.edit_in_place.active.as_mut());
    edits
}

/// The open design saved at `path` read every link again without an error, from the files as
/// `stamps` found them: its record of them (`Documents::link_stamps`, or its tab's) is now that.
pub(crate) fn record_stamps_at(app: &mut SolveApp, path: &str, stamps: &[(u64, crate::linked_source::Stamp)]) {
    let record = if app.session.path.as_deref().is_some_and(|p| same_path(p, path)) {
        &mut app.docs.link_stamps
    } else {
        let saved_at = |s: &DocSlot| s.session.path.as_deref().is_some_and(|p| same_path(p, path));
        let Some(slot) = app.docs.slots.iter_mut().flatten().find(|s| saved_at(s)) else { return };
        &mut slot.link_stamps
    };
    for (c, s) in stamps {
        crate::linked_source::record(record, *c, *s);
    }
}

/// [`session_at`], to change it.
pub(crate) fn session_by_uid_mut<'a>(app: &'a mut SolveApp, uid: u64) -> Option<&'a mut Session> {
    if app.session.uid == uid {
        return Some(&mut app.session);
    }
    app.docs.slots.iter_mut().flatten().map(|slot| &mut slot.session).find(|session| session.uid == uid)
}

pub(crate) fn session_at_mut<'a>(app: &'a mut SolveApp, path: &str) -> Option<&'a mut Session> {
    let saved_at = |s: &Session| s.path.as_deref().is_some_and(|p| same_path(p, path));
    if saved_at(&app.session) {
        return Some(&mut app.session);
    }
    app.docs.slots.iter_mut().flatten().map(|s| &mut s.session).find(|s| saved_at(s))
}

/// Select an already-open saved design without reloading or framing it. Identity is derived
/// from the current session path so Save As immediately changes which file the tab owns.
pub(crate) fn reuse_path(app: &mut SolveApp, path: &str) -> Result<bool, String> {
    solidcraft_engine::io::vfs::check(path).map_err(|e| e.to_string())?;
    // Imports create unsaved designs, rather than owning their source file.
    if solidcraft_engine::io::is_step_path(path) || solidcraft_engine::io::is_mesh_path(path) {
        return Ok(false);
    }
    let matches = |s: &Session| s.path.as_deref().is_some_and(|p| same_path(p, path));
    let index = if matches(&app.session) {
        Some(app.docs.active)
    } else {
        app.docs.slots.iter().position(|s| s.as_ref().is_some_and(|s| matches(&s.session)))
    };
    let Some(index) = index else { return Ok(false) };
    if app.agent_chat.following_document && index != app.docs.active {
        return Err("the design is already open in another tab; select that tab to continue in its own conversation".into());
    }
    if app.docs.assistant_guard.is_some() {
        return Err(Refusal::busy().words());
    }
    if let Some(refusal) = Refusal::for_switch(app) {
        return Err(refusal.words());
    }
    switch(app, index);
    Ok(true)
}

/// The tab index of the open design saved at `path` (the shown design too); `None` when no
/// tab has that file.
pub(crate) fn index_at(app: &SolveApp, path: &str) -> Option<usize> {
    let matches = |s: &Session| s.path.as_deref().is_some_and(|p| same_path(p, path));
    if matches(&app.session) {
        return Some(app.docs.active);
    }
    app.docs.slots.iter().position(|s| s.as_ref().is_some_and(|s| matches(&s.session)))
}

/// A file or folder inside the tree was renamed or moved: every open design at `from`, or below
/// it, takes its new path. The tab, the design's name on save and its file all follow; unsaved
/// edits stay unsaved. Answers how many designs moved.
pub(crate) fn retarget_paths(app: &mut SolveApp, from: &std::path::Path, to: &std::path::Path) -> usize {
    let moved = |path: &str| -> Option<String> {
        let path = std::path::Path::new(path);
        if path == from {
            return Some(to.to_string_lossy().into_owned());
        }
        path.strip_prefix(from).ok().map(|rest| to.join(rest).to_string_lossy().into_owned())
    };
    let mut moved_count = 0;
    let mut opened = Vec::new();
    let mut rewrite = |session: &mut Session| {
        let Some(path) = session.path.clone() else { return };
        let Some(new_path) = moved(&path) else { return };
        // The engine owns the design's name and its file: a borrowed name follows the file, a
        // name the person chose stays. The unsaved edits are kept.
        session.follow_file_move(&path, &new_path);
        opened.push(new_path);
        moved_count += 1;
    };
    rewrite(&mut app.session);
    for slot in app.docs.slots.iter_mut().flatten() {
        rewrite(&mut slot.session);
    }
    // An open tab now holds these paths: a close marker left on a destination path was for a
    // pending reload of an absent tab, not for this design.
    for path in &opened {
        crate::file_tree::reload_opened(app, path);
    }
    for path in &mut app.preferences.open_designs {
        if let Some(new_path) = moved(path) {
            *path = new_path;
        }
    }
    moved_count
}

/// Close every tab whose file is one of `paths` (or inside one of them), as after a delete.
pub(crate) fn close_paths(app: &mut SolveApp, paths: &[String]) {
    for _ in 0..MAX_OPEN {
        if app.docs.assistant_guard.is_some() {
            break;
        }
        let found = (0..app.docs.count()).find(|i| {
            let session = if *i == app.docs.active || app.docs.slots.is_empty() {
                &app.session
            } else {
                match app.docs.slots.get(*i).and_then(Option::as_ref) {
                    Some(slot) => &slot.session,
                    None => return false,
                }
            };
            session.path.as_deref().is_some_and(|path| paths.iter().any(|deleted| std::path::Path::new(path).starts_with(deleted)))
        });
        let Some(index) = found else { break };
        close(app, index, true);
    }
}

pub(crate) fn same_path(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        // canonicalize resolves symlinks and Windows long names/case using the filesystem.
        // Never lowercase: Windows can also host case-sensitive directories.
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
            return a == b;
        }
        // A deleted file can still select its live editing session. Path equality also
        // accepts redundant separators and `.` without guessing how symlinks resolve `..`.
        if let (Ok(a), Ok(b)) = (std::path::absolute(a), std::path::absolute(b)) {
            return a == b;
        }
    }
    // Browser VFS keys are exact strings, independent of the host's path conventions.
    false
}

/// Why a design could not be made this window's active design. It carries the cause, so the UI
/// says a waiting dialog or prompt needs the person, while a background save or load just needs
/// time; no technical English reaches normal text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    cause: Cause,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Cause {
    AssistantActive,
    Busy,
    WaitingForPerson,
    Limit,
}

impl Refusal {
    /// The window is busy with a background save or load: the switch can be tried again.
    pub fn busy() -> Self {
        Self { cause: Cause::Busy }
    }

    /// A file dialog or a disk-change prompt waits for the person to finish or close it.
    pub fn waiting_for_person() -> Self {
        Self { cause: Cause::WaitingForPerson }
    }

    /// The window already has its fill of open designs.
    pub fn limit() -> Self {
        Self { cause: Cause::Limit }
    }

    /// What blocks switching tabs now, if anything (a loader's own load is not in the way).
    pub fn for_switch(app: &SolveApp) -> Option<Self> {
        if app.file_picker.is_some() || app.disk_prompt {
            Some(Self::waiting_for_person())
        } else if app.saving.is_some() {
            Some(Self::busy())
        } else {
            None
        }
    }

    /// What blocks opening or replacing a design in this window now, including a running load.
    pub fn for_window(app: &SolveApp) -> Option<Self> {
        Self::for_switch(app).or_else(|| app.file_load.busy().then(Self::busy))
    }

    /// The refusal in the person's language.
    pub fn words(self) -> String {
        let key = match self.cause {
            Cause::AssistantActive => "document.assistant_finish_first",
            Cause::Busy => "ui.window_work_action_busy",
            Cause::WaitingForPerson => "render.ribbon_finish_dialog",
            Cause::Limit => "ui.document_tab_limit",
        };
        crate::i18n::tr_reading(key).to_owned()
    }
}

/// Open `session` in a new tab after the active one and switch to it (`fit`: frame its model).
/// A switch the window cannot make now is checked before anything is inserted: no tab is left
/// behind and the caller is told to try again later.
pub fn open_tab(app: &mut SolveApp, session: Session) -> Result<(), Refusal> {
    if app.docs.assistant_guard.is_some() {
        return Err(Refusal::busy());
    }
    if let Some(refusal) = Refusal::for_switch(app) {
        return Err(refusal);
    }
    // Callers expect the new design to be active on success. Do not silently cancel
    // the old turn, or report success while a confirmation is still pending.
    if !crate::tickets::enabled(app) && !app.agent_chat.following_document && assistant_risk(app).is_some() {
        return Err(Refusal { cause: Cause::AssistantActive });
    }
    let had_slots = !app.docs.slots.is_empty();
    if !had_slots {
        app.docs.slots.push(None);
        app.docs.active = 0;
    }
    if app.docs.slots.len() >= MAX_OPEN {
        if !had_slots {
            app.docs.slots.clear();
        }
        return Err(Refusal::limit());
    }
    let at = app.docs.active + 1;
    let opened = session.path.clone();
    let uid = session.uid;
    app.docs.slots.insert(at, Some(DocSlot::new(session)));
    if let Some(path) = &opened {
        crate::file_tree::reload_opened(app, path);
    }
    // Opening or creating a design is the window's own switch, not a person's tab switch: it
    // carries the Assistant's conversation when the Assistant itself asked for it.
    crate::agent_chat::follow_new_tab(app, |app| switch_now(app, at));
    if app.session.uid != uid {
        // The window did not take the new tab after all: take the tab back out and refuse.
        app.docs.slots.remove(at);
        if !had_slots {
            app.docs.slots.clear();
        }
        return Err(Refusal::busy());
    }
    app.fit_view();
    Ok(())
}

/// Is the active design an untouched new one (it can be replaced instead of opening a tab)?
pub fn active_is_blank(app: &SolveApp) -> bool {
    let s = &app.session;
    s.path.is_none() && s.doc.features.is_empty() && s.doc.params.is_empty() && s.doc.components.is_empty() && !s.is_dirty()
}

/// Show `session` (a design built or read elsewhere): in place of a blank active design,
/// otherwise in a new tab. A blocked switch changes nothing and returns the refusal.
pub fn adopt(app: &mut SolveApp, session: Session) -> Result<(), Refusal> {
    if let Some(refusal) = Refusal::for_window(app).or_else(|| closed_window(app)) {
        return Err(refusal);
    }
    adopt_allowed(app, session)
}

/// Show a design the file loader already read: the loader's own load is not in its way, but a
/// waiting dialog or prompt, running save, or closing window still refuses it first.
pub(crate) fn adopt_opened(app: &mut SolveApp, session: Session) -> Result<(), Refusal> {
    if let Some(refusal) = Refusal::for_switch(app).or_else(|| closed_window(app)) {
        return Err(refusal);
    }
    adopt_allowed(app, session)
}

fn closed_window(app: &SolveApp) -> Option<Refusal> {
    (app.docs.closing.is_some() || app.docs.quitting.is_some() || app.docs.batch.is_some()).then(Refusal::busy)
}

fn adopt_allowed(app: &mut SolveApp, session: Session) -> Result<(), Refusal> {
    if active_is_blank(app) {
        let rev = app.session.revision;
        crate::execution_guard::invalidate_context(app);
        crate::browser::discard_reveals(app);
        crate::semantic_content::leave_document(app);
        crate::dialogs::cancel(app);
        app.tool = None;
        crate::design_properties::close_object(app);
        crate::sketch_attachment_ui::clear(app);
        app.session.replace_design(session);
        if let Some(path) = app.session.path.clone() {
            crate::file_tree::reload_opened(app, &path);
        }
        reset_chat(app);
        // The blank design's record of its links goes with it; the new one's start now.
        app.docs.link_stamps.clear();
        crate::render_workspace::reset_document(app);
        app.session.invalidate_view(rev);
        app.cam = Camera::default();
        app.fit_view();
        // The linked designs that changed while it was closed are read again (#9739): last, as a
        // read is taken up only by the design revision it started from.
        crate::linked_source::update_changed(app);
        Ok(())
    } else {
        open_tab(app, session)
    }
}

/// The active design as its file holds it (`document.export`): what a host that keeps the files
/// itself writes (#8517). `text` is the design's JSON, the same a `.json` design file holds, and
/// `revision` is the one `document.revision` names this state by.
pub fn export(app: &mut SolveApp) -> Result<Value, String> {
    let revision = app.session.design_revision();
    let design = app.session.design();
    let text = String::from_utf8(solidcraft_engine::io::write_design(&design)).map_err(|e| e.to_string())?;
    Ok(json!({"name": design.name, "revision": revision, "dirty": app.session.is_dirty(), "format": "json", "text": text}))
}

/// Replace the active design with one a host kept (`document.import {text, name?}`): the text of
/// a design file (its JSON, as `document.export` gives it). It opens saved, with nothing to undo,
/// in the active design's place: as a design opened in a tab of its own, with that tab closed
/// without asking. A text that does not read changes nothing.
pub fn import(app: &mut SolveApp, p: &Value) -> Result<Value, String> {
    if let Some(refusal) = Refusal::for_window(app).or_else(|| closed_window(app)) {
        return Err(refusal.words());
    }
    let text = p.get("text").and_then(Value::as_str).ok_or("missing `text` (the design's JSON)")?;
    let mut doc = solidcraft_engine::io::read_design(text.as_bytes()).map_err(|e| e.to_string())?;
    if let Some(name) = p.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()) {
        doc.name = name.to_string();
    }
    let replaced = app.docs.active;
    let opened = inherit_render_provider(&app.session, Session::opened(doc, None));
    open_tab(app, opened).map_err(Refusal::words)?;
    close_now(app, replaced, true);
    let errors = app.session.model.results.iter().filter(|r| r.error.is_some()).count();
    let revision = app.session.design_revision();
    Ok(json!({"name": app.session.doc.name, "features": app.session.doc.features.len(), "errors": errors, "revision": revision}))
}

/// The host saved the design at `revision` (`document.saved`): it counts as saved from there.
/// Refused when the design has changed since.
pub fn saved(app: &mut SolveApp, p: &Value) -> Result<Value, String> {
    let revision = p.get("revision").and_then(Value::as_u64).ok_or("missing `revision`")?;
    let now = app.session.design_revision();
    if revision != now {
        return Err(format!("the design changed since revision {revision} (now {now})"));
    }
    app.session.mark_saved();
    Ok(json!({"revision": revision, "dirty": app.session.is_dirty()}))
}

/// A new, empty design in its own tab. One that is already empty keeps its tab and still
/// takes Units of new designs (#1205): a launch starts on that empty design, so returning
/// here used to leave it in millimetres.
pub fn new_design(app: &mut SolveApp) {
    if app.file_picker_busy() || app.docs.assistant_guard.is_some() {
        return;
    }
    if app.preferences.new_design_makes_project && app.services.pick_folder.is_some() {
        crate::new_project::open(app);
        return;
    }
    app.home.open = false;
    if active_is_blank(app) {
        crate::prefs::apply_new_design(app);
        return;
    }
    let session = fresh_session(&app.session);
    if let Err(refusal) = open_tab(app, session) {
        app.set_status(refusal.words(), true);
    } else {
        crate::prefs::apply_new_design(app);
    }
}

/// Create a new tab directly; the File view chooses units before using [`new_design`].
/// An untouched blank launch design is reused.
pub fn new_tab(app: &mut SolveApp) {
    if app.file_picker_busy() || app.docs.assistant_guard.is_some() {
        return;
    }
    if app.home.open && active_is_blank(app) {
        new_design(app);
        return;
    }
    app.home.open = false;
    let session = fresh_session(&app.session);
    if let Err(refusal) = open_tab(app, session) {
        app.set_status(refusal.words(), true);
    } else {
        crate::prefs::apply_new_design(app);
    }
}

/// Before opening a file: a fresh tab unless the active design is blank. The empty design,
/// new or already showing, takes Units of new designs so a cancelled open is not millimetres
/// when the preference says otherwise.
pub fn prepare_open(app: &mut SolveApp) -> Result<(), Refusal> {
    if let Some(refusal) = Refusal::for_window(app) {
        return Err(refusal);
    }
    if active_is_blank(app) {
        crate::prefs::apply_new_design(app);
        return Ok(());
    }
    let session = fresh_session(&app.session);
    open_tab(app, session)?;
    crate::prefs::apply_new_design(app);
    Ok(())
}

/// Close tab `i`: asks first when it has unsaved changes (`force`: close anyway), and before that
/// asks when closing the shown design would interrupt the Assistant.
pub fn close(app: &mut SolveApp, i: usize, force: bool) {
    if app.file_picker_busy() || app.docs.assistant_guard.is_some() {
        return;
    }
    let n = app.docs.count();
    if i >= n {
        return;
    }
    let active = i == app.docs.active || app.docs.slots.is_empty();
    if active && !app.agent_chat.following_document && hold_for_assistant(app, GuardAction::Close { index: i, force }) {
        return;
    }
    close_now(app, i, force);
}

/// Close tab `i` after the Assistant guard, if any, was answered.
fn close_now(app: &mut SolveApp, i: usize, force: bool) {
    if app.file_picker_busy() {
        return;
    }
    let n = app.docs.count();
    if i >= n {
        return;
    }
    let closed_path = if i == app.docs.active || app.docs.slots.is_empty() {
        app.session.path.clone()
    } else {
        app.docs.slots.get(i).and_then(Option::as_ref).and_then(|slot| slot.session.path.clone())
    };
    if !force && dirty(app, i) {
        app.docs.closing = Some(i);
        return;
    }
    app.docs.closing = None;
    if n <= 1 {
        crate::execution_guard::invalidate_context(app);
        crate::browser::discard_reveals(app);
        crate::semantic_content::leave_document(app);
        // The last design: a blank one takes its place.
        #[cfg(not(target_arch = "wasm32"))]
        crate::work_items_session::release_conversation(app);
        reset_chat(app);
        if let Some(a) = app.autosave.as_mut().and_then(|a| a.active.take()) {
            a.discard();
        }
        // What it had computing goes with it: the blank design waits for none of it.
        app.cancel_computing();
        app.big_operation = false;
        crate::sketch_text_move::cancel_drag(app);
        let rev = app.session.revision;
        crate::dialogs::cancel(app);
        app.tool = None;
        app.session.replace_design(Session::default());
        app.session.revision = rev + 1;
        crate::prefs::apply_new_design(app);
        app.cam = Camera::default();
        app.fit_view();
        put_view(app, DocView::default());
        app.docs = Documents::default();
        app.edit_in_place = Default::default();
        app.home.open = true;
        if let Some(path) = closed_path {
            crate::file_tree::forget_reload(app, &path);
        }
        return;
    }
    if i == app.docs.active {
        // Show a neighbour first, then drop this one.
        let next = if i + 1 < n { i + 1 } else { i - 1 };
        switch_now(app, next);
    }
    if let Some(slot) = app.docs.slots.remove(i) {
        #[cfg(not(target_arch = "wasm32"))]
        app.work_items_session.release_owned_by(&slot.agent_chat.conversation);
        slot.session.stop_computing();
        if let Some(a) = slot.autosave {
            a.discard();
        }
    }
    if app.docs.active > i {
        app.docs.active -= 1;
    }
    if let Some(path) = closed_path {
        crate::file_tree::forget_reload(app, &path);
    }
}

/// A replacement starts a fresh conversation, unless the current chat itself requested it.
pub(crate) fn reset_chat(app: &mut SolveApp) {
    if app.agent_chat.following_document {
        crate::agent_chat::continue_in_document(app);
        return;
    }
    // A chat not asked anything yet (an agent connected at start, say) holds nothing of the old
    // design: it starts over in place, and its agent stays connected.
    if !app.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::User { .. })) {
        crate::agent_chat::new_chat(app);
        app.agent_chat.input.clear();
        return;
    }
    crate::agent_chat::leave_document(app);
    app.agent_chat.swap_document(&mut crate::agent_chat::AgentChat::default());
}

/// A sign-in in a hidden design would hold the port the shown design's sign-in needs (INT-1522).
pub(crate) fn cancel_background_sign_ins(app: &mut SolveApp) {
    for slot in app.docs.background_mut() {
        crate::agent_chat::connections::cancel_sign_in(&mut slot.agent_chat);
    }
}

/// Hidden conversations must also stop when AI is disabled or the application quits.
pub(crate) fn disconnect_background_chats(app: &mut SolveApp, wait: bool) {
    for slot in app.docs.background_mut() {
        slot.agent_chat.disconnect_document(&mut slot.session, wait);
    }
}

/// Close several tabs (Close Other Tabs, Close All Tabs; #3055): each with unsaved changes asks
/// "save changes?" in turn, the others close; Cancel keeps the tabs not closed yet. When the
/// shown tab is among them and the Assistant is active, asks first before closing any of them.
pub fn close_many(app: &mut SolveApp, mut tabs: Vec<usize>) {
    if app.file_picker_busy() || app.docs.quitting.is_some() || app.docs.closing.is_some() || app.docs.assistant_guard.is_some() {
        return;
    }
    tabs.sort_unstable();
    tabs.dedup();
    let active = app.docs.active;
    if tabs.contains(&active) && !app.agent_chat.following_document && hold_for_assistant(app, GuardAction::CloseMany(tabs.clone())) {
        return;
    }
    close_many_now(app, tabs);
}

/// Close several tabs after the Assistant guard, if any, was answered.
fn close_many_now(app: &mut SolveApp, tabs: Vec<usize>) {
    app.docs.batch = Some(tabs);
    batch_step(app);
}

/// Close the next tab of [`close_many`]'s batch, or ask about it when it has unsaved changes.
fn batch_step(app: &mut SolveApp) {
    if app.docs.closing.is_some() || app.docs.quitting.is_some() {
        return;
    }
    if app.docs.batch.is_none() {
        return;
    }
    // The tabs left stay in `batch` while each closes, so the tabs shown on the way know it.
    while let Some(i) = app.docs.batch.as_mut().and_then(Vec::pop) {
        if i >= app.docs.count() {
            continue;
        }
        if dirty(app, i) {
            app.docs.closing = Some(i);
            return;
        }
        close_now(app, i, true);
    }
    app.docs.batch = None;
    // The tab left in front reads now what it skipped on the way.
    crate::linked_source::update_changed(app);
}

/// Quit (the title bar's ×, File ▸ Quit, the window being closed): asks "save changes?" for each
/// design with unsaved changes, then sets `app.quit_requested` for the host to close the window.
/// Cancel, or a Save that didn't save, stays open.
pub fn request_quit(app: &mut SolveApp) {
    if app.docs.assistant_guard.is_some() || hold_for_assistant(app, GuardAction::Quit) {
        return;
    }
    quit_now(app);
}

fn quit_now(app: &mut SolveApp) {
    #[cfg(not(target_arch = "wasm32"))]
    crate::tickets::goal_quit_intent(app);
    if app.docs.quitting.is_none() {
        app.docs.quitting = Some(Vec::new());
    }
    quit_step(app);
}

/// Ask about the next design with unsaved changes, or quit when none is left.
pub(crate) fn quit_step(app: &mut SolveApp) {
    let Some(skip) = app.docs.quitting.clone() else { return };
    if app.docs.closing.is_some() || app.file_picker_busy() || crate::save_job::record_busy(app)
        || crate::tickets::confirmed_change_pending(app)
    {
        return;
    }
    match (0..app.docs.count()).find(|i| !skip.contains(i) && dirty(app, *i)) {
        Some(i) => {
            switch_now(app, i);
            app.docs.closing = Some(i);
        }
        None => {
            // Don't Save means discard: no recovery copy is kept for the next launch either.
            for i in skip {
                switch_now(app, i);
                app.session.mark_saved();
            }
            app.docs.quitting = None;
            if crate::tickets::work_items_publication_busy(app) {
                log::warn!("The window closed before the publication result could be verified. Check project history and recovery when the checkout is readable.");
            }
            app.quit_requested = true;
            // The next launch reopens the designs saved to a file (#5542).
            let sessions: Vec<&solidcraft_engine::Session> = match app.docs.slots.is_empty() {
                true => vec![&app.session],
                false => app.docs.slots.iter().map(|s| s.as_ref().map_or(&app.session, |d| &d.session)).collect(),
            };
            app.preferences.open_designs = sessions.into_iter().filter_map(|s| s.path.clone()).collect();
        }
    }
}

/// Is any open design unsaved (the web page asks before it is left)?
pub fn any_dirty(app: &SolveApp) -> bool {
    (0..app.docs.count()).any(|i| dirty(app, i))
}

/// Every open design, in tab order (the shown one in its place): what the web app keeps a copy
/// of in the browser when "keep unsaved work in this browser" is on (#10220).
pub fn open_sessions(app: &SolveApp) -> Vec<&Session> {
    if app.docs.slots.is_empty() {
        return vec![&app.session];
    }
    app.docs.slots.iter().map(|s| s.as_ref().map_or(&app.session, |d| &d.session)).collect()
}

fn dirty(app: &SolveApp, i: usize) -> bool {
    if i == app.docs.active || app.docs.slots.is_empty() {
        return app.session.is_dirty();
    }
    app.docs.slots.get(i).and_then(Option::as_ref).is_some_and(|s| s.session.is_dirty())
}

/// A tab as the strip reads it: its name, its unsaved flag, and how many trailing characters of
/// the shown name carry the copy wording that tells it from the main design (`tab_label` adds the
/// two characters of the unsaved marker when `dirty`). Copy wording that stands before the name
/// counts for nothing here: shortening keeps a label's start.
struct TabRow {
    name: String,
    dirty: bool,
    tail: usize,
}

fn tab_row(locale: crate::i18n::Locale, trailing_wording: Option<usize>, session: &Session, copy: bool) -> TabRow {
    let plain = tab_name(locale, session, false);
    let name = if copy { tab_name(locale, session, true) } else { plain.clone() };
    // The copy's name carries the plain name as it is, so it is looked for as it is: `given_name`
    // would put a default name (`Untitled`) into the language and no longer find it.
    let tail = if copy { copy_tail_chars(&locale.given_name(&name), &crate::bidi::visual(&plain), trailing_wording) } else { 0 };
    TabRow { name, dirty: session.is_dirty(), tail }
}

/// How many characters of copy wording a catalog (`document.copy_name`) draws after the name on
/// screen, or `None` when it draws its wording before the name. `{name} copy` gives 5 and
/// `Copia de {name}` gives `None`. A right-to-left catalog writes its wording before the name in
/// reading order and `given_name` draws it after the name, so there the order is the other way
/// round.
fn copy_trailing_wording(locale: crate::i18n::Locale, language: &str) -> Option<usize> {
    let template = locale.reading("document.copy_name");
    let (before, after) = template.split_once("{name}")?;
    let name_first = before.trim().is_empty();
    let wording = if name_first { after } else { before };
    (name_first != crate::i18n::right_to_left(language)).then(|| wording.chars().count())
}

/// How many trailing characters of the shown copy name are copy wording, both names in display
/// order. Wording after the name (`R2v2 Block copy`) is that tail, which a narrow tab keeps.
/// Wording before the name (`Copia de R2v2 Block`) needs no kept tail: a narrow tab keeps the
/// label's start, so the wording stays as far as the room allows (keeping the name's end in its
/// place hid that the tab is a copy). `trailing_wording` is the catalog's own answer (see
/// `copy_trailing_wording`); it decides when the plain name stands at both ends of the shown one,
/// and it is the tail when the plain name is not found in the shown one at all.
pub fn copy_tail_chars(shown: &str, plain: &str, trailing_wording: Option<usize>) -> usize {
    let after = shown.strip_prefix(plain).map(|rest| rest.chars().count());
    let before = shown.strip_suffix(plain).is_some();
    match (after, before) {
        (Some(tail), false) => tail,
        (None, true) => 0,
        (Some(tail), true) => {
            if trailing_wording.is_some() { tail } else { 0 }
        }
        (None, false) => trailing_wording.map_or(0, |wording| wording.min(shown.chars().count())),
    }
}

fn tab_rows(app: &SolveApp) -> Vec<TabRow> {
    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
    let trails = copy_trailing_wording(locale, &app.preferences.language);
    if app.docs.slots.is_empty() {
        let copy = app.docs.tab_copy.borrow_mut().is_copy(app.session.path.as_deref());
        return vec![tab_row(locale, trails, &app.session, copy)];
    }
    app.docs
        .slots
        .iter()
        .map(|s| match s {
            Some(d) => {
                let copy = d.tab_copy.borrow_mut().is_copy(d.session.path.as_deref());
                tab_row(locale, trails, &d.session, copy)
            }
            None => {
                let copy = app.docs.tab_copy.borrow_mut().is_copy(app.session.path.as_deref());
                tab_row(locale, trails, &app.session, copy)
            }
        })
        .collect()
}

/// A tab's label as the strip draws it (display order, with the unsaved dot), and how many of its
/// trailing characters `elide_middle` keeps when the tab is too narrow for the whole label.
fn tab_label(locale: crate::i18n::Locale, row: &TabRow) -> (String, usize) {
    let mark = if row.dirty { " •" } else { "" };
    (format!("{}{mark}", locale.given_name(&row.name)), row.tail + mark.chars().count())
}

/// Every tab's label and kept tail (see `tab_label`), in tab order.
pub fn tab_labels(app: &SolveApp) -> Vec<(String, usize)> {
    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
    tab_rows(app).iter().map(|row| tab_label(locale, row)).collect()
}

/// Tab names (with an unsaved-changes flag), in order. The copy-checkout lookup is cached per
/// design by saved path, so drawing the tab strip reads no files each frame.
pub fn tabs_info(app: &SolveApp) -> Vec<(String, bool)> {
    tab_rows(app).into_iter().map(|row| (row.name, row.dirty)).collect()
}

/// A tab's name: the saved file's stem, so an ordinary copied file shows its own name, and for a
/// Work Items copy checkout the copy wording (`document.copy_name`) so it differs from the
/// destination's tab of the same design. An unsaved design keeps its design name.
fn tab_name(locale: crate::i18n::Locale, session: &Session, copy: bool) -> String {
    let base = session
        .path
        .as_deref()
        .and_then(|path| std::path::Path::new(path).file_stem())
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .unwrap_or(&session.doc.name);
    if copy {
        // Reading order: the title bar turns names into display order itself.
        return locale.format_reading("document.copy_name", &[("name", base)]);
    }
    base.to_owned()
}

/// A design open in another tab, as Insert Design offers it (#8570): its name, its file (`None`:
/// not saved yet, so there is nothing to link) and whether it has unsaved changes.
pub(crate) struct OpenDesign {
    pub name: String,
    pub path: Option<String>,
    pub unsaved: bool,
}

/// The designs open in the other tabs, in tab order: none on the shown design's file, and no
/// blank one (an empty new design has nothing to insert).
pub(crate) fn other_designs(app: &SolveApp) -> Vec<OpenDesign> {
    let shown = app.session.path.as_deref();
    app.docs
        .background()
        .filter(|s| s.path.is_some() || !s.doc.features.is_empty())
        .filter(|s| !s.path.as_deref().zip(shown).is_some_and(|(a, b)| same_path(a, b)))
        .map(|s| OpenDesign { name: s.doc.name.clone(), path: s.path.clone(), unsaved: s.is_dirty() })
        .collect()
}

/// Where each tab's design is saved, in `tabs_info`'s order (`None`: not saved yet).
fn tab_paths(app: &SolveApp) -> Vec<Option<String>> {
    if app.docs.slots.is_empty() {
        return vec![app.session.path.clone()];
    }
    app.docs.slots.iter().map(|s| s.as_ref().map_or(&app.session, |d| &d.session).path.clone()).collect()
}

/// A tab's tooltip: where its design is saved (home shortened to `~`), or that it isn't yet; with
/// the full name above when the tab cut it short (#5868), and below, that a saved design has
/// changes not saved yet (`dirty`), which the bullet after a cut name no longer shows (#11408).
fn tab_tooltip(name: &str, path: Option<&str>, cut: bool, dirty: bool) -> String {
    let place = path.map_or_else(|| crate::i18n::tr_label("Not saved yet").to_string(), crate::home::friendly_path);
    let place = if dirty && path.is_some() { format!("{place}\n{}", crate::i18n::tr("document.tab_unsaved_changes")) } else { place };
    if cut { format!("{name}\n{place}") } else { place }
}

/// `label` shortened in the middle when it does not fit: its start, then `…`, then its last
/// `keep_tail_chars` characters (clamped to the label's length), so a copied or unsaved tab keeps
/// the copy wording and the unsaved dot that tell it apart from the main design (#320). When even
/// `…` and the whole tail do not fit, only as much of the tail as fits is kept. Counts characters,
/// never bytes, so any name is safe; `fits` says whether a candidate label fits the room.
pub fn elide_middle(label: &str, keep_tail_chars: usize, fits: impl Fn(&str) -> bool) -> String {
    if fits(label) {
        return label.to_owned();
    }
    let chars: Vec<char> = label.chars().collect();
    let n = chars.len();
    let tail_len = keep_tail_chars.min(n);
    let tail: String = chars[n - tail_len..].iter().collect();
    let with_ellipsis = format!("…{tail}");
    if !fits(&with_ellipsis) {
        let (mut low, mut high) = (0, tail_len);
        while low < high {
            let mid = low + (high - low).div_ceil(2);
            let suffix: String = chars[n - mid..].iter().collect();
            if fits(&suffix) {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        return chars[n - low..].iter().collect();
    }
    // At most `n - tail_len` characters can start the label before the tail begins.
    let (mut low, mut high) = (0, n - tail_len);
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        candidate.push_str(&tail);
        if fits(&candidate) {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    let mut result: String = chars[..low].iter().collect();
    result.push('…');
    result.push_str(&tail);
    result
}

/// The designs a launch with no file to open reopens: those open at the last quit that still
/// exist, when Preferences › General asks for it (#5542).
pub fn designs_to_reopen(app: &SolveApp) -> Vec<String> {
    if !app.preferences.reopen_designs {
        return Vec::new();
    }
    app.preferences.open_designs.iter().filter(|p| std::path::Path::new(p.as_str()).is_file()).take(MAX_OPEN).cloned().collect()
}

/// What this launch reopens (#5542), with the crash guard applied (#5064): when the recovery
/// folder still holds the marker of a session that died mid-reopen, nothing is reopened this
/// time and the designs it died on come back as the reason, so the app starts usable instead
/// of hanging on the same design every launch. The marker is written here and cleared as each
/// design finishes opening (`file_load`), so a healthy session leaves nothing behind.
pub fn reopen_plan(app: &SolveApp, dir: Option<&std::path::Path>) -> (Vec<String>, Vec<String>) {
    let Some(dir) = dir else {
        return (designs_to_reopen(app), Vec::new());
    };
    let stuck = solidcraft_engine::recovery::stuck_reopen(dir);
    if !stuck.is_empty() {
        solidcraft_engine::recovery::clear_reopen(dir);
        return (Vec::new(), stuck);
    }
    let reopen = designs_to_reopen(app);
    solidcraft_engine::recovery::begin_reopen(dir, &reopen);
    (reopen, Vec::new())
}

/// The control channel's `ui.documents`: list, `new`, `switch`, `close` (by index; `force`
/// closes without asking), `close_others` (all but `index`), `close_all`, `move` (`from`, `to`)
/// or `quit`; `answer`: save | dont_save | cancel answers "save changes?"; `assistant_guard`:
/// cancel | continue answers the Assistant risk prompt; `open_elsewhere`:
/// read_only | anyway | cancel and `changed_on_disk`: save_copy | overwrite | cancel answer those
/// questions (#5467).
pub fn control(app: &mut SolveApp, p: &Value) -> Value {
    let i = p.get("index").and_then(Value::as_u64).map(|x| x as usize);
    match p.get("action").and_then(Value::as_str) {
        Some("new") => new_design(app),
        Some("switch") => switch(app, i.unwrap_or(app.docs.active)),
        Some("close") => close(app, i.unwrap_or(app.docs.active), p.get("force").and_then(Value::as_bool).unwrap_or(false)),
        Some("close_others") => {
            let keep = i.unwrap_or(app.docs.active);
            close_many(app, (0..app.docs.count()).filter(|k| *k != keep).collect());
        }
        Some("close_all") => close_many(app, (0..app.docs.count()).collect()),
        Some("move") => {
            let at = |k: &str| p.get(k).and_then(Value::as_u64).map(|x| x as usize);
            if let (Some(from), Some(to)) = (at("from"), at("to")) {
                move_tab(app, from, to);
            }
        }
        Some("quit") => request_quit(app),
        _ => {}
    }
    let answer = match p.get("answer").and_then(Value::as_str) {
        Some("save") => Some(Answer::Save),
        Some("dont_save") => Some(Answer::DontSave),
        Some("cancel") => Some(Answer::Cancel),
        _ => None,
    };
    if let Some(a) = answer {
        if app.docs.closing.is_some() {
            answer_prompt(app, a);
        } else if app.docs.assistant_guard.is_some() && a == Answer::Cancel {
            answer_assistant_guard(app, GuardAnswer::Cancel);
        }
    }
    if let Some(a) = p.get("assistant_guard").and_then(Value::as_str) {
        match a {
            "cancel" => answer_assistant_guard(app, GuardAnswer::Cancel),
            "continue" | "confirm" => answer_assistant_guard(app, GuardAnswer::Continue),
            _ => {}
        }
    }
    use crate::open_elsewhere::{DiskAnswer, LockAnswer, answer_disk, answer_lock};
    match p.get("open_elsewhere").and_then(Value::as_str) {
        Some("read_only") => answer_lock(app, LockAnswer::ReadOnly),
        Some("anyway") => answer_lock(app, LockAnswer::Anyway),
        Some("cancel") => answer_lock(app, LockAnswer::Cancel),
        _ => {}
    }
    match p.get("changed_on_disk").and_then(Value::as_str) {
        Some("save_copy") => answer_disk(app, DiskAnswer::SaveCopy),
        Some("overwrite") => answer_disk(app, DiskAnswer::Overwrite),
        Some("cancel") => answer_disk(app, DiskAnswer::Cancel),
        _ => {}
    }
    let tabs: Vec<Value> = tabs_info(app).into_iter().map(|(name, dirty)| json!({"name": name, "dirty": dirty})).collect();
    json!({
        "documents": tabs,
        "active": app.docs.active,
        "closing": app.docs.closing,
        "quitting": app.docs.quitting.is_some(),
        "batch": app.docs.batch,
        "assistant_guard": app.docs.assistant_guard.as_ref().map(|g| json!({
            "busy": g.risk.busy,
            "approval": g.risk.approval,
            "preview": g.risk.preview,
            "target": g.target(),
        })),
        "read_only": app.session.read_only,
        "open_elsewhere": app.lock_prompts.len(),
        "changed_on_disk": app.disk_prompt,
    })
}

/// A design tab being dragged along the strip to a new place: its index, and where the pointer
/// grabbed it (from the tab's left edge).
#[derive(Clone, Copy, Debug)]
struct TabDrag {
    from: usize,
    grab: f32,
}

/// The document tabs in the application bar, from `x0` to `x1`: click to switch, × to close,
/// drag to reorder, + for a new design.
pub fn tabs(app: &mut SolveApp, ui: &mut egui::Ui, r: Rect, x0: f32, x1: f32) {
    let t = Tokens::get();
    let rows = tab_rows(app);
    let paths = tab_paths(app);
    let n = rows.len();
    let (first, shown, w) = layout(n, app.docs.active, x1 - x0);
    let mut pick: Option<usize> = None;
    let mut shut: Option<usize> = None;
    // Each tab fits its name (up to MAX_FIT) while all of them fit; otherwise they share the room.
    const MAX_FIT: f32 = 200.0;
    let natural: Vec<f32> = rows
        .iter()
        .map(|row| {
            let shown_name = crate::i18n::Locale::for_language(&app.preferences.language).given_name(&row.name);
            let label = format!("{shown_name}{}", if row.dirty { " •" } else { "" });
            let text = ui.painter().layout_no_wrap(label, crate::fonts::semibold(crate::theme::Tokens::get().font_button), t.app_bar_text).size().x;
            (text + 40.0).clamp(72.0, MAX_FIT)
        })
        .collect();
    let fit_all = shown == n && natural.iter().sum::<f32>() <= x1 - x0 - 34.0;
    // A right-click on a tab opens its menu (#3055): the tab and where the menu opens.
    let menu_id = egui::Id::new("sc_doc_tab_menu");
    let mut menu: Option<(usize, egui::Pos2)> = ui.ctx().data(|d| d.get_temp(menu_id));
    // The shown tabs' widths, in strip order.
    let widths: Vec<f32> = (first..first + shown).map(|i| if fit_all { natural.get(i).copied().unwrap_or(w) } else { w }).collect();
    let width = |i: usize| i.checked_sub(first).and_then(|k| widths.get(k)).copied().unwrap_or(w);
    let strip_end = x0 + widths.iter().sum::<f32>();
    let title_bar = app.custom_titlebar || app.integrated_titlebar;
    // A tab being dragged to a new place follows the pointer and the others make room for it;
    // Escape puts it back.
    let drag_id = egui::Id::new("sc_doc_tab_drag");
    let (held_down, released, escape) = ui.input(|i| (i.pointer.primary_down(), i.pointer.primary_released(), i.key_pressed(egui::Key::Escape)));
    let mut drag =
        ui.ctx().data(|d| d.get_temp::<TabDrag>(drag_id)).filter(|d| (held_down || released) && !escape && (first..first + shown).contains(&d.from));
    let pointer = ui.ctx().pointer_latest_pos();
    let held = drag.zip(pointer).map(|(d, p)| (d.from, (p.x - d.grab).clamp(x0, (strip_end - width(d.from)).max(x0))));
    let to = held.map(|(from, left)| (from, drop_slot(left, x0, &widths, first, from)));
    // Where each shown tab sits: in strip order, or with the dragged tab moved to its slot.
    let mut slots: Vec<usize> = (first..first + shown).filter(|&i| to.is_none_or(|(from, _)| from != i)).collect();
    if let Some((from, to)) = to {
        slots.insert(to.saturating_sub(first).min(slots.len()), from);
    }
    let mut lefts = vec![x0; shown];
    let mut at = x0;
    for &i in &slots {
        if let Some(l) = i.checked_sub(first).and_then(|k| lefts.get_mut(k)) {
            *l = at;
        }
        at += width(i);
    }
    // The dragged tab is drawn last, over the others.
    let mut order: Vec<usize> = (first..first + shown).filter(|&i| held.is_none_or(|(from, _)| from != i)).collect();
    order.extend(held.map(|(from, _)| from));
    let mut dropped: Option<(usize, usize)> = None;
    for i in order {
        let Some(row) = rows.get(i) else { continue };
        let name = &row.name;
        let dirty = row.dirty;
        let w = width(i);
        let left = match held {
            Some((from, left)) if from == i => left,
            _ => i.checked_sub(first).and_then(|k| lefts.get(k)).copied().unwrap_or(x0),
        };
        let tr = Rect::from_min_size(pos2(left, r.top() + 4.0), vec2(w - 2.0, r.height() - 8.0));
        let active = !app.home.open && (i == app.docs.active || app.docs.slots.is_empty());
        let resp = ui.interact(tr, ui.id().with(("doc_tab", i)), Sense::click_and_drag());
        crate::scenario::publish_target(&format!("tab:design:{i}"), tr);
        // Dragging a tab along the strip moves it. The tabs are also part of the title bar:
        // dragging the only tab, or one mostly up or down, moves the window, and a double click
        // maximizes it.
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin()).unwrap_or(tr.center());
            let moved = pointer.unwrap_or(origin) - origin;
            if n > 1 && (!title_bar || moved.x.abs() >= moved.y.abs()) {
                drag = Some(TabDrag { from: i, grab: origin.x - tr.left() });
            } else if title_bar {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
        } else if title_bar && resp.double_clicked() {
            crate::titlebar::toggle_maximize(ui.ctx());
        }
        if resp.drag_stopped() && drag.is_some_and(|d| d.from == i) {
            // Released over the bar (not dropped somewhere down the window): the tab lands there.
            if let Some((from, to)) = to
                && pointer.is_some_and(|p| p.y < r.bottom() + r.height())
            {
                dropped = Some((from, to));
            }
            drag = None;
        }
        let lit = resp.hovered() || held.is_some_and(|(from, _)| from == i);
        tab_shape(ui.painter(), &t, tr, active, lit || resp.has_focus());
        let ink = if active || lit { t.app_bar_text } else { t.app_bar_text.gamma_multiply(0.7) };
        let locale = crate::i18n::Locale::for_language(&app.preferences.language);
        let name_display = locale.given_name(name);
        let (label, keep_tail) = tab_label(locale, row);
        let font = if active {
            crate::fonts::semibold(crate::theme::Tokens::get().font_button)
        } else {
            FontId::proportional(crate::theme::Tokens::get().font_button)
        };
        let full = ui.painter().layout_no_wrap(label.clone(), font.clone(), ink);
        let text_w = (tr.width() - 30.0).max(10.0);
        let cut = full.size().x > text_w;
        let tip = tab_tooltip(&name_display, paths.get(i).cloned().flatten().as_deref(), cut, dirty);
        let g = if cut {
            // Shorten the middle so the end stays visible: the unsaved dot, and a copy's wording
            // where the language puts it after the name.
            let fits = |text: &str| ui.painter().layout_no_wrap(text.to_owned(), font.clone(), ink).size().x <= text_w;
            let shown = elide_middle(&label, keep_tail, fits);
            ui.painter().layout_no_wrap(shown, font, ink)
        } else {
            full
        };
        let clip = Rect::from_min_size(tr.min, vec2(text_w + 10.0, tr.height()));
        ui.painter().with_clip_rect(clip).galley(pos2(tr.left() + 10.0, tr.center().y - g.size().y / 2.0), g, ink);
        // ×
        let xr = Rect::from_center_size(pos2(tr.right() - 13.0, tr.center().y), vec2(16.0, 16.0));
        let show_close = active || resp.hovered() || ui.rect_contains_pointer(tr);
        let xresp = ui.interact(xr, ui.id().with(("doc_close", i)), if show_close { Sense::click() } else { Sense::hover() });
        crate::scenario::publish_target(&format!("tab:close:{i}"), xr);
        if show_close && (xresp.hovered() || xresp.has_focus()) {
            ui.painter().rect_filled(xr, t.radius_sm.saturating_sub(1), t.app_bar_hover_strong);
        }
        if show_close {
            crate::icons::paint_app_bar(
                ui.painter(),
                Rect::from_center_size(xr.center(), vec2(14.0, 14.0)),
                "close",
                if xresp.hovered() || xresp.has_focus() { 1.0 } else { 0.55 },
            );
        }
        if resp.secondary_clicked() {
            menu = Some((i, ui.ctx().pointer_interact_pos().unwrap_or(tr.left_bottom())));
        }
        if xresp.backing_on_hover_text("Close").clicked() {
            shut = Some(i);
        } else if (if held.is_some() { resp } else { resp.backing_on_hover_text(tip) }).clicked() {
            pick = Some(i);
        }
    }
    ui.ctx().data_mut(|d| match drag {
        Some(v) => {
            d.insert_temp(drag_id, v);
        }
        None => d.remove::<TabDrag>(drag_id),
    });
    let mut x = strip_end;
    // More tabs than fit: a chevron lists them all.
    if shown < n {
        let mr = Rect::from_center_size(pos2(x + 12.0, r.center().y), vec2(20.0, 22.0));
        let mresp = ui.interact(mr, ui.id().with("doc_more"), Sense::click());
        crate::scenario::publish_handle("tab:overflow", mr.center());
        if mresp.hovered() {
            ui.painter().rect_filled(mr, t.radius_sm, t.app_bar_hover_button);
        }
        ui.painter().text(
            mr.center(),
            egui::Align2::CENTER_CENTER,
            format!("»{}", n - shown),
            FontId::proportional(crate::theme::Tokens::get().font_body),
            t.app_bar_text,
        );
        let id = egui::Id::new("sc_doc_more");
        if mresp.clone().backing_on_hover_text(crate::i18n::tr_label("All open designs")).clicked() {
            ui.ctx().data_mut(|d| d.insert_temp(id, !d.get_temp::<bool>(id).unwrap_or(false)));
        }
        if ui.ctx().data(|d| d.get_temp::<bool>(id).unwrap_or(false)) {
            let resp = Container::new(ui.ctx(), Surface::Popup)
                .area(id.with("area"))
                .fixed_pos(pos2(mr.left(), r.bottom()))
                .order(egui::Order::Foreground)
                .show(ui.ctx(), |ui| {
                    crate::context_menu::menu_frame(ui, |ui| {
                        for (i, row) in rows.iter().enumerate() {
                            let label = format!("{}{}", row.name, if row.dirty { " •" } else { "" });
                            if ui_kit::list_picker(ui, &format!("document:{i}"), &label, i == app.docs.active).clicked() {
                                pick = Some(i);
                            }
                        }
                    })
                });
            let pressed_outside = ui.ctx().input(|i| i.pointer.any_pressed()) && !resp.response.contains_pointer() && !mresp.contains_pointer();
            if pick.is_some() || pressed_outside {
                ui.ctx().data_mut(|d| d.insert_temp(id, false));
            }
        }
        x += 26.0;
    }
    // The tab's menu: close it, the others, or all of them.
    let mut many: Option<Vec<usize>> = None;
    if let Some((i, at)) = menu.filter(|(i, _)| *i < n) {
        let items = [("ui.closeTab", "Close"), ("ui.closeOtherTabs", "Close Other Tabs"), ("ui.closeAllTabs", "Close All Tabs")];
        let resp =
            Container::new(ui.ctx(), Surface::Popup).area(menu_id.with("area")).fixed_pos(at).order(egui::Order::Foreground).show(ui.ctx(), |ui| {
                crate::context_menu::menu_frame(ui, |ui| {
                    let mut chosen = None;
                    for (id, label) in items {
                        let mut item = crate::context_menu::Item::action(id, label, "");
                        if id == "ui.closeTab" && i == app.docs.active {
                            item = item.key("Ctrl+W");
                        }
                        item.enabled = id != "ui.closeOtherTabs" || n > 1;
                        let top = ui.cursor().top();
                        let row = crate::context_menu::list_row(ui, &item);
                        let rect = Rect::from_min_max(pos2(ui.min_rect().left(), top), pos2(ui.min_rect().right(), ui.cursor().top()));
                        crate::scenario::publish_handle(&format!("tab_menu:{id}"), rect.center());
                        if row.is_some() {
                            chosen = Some(id);
                        }
                    }
                    chosen
                })
            });
        match resp.inner {
            Some("ui.closeTab") => shut = Some(i),
            Some("ui.closeOtherTabs") => many = Some((0..n).filter(|k| *k != i).collect()),
            Some("ui.closeAllTabs") => many = Some((0..n).collect()),
            _ => {}
        }
        let pressed_outside = ui.ctx().input(|x| x.pointer.any_pressed()) && !resp.response.contains_pointer();
        menu = if resp.inner.is_some() || pressed_outside || ui.ctx().input(|x| x.key_pressed(egui::Key::Escape)) { None } else { Some((i, at)) };
    }
    ui.ctx().data_mut(|d| match menu {
        Some(m) => {
            d.insert_temp(menu_id, m);
        }
        None => {
            d.remove::<(usize, egui::Pos2)>(menu_id);
        }
    });
    // Choose a new design, open or sample from the File view before creating a tab.
    let pr = Rect::from_center_size(pos2(x + 14.0, r.center().y), vec2(22.0, 22.0));
    let presp = ui.interact(pr, ui.id().with("doc_new"), Sense::click());
    if presp.hovered() {
        ui.painter().rect_filled(pr, t.radius_sm, t.app_bar_hover_button);
    }
    crate::icons::paint_app_bar(
        ui.painter(),
        Rect::from_center_size(pr.center(), vec2(16.0, 16.0)),
        "plus",
        if presp.hovered() { 1.0 } else { 0.55 },
    );
    // A file loading into the window keeps the tabs as they are (dragging still moves it).
    let idle = !app.file_load.busy() && app.docs.assistant_guard.is_none();
    crate::scenario::publish_handle("tab:new", pr.center());
    if presp.backing_on_hover_text(app.tr("ui.start_page")).clicked() && idle {
        app.home.show(app.session.revision);
    }
    match (shut, pick) {
        _ if !idle => {}
        _ if many.is_some() => close_many(app, many.unwrap_or_default()),
        (Some(i), _) => close(app, i, false),
        (None, Some(i)) => switch(app, i),
        (None, None) => {
            if let Some((from, to)) = dropped {
                move_tab(app, from, to);
            }
        }
    }
}

/// The place among the shown tabs (`first..`, `widths` wide in strip order from `x0`) for
/// tab `from` whose left edge is dragged to `left`: the slot whose place for it is nearest.
pub fn drop_slot(left: f32, x0: f32, widths: &[f32], first: usize, from: usize) -> usize {
    let mut best = (0, f32::INFINITY);
    let mut at = x0;
    let others = widths.iter().enumerate().filter(|(k, _)| first + k != from).map(|(_, w)| *w);
    for (k, w) in others.map(Some).chain([None]).enumerate() {
        if (left - at).abs() < best.1 {
            best = (k, (left - at).abs());
        }
        at += w.unwrap_or(0.0);
    }
    first + best.0
}

/// Tabs are rounded chips on the bar; the active design has the stronger fill.
fn tab_shape(painter: &egui::Painter, t: &Tokens, r: Rect, active: bool, hovered: bool) {
    let fill = if active {
        t.app_bar_tab_active
    } else if hovered {
        t.app_bar_hover
    } else {
        egui::Color32::TRANSPARENT
    };
    painter.rect_filled(r, t.radius_md, fill);
}

/// Which tabs the strip shows in `room` points: (first, how many, tab width). Tabs shrink to
/// `MIN_TAB`; past that a window of tabs around the active one is shown and the rest go in the »
/// list.
pub fn layout(n: usize, active: usize, room: f32) -> (usize, usize, f32) {
    const MIN_TAB: f32 = 90.0;
    let n = n.max(1);
    let avail = (room - 34.0).max(MIN_TAB);
    if avail / n as f32 >= MIN_TAB {
        return (0, n, (avail / n as f32).min(220.0));
    }
    // Leave room for the » button.
    let fit = (((avail - 26.0) / MIN_TAB).floor() as usize).max(1);
    let first = active.saturating_sub(fit - 1).min(n - fit);
    (first, fit, MIN_TAB)
}

/// What "save changes?" was answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Answer {
    #[default]
    Save,
    DontSave,
    Cancel,
}

/// What the Assistant risk prompt before a manual tab switch or close was answered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GuardAnswer {
    /// Keep the design shown and leave the Assistant as it was.
    #[default]
    Cancel,
    /// Stop the Assistant for this design, keeping its already-made changes, then continue.
    Continue,
}

/// Act on the Assistant risk prompt's answer (also the control channel's
/// `ui.documents {assistant_guard}`). Cancelling changes nothing; continuing stops the Assistant
/// on the shown design before the held switch or close runs.
pub fn answer_assistant_guard(app: &mut SolveApp, answer: GuardAnswer) {
    let Some(guard) = app.docs.assistant_guard.take() else { return };
    if answer == GuardAnswer::Cancel {
        return;
    }
    if let GuardAction::Switch { to, save_as: Some(path) } = &guard.action
        && (app.file_picker_busy() || index_at(app, path) != Some(*to))
    {
        return;
    }
    stop_assistant_for_document_change(app);
    match guard.action {
        GuardAction::Switch { to, save_as } => finish_switch(app, to, save_as.as_deref()),
        GuardAction::Close { index, force } => close_now(app, index, force),
        GuardAction::CloseMany(tabs) => close_many_now(app, tabs),
        GuardAction::Quit => quit_now(app),
    }
}

/// Ask before a manual switch or close would interrupt the shown design's Assistant.
fn assistant_guard_prompt(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(guard) = app.docs.assistant_guard.clone() else { return };
    let title = crate::i18n::tr("document.assistant_guard_title");
    let mut lines = Vec::new();
    if guard.risk.busy {
        lines.push(crate::i18n::tr("document.assistant_guard_busy"));
    }
    if guard.risk.approval {
        lines.push(crate::i18n::tr("document.assistant_guard_approval"));
    }
    if guard.risk.preview {
        lines.push(crate::i18n::tr("document.assistant_guard_preview"));
    }
    let body = lines.join("\n\n");
    let (action_label, report) = match guard.action {
        GuardAction::Switch { .. } => ("document.assistant_guard_switch", "assistant_guard_switch"),
        GuardAction::Close { .. } => ("document.assistant_guard_close", "assistant_guard_close"),
        GuardAction::CloseMany(_) => ("document.assistant_guard_close_many", "assistant_guard_close_many"),
        GuardAction::Quit => ("document.assistant_guard_quit", "assistant_guard_quit"),
    };
    let (closed, action) = ui_kit::Confirm::new(egui::Id::new("sc_assistant_guard"), "status_warning", title)
        .tone(ui_kit::Tone::Warning)
        .actions(crate::i18n::tr(action_label), crate::i18n::tr("ui.cancel"), None)
        .selected(ui_kit::Action::Cancel)
        .show(ctx, true, |ui| {
            ui_kit::text(ui, &body, ui_kit::Text::Report(report, false));
        });
    let answer = match action {
        ui_kit::Action::Ok => Some(GuardAnswer::Continue),
        ui_kit::Action::Cancel => Some(GuardAnswer::Cancel),
        ui_kit::Action::None if closed => Some(GuardAnswer::Cancel),
        _ => None,
    };
    if ctx.input(|x| x.key_pressed(egui::Key::Escape)) {
        app.esc_handled = true;
    }
    if let Some(answer) = answer {
        answer_assistant_guard(app, answer);
    }
}

/// The "save changes?" prompt for a tab being closed, or for each unsaved design when quitting.
pub fn prompt(app: &mut SolveApp, ctx: &egui::Context) {
    let _language = crate::i18n::scope(&app.preferences.language);
    if app.docs.assistant_guard.is_some() {
        assistant_guard_prompt(app, ctx);
        return;
    }
    quit_step(app);
    let Some(i) = app.docs.closing else { return };
    let name = tabs_info(app).get(i).map(|x| x.0.clone()).unwrap_or_default();
    let name_display = crate::i18n::tr_name(&name);
    let mut answer: Option<Answer> = None;
    // Left and Right move between the buttons as they are laid out (Save is picked first, at the
    // right); Enter gives the picked one.
    let order = [Answer::DontSave, Answer::Cancel, Answer::Save];
    let (left, right, enter) = ctx.input_mut(|x| {
        (
            x.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft),
            x.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight),
            x.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
        )
    });
    let at = order.iter().position(|a| *a == app.docs.choice).unwrap_or(order.len() - 1);
    let at = if left {
        at.saturating_sub(1)
    } else if right {
        (at + 1).min(order.len() - 1)
    } else {
        at
    };
    let choice = order.get(at).copied().unwrap_or_default();
    app.docs.choice = choice;
    if enter {
        answer = Some(choice);
    }
    let title = crate::i18n::format("document.save_changes", &[("name", &name_display)]);
    let (closed, action) = ui_kit::Confirm::new(egui::Id::new("sc_close_prompt"), "status_warning", &title)
        .tone(ui_kit::Tone::Warning)
        .actions(crate::i18n::tr("ui.save"), crate::i18n::tr("ui.cancel"), Some(crate::i18n::tr("ui.don_t_save")))
        .secondary_left()
        .selected(match choice {
            Answer::Save => ui_kit::Action::Ok,
            Answer::DontSave => ui_kit::Action::Apply,
            Answer::Cancel => ui_kit::Action::Cancel,
        })
        .show(ctx, true, |ui| {
            ui_kit::text(ui, &crate::i18n::format("document.unsaved_changes", &[("name", &name_display)]), ui_kit::Text::Report("unsaved", false));
        });
    answer = match action {
        ui_kit::Action::Ok => Some(Answer::Save),
        ui_kit::Action::Apply => Some(Answer::DontSave),
        ui_kit::Action::Cancel => Some(Answer::Cancel),
        ui_kit::Action::None if closed => Some(Answer::Cancel),
        ui_kit::Action::None => answer,
    };
    if ctx.input(|x| x.key_pressed(egui::Key::Escape)) {
        answer = Some(Answer::Cancel);
        app.esc_handled = true;
    }
    if let Some(a) = answer {
        answer_prompt(app, a);
    }
}

/// Act on the "save changes?" answer (also the control channel's `ui.documents {answer}`).
pub fn answer_prompt(app: &mut SolveApp, answer: Answer) {
    if app.file_picker_busy() {
        return;
    }
    let Some(i) = app.docs.closing else { return };
    app.docs.choice = Answer::Save;
    match answer {
        Answer::Save => {
            switch_now(app, i);
            app.docs.saving = true;
            crate::toolbar::save(app);
            if !app.file_picker_busy() {
                saved_for_close(app);
            }
        }
        Answer::DontSave => {
            if let Some(skip) = app.docs.quitting.as_mut() {
                skip.push(i);
                app.docs.closing = None;
            } else {
                close_now(app, i, true);
            }
        }
        Answer::Cancel => {
            app.docs.closing = None;
            app.docs.quitting = None;
            app.docs.batch = None;
            // The tab left in front was shown on the way without reading what it missed.
            crate::linked_source::update_changed(app);
        }
    }
    quit_step(app);
    batch_step(app);
}

/// Resume Close/Quit only after Save As has answered and the write succeeded.
pub(crate) fn saved_for_close(app: &mut SolveApp) {
    if !std::mem::take(&mut app.docs.saving) || app.docs.closing.is_none() {
        return;
    }
    let saved = !app.session.is_dirty();
    app.docs.closing = None;
    if app.docs.quitting.is_some() {
        if !saved {
            app.docs.quitting = None;
            crate::linked_source::update_changed(app);
        }
    } else if saved {
        close_now(app, app.docs.active, true);
    } else {
        // Save As cancelled: the tabs not closed yet stay, the one in front reads what it missed.
        app.docs.batch = None;
        crate::linked_source::update_changed(app);
    }
    quit_step(app);
    batch_step(app);
}

#[cfg(test)]
mod tests {
    #[test]
    fn reopening_saved_design_preserves_dirty_session_and_view() {
        let mut a = super::SolveApp::new(solidcraft_engine::Session::default(), Default::default());
        let path = std::env::temp_dir().join(format!("solidcraft-reopen-{}.solidcraft", std::process::id()));
        let path = path.to_string_lossy().into_owned();
        a.session.execute("file.save", &serde_json::json!({"path": path})).unwrap();
        a.session.execute("solid.box", &serde_json::json!({"length": 10, "width": 12, "height": 14})).unwrap();
        a.session.selection = vec![solidcraft_engine::Sel::Body { name: "Body1".into() }];
        a.cam.distance = 123.0;
        a.session.visibility.hidden_profiles = vec![7];
        let doc = a.session.doc.clone();
        let undo = a.session.undo.len();
        let cam = a.cam;
        a.open_path(&path).unwrap();
        assert_eq!(a.docs.count(), 1);
        assert!(std::sync::Arc::ptr_eq(&doc, &a.session.doc));
        assert!(a.session.is_dirty());
        assert_eq!(a.session.undo.len(), undo);
        assert_eq!(a.cam, cam);
        assert_eq!(a.session.selection.len(), 1);
        assert_eq!(a.session.visibility.hidden_profiles, vec![7]);
        super::new_tab(&mut a);
        a.open_path(&path).unwrap();
        assert_eq!(a.docs.count(), 2);
        assert_eq!(a.docs.active, 0);
        assert!(std::sync::Arc::ptr_eq(&doc, &a.session.doc));
        assert_eq!(a.cam, cam);
        assert_eq!(a.session.selection.len(), 1);
        assert_eq!(a.session.visibility.hidden_profiles, vec![7]);
        assert_eq!(a.session.undo.len(), undo);
        assert!(a.session.is_dirty());
        std::fs::remove_file(&path).unwrap();
        let _ = a.open_path(&path);
        assert_eq!(a.docs.count(), 2);
        assert!(std::sync::Arc::ptr_eq(&doc, &a.session.doc));
    }

    #[test]
    fn reuse_tracks_save_as_missing_files_and_full_capacity() {
        let mut a = app();
        a.session.path = Some("original.solidcraft".into());
        let original = a.session.doc.clone();
        // Save As updates the live path; lookup must not retain the old identity.
        a.session.path = Some("renamed.solidcraft".into());
        assert!(!reuse_path(&mut a, "original.solidcraft").unwrap());
        for _ in 1..MAX_OPEN {
            new_tab(&mut a);
        }
        assert_eq!(a.docs.count(), MAX_OPEN);
        assert!(reuse_path(&mut a, "renamed.solidcraft").unwrap());
        assert_eq!(a.docs.active, 0);
        assert!(std::sync::Arc::ptr_eq(&original, &a.session.doc));
        assert!(!reuse_path(&mut a, "elsewhere/renamed.solidcraft").unwrap());
        assert_eq!(a.docs.count(), MAX_OPEN);
        a.home.open = true;
        assert!(reuse_path(&mut a, "renamed.solidcraft").unwrap());
        assert!(!a.home.open);
    }

    #[test]
    fn reuse_does_not_claim_a_switch_while_a_picker_is_open() {
        let mut a = app();
        a.session.path = Some("picker.solidcraft".into());
        new_tab(&mut a);
        a.services.pick_open = Some(Box::new(|_| Box::pin(std::future::pending())));
        a.pick_open(|_, _| {});
        assert!(a.file_picker_busy());
        assert!(reuse_path(&mut a, "picker.solidcraft").is_err());
        assert_eq!(a.docs.active, 1);
        assert_eq!(a.docs.count(), 2);
    }

    #[test]
    fn saved_path_identity_uses_the_filesystem_without_folding_case() {
        let dir = std::env::temp_dir().join(format!("solidcraft-tab-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("other")).unwrap();
        let path = dir.join("design.solidcraft");
        std::fs::write(&path, b"identity test").unwrap();
        let text = |p: &std::path::Path| p.to_string_lossy().into_owned();
        assert!(same_path(&text(&path), &text(&dir.join("other/../design.solidcraft"))));
        assert!(!same_path(&text(&path), &text(&dir.join("other/design.solidcraft"))));
        #[cfg(windows)]
        assert!(same_path(&text(&path), &text(&dir.join("DESIGN.solidcraft"))));
        #[cfg(unix)]
        {
            let link = dir.join("alias.solidcraft");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(same_path(&text(&path), &text(&link)));
            std::fs::write(dir.join("DESIGN.solidcraft"), b"distinct").unwrap();
            if std::fs::read(&path).unwrap() != b"distinct" {
                assert!(!same_path(&text(&path), &text(&dir.join("DESIGN.solidcraft"))));
            }
        }
        std::fs::remove_file(&path).unwrap();
        assert!(same_path(&text(&path), &text(&dir.join("./design.solidcraft"))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    use super::*;
    use crate::Services;
    use egui::Color32;

    /// #5868: a tab's tooltip says where its design is saved (home as `~`), or that it isn't
    /// yet, with the full name above when the tab cut the name short. #11408: a saved design with
    /// changes not saved yet says so below, since a cut name hides the tab's bullet.
    #[test]
    fn tab_tooltip_says_where_the_design_is_saved() {
        assert_eq!(tab_tooltip("plate", Some("/srv/designs/plate.solidcraft"), false, false), "/srv/designs/plate.solidcraft");
        assert_eq!(tab_tooltip("a-long-name", Some("/srv/a-long-name.solidcraft"), true, false), "a-long-name\n/srv/a-long-name.solidcraft");
        assert_eq!(tab_tooltip("Untitled", None, false, false), "Not saved yet");
        assert_eq!(tab_tooltip("Untitled", None, true, false), "Untitled\nNot saved yet");
        assert_eq!(tab_tooltip("plate", Some("/srv/designs/plate.solidcraft"), false, true), "/srv/designs/plate.solidcraft\nUnsaved changes");
        assert_eq!(
            tab_tooltip("a-long-name", Some("/srv/a-long-name.solidcraft"), true, true),
            "a-long-name\n/srv/a-long-name.solidcraft\nUnsaved changes"
        );
        // A design never saved says so already, changed or not.
        assert_eq!(tab_tooltip("Untitled", None, true, true), "Untitled\nNot saved yet");
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).filter(|h| !h.is_empty()) {
            // The abbreviation keeps the relative path's native separators after `~/`.
            let relative = std::path::Path::new("Designs").join("bracket.solidcraft");
            let path = std::path::Path::new(&home).join(&relative);
            assert_eq!(tab_tooltip("bracket", path.to_str(), false, false), format!("~/{}", relative.display()));
        }
    }

    fn app() -> SolveApp {
        SolveApp::new(Session::default(), Services::default())
    }

    /// Each tab keeps its own design, undo, selection and camera; closing asks when there are
    /// unsaved changes; the last tab closing leaves a blank design.
    #[test]
    fn the_tab_strip_overflows_into_a_list_keeping_the_active_tab() {
        assert_eq!(layout(2, 0, 800.0), (0, 2, 220.0));
        let (first, shown, w) = layout(12, 11, 600.0);
        assert!(shown < 12 && w == 90.0);
        assert!((first..first + shown).contains(&11), "the active tab stays visible");
        assert!(shown as f32 * w + 26.0 + 34.0 <= 600.0 + 0.5);
        assert_eq!(layout(12, 0, 600.0).0, 0);
    }

    /// Active and hovered document tabs keep the bar's light text readable in both themes.
    #[test]
    fn title_bar_tabs_keep_their_text_readable_on_hover() {
        fn luminance(c: Color32) -> f32 {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b()
        }
        // egui blends premultiplied colours in gamma space.
        fn over(top: Color32, bottom: Color32) -> Color32 {
            let ch = |t: u8, b: u8| t.saturating_add(((u16::from(b) * u16::from(255 - top.a())) / 255) as u8);
            Color32::from_rgb(ch(top.r(), bottom.r()), ch(top.g(), bottom.g()), ch(top.b(), bottom.b()))
        }
        for t in [Tokens::light(), Tokens::dark()] {
            let r = Rect::from_min_size(pos2(10.0, 5.0), vec2(80.0, 30.0));
            for (active, hovered) in [(false, false), (false, true), (true, false)] {
                let ctx = crate::fonts::test_context();
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| tab_shape(ui.painter(), &t, r, active, hovered));
                out.textures_delta.clear();
                let rects: Vec<_> = out
                    .shapes
                    .iter()
                    .filter_map(|s| match &s.shape {
                        egui::Shape::Rect(rect) => Some((rect.clone(), s.clip_rect)),
                        _ => None,
                    })
                    .collect();
                let fill = rects.iter().find(|(rect, _)| rect.fill.a() > 0).map(|(rect, _)| rect.fill).unwrap_or_default();
                let bg = over(fill, t.app_bar);
                let (hi, lo) = (luminance(t.app_bar_text).max(luminance(bg)), luminance(t.app_bar_text).min(luminance(bg)));
                assert!((hi + 0.05) / (lo + 0.05) >= 4.5, "text on a tab (hovered: {hovered}) must stay readable: {bg:?} {t:?}");
                assert!(rects.iter().all(|(rect, _)| rect.stroke.width == 0.0), "tabs have no outline (active: {active})");
            }
        }
    }

    /// Four tabs: the first and third with a part (unsaved), the second and fourth blank.
    fn four_tabs() -> SolveApp {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        open_tab(&mut a, Session::default()).unwrap();
        open_tab(&mut a, Session::default()).unwrap();
        a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).unwrap();
        open_tab(&mut a, Session::default()).unwrap();
        assert_eq!(a.docs.count(), 4);
        a
    }

    /// #10220: every open design in tab order, the shown one in its place.
    #[test]
    fn open_sessions_lists_every_tab_in_order() {
        let mut a = app();
        assert_eq!(open_sessions(&a).len(), 1);
        let mut a4 = four_tabs();
        switch(&mut a4, 1);
        let uids: Vec<u64> = open_sessions(&a4).iter().map(|s| s.uid).collect();
        assert_eq!(uids.len(), 4);
        assert_eq!(uids.get(1), Some(&a4.session.uid));
        let dirty: Vec<bool> = open_sessions(&a4).iter().map(|s| s.is_dirty()).collect();
        assert_eq!(dirty, [true, false, true, false]);
        a.run("solid.box", json!({"length": 1, "width": 1, "height": 1})).unwrap();
        assert!(open_sessions(&a).iter().all(|s| s.is_dirty()));
    }

    /// #3055: Close Other Tabs on the first tab closes the blank fourth, asks about the third
    /// (unsaved), and after Don't Save closes it and the blank second: the first is left, its
    /// part as it was.
    #[test]
    fn close_other_tabs_asks_about_unsaved_ones_and_keeps_the_tab() {
        let mut a = four_tabs();
        let v = control(&mut a, &json!({"action": "close_others", "index": 0}));
        assert_eq!(v["closing"], json!(2), "{v}");
        assert_eq!(a.docs.count(), 3, "the blank fourth closed without asking");
        let v = control(&mut a, &json!({"answer": "dont_save"}));
        assert_eq!(a.docs.count(), 1, "{v}");
        assert!(a.docs.closing.is_none() && a.docs.batch.is_none());
        let volume = a.run("inspect.measure", json!({})).unwrap()["total"]["volume_mm3"].as_f64().unwrap();
        assert!((volume - 1000.0).abs() < 1e-6, "the first tab's part: {volume}");
    }

    /// #3055: Close All Tabs, and Cancel at the first question: the tabs not closed yet stay.
    /// Close All Tabs on blank designs leaves one blank design.
    #[test]
    fn close_all_tabs_stops_at_cancel_and_ends_on_a_blank_design() {
        let mut a = four_tabs();
        control(&mut a, &json!({"action": "close_all"}));
        assert_eq!((a.docs.count(), a.docs.closing), (3, Some(2)));
        control(&mut a, &json!({"answer": "cancel"}));
        assert_eq!((a.docs.count(), a.docs.closing, a.docs.batch.clone()), (3, None, None), "Cancel keeps the rest");
        control(&mut a, &json!({"action": "close_all"}));
        control(&mut a, &json!({"answer": "dont_save"}));
        control(&mut a, &json!({"answer": "dont_save"}));
        assert_eq!(a.docs.count(), 1);
        assert!(active_is_blank(&a), "all closed: a blank design");
    }

    /// #3055: a right-click on a tab opens its menu; Close Other Tabs from it keeps that tab.
    #[test]
    fn a_tab_right_clicked_offers_close_others() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.custom_titlebar = true;
        h.call("ui.resize", json!({"width": 1400, "height": 720}));
        open_tab(&mut h.app, Session::default()).unwrap();
        open_tab(&mut h.app, Session::default()).unwrap();
        assert_eq!(h.app.docs.count(), 3);
        h.frames(3);
        h.step(&json!({"click": {"handle": "tab:design:1"}, "button": "right"})).unwrap();
        h.frames(2);
        h.step(&json!({"click": {"handle": "tab_menu:ui.closeOtherTabs"}})).unwrap();
        h.frames(2);
        assert_eq!(h.app.docs.count(), 1);
    }

    /// #3187: a tab moved to another place keeps its design, and the active design stays
    /// active wherever it ends up.
    #[test]
    fn a_moved_tab_keeps_its_design_and_the_active_one_stays_active() {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        for k in 1..3 {
            open_tab(&mut a, Session::default()).unwrap();
            for _ in 0..=k {
                a.run("solid.sphere", json!({"diameter": 4})).unwrap();
            }
        }
        // Tabs hold 1, 2 and 3 features; the third is active.
        let features = |a: &mut SolveApp| {
            let back = a.docs.active;
            let v: Vec<usize> = (0..a.docs.count())
                .map(|i| {
                    switch(a, i);
                    a.session.doc.features.len()
                })
                .collect();
            switch(a, back);
            v
        };
        assert_eq!(features(&mut a), [1, 2, 3]);
        assert_eq!(a.docs.active, 2);
        move_tab(&mut a, 0, 2);
        assert_eq!(features(&mut a), [2, 3, 1]);
        assert_eq!(a.docs.active, 1, "the active design moved over with the others");
        assert_eq!(a.session.doc.features.len(), 3);
        move_tab(&mut a, 1, 0);
        assert_eq!(features(&mut a), [3, 2, 1]);
        assert_eq!(a.docs.active, 0);
        move_tab(&mut a, 0, 9);
        assert_eq!(features(&mut a), [3, 2, 1], "out of range: nothing moves");
        assert_eq!(moved_index(5, 5, 1), 1);
        assert_eq!(drop_slot(0.0, 100.0, &[90.0; 4], 2, 2), 2);
        assert_eq!(drop_slot(240.0, 100.0, &[90.0; 4], 2, 2), 4);
        assert_eq!(drop_slot(9000.0, 100.0, &[90.0; 4], 2, 2), 5);
        // Tabs fit their names: the slots follow the other tabs' own widths.
        assert_eq!(drop_slot(90.0, 0.0, &[80.0, 200.0, 80.0], 0, 0), 0);
        assert_eq!(drop_slot(150.0, 0.0, &[80.0, 200.0, 80.0], 0, 0), 1);
        assert_eq!(drop_slot(260.0, 0.0, &[80.0, 200.0, 80.0], 0, 0), 2);
    }

    /// #8565: Ctrl+Tab shows the tab to the right and Ctrl+Shift+Tab the one to the left, going
    /// round at either end; both are commands with their keys on the Keyboard Shortcuts page, and
    /// `engine.execute` switches the same way. A "save changes?" prompt keeps the tab shown.
    #[test]
    fn ctrl_tab_and_ctrl_shift_tab_go_round_the_design_tabs() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        for k in 1..3 {
            open_tab(&mut h.app, Session::default()).unwrap();
            for _ in 0..k {
                h.app.run("solid.sphere", json!({"diameter": 4})).unwrap();
            }
        }
        h.frames(2);
        assert_eq!((h.app.docs.active, h.app.session.doc.features.len()), (2, 2));
        let press = |h: &mut crate::scenario::Harness, shift: bool| {
            h.call("ui.key", json!({"key": "Tab", "cmd": true, "shift": shift}));
            h.frames(2);
            (h.app.docs.active, h.app.session.doc.features.len())
        };
        assert_eq!(press(&mut h, false), (0, 0), "after the last tab, the first");
        assert_eq!(press(&mut h, false), (1, 1));
        assert_eq!(press(&mut h, true), (0, 0));
        assert_eq!(press(&mut h, true), (2, 2), "before the first tab, the last");
        assert_eq!(crate::keymap::effective(&h.app, "view.next_tab").as_deref(), Some("Ctrl+Tab"));
        assert_eq!(crate::keymap::effective(&h.app, "view.previous_tab").as_deref(), Some("Ctrl+Shift+Tab"));
        assert_eq!(h.call("engine.execute", json!({"command": "view.next_tab"}))["ok"], true);
        assert_eq!(h.app.docs.active, 0);
        assert_eq!(h.call("engine.execute", json!({"command": "view.previous_tab"}))["ok"], true);
        assert_eq!(h.app.docs.active, 2);
        control(&mut h.app, &json!({"action": "close"}));
        assert_eq!(h.app.docs.closing, Some(2), "the unsaved design asks first");
        assert_eq!(press(&mut h, false).0, 2, "the asking tab stays shown");
        control(&mut h.app, &json!({"answer": "cancel"}));
        let mut one = app();
        cycle(&mut one, true);
        assert_eq!((one.docs.active, one.docs.count()), (0, 1), "a single design: nothing to go to");
    }

    /// #3187: dragging a tab along the strip drops it where it is released; a drag mostly down
    /// the window (it moves the window) or one Escape cancelled leaves the order as it was.
    #[test]
    fn dragging_a_tab_along_the_strip_moves_it() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.custom_titlebar = true;
        h.call("ui.resize", json!({"width": 1400, "height": 720}));
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        open_tab(&mut h.app, Session::default()).unwrap();
        open_tab(&mut h.app, Session::default()).unwrap();
        switch(&mut h.app, 0);
        h.frames(3);
        let at = |h: &mut crate::scenario::Harness, i: usize| {
            let [x, y] = h.at(&json!({"handle": format!("tab:design:{i}")})).unwrap();
            egui::pos2(x as f32, y as f32)
        };
        let button =
            |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        let path = |a: egui::Pos2, b: egui::Pos2| (1..=8).map(move |k| egui::Event::PointerMoved(a + (b - a) * (k as f32 / 8.0)));
        let (t0, t2) = (at(&mut h, 0), at(&mut h, 2));
        // Down first: that moves the window, and coming back along the bar moves no tab.
        let down = t0 + vec2(0.0, 20.0);
        h.app.synthetic.extend([egui::Event::PointerMoved(t0), button(t0, true)]);
        h.app.synthetic.extend(path(t0, down).chain(path(down, t2)));
        h.app.synthetic.push(button(t2, false));
        h.frames(24);
        assert_eq!(h.app.docs.active, 0, "a drag down the window leaves the tabs");
        assert_eq!(h.app.session.doc.features.len(), 1);
        h.app.synthetic.extend([egui::Event::PointerMoved(t0), button(t0, true)]);
        h.app.synthetic.extend(path(t0, t2));
        h.app.synthetic.push(button(t2, false));
        h.frames(16);
        assert_eq!(h.app.docs.active, 2, "the dragged tab is now last");
        assert_eq!(h.app.session.doc.features.len(), 1, "and still shows its design");
        let (t2, t1) = (at(&mut h, 2), at(&mut h, 1));
        let escape = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        h.app.synthetic.extend([egui::Event::PointerMoved(t2), button(t2, true)]);
        h.app.synthetic.extend(path(t2, t1));
        h.app.synthetic.extend([escape, egui::Event::PointerMoved(t1), button(t1, false)]);
        h.frames(16);
        assert_eq!(h.app.docs.active, 2, "Escape put it back");
    }

    /// #5366: Ctrl+W closes the design shown: a saved one at once (the last one leaves the start
    /// page), an unsaved one after "save changes?", and on the start page it does nothing (the
    /// browser closes its tab there).
    #[test]
    fn ctrl_w_closes_the_design_shown() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        new_design(&mut h.app);
        h.app.run("solid.sphere", json!({"diameter": 8})).unwrap();
        h.app.session.mark_saved();
        assert_eq!(h.app.docs.count(), 2);
        h.frames(2);
        h.step(&json!({"key": "W", "cmd": true})).unwrap();
        h.frames(2);
        assert_eq!((h.app.docs.count(), h.app.docs.closing), (1, None), "the saved design closed without asking");
        assert!(!h.app.home.open, "the other design is shown");

        h.step(&json!({"key": "W", "cmd": true})).unwrap();
        h.frames(2);
        assert_eq!((h.app.docs.count(), h.app.docs.closing), (1, Some(0)), "the unsaved one asks first");
        answer_prompt(&mut h.app, Answer::DontSave);
        assert!(active_is_blank(&h.app) && h.app.home.open, "the last one closed: the start page");

        let revision = h.app.session.revision;
        h.step(&json!({"key": "W", "cmd": true})).unwrap();
        h.frames(2);
        assert_eq!((h.app.docs.closing, h.app.session.revision), (None, revision), "the start page has nothing to close");
        assert!(h.app.home.open);
    }

    #[test]
    fn tabs_keep_their_own_design() {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        a.session.selection = vec![solidcraft_engine::Sel::Body { name: "Body1".into() }];
        a.cam.distance = 123.0;
        new_design(&mut a);
        assert_eq!(a.docs.count(), 2);
        assert_eq!(a.docs.active, 1);
        assert!(a.session.doc.features.is_empty() && a.session.selection.is_empty());
        a.run("solid.sphere", json!({"diameter": 8})).unwrap();
        a.run("solid.sphere", json!({"diameter": 4})).unwrap();
        switch(&mut a, 0);
        assert_eq!(a.session.doc.features.len(), 1);
        assert_eq!(a.session.selection.len(), 1);
        assert!((a.cam.distance - 123.0).abs() < 1e-9);
        a.run("edit.undo", json!({})).unwrap();
        assert!(a.session.doc.features.is_empty(), "undo is this design's");
        switch(&mut a, 1);
        assert_eq!(a.session.doc.features.len(), 2, "the other design kept its features");
        // Unsaved: closing asks, Don't Save closes.
        close(&mut a, 1, false);
        assert_eq!(a.docs.closing, Some(1));
        assert_eq!(a.docs.count(), 2);
        close(&mut a, 1, true);
        assert_eq!(a.docs.count(), 1);
        assert_eq!(a.docs.active, 0);
        close(&mut a, 0, true);
        assert!(active_is_blank(&a) && a.home.open);
    }

    /// Direct tab creation remains available, including reuse of an untouched launch design.
    #[test]
    fn direct_new_tab_reuses_the_launch_design_then_opens_a_tab_every_time() {
        let mut a = app();
        a.home.open = true;
        new_tab(&mut a);
        assert_eq!(a.docs.count(), 1, "the launch's blank design is used");
        assert!(!a.home.open);
        new_tab(&mut a);
        new_tab(&mut a);
        assert_eq!(a.docs.count(), 3);
        assert_eq!(a.docs.active, 2);
    }

    /// Quitting asks once per design with unsaved changes: Don't Save moves on (and keeps no
    /// recovery copy), Save saves and moves on, and the app quits after the last answer.
    #[test]
    fn quit_asks_about_each_unsaved_design_then_quits() {
        let mut a = app();
        request_quit(&mut a);
        assert!(a.quit_requested, "nothing unsaved: quits at once");

        let mut a = app();
        let file = std::env::temp_dir().join(format!("solidcraft-quit-save-{}.solidcraft", std::process::id()));
        let _ = std::fs::remove_file(&file);
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        a.run("file.save_as", json!({"path": file.to_string_lossy()})).unwrap();
        a.run("solid.sphere", json!({"diameter": 4})).unwrap();
        new_design(&mut a);
        a.run("solid.sphere", json!({"diameter": 8})).unwrap();
        assert!(dirty(&a, 0) && dirty(&a, 1));

        request_quit(&mut a);
        assert!(!a.quit_requested);
        assert_eq!(a.docs.closing, Some(0), "the first unsaved design is asked about first");
        assert_eq!(a.docs.active, 0, "and shown");
        answer_prompt(&mut a, Answer::Save);
        crate::save_job::tick(&mut a, true);
        assert!(!dirty(&a, 0), "saved");
        assert_eq!(
            std::fs::read(&file).ok().and_then(|b| solidcraft_engine::io::read_design(&b).ok()).map(|d| d.features.len()),
            Some(2),
            "the file holds the change"
        );
        assert_eq!(a.docs.closing, Some(1), "then the next one");
        assert!(!a.quit_requested);
        answer_prompt(&mut a, Answer::DontSave);
        assert_eq!(a.docs.closing, None);
        assert!(a.quit_requested, "every design answered: quit");
        assert!(!any_dirty(&a), "Don't Save discards: nothing is kept for recovery");
        // The next launch reopens the saved design; the never-saved one has no file (#5542).
        let path = file.to_string_lossy().to_string();
        assert_eq!(a.preferences.open_designs, vec![path.clone()]);
        assert_eq!(designs_to_reopen(&a), vec![path]);
        a.preferences.reopen_designs = false;
        assert!(designs_to_reopen(&a).is_empty(), "turned off in Preferences");
        a.preferences.reopen_designs = true;
        let _ = std::fs::remove_file(&file);
        assert!(designs_to_reopen(&a).is_empty(), "a file that is gone is skipped");
    }

    /// #5064: a design that kills the app while it is being reopened is skipped once, with the
    /// reason said, and the launch after that reopens normally again.
    #[test]
    fn reopen_plan_skips_what_killed_the_last_session() {
        let dir = std::env::temp_dir().join(format!("solidcraft-reopen-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("part.solidcraft");
        std::fs::write(&file, []).unwrap();
        let path = file.to_string_lossy().to_string();
        let mut a = app();
        a.preferences.open_designs = vec![path.clone()];

        // A normal launch: it reopens the design and marks that it is doing so.
        assert_eq!(reopen_plan(&a, Some(&dir)), (vec![path.clone()], Vec::new()));
        // The session dies while opening it: the marker survives, so the next launch skips it
        // and says what it skipped.
        assert_eq!(
            reopen_plan(&a, Some(&dir)),
            (Vec::new(), vec![path.clone()]),
            "the design that killed the last session is skipped, with the reason"
        );
        // The skip cleared the marker: the launch after it works normally again.
        assert_eq!(reopen_plan(&a, Some(&dir)), (vec![path.clone()], Vec::new()));
        // No recovery folder on this system: the guard is off, the plain list is used.
        assert_eq!(reopen_plan(&a, None).0, vec![path]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Cancel, Esc's answer, or a Save that saves nothing (a never-saved design whose Save As
    /// picker is cancelled) stay open with the changes.
    #[test]
    fn quit_cancelled_or_unsaved_stays_open() {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        request_quit(&mut a);
        assert_eq!(a.docs.closing, Some(0));
        answer_prompt(&mut a, Answer::Cancel);
        assert!(!a.quit_requested && a.docs.closing.is_none() && a.docs.quitting.is_none());
        assert!(a.session.is_dirty(), "the changes are still there");

        // No Save As picker answer (the default services have none): not saved, so no quit.
        request_quit(&mut a);
        answer_prompt(&mut a, Answer::Save);
        assert!(!a.quit_requested && a.docs.quitting.is_none() && a.session.is_dirty());

        // A picked file: saved, then quit.
        let file = std::env::temp_dir().join(format!("solidcraft-quit-saveas-{}.solidcraft", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let to = file.to_string_lossy().to_string();
        a.services.pick_save = Some(Box::new(move |_: &str, _: &[&str]| Box::pin(std::future::ready(Some(to.clone())))));
        request_quit(&mut a);
        answer_prompt(&mut a, Answer::Save);
        assert!(!a.quit_requested && a.file_picker_busy());
        crate::file_picker::tick(&mut a, &crate::fonts::test_context());
        crate::save_job::tick(&mut a, true);
        assert!(a.quit_requested && file.exists());
        let _ = std::fs::remove_file(&file);
    }

    /// #680: "Project face edges into new sketches" is a preference: it holds in new tabs, in
    /// the tab switched to, in a design adopted over a blank one and after the last tab closes,
    /// and it is what the preferences file keeps.
    #[test]
    fn auto_project_follows_the_user_across_tabs() {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        a.run("sketch.auto_project", json!({"value": false})).unwrap();
        new_design(&mut a);
        assert_eq!(a.docs.count(), 2);
        assert!(!a.session.auto_project, "a new tab");
        a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).unwrap();
        a.run("sketch.auto_project", json!({"value": true})).unwrap();
        switch(&mut a, 0);
        assert!(a.session.auto_project, "the tab switched to");
        a.run("sketch.auto_project", json!({"value": false})).unwrap();
        switch(&mut a, 1);
        assert!(!a.session.auto_project);
        let prefs: Value = serde_json::from_str(&a.prefs()).unwrap();
        assert_eq!(prefs["auto_project"], false);
        close(&mut a, 1, true);
        close(&mut a, 0, true);
        assert!(active_is_blank(&a) && !a.session.auto_project, "after the last tab closes");
        adopt(&mut a, Session::default());
        assert_eq!(a.docs.count(), 1);
        assert!(!a.session.auto_project, "a design adopted over a blank one");
    }

    /// The host's pre-command check holds in every tab: new ones, the one switched to, a design
    /// adopted over a blank one and after the last tab closes.
    #[test]
    fn the_command_check_follows_the_host_across_tabs() {
        let mut a = app();
        a.session.set_command_check(Some(std::sync::Arc::new(
            |id: &str, _: &Value, _: &Session| {
                if id == "solid.box" { Err("no boxes".to_string()) } else { Ok(()) }
            },
        )));
        assert_eq!(a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})), Err("no boxes".to_string()));
        a.run("solid.cylinder", json!({"radius": 5, "height": 10})).unwrap();
        new_design(&mut a);
        assert_eq!(a.docs.count(), 2);
        assert!(a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).is_err(), "a new tab");
        switch(&mut a, 0);
        assert!(a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).is_err(), "the tab switched to");
        close(&mut a, 1, true);
        close(&mut a, 0, true);
        assert!(a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).is_err(), "after the last tab closes");
        adopt(&mut a, Session::default());
        assert!(a.run("solid.box", json!({"length": 5, "width": 5, "height": 5})).is_err(), "a design adopted over a blank one");
    }

    /// Hide Origin by Default hides the Origin of designs that don't keep its eye; a design that
    /// does keeps it, along with the rest of the browser's view, in its tab and in its file.
    #[test]
    fn the_browsers_view_follows_each_design_and_the_origin_preference() {
        let mut a = app();
        assert!(a.origin_shown());
        a.preferences.hide_origin = true;
        assert!(!a.origin_shown() && !a.session.is_dirty(), "the preference is not a change to the design");
        let mut b = app();
        b.load_prefs(&a.prefs());
        assert!(b.preferences.hide_origin && !b.origin_shown(), "the preference is kept between runs");
        // This design shows its Origin and locks its body and hides its Sketches folder.
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        a.set_origin_shown(true);
        a.session.visibility.locked_bodies.push("Body1".into());
        a.session.visibility.hidden_folders.push("c0/sketches".into());
        new_design(&mut a);
        assert!(!a.origin_shown() && a.session.visibility.is_empty(), "a new design follows the preference");
        switch(&mut a, 0);
        assert!(a.origin_shown() && a.session.visibility.locked_bodies == ["Body1"] && a.session.folder_hidden("c0/sketches"));
        // Opened again, the design's own Origin setting wins over the preference.
        let text = a.session.design().to_json();
        let mut c = app();
        c.preferences.hide_origin = true;
        c.session = Session::new(solidcraft_engine::doc::Document::from_json(&text).unwrap());
        assert!(c.origin_shown() && c.session.visibility == a.session.visibility);
    }

    /// #1205: Units of new designs apply to the empty design a launch shows, to New while that
    /// design is still empty, to `file.new`, and to the blank design left when the last tab closes.
    /// A design that already has features keeps its units.
    #[test]
    fn new_designs_use_the_preferred_units_including_a_blank_one() {
        let mut a = app();
        a.preferences.default_units = "in".into();
        assert_eq!(a.session.doc.units, "mm");
        // What a launch with no file does after reading preferences.
        crate::prefs::apply_new_design(&mut a);
        assert_eq!(a.session.doc.units, "in");
        assert!(!a.session.is_dirty());
        assert!(active_is_blank(&a));
        let tabs = a.docs.count();
        new_design(&mut a);
        assert_eq!(a.docs.count(), tabs, "New on an empty design does not open another tab");
        assert_eq!(a.session.doc.units, "in");
        assert!(!a.session.is_dirty());
        // Geometry already there is left alone. New then opens a tab in the preferred units.
        a.run("solid.box", json!({"length": 25.4, "width": 25.4, "height": 25.4})).unwrap();
        assert_eq!(a.session.doc.units, "in");
        a.preferences.default_units = "ft".into();
        new_design(&mut a);
        assert_eq!(a.docs.count(), tabs + 1);
        assert_eq!(a.session.doc.units, "ft");
        assert!(a.session.doc.features.is_empty());
        assert!(!a.session.is_dirty());
        a.run("file.new", json!({"name": "From command"})).unwrap();
        assert_eq!(a.session.doc.units, "ft");
        assert_eq!(a.session.doc.name, "From command");
        assert!(!a.session.is_dirty());
        // Closing every tab leaves a blank design in the preferred units.
        assert_eq!(a.docs.count(), 2);
        let active = a.docs.active;
        close(&mut a, active, true);
        assert_eq!(a.docs.count(), 1);
        assert!(!a.session.doc.features.is_empty(), "the other tab still has its part");
        close(&mut a, 0, true);
        assert!(active_is_blank(&a));
        assert_eq!(a.session.doc.units, "ft");
        assert!(!a.session.is_dirty());
    }

    /// A design built elsewhere replaces a blank one and gets a tab otherwise.
    #[test]
    fn adopt_reuses_a_blank_design() {
        let mut a = app();
        let mut s = Session::default();
        s.run_script(&solidcraft_engine::sample::script()).unwrap();
        adopt(&mut a, s);
        assert_eq!(a.docs.count(), 1);
        assert!(!a.session.doc.features.is_empty());
        adopt(&mut a, Session::default());
        assert_eq!(a.docs.count(), 2);
        let v = control(&mut a, &json!({"action": "switch", "index": 0}));
        assert_eq!(v["active"], 0);
        assert_eq!(v["documents"].as_array().map(Vec::len), Some(2));
    }

    /// The items picked in the open dialog's first input.
    fn dialog_picks(a: &SolveApp) -> Vec<solidcraft_engine::Sel> {
        a.dialog.as_ref().and_then(|d| d.inputs.first()).map(|i| i.items.clone()).unwrap_or_default()
    }

    /// Tab 1: a box measured between two corners, on INSPECT. Tab 2: a sketch with the Line tool.
    fn measuring_and_drawing(keep: bool) -> (SolveApp, Vec<solidcraft_engine::Sel>) {
        let mut a = app();
        a.preferences.keep_work_on_tab_switch = keep;
        a.run("solid.box", json!({"length": 3, "width": 4, "height": 12, "body_name": "Box"})).unwrap();
        a.session.selection =
            [[0.0, 0.0, 0.0], [3.0, 4.0, 12.0]].into_iter().map(|p| solidcraft_engine::Sel::Vertex { body: "Box".into(), point: p.into() }).collect();
        a.ui.tab = "INSPECT".into();
        a.start("inspect.measure");
        let picks = dialog_picks(&a);
        assert_eq!(picks.len(), 2, "Measure opens on the two picked corners");
        new_design(&mut a);
        a.run("sketch.create", json!({"plane": "XY"})).unwrap();
        crate::workspace::sync_context(&mut a);
        a.start("sketch.line");
        assert!(a.tool.as_ref().is_some_and(|t| t.cmd == "sketch.line") && a.ui.tab == "SKETCH");
        (a, picks)
    }

    /// #9360: with "Keep dialogs and tools open when switching designs", each design tab has its
    /// open dialog (with its picks), its tool and its toolbar tab back when it is shown again, and
    /// none of them shows in the other design.
    #[test]
    fn tabs_keep_their_dialog_tool_and_toolbar_tab_with_the_preference() {
        let (mut a, picks) = measuring_and_drawing(true);
        switch(&mut a, 0);
        assert!(a.tool.is_none(), "the Line tool stays with the sketch's design");
        assert!(matches!(a.dialog.as_ref().map(|d| &d.kind), Some(crate::dialogs::Kind::Measure { .. })), "Measure is open again");
        assert_eq!(dialog_picks(&a), picks, "with the same two corners");
        assert_eq!(a.ui.tab, "INSPECT");
        assert!(a.session.active_sketch.is_none());
        switch(&mut a, 1);
        assert!(a.dialog.is_none(), "Measure stays with the box's design");
        assert!(a.tool.as_ref().is_some_and(|t| t.cmd == "sketch.line"), "the Line tool is back");
        assert!(a.session.active_sketch.is_some());
        assert_eq!(a.ui.tab, "SKETCH");
        // Kept work comes back even once the preference is off; after that, a switch cancels.
        a.preferences.keep_work_on_tab_switch = false;
        switch(&mut a, 0);
        assert!(dialog_picks(&a) == picks && a.ui.tab == "INSPECT");
        switch(&mut a, 1);
        switch(&mut a, 0);
        assert!(a.dialog.is_none() && a.ui.tab == "MODEL");
    }

    /// Without the preference (the default), a switch cancels the dialog and the tool and shows
    /// MODEL, as before #9360.
    #[test]
    fn a_tab_switch_cancels_the_dialog_and_tool_by_default() {
        assert!(!crate::prefs::Prefs::default().keep_work_on_tab_switch);
        let (mut a, _) = measuring_and_drawing(false);
        switch(&mut a, 0);
        assert!(a.dialog.is_none() && a.tool.is_none());
        assert_eq!(a.ui.tab, "MODEL");
        switch(&mut a, 1);
        assert!(a.dialog.is_none() && a.tool.is_none());
        // The sketch itself stays open in its design, so its tab is SKETCH.
        assert_eq!(a.ui.tab, "SKETCH");
    }

    /// #9360: a feature being edited keeps its history rolled back to it in its own design only,
    /// and its Cancel, after the switch back, puts that design's history back.
    #[test]
    fn a_feature_edit_waits_in_its_tab_and_cancels_there() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.preferences.keep_work_on_tab_switch = true;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        h.app.run("solid.box", json!({"length": 5, "width": 5, "height": 30})).unwrap();
        let features = h.app.session.doc.features.len();
        let first = h.app.session.doc.features.first().map(|f| f.id).unwrap();
        h.call("ui.editFeature", json!({"feature": first}));
        h.frames(3);
        let editing = |h: &crate::scenario::Harness| h.app.dialog.as_ref().and_then(|d| d.editing).map(|(id, _)| id);
        assert_eq!(editing(&h), Some(first), "the first box's dialog is open");
        let marker = h.app.session.doc.marker;
        new_design(&mut h.app);
        h.frames(2);
        assert!(h.app.dialog.is_none() && h.app.editing_state.is_none());
        assert!(h.app.session.doc.features.is_empty() && h.app.session.doc.marker.is_none(), "the new design is untouched");
        switch(&mut h.app, 0);
        h.frames(2);
        assert_eq!(editing(&h), Some(first), "the edit is open again");
        assert_eq!(h.app.session.doc.marker, marker, "with the history where the edit left it");
        crate::dialogs::cancel(&mut h.app);
        assert!(h.app.dialog.is_none());
        assert_eq!((h.app.session.doc.features.len(), h.app.session.doc.marker), (features, None), "Cancel puts the history back");
    }

    /// The New Design preference: on (with a folder picker) asks for a project; off keeps the
    /// pathless design it has always made, and so does a host that cannot ask for a folder.
    #[test]
    fn a_new_design_asks_for_a_project_only_when_the_preference_is_on() {
        let mut a = app();
        a.preferences.new_design_makes_project = true;
        a.services.pick_folder = Some(Box::new(|| Box::pin(std::future::pending())));
        new_design(&mut a);
        assert!(a.new_project.is_some(), "the project window is open");
        assert_eq!(a.docs.count(), 1, "the window replaces the new tab");

        let mut a = app();
        a.preferences.new_design_makes_project = false;
        a.services.pick_folder = Some(Box::new(|| Box::pin(std::future::pending())));
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        new_design(&mut a);
        assert!(a.new_project.is_none(), "the preference is off");
        assert_eq!(a.docs.count(), 2, "a pathless new design is made");

        let mut a = app();
        a.preferences.new_design_makes_project = true;
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        new_design(&mut a);
        assert!(a.new_project.is_none(), "a host without a folder dialog cannot ask");
        assert_eq!(a.docs.count(), 2);
    }

    /// Cancelling the folder choice keeps the window open and writes nothing: no design, no
    /// `.intcad` folder.
    #[test]
    fn a_cancelled_folder_choice_leaves_no_file_and_no_project() {
        let mut h = crate::scenario::Harness::new();
        let target = h.dir.join("chosen");
        std::fs::create_dir_all(&target).unwrap();
        h.app.preferences.new_design_makes_project = true;
        h.app.last_project_folder = Some(target.to_string_lossy().into_owned());
        h.app.services.pick_folder = Some(Box::new(|| Box::pin(std::future::ready(None))));
        new_design(&mut h.app);
        assert!(h.app.new_project.is_some());
        crate::new_project::choose_folder(&mut h.app);
        h.frames(2);
        let dialog = h.app.new_project.as_ref().expect("the window stays open");
        assert_eq!(dialog.folder, target.to_string_lossy());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0, "the cancelled choice wrote nothing");
    }

    struct HoldingBackend;

    impl crate::agent_chat::backend::ChatBackend for HoldingBackend {
        fn poll(&mut self) -> Vec<crate::agent_chat::backend::Event> {
            Vec::new()
        }
        fn prompt(&mut self, _: &[crate::agent_chat::backend::PromptPart]) {}
        fn cancel(&mut self) {}
        fn new_session(&mut self) {}
        fn answer_permission(&mut self, _key: u64, _option: Option<&str>) {}
        fn authenticate(&mut self, _method: &str) {}
        fn shutdown(&mut self, _wait: bool) {}
    }

    fn two_changed_tabs() -> SolveApp {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        open_tab(&mut a, Session::default()).unwrap();
        a.run("solid.sphere", json!({"diameter": 4})).unwrap();
        switch(&mut a, 0);
        assert_eq!((a.docs.active, a.session.doc.features.len()), (0, 1));
        a
    }

    fn push_pending_permission(a: &mut SolveApp) {
        a.agent_chat.items.push(crate::agent_chat::Item::Permission {
            key: 5,
            title: "Run tool".into(),
            tool: "Run tool".into(),
            options: Vec::new(),
            answer: None,
        });
    }

    fn push_pending_preview(a: &mut SolveApp) {
        a.agent_chat.force_preview = true;
        crate::agent_chat::review::begin(a);
        let preview = a.agent_chat.preview.as_mut().expect("a preview copy started");
        preview.phase = crate::agent_chat::review::Phase::Review;
    }

    #[test]
    fn a_manual_switch_with_a_busy_assistant_warns_and_confirms_by_stopping() {
        let mut a = two_changed_tabs();
        // A change already made to the shown design stays when the busy message stops.
        a.run("solid.box", json!({"length": 2, "width": 2, "height": 2})).unwrap();
        crate::agent_chat::install_test_backend(&mut a, Box::new(HoldingBackend));
        let ctx = egui::Context::default();
        crate::agent_chat::send(&mut a, &ctx, "Change the box".into());
        assert_eq!(a.agent_chat.state(), crate::agent_chat::State::Busy);
        let from_uid = a.session.uid;
        let target_uid = a.docs.slots.get(1).and_then(Option::as_ref).map(|s| s.session.uid).unwrap();
        switch(&mut a, 1);
        assert_eq!(a.docs.active, 0, "the switch waits for the answer");
        assert_eq!(a.session.uid, from_uid);
        let guard = a.docs.assistant_guard.as_ref().expect("the busy Assistant asks first");
        assert!(guard.risk().busy && !guard.risk().approval && !guard.risk().preview);
        assert_eq!(guard.target(), Some(1));
        let state = control(&mut a, &json!({}));
        assert_eq!(state["assistant_guard"]["busy"], json!(true), "{state}");
        assert_eq!(a.agent_chat.state(), crate::agent_chat::State::Busy, "nothing stopped before the answer");
        answer_assistant_guard(&mut a, GuardAnswer::Cancel);
        assert!(a.docs.assistant_guard.is_none());
        assert_eq!((a.docs.active, a.session.uid), (0, from_uid));
        assert_eq!(a.agent_chat.state(), crate::agent_chat::State::Busy, "Cancel leaves the Assistant running");
        switch(&mut a, 1);
        assert!(a.docs.assistant_guard.is_some());
        answer_assistant_guard(&mut a, GuardAnswer::Continue);
        assert!(a.docs.assistant_guard.is_none());
        assert_eq!(a.docs.active, 1);
        assert_eq!(a.session.uid, target_uid);
        assert_eq!(a.session.doc.features.len(), 1, "the other design is untouched");
        let old = a.docs.slots.get(0).and_then(Option::as_ref).expect("the first design waits in its tab");
        assert_eq!(old.session.uid, from_uid);
        assert_eq!(old.session.doc.features.len(), 2, "the changes already made are kept");
        assert!(old.session.is_dirty());
        assert!(old.agent_chat.items.iter().any(|item| matches!(item, crate::agent_chat::Item::User { .. })), "the conversation stays with its design");
    }

    #[test]
    fn pending_approval_blocks_a_manual_switch_and_confirmation_declines_it() {
        let mut a = two_changed_tabs();
        push_pending_permission(&mut a);
        a.agent_chat.items.push(crate::agent_chat::Item::Approval {
            id: 9,
            title: "Save".into(),
            tool: "file.save".into(),
            details: None,
            allow_always: true,
            answer: None,
        });
        switch(&mut a, 1);
        assert_eq!(a.docs.active, 0);
        assert!(a.docs.assistant_guard.as_ref().is_some_and(|g| g.risk().approval && !g.risk().busy && !g.risk().preview));
        answer_assistant_guard(&mut a, GuardAnswer::Cancel);
        assert!(a.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: None, .. })));
        assert!(a.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Approval { answer: None, .. })));
        switch(&mut a, 1);
        assert!(a.docs.assistant_guard.is_some());
        answer_assistant_guard(&mut a, GuardAnswer::Continue);
        assert_eq!(a.docs.active, 1);
        let old = a.docs.slots.get(0).and_then(Option::as_ref).expect("the first design waits");
        assert!(old.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: Some(_), .. })));
        assert!(old.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Approval { answer: Some(false), .. })));
    }

    #[test]
    fn pending_preview_is_dropped_on_a_confirmed_switch_and_never_reaches_the_other_design() {
        let mut a = two_changed_tabs();
        push_pending_preview(&mut a);
        assert!(a.agent_chat.preview.is_some());
        switch(&mut a, 1);
        assert_eq!(a.docs.active, 0);
        let guard = a.docs.assistant_guard.as_ref().expect("pending preview asks first");
        assert!(guard.risk().preview && !guard.risk().busy && !guard.risk().approval);
        answer_assistant_guard(&mut a, GuardAnswer::Cancel);
        assert!(a.agent_chat.preview.is_some(), "Cancel keeps the preview waiting");
        switch(&mut a, 1);
        answer_assistant_guard(&mut a, GuardAnswer::Continue);
        assert_eq!(a.docs.active, 1);
        assert_eq!(a.session.doc.features.len(), 1, "no preview step was written to the other design");
        let old = a.docs.slots.get(0).and_then(Option::as_ref).expect("the first design waits");
        assert!(old.agent_chat.preview.is_none(), "the preview is gone");
        assert_eq!(old.session.doc.features.len(), 1, "the original design keeps its current changes");
        assert!(old.session.is_dirty());
    }

    #[test]
    fn closing_the_shown_design_warns_then_asks_to_save_after_stopping_the_assistant() {
        let mut a = two_changed_tabs();
        push_pending_permission(&mut a);
        let target_uid = a.docs.slots.get(1).and_then(Option::as_ref).map(|s| s.session.uid).unwrap();
        close(&mut a, 0, false);
        assert_eq!((a.docs.count(), a.docs.active, a.docs.closing), (2, 0, None));
        assert!(a.docs.assistant_guard.as_ref().is_some_and(|g| g.risk().approval && g.target() == Some(0)));
        answer_assistant_guard(&mut a, GuardAnswer::Cancel);
        assert!(a.docs.assistant_guard.is_none());
        assert_eq!(a.docs.count(), 2);
        assert!(a.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: None, .. })));
        close(&mut a, 0, false);
        assert!(a.docs.assistant_guard.is_some());
        answer_assistant_guard(&mut a, GuardAnswer::Continue);
        assert!(a.docs.assistant_guard.is_none());
        assert_eq!(a.docs.closing, Some(0), "after stopping, the existing save prompt asks");
        assert_eq!(a.docs.count(), 2);
        assert!(a.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: Some(_), .. })));
        answer_prompt(&mut a, Answer::Cancel);
        assert_eq!((a.docs.closing, a.docs.count(), a.docs.active), (None, 2, 0));
        assert!(a.session.is_dirty());
        close(&mut a, 0, false);
        assert!(a.docs.assistant_guard.is_none(), "the stopped Assistant does not ask again");
        assert_eq!(a.docs.closing, Some(0));
        answer_prompt(&mut a, Answer::DontSave);
        assert_eq!((a.docs.count(), a.docs.active), (1, 0));
        assert_eq!(a.session.uid, target_uid);
        assert_eq!(a.session.doc.features.len(), 1);
    }

    #[test]
    fn closing_all_tabs_asks_once_before_stopping_the_assistant() {
        let mut a = app();
        a.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        a.session.mark_saved();
        open_tab(&mut a, Session::default()).unwrap();
        switch(&mut a, 0);
        push_pending_permission(&mut a);
        close_many(&mut a, vec![0, 1]);
        assert_eq!(a.docs.count(), 2);
        assert!(a.docs.batch.is_none(), "no tab closed before the answer");
        assert!(a.docs.assistant_guard.is_some());
        answer_assistant_guard(&mut a, GuardAnswer::Cancel);
        assert_eq!(a.docs.count(), 2);
        assert!(a.docs.batch.is_none());
        assert!(a.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: None, .. })));
        close_many(&mut a, vec![0, 1]);
        assert!(a.docs.assistant_guard.is_some());
        answer_assistant_guard(&mut a, GuardAnswer::Continue);
        assert_eq!(a.docs.count(), 1, "both tabs closed: one blank design remains");
        assert!(active_is_blank(&a));
    }

    #[test]
    fn assistant_controlled_and_window_opened_switches_still_switch_directly() {
        let mut a = two_changed_tabs();
        push_pending_permission(&mut a);
        a.agent_chat.following_document = true;
        switch(&mut a, 1);
        assert_eq!(a.docs.active, 1, "the Assistant's own controlled switch is not a person's prompt");
        assert!(a.docs.assistant_guard.is_none());

        let mut b = two_changed_tabs();
        push_pending_permission(&mut b);
        open_tab(&mut b, Session::default()).unwrap();
        assert_eq!(b.docs.active, 1, "opening a design still switches to its tab");
        assert!(b.docs.assistant_guard.is_none());
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn test_switch_keeps_the_unguarded_test_path() {
        let mut a = two_changed_tabs();
        push_pending_permission(&mut a);
        test_switch(&mut a, 1);
        assert_eq!(a.docs.active, 1);
        assert!(a.docs.assistant_guard.is_none());
    }

    #[test]
    fn the_assistant_guard_prompt_cancels_and_confirms_with_the_dialog_buttons() {
        let mut h = crate::scenario::Harness::new();
        h.app.home.open = false;
        h.app.run("solid.box", json!({"length": 10, "width": 10, "height": 10})).unwrap();
        open_tab(&mut h.app, Session::default()).unwrap();
        switch(&mut h.app, 0);
        push_pending_permission(&mut h.app);
        switch(&mut h.app, 1);
        assert!(h.app.docs.assistant_guard.is_some());
        h.frames(2);
        h.step(&json!({"click": {"handle": "dialog:cancel"}})).unwrap();
        h.frames(2);
        assert_eq!(h.app.docs.active, 0);
        assert!(h.app.docs.assistant_guard.is_none());
        assert!(h.app.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: None, .. })));
        switch(&mut h.app, 1);
        h.frames(2);
        h.step(&json!({"click": {"handle": "dialog:ok"}})).unwrap();
        h.frames(2);
        assert_eq!(h.app.docs.active, 1);
        assert!(h.app.docs.assistant_guard.is_none());
        let old = h.app.docs.slots.get(0).and_then(Option::as_ref).expect("the first design waits");
        assert!(old.agent_chat.items.iter().any(|i| matches!(i, crate::agent_chat::Item::Permission { answer: Some(_), .. })));
    }
}
