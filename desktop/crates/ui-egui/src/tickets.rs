//! The host side of the project's part tickets: the state the tickets view of the Assistant's page
//! is told ([`page_state`]), the person's steps its buttons ask for ([`receive`]), Start's message and
//! the note every message carries.
//!
//! The tickets are the project's own (`intcad_project::project::tickets`). The agent drafts
//! them, sets their states and says it has finished the ticket it works through the `ticket.*`
//! commands; a person accepts or declines a draft, hands a confirmed ticket to the Assistant or
//! works it, sets a state, and creates, edits, deletes or restores a ticket through
//! the functions here, which the view's buttons call and no command reaches. Each such step names the revision the person saw, and the store refuses it
//! when the ticket has changed since. The view's messages come in on its own channel ([`receive`]);
//! the Assistant's view refuses them. Start sends the Assistant one message about that ticket, with
//! its chip, and while the Assistant works a ticket every message carries it in full and the others
//! by id, title and state ([`note`]).
//!
//! Experiment (branch `experiment/part-tickets`, 2026-11-26): the demo of the part-ticket loop.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::sync::Arc;

#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
use intcad_project::project::tickets::{self, Actor, Event, Goal, GoalState, State as TicketState, Ticket, Who};

use crate::SolveApp;
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
// Everything this host words goes to the Tickets page (a web view) or to the Assistant, both of
// which order right-to-left text themselves: reading order, never egui's display order (#122).
use crate::i18n::{format_reading as trf, tr_reading as tr};

#[cfg(not(target_arch = "wasm32"))]
mod goal;
#[cfg(not(target_arch = "wasm32"))]
mod contribution;
#[cfg(not(target_arch = "wasm32"))]
mod snapshot;
#[cfg(not(target_arch = "wasm32"))]
mod decision;
#[cfg(not(target_arch = "wasm32"))]
mod work_items_record;
#[cfg(not(target_arch = "wasm32"))]
mod work_items_read;
#[cfg(not(target_arch = "wasm32"))]
pub mod work_items_inbox;
#[cfg(not(target_arch = "wasm32"))]
mod work_items_delegation;

/// The exact desktop process and arguments that open a started contribution copy. The design path
/// is the only argument: a normal desktop window, not the restricted third-result editor.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContributionLaunch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub current_dir: PathBuf,
}

#[cfg(not(target_arch = "wasm32"))]
impl ContributionLaunch {
    pub fn from_environment(design: &Path, directory: &Path) -> Result<Self, String> {
        let program = std::env::current_exe()
            .map_err(|error| format!("could not find the desktop executable: {error}"))?;
        // Windows may hand the app a verbatim `\\?\` path; a child process and the page show the
        // ordinary spelling. The check above used the canonical path for containment.
        let design = native_display_path(design);
        let design = design
            .to_str()
            .ok_or("the contribution design path is not UTF-8")?
            .to_string();
        Ok(Self { program, args: vec![design], current_dir: native_display_path(directory) })
    }

    /// The command that opens the copy: the desktop binary with the design path only, in its own
    /// process group, with every control-port and storage override removed. A spawned window is
    /// a normal desktop, not a second endpoint for this window's control channel or profile.
    pub fn spawn_command(&self) -> std::process::Command {
        let mut command = std::process::Command::new(&self.program);
        command.args(&self.args)
            .current_dir(&self.current_dir)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .env_remove("CONTROL_PORT")
            .env_remove("SOLIDCRAFT_CONTROL_PORT")
            .env_remove("SOLIDCRAFT_CONTROL_DIR")
            .env_remove("SOLIDCRAFT_CONTROL_TOKEN")
            .env_remove("SOLIDCRAFT_SETTINGS_DIR")
            .env_remove("SOLIDCRAFT_RECOVERY_DIR");
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
        }
        command
    }

    /// Start the copy in its own process group and do not wait for it.
    pub fn spawn(&self) -> Result<(), String> {
        self.spawn_command()
            .spawn()
            .map(|_| ())
            .map_err(|error| format!("could not open the contribution in a new window: {error}"))
    }
}

/// The Windows canonical path without its verbatim prefix, in the one spelling Git and the page
/// share; unchanged elsewhere. A form that only the verbatim API can name stays as it is here.
#[cfg(not(target_arch = "wasm32"))]
fn native_display_path(path: &Path) -> PathBuf {
    intcad_project::path::plain_path_or_self(path)
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkItemsPicture {
    context: String,
    comparison: String,
    result: std::sync::mpsc::Receiver<Result<intcad_project::work_items::panel::ComparisonPicture, String>>,
}

#[cfg(not(target_arch = "wasm32"))]
enum HistoryCompletion {
    Targets(intcad_project::work_items::panel::HistoryTargetsCompletion),
    Scan(intcad_project::work_items::panel::HistoryCompletion),
}

#[cfg(not(target_arch = "wasm32"))]
impl HistoryCompletion {
    fn apply(self, panel: &mut intcad_project::work_items::panel::Panel) {
        match self {
            Self::Targets(result) => { panel.complete_history_targets(result); }
            Self::Scan(result) => { panel.complete_history(result); }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct WorkItemsHistory {
    thread: std::thread::JoinHandle<()>,
    result: std::sync::mpsc::Receiver<HistoryCompletion>,
    unavailable: HistoryCompletion,
}

/// What the host keeps between frames for a Tickets view.
#[cfg(not(target_arch = "wasm32"))]
#[derive(PartialEq)]
struct PageOwner {
    root: Option<PathBuf>,
    checkout: Option<WorkItemsRootKey>,
    design: Option<String>,
    session: u64,
    writer: Option<crate::account::RecordWriter>,
}

#[derive(Default)]
pub struct State {
    #[cfg(not(target_arch = "wasm32"))]
    page_owner: Option<PageOwner>,
    #[cfg(not(target_arch = "wasm32"))]
    page_activation: PageActivation,
    /// The page generation given to each WebView the host creates for Tickets. A reopen starts a
    /// new one, so the page it replaces cannot admit the replacement with a late `ready`.
    #[cfg(not(target_arch = "wasm32"))]
    page_generation: u64,
    #[cfg(not(target_arch = "wasm32"))]
    assistant_page_activation: PageActivation,
    /// The Tickets page was placed in this window on the last frame it was drawn.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) page_shown: bool,
    /// A reopen asked the host to recreate/load the page; only its own ready handshake clears it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) page_reload_requested: bool,
    /// The page was opened (first show or reopen) and no explicit close came since: only such a
    /// generation's ready handshake may admit writes.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) page_open: bool,
    /// The shared web review shell has a review open; it drives placement for every review type.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) review_open: bool,
    #[cfg(not(target_arch = "wasm32"))]
    write_refusals: Vec<serde_json::Value>,
    #[cfg(not(target_arch = "wasm32"))]
    work_items: intcad_project::work_items::panel::Panel,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_picture: Option<WorkItemsPicture>,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_history: Option<WorkItemsHistory>,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_goal: goal::State,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_inbox: work_items_inbox::State,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_delegation: work_items_delegation::State,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_contribution: contribution::State,
    #[cfg(not(target_arch = "wasm32"))]
    work_items_snapshot: snapshot::State,
    /// The open copy's header and the selected item's contribution rows, read on a worker.
    #[cfg(not(target_arch = "wasm32"))]
    work_items_read: work_items_read::State,
    /// Saved changes not recorded yet, and the recovery banner's read-only inspection.
    #[cfg(not(target_arch = "wasm32"))]
    work_items_record: work_items_record::State,
    #[cfg(not(target_arch = "wasm32"))]
    third_editor: Option<intcad_project::work_items::panel::ThirdEditorProcess>,
    #[cfg(not(target_arch = "wasm32"))]
    third_retained: Option<String>,
    /// Current native host state, populated by `pass_host` from preferences and account.
    pub(crate) host: tickets::Host,
    /// The project's tickets, by number, as last read.
    pub tickets: Vec<Ticket>,
    /// The ticket whose details are open.
    pub selected: Option<String>,
    /// The open ticket's record, oldest first.
    pub record: Vec<Event>,
    /// The project's goals, by number, as last read.
    pub goals: Vec<Goal>,
    /// The goal whose page is open (a ticket's page and a goal's are never open together), and its
    /// record, oldest first.
    pub goal: Option<String>,
    pub goal_record: Vec<Event>,
    /// Every line of the project's record, as last read: who finished each ticket, who opened
    /// each round.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    events: Vec<Event>,
    /// Why the tickets could not be read or a button's step was refused.
    pub error: Option<String>,
    /// Why the last version-history setup attempt failed, kept beside the setup banner.
    work_items_setup_error: Option<intcad_project::work_items::PageError>,
    /// Files a checked-out delivery or undo installed, keyed by the checkout that admitted the
    /// write. An unseen checkout keeps its entry until its design reload is complete.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pending_reloads: BTreeMap<PathBuf, PendingReload>,
    /// A refusal the page says in the person's words (`{kind, …}`), alongside the store's `error`.
    pub refusal: Option<serde_json::Value>,
    /// The project folder the tickets were read from.
    root: Option<PathBuf>,
    /// The design file that folder was found from.
    path: Option<String>,
    /// The store's write count when the tickets were read.
    seen: Option<u64>,
    /// The view's latest requests and how each went: the host's count of requests, the page's own
    /// number for it, and whether the step was taken (a refusal's reason is `error`). Several, as
    /// the page may send more than one between two states.
    pub answered: Vec<(u64, Option<u64>, bool)>,
    /// The open ticket is shown large over the window.
    pub expanded: bool,
    /// A part picked in the model: the view lists only the tickets that bear on it.
    pub filter: Option<tickets::Part>,
    /// The tickets whose 3D picture the app has tried to take, so a failed try is not repeated
    /// every frame.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    viewed: BTreeSet<String>,
    /// The model's selection as parts when the view was last told it: a change sets `filter`.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    picked: Vec<tickets::Part>,
    /// Files taken into the project for the ticket being created, by their paths there.
    pub adding: Vec<String>,
    /// Files taken into the project for the comment being written on the open ticket.
    pub commenting: Vec<String>,
    /// Lines whose picture of the 3D view the agent asked for, as (ticket, line's `at`), and those
    /// the app has tried, so a picture that cannot be taken is not tried every frame.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    views: Vec<(String, String)>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    views_tried: BTreeSet<(String, String)>,
    /// The picture attachments of the tickets, by path: the key they are served by and their bytes.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pictures: BTreeMap<String, (String, Arc<Vec<u8>>)>,
    /// Where the right rail's Tickets panel gives its place to the tickets view this frame.
    pub(crate) web_place: Option<(egui::Rect, egui::LayerId)>,
    /// Whether the host could make the tickets view's web view (`None`: not asked yet).
    pub(crate) web_host: Option<bool>,
    /// Each live ticket's state and whether the Assistant works it, as last read (`None`: not read
    /// yet in this project), so the app sees the moves between two reads ([`follow_moves`]).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    last_states: Option<Vec<(String, TicketState, bool)>>,
    /// How many times the store was read, and the read the moves were last looked for in.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    reads: u64,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    followed: Option<u64>,
    /// The goals whose last round closed without a picture, as last read.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    rounds_wanted: Vec<String>,
    /// The design as it was when the Assistant took each ticket up, by ticket.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    started_bodies: BTreeMap<String, Arc<solidcraft_engine::doc::ModelState>>,
    /// The design as it was when the Assistant's turn started.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    turn_bodies: Option<Arc<solidcraft_engine::doc::ModelState>>,
    /// The goals whose round picture the app has tried to take.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    round_pictures_tried: BTreeSet<String>,
    /// The recent designs and the open project the user's projects were last found from, and those
    /// projects ([`pass_host`]).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    recent_seen: Option<(Vec<String>, Option<PathBuf>)>,
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    projects: Vec<PathBuf>,
}

/// The rail's Tickets panel, each frame it gives up `rect` to the tickets view's web view.
pub(crate) fn place(app: &mut SolveApp, ui: &egui::Ui, rect: egui::Rect) {
    app.tickets.web_place = Some((rect, ui.layer_id()));
}

/// The host says whether it could make the tickets view's web view; without one the panel says so.
pub fn set_host(app: &mut SolveApp, available: bool) {
    app.tickets.web_host = Some(available);
}

/// A ticket is open large over the window: the Assistant's view gives way to it, as it does to
/// the picture viewer, and comes back where it was when the ticket closes or goes back to the rail.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn open_large(app: &SolveApp) -> bool {
    if !enabled(app) { return false; }
    #[cfg(not(target_arch = "wasm32"))]
    if (app.tickets.review_open || app.tickets.work_items.has_open_comparison() || app.tickets.work_items_inbox.decision_open()
        || app.tickets.work_items_goal.acceptance_open())
        && app.shell.right_rail_panel.is_some()
        && crate::right_rail::open(app) == Some(crate::right_rail::Item::Tickets)
        && app.tickets.web_host == Some(true)
    {
        return true;
    }
    app.tickets.expanded && (app.tickets.selected.is_some() || app.tickets.goal.is_some())
}

/// The host, once a frame after the app's UI: where the tickets view goes, in the window's egui
/// points, or `None` to hide it. In the rail, as for the Assistant's view
/// (`agent_chat::web::placement`): it stays off the window's resize edges and off the panel's own
/// resize grip, and it is hidden while a menu, a tooltip, a dialog or a floating panel lies over its
/// place. With a ticket open large it lies over the window below the application bar (the page dims
/// the rest), and only a menu, a popup or a dialog of the app hides it.
#[cfg(not(target_arch = "wasm32"))]
pub fn placement(app: &mut SolveApp, ctx: &egui::Context) -> Option<egui::Rect> {
    let shown = if enabled(app) { placement_rect(app, ctx) } else { None };
    // The page is "shown" only while the rail is actually placing it this frame; closing the
    // rail or hiding the page withdraws the human entry.
    app.tickets.page_shown = shown.is_some();
    shown
}

#[cfg(not(target_arch = "wasm32"))]
fn placement_rect(app: &mut SolveApp, ctx: &egui::Context) -> Option<egui::Rect> {
    let (rect, layer) = app.tickets.web_place.take()?;
    if crate::app_modal_open(app) || crate::dialogs_save_mesh::popup_open(ctx)
        || crate::ui_kit::web_view_hidden(ctx, rect)
    {
        return None;
    }
    if open_large(app) {
        let window = ctx.content_rect();
        // The rail begins under the application bar: so does the ticket opened large.
        let rect = window.with_min_y(app.shell.right_rail.map_or(window.top(), |rail| rail.top().max(window.top())));
        let rect = if app.custom_titlebar { rect.intersect(crate::titlebar::inside_resize_zones(ctx)) } else { rect };
        let popup = ctx.memory(|memory| {
            memory.layer_ids().any(|other| {
                other.order >= egui::Order::Foreground
                    && memory.areas().is_visible(&other)
                    && memory.area_rect(other.id).is_some_and(|area| area.intersects(rect))
            })
        });
        return (rect.is_positive() && !popup && !crate::agent_chat::gallery_open(app)).then_some(rect);
    }
    let rect = if app.custom_titlebar { rect.intersect(crate::titlebar::inside_resize_zones(ctx)) } else { rect };
    let grip = ctx.global_style().interaction.resize_grab_radius_side;
    let rect = rect.with_min_x(rect.left() + grip);
    // The picture viewer has the window and its keys while it is open, as for the Assistant's view.
    if rect.width() < 1.0 || rect.height() < 1.0 || crate::agent_chat::gallery_open(app) {
        return None;
    }
    (!crate::agent_chat::web::covered(ctx, layer, rect)).then_some(rect)
}

/// The folder of the open design's project, if it is in one.
pub fn root(app: &mut SolveApp) -> Option<PathBuf> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let current = work_items_record::sync_open_roots(app);
        let previous = std::mem::replace(&mut app.tickets.root, current);
        if previous.as_deref() != app.tickets.root.as_deref() {
            app.tickets.viewed.clear();
            app.tickets.views_tried.clear();
            app.tickets.round_pictures_tried.clear();
        }
    }
    if app.tickets.path != app.session.path {
        app.tickets.path = app.session.path.clone();
        #[cfg(target_arch = "wasm32")]
        {
            app.tickets.root = app.session.path.as_deref().and_then(|path| intcad_project::project::Project::locate(std::path::Path::new(path)));
        }
        app.tickets.seen = None;
        app.tickets.last_states = None;
        app.tickets.started_bodies.clear();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let owner = PageOwner {
            root: app.tickets.root.clone(),
            checkout: work_items_record::readable_checkout(app).cloned(),
            design: app.session.path.clone(),
            session: app.session.uid,
            writer: app.account.record_writer(),
        };
        if app.tickets.page_owner.as_ref() != Some(&owner) {
            app.tickets.page_owner = Some(owner);
            app.tickets.page_activation.advance();
        }
    }
    app.tickets.root.clone()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn page_activation(app: &mut SolveApp) -> u64 {
    root(app);
    app.tickets.page_activation.0
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct PageActivation(u64);

#[cfg(not(target_arch = "wasm32"))]
impl PageActivation {
    fn advance(&mut self) { self.0 = self.0.wrapping_add(1); }

    fn read(action: &serde_json::Value) -> Option<u64> {
        action["activation"].as_str()?.parse().ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn activate_assistant_page(app: &mut SolveApp) {
    app.tickets.assistant_page_activation.advance();
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn assistant_page_activation(app: &SolveApp) -> String {
    app.tickets.assistant_page_activation.0.to_string()
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_page_activation(app: &mut SolveApp) -> String {
    page_activation(app).to_string()
}

/// Host tests: the generation a page instance created now would echo in `ready`.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_page_generation(app: &SolveApp) -> String {
    page_generation(app).to_string()
}

/// Everything a Work Items write admission depends on: the window's page activation, the bound
/// goal page's loaded instance, the signed-in account epoch, and the bound conversation. Any
/// change mints a new admission id, so a write admitted under the old one is revoked. The
/// instance is not the page's review generation: the person opening or closing an item in the
/// same loaded page retires what the page showed, not the admission (`goal::viewed`).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReadinessKey {
    activation: u64,
    goal_page: u64,
    account: u64,
    session: u64,
    goal: String,
}

#[cfg(not(target_arch = "wasm32"))]
static NEXT_ADMISSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The live readiness of this window's human entry: signed in, the Tickets entry enabled, the
/// page loaded and activated in this generation (it may be hidden behind another panel), its
/// snapshot loaded, the bound goal's page loaded, and the loaded, writable inbox of the current
/// generation serving the bound session and holding the goal's human controls.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn readiness_key(app: &SolveApp) -> Option<ReadinessKey> {
    let signed_in = app.tickets.host.enabled
        && app.tickets.host.account.as_ref().is_some_and(|person| !person.account.trim().is_empty());
    if !signed_in || !enabled(app)
        || app.tickets.work_items.snapshot().is_none()
        || app.tickets.page_activation.0 == 0
    {
        return None;
    }
    let binding = app.work_items_session.active_binding()?;
    let goal_page = app.tickets.work_items_goal.instance()?;
    if !app.tickets.work_items_inbox.goal_controls_ready(binding.goal(), binding.session()) {
        return None;
    }
    Some(ReadinessKey {
        activation: app.tickets.page_activation.0,
        goal_page,
        account: work_items_record::account_epoch(app).value(),
        session: binding.session(),
        goal: binding.goal().to_owned(),
    })
}

/// Signed in with the Tickets entry on, for panel decisions that must not depend on the inbox.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn panel_signed_in(app: &SolveApp) -> bool {
    app.tickets.host.enabled
        && app.tickets.host.account.as_ref().is_some_and(|person| !person.account.trim().is_empty())
        && enabled(app)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_ready(app: &SolveApp) -> bool {
    readiness_key(app).is_some()
}

/// Whether a goal hand-off attempt is under way. Window-wide: every composer holds while it is,
/// whichever design the open is showing.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handoff_attempt_alive(app: &SolveApp) -> bool {
    app.tickets.work_items_delegation.attempt_alive()
}

/// Whether `id` names the live attempt; a late result of an ended one is ignored.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handoff_attempt_matches(app: &SolveApp, id: &str) -> bool {
    app.tickets.work_items_delegation.attempt_matches(id)
}

/// End the one attempt: clear the hold everywhere, drop its recording and open so their late
/// results cannot act, release the goal (Tickets offers Open Assistant again), and say why when
/// the person did not cause it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn cancel_handoff_attempt(app: &mut SolveApp, notice: Option<&'static str>) {
    let had = app.tickets.work_items_delegation.end_attempt_work();
    crate::agent_chat::clear_waiting_handoff(app);
    if had && let Some(key) = notice {
        crate::agent_chat::notify(app, crate::i18n::Phrase::id(key), true);
    }
}

/// The first turn started: the attempt is over, and its binding and conversation stay.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handoff_attempt_started(app: &mut SolveApp) {
    app.tickets.work_items_delegation.end_attempt_work();
}

/// End an attempt whose fixed deadline has passed, with the plain notice.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn expire_handoff_attempt(app: &mut SolveApp) {
    if app.tickets.work_items_delegation.attempt_deadline_passed() {
        cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
    }
}

/// Host tests: age the attempt past its fixed deadline.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_expire_handoff_attempt(app: &mut SolveApp) {
    app.tickets.work_items_delegation.test_expire_attempt();
}

/// Host tests: start the one hand-off attempt directly.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_begin_handoff_attempt(app: &mut SolveApp) -> String {
    app.tickets.work_items_delegation.begin_attempt()
}

/// Host tests: the live attempt's id, as the page is told it.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_handoff_attempt_id(app: &SolveApp) -> Option<String> {
    app.tickets.work_items_delegation.attempt_id().map(str::to_owned)
}

/// Recompute the live admission id once a frame (or before a pin). The id is 0 while the window
/// cannot admit, and changes whenever any readiness input changes. A transient unready frame
/// that leaves every input as it was (an inbox re-read, a briefly absent account writer) keeps
/// the id the running turn pinned: 0 is published meanwhile, and the same key mints no new id.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn refresh_readiness(app: &mut SolveApp) {
    #[cfg(feature = "test-support")]
    if crate::work_items_session::dispatch::fixture_ready(app) {
        // A fixture models a ready window without a painted page; the id stays 1 so a test can
        // revoke it exactly as a real close does.
        app.work_items_ready.store(1, std::sync::atomic::Ordering::Release);
        app.work_items_account.store(account_pin(app), std::sync::atomic::Ordering::Release);
        return;
    }
    let key = readiness_key(app);
    if key != app.work_items_key {
        let id = match &key {
            None => 0,
            Some(key) => match app.work_items_admitted.as_ref() {
                // The same key came back: the window was only transiently unready, so the turn
                // that pinned this id is still the one running in it.
                Some((admitted, id)) if admitted == key => *id,
                _ => NEXT_ADMISSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1,
            },
        };
        if let Some(key) = key.clone() {
            app.work_items_admitted = Some((key, id));
        }
        app.work_items_key = key;
        app.work_items_ready.store(id, std::sync::atomic::Ordering::Release);
    }
    app.work_items_account.store(account_pin(app), std::sync::atomic::Ordering::Release);
}

/// Withdraw the admission now: every worker pin and every bridge pin stops matching this frame.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn revoke_readiness(app: &mut SolveApp) {
    app.work_items_key = None;
    app.work_items_admitted = None;
    crate::work_items_session::dispatch::invalidate_copy_transition(app);
    app.work_items_ready.store(0, std::sync::atomic::Ordering::Release);
}

/// The Tickets page was closed explicitly: unload it and withdraw the admission at once.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_closed(app: &mut SolveApp) {
    app.tickets.page_open = false;
    goal_page_reset(app, false);
    revoke_readiness(app);
}

/// Showing Tickets again starts a fresh page generation. Readiness returns only on the page's own
/// `ready` handshake (load / reload / reopen alike) for this generation; the host reloads the
/// reused WebView.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_reopened(app: &mut SolveApp) {
    app.tickets.page_open = true;
    // A page instance born before this reopen must not admit the one born after it.
    app.tickets.page_generation = app.tickets.page_generation.wrapping_add(1);
    goal_page_reset(app, false);
    app.tickets.page_reload_requested = true;
}

/// The page generation the host gives each Tickets WebView it creates; the page echoes it in
/// `ready`, and only a `ready` for this generation is admitted.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_generation(app: &SolveApp) -> u64 {
    app.tickets.page_generation
}

/// Whether the Tickets page was opened (first show or reopen) and not closed since. A `ready`
/// message is the handshake of an opened generation only; a page hidden behind another panel
/// stays open, an explicitly closed one does not.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_open(app: &SolveApp) -> bool {
    app.tickets.page_open
}

/// The host takes one pending reload request for the Tickets WebView.
#[cfg(not(target_arch = "wasm32"))]
pub fn take_page_reload(app: &mut SolveApp) -> bool {
    std::mem::take(&mut app.tickets.page_reload_requested)
}

/// Show the Tickets page from anywhere (rail or a chat request) through the same reactivation.
#[cfg(not(target_arch = "wasm32"))]
pub fn show_page(app: &mut SolveApp) {
    // Tickets is already the rail's open panel and its page is loaded and ready in this
    // generation: what the caller selects is shown inside that page. Reactivation is for Tickets
    // coming back from not being shown; reloading a page that is showing would only discard it,
    // and with it the admission a running Assistant turn holds on it.
    if page_showing(app) {
        return;
    }
    app.preferences.right_rail_open = crate::right_rail::Item::Tickets.id().to_owned();
    page_reopened(app);
}

/// Whether the Tickets page is the one the rail shows now: the rail is drawn with Tickets as its
/// open panel, the page was opened and not closed since, and it answered `ready` for the
/// current generation (a reload, a reopen and a close all clear that until the next handshake).
#[cfg(not(target_arch = "wasm32"))]
fn page_showing(app: &SolveApp) -> bool {
    crate::right_rail::shown(app)
        && crate::right_rail::open(app) == Some(crate::right_rail::Item::Tickets)
        && app.tickets.page_open
        && !app.tickets.page_reload_requested
        && app.tickets.work_items_goal.instance().is_some()
}

/// The id a write admission is pinned to: non-zero only while the window can admit.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn readiness_generation(app: &SolveApp) -> u64 {
    app.work_items_ready.load(std::sync::atomic::Ordering::Acquire)
}

/// The signed-in account epoch, as the bridge pins it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn account_pin(app: &SolveApp) -> u64 {
    work_items_record::account_epoch(app).value()
}

/// Pin the current admission id for the turn about to start.
#[cfg(not(target_arch = "wasm32"))]
pub fn pin_readiness_generation(app: &mut SolveApp) -> u64 {
    refresh_readiness(app);
    let generation = readiness_generation(app);
    app.work_items_expected.store(generation, std::sync::atomic::Ordering::Release);
    app.work_items_expected_account.store(account_pin(app), std::sync::atomic::Ordering::Release);
    generation
}

/// Host tests: reload the page under the same window, so a pinned generation goes stale.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_bump_page_activation(app: &mut SolveApp) {
    app.tickets.page_activation.0 = app.tickets.page_activation.0.wrapping_add(1).max(1);
}

/// Host tests: reload the goal page under the same window, as a real reload does.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_reload_page(app: &mut SolveApp) {
    // A real WebView reload: the page generation turns over and its controls are not ready.
    goal_page_reset(app, false);
}

/// Host tests: close the Tickets page in this window.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_close_page(app: &mut SolveApp) {
    // An explicit close unloads the page and withdraws the admission at once.
    page_closed(app);
}

/// Host tests: the shared live admission handle, so a fixture can revoke it mid-worker.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_readiness_handle(app: &SolveApp) -> std::sync::Arc<std::sync::atomic::AtomicU64> {
    app.work_items_ready.clone()
}

/// Host tests: the id a turn pinned, without consulting the live one.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_expected_readiness(app: &SolveApp) -> u64 {
    app.work_items_expected.load(std::sync::atomic::Ordering::Acquire)
}

/// Host tests: the live page generation the bridge admits under (0 when not ready).
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_readiness_generation(app: &SolveApp) -> u64 {
    app.work_items_ready.load(std::sync::atomic::Ordering::Acquire)
}

/// Before a write, prove the captured checkout still exists even between identity probes.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn verify_page_activation(app: &mut SolveApp, activation: u64) -> bool {
    page_activation(app) == activation && work_items_record::verify_shown_checkout(app)
}

#[cfg(not(target_arch = "wasm32"))]
const STALE_PAGE: &str = "the Tickets project changed; open it again";

#[cfg(not(target_arch = "wasm32"))]
fn return_to_main_design(app: &mut SolveApp) -> Result<(), String> {
    use intcad_project::{path::relative_within, project::Project, work_items::Git};
    use std::path::Path;

    let unavailable = || crate::i18n::tr_reading("ui.work_items_copy_main_unavailable").to_owned();
    let context = crate::work_items_session::context(app);
    let copy = context.copy().ok_or_else(unavailable)?;
    let main = context.separate_main().ok_or_else(unavailable)?;
    let path = app.session.path.as_deref().ok_or_else(unavailable)?;
    let relative = relative_within(Path::new(path), copy.root()).ok_or_else(unavailable)?;
    let destination = main.join(relative);
    let id = Project::manifest_id(main).ok_or_else(unavailable)?;
    if Project::manifest_id(copy.root()).as_deref() != Some(id.as_str())
        || relative_within(&destination, main).is_none()
        || !destination.is_file()
        || !Git::checkout_symbolic_ref(main).is_ok_and(|branch| branch.as_deref().is_some_and(intcad_project::work_items::kinds::valid_delivery_target))
    {
        return Err(unavailable());
    }
    if app.saving.is_some() || work_items_edit_blocked(app) || work_items_edit_blocked_path(app, &destination) {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_busy").into());
    }
    let path = destination.to_str().ok_or_else(unavailable)?;
    crate::file_load::begin_request(app, crate::file_load::Request::new(path, crate::file_load::Kind::Open))
}

/// A project was made, or its version history was initialized: detect the project and read the
/// Work Items view again in this same session, without reopening the design.
pub fn project_changed(app: &mut SolveApp) {
    app.tickets.path = None;
    app.tickets.root = None;
    #[cfg(not(target_arch = "wasm32"))]
    work_items_record::rediscover_checkout(app);
    app.tickets.work_items_setup_error = None;
    reset_project_view(app);
}

fn reset_project_view(app: &mut SolveApp) {
    app.tickets.seen = None;
    app.tickets.last_states = None;
    app.tickets.started_bodies.clear();
    #[cfg(not(target_arch = "wasm32"))]
    app.tickets.work_items.observe(None);
    #[cfg(not(target_arch = "wasm32"))]
    work_items_record::read_again(app);
}

/// A version-history setup attempt finished: keep `error` beside the setup banner and re-read the
/// repository, so the page shows the state the attempt left (a repository made but no baseline)
/// instead of the state before it started. `None` is a success.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_setup_changed(app: &mut SolveApp, error: Option<intcad_project::work_items::PageError>) {
    project_changed(app);
    app.tickets.work_items_setup_error = error;
}

/// The repository identity was saved: clear a comparison's identity refusal without closing it,
/// but only in the project whose identity was saved.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_identity_saved(app: &mut SolveApp, root: &std::path::Path) {
    let context = app.tickets.work_items.context();
    app.tickets.work_items.clear_comparison_identity(root, &context);
}

/// Invalidate the saved-changes scan for a read or refused request.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_record_read_again(app: &mut SolveApp) {
    work_items_record::read_again(app);
}

/// Report a write-shaped result through the one typed recovery entry point.
#[cfg(not(target_arch = "wasm32"))]
pub use work_items_record::{AccountEpoch, WriteReport};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use work_items_record::account_epoch as work_items_account_epoch;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use work_items_record::RootKey as WorkItemsRootKey;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_readable_checkout(app: &SolveApp) -> Option<&WorkItemsRootKey> {
    work_items_record::readable_checkout(app)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_verify_checkout(app: &mut SolveApp, checkout: &WorkItemsRootKey) -> bool {
    matches!(work_items_record::verify_checkout(app, checkout), work_items_record::Identity::Current)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_checkout_was_replaced(app: &mut SolveApp, checkout: &WorkItemsRootKey) -> bool {
    matches!(work_items_record::verify_checkout(app, checkout), work_items_record::Identity::Different(_))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_checkout_changed_error() -> intcad_project::work_items::PageError {
    work_items_record::changed_checkout()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_checkout_owner_reason(app: &SolveApp, checkout: &WorkItemsRootKey) -> Option<String> {
    work_items_record::checkout_owner_reason(app, checkout)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_record_write_finished(app: &mut SolveApp, report: WriteReport) {
    work_items_record::write_finished(app, report);
}

/// Exercise notice wording independently of Git's ability to produce a particular result.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_write_notice(app: &mut SolveApp, operation: &str, outcome: &str) {
    test_write_notice_for_target(app, operation, outcome, "refs/heads/main");
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_write_notice_for_target(app: &mut SolveApp, operation: &str, outcome: &str, target: &str) {
    use work_items_record::{NoticeOperation, NoticeOutcome, WriteNotice};
    let operation = match operation {
        "deliver" => NoticeOperation::Delivered,
        "undo" => NoticeOperation::DeliveryUndone,
        "restore" => NoticeOperation::FileRestored,
        _ => unreachable!("test notice operation"),
    };
    let outcome = match outcome {
        "recorded" => NoticeOutcome::Recorded,
        "uncertain" => NoticeOutcome::Uncertain,
        "needs_recovery" => NoticeOutcome::NeedsRecovery,
        _ => unreachable!("test notice outcome"),
    };
    let root = root(app).unwrap();
    let notice = WriteNotice {
        operation, outcome, item: "goal".into(), item_name: Some("Example item".into()),
        paths: Vec::new(), file: Some("models/Box.sc".into()), actor: Some("Alice".into()),
        at: 1, commit: "test-commit".into(), receipt_path: "receipt".into(),
        target: target.into(), error: None,
    };
    work_items_record::test_submit_notice(app, &root, notice);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_request_project_open(app: &mut SolveApp, root: &Path) -> bool {
    work_items_record::test_request_project_open(app, root)
}

/// Read the saved-changes banner again for host tests without clearing pending decisions.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn work_items_record_refreshed(app: &mut SolveApp) {
    work_items_record::read_again(app);
}

/// Run exactly one saved-changes scan for host tests, even without a Work Items snapshot.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn work_items_record_ticked(app: &mut SolveApp) {
    work_items_record::tick(app);
}

/// Apply the native account-transition revocation for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_account_changed(app: &mut SolveApp) {
    goal_account_changed(app);
}

/// Make the next admitted publication worker fail to spawn for `root`.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_fail_next_publication_spawn(root: &std::path::Path) {
    goal::test_fail_next_publication_spawn(&root.to_path_buf());
}


/// Run one saved-changes tick with no Work Items snapshot, as a transient frame does.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_no_snapshot_record_tick(app: &mut SolveApp) {
    app.tickets.work_items.observe(None);
    work_items_record::tick(app);
}

/// Seed both pending archive decisions for an archive already listed by the banner.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_pending_archive_decisions(app: &mut SolveApp, action: &str) {
    work_items_record::test_set_pending_archive_decisions(app, action);
}

/// The tracked saved modifications the last banner scan listed, for host tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_unrecorded(app: &SolveApp) -> Vec<String> {
    work_items_record::unrecorded(app).to_vec()
}

/// The recovery directories the last banner scan found, for host tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_manual_directories(app: &SolveApp) -> Vec<String> {
    work_items_record::manual_directories(app).to_vec()
}

/// Whether the project is known but has no repository at its root yet, so version history can be
/// started from the Tickets view.
pub fn setup_available(app: &mut SolveApp) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        root(app);
        work_items_record::checkout_path(app).is_some_and(|root| !root.join(".git").exists())
    }
    #[cfg(target_arch = "wasm32")]
    root(app).is_some_and(|root| !root.join(".git").exists())
}

#[cfg(not(target_arch = "wasm32"))]
fn observe_work_items(app: &mut SolveApp) {
    let root = root(app);
    work_items_record::poll_identities(app, None);
    app.tickets.work_items.observe(root.as_deref());
    // A closed selection discards its completion, but not the occupied slot.
    if app.tickets.work_items_history.as_ref().is_some_and(|worker| worker.thread.is_finished())
        && let Some(worker) = app.tickets.work_items_history.take()
    {
        worker.result.try_recv().unwrap_or(worker.unavailable).apply(&mut app.tickets.work_items);
    }
    // The job owns only immutable Git pins. The current native context is
    // checked after observing the live checkout and before displaying anything.
    if let Some(picture) = &app.tickets.work_items_picture {
        use std::sync::mpsc::TryRecvError;
        let result = match picture.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the geometry preview worker stopped".into()),
        };
        let _ = app.tickets.work_items.complete_preview(&picture.context, &picture.comparison, result);
        app.tickets.work_items_picture = None;
    }
    work_items_record::tick(app);
    contribution::observe(app);
}

/// The Tickets WebView lifecycle, independently of the Assistant's page.
#[cfg(not(target_arch = "wasm32"))]
pub fn goal_page_reset(app: &mut SolveApp, ready: bool) {
    // The shared review shell belongs to the page that opened it: closing, reloading or
    // reopening Tickets ends it even when the unmount never reaches the host.
    app.tickets.review_open = false;
    goal::reset(&mut app.tickets, ready);
    contribution::reset(&mut app.tickets, ready);
    if !ready {
        revoke_readiness(app);
    }
}

/// Explicit account transitions revoke even if the new sign-in has the same label.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn goal_account_changed(app: &mut SolveApp) {
    goal::account_changed(&mut app.tickets);
    contribution::account_changed(&mut app.tickets);
    // A write admission earned by one account must not resolve a journal under another.
    work_items_record::account_changed(app);
    crate::save_job::clear_record_state(app);
    // An explicit sign-out or switch moves the bound conversation's generation now.
    crate::work_items_session::tick(app);
    // A hand-off that was recording or opening for the old account must not keep holding the
    // composer for the next one.
    cancel_handoff_attempt(app, None);
    revoke_readiness(app);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn goal_visibility(app: &mut SolveApp, visible: bool) {
    goal::visibility(app, visible);
    contribution::visibility(app, visible);
}

/// Revoke reviews as soon as Quit is asked for, keeping only a confirmed change that Quit awaits.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn goal_quit_intent(app: &mut SolveApp) {
    if app.tickets.work_items_goal.confirmed_change_checkout().is_none() {
        goal::invalidate(&mut app.tickets);
    }
    contribution::quit_intent(&mut app.tickets);
}

/// Whether a detached Tickets review result is ready for the native owner.
#[cfg(not(target_arch = "wasm32"))]
pub fn goal_completion_ready(app: &SolveApp) -> bool {
    app.tickets.work_items_goal.completion_ready()
}

/// Whether an owner-admitted publication still owns the affected design.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_publication_busy(app: &SolveApp) -> bool {
    work_items_record::unsettled_writes(app).any(|(_, kind)| {
        matches!(kind, work_items_record::WriteOwner::Publication(_) | work_items_record::WriteOwner::Report(_))
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn work_items_publication_busy(_app: &SolveApp) -> bool { false }

/// Quit waits from confirmation through the write, not for later checkout verification.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn confirmed_change_pending(app: &SolveApp) -> bool {
    confirmed_change_checkouts(app).next().is_some()
}

/// Save, Save As and Quit use the same live confirmation and write owners.
#[cfg(not(target_arch = "wasm32"))]
fn confirmed_change_checkouts(app: &SolveApp) -> impl Iterator<Item = &WorkItemsRootKey> {
    app.tickets.work_items_goal.confirmed_change_checkout().into_iter()
        .chain(app.tickets.work_items_inbox.writing_checkout())
        .chain(app.tickets.work_items_delegation.checkout())
        .chain(crate::work_items_session::dispatch::confirmed_checkouts(app))
        .chain(app.agent_chat.bridge_admission.iter().filter_map(|bridge| bridge.confirmed_checkouts.as_ref()).flatten())
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn confirmed_change_pending(_app: &SolveApp) -> bool { false }

/// Whether any Tickets review or publication worker occupies the slot, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn goal_busy(app: &SolveApp) -> bool {
    app.tickets.work_items_goal.busy()
}

/// Whether an owner-admitted publication worker is running, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn goal_publishing(app: &SolveApp) -> bool {
    work_items_record::unsettled_writes(app).any(|(_, kind)| matches!(kind, work_items_record::WriteOwner::Publication(_)))
}

/// Poll every record/recovery worker from the always-run frame path, not only the Tickets frame.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn poll_record_background(app: &mut SolveApp, ctx: &egui::Context) {
    work_items_record::poll_identities(app, Some(ctx));
    work_items_record::poll_background(app);
    crate::work_items_session::dispatch::poll(app, ctx);
    if app.docs.quitting.is_some() {
        if app.tickets.work_items_goal.confirmed_change_checkout().is_some() {
            goal::poll_protected(app, ctx);
        }
        if app.tickets.work_items_inbox.writing_checkout().is_some() {
            work_items_inbox::poll(app, ctx);
        }
    }
    settle_pending_reloads(app);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn window_work_wait(app: &SolveApp) -> bool {
    work_items_record::owner_wait(app).is_some() || app.file_picker_busy()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn finish_window_write(
    app: &mut SolveApp, checkout: WorkItemsRootKey, account: work_items_record::AccountEpoch, may_have_written: bool,
) {
    work_items_record::write_finished(app, work_items_record::WriteReport::window_action(checkout, account, may_have_written));
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct WindowDeliveryNotice {
    subject: work_items_record::NoticeSubject,
    target: String,
}

#[cfg(not(target_arch = "wasm32"))]
impl WindowDeliveryNotice {
    /// `actor` is who the delivery records as: the Assistant acting for the person
    /// (`agent <name> for <account>`), so its notice reads "The assistant, for you", not "You".
    pub(crate) fn new(app: &SolveApp, item: &str, target: &str, actor: String) -> Self {
        Self {
            subject: work_items_record::NoticeSubject::capture(
                &app.tickets, work_items_record::NoticeOperation::Delivered, item.into(), None,
            ).recorded_as(actor),
            target: target.into(),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn finish_window_delivery(
    app: &mut SolveApp,
    checkout: WorkItemsRootKey,
    account: work_items_record::AccountEpoch,
    delivery: intcad_project::work_items::Delivery,
    notice: Option<WindowDeliveryNotice>,
) {
    let notice = notice.map(|notice| {
        let designs = delivery.paths.iter().filter(|path| !path.starts_with(".intcad/")
            && solidcraft_engine::io::is_design_path(path)).cloned().collect();
        notice.subject.finish(work_items_record::NoticeOutcome::Recorded, notice.target,
            delivery.commit.clone(), delivery.receipt.clone(), designs, None)
    });
    work_items_record::write_finished(app, work_items_record::WriteReport::window_delivery(checkout, account, delivery, notice));
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use goal::{DesignNotice, clear_unapproved_notice, design_notice_message, dismiss_design_notice, record_design_notice};

/// Whether the page's Recover action is running on a worker, for the host and tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn work_items_recovery_busy(app: &SolveApp) -> bool {
    work_items_record::recovery_busy(app)
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_recovery_worker_running(app: &SolveApp) -> bool {
    work_items_record::test_recovery_worker_running(app)
}

/// A checkout path key: existing roots are canonical, so equal checkouts share one entry.
#[cfg(not(target_arch = "wasm32"))]
fn canonical_root(root: &std::path::Path) -> PathBuf {
    std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

/// Whether two roots name the same checkout, tolerating a resolved or unresolved spelling.
#[cfg(not(target_arch = "wasm32"))]
fn roots_match(a: &std::path::Path, b: &std::path::Path) -> bool {
    intcad_project::path::relative_within(a, b).is_some()
        || intcad_project::path::relative_within(b, a).is_some()
}

/// A checkout's installed files and the session identities that must reload before a save may
/// trust those designs again.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Clone)]
pub(crate) struct PendingReload {
    pub(crate) paths: Vec<String>,
    /// Path to the open session's uid when the write was admitted.
    pub(crate) sessions: BTreeMap<String, u64>,
    /// Designs whose automatic reopen already failed; they stay guarded until the person acts.
    pub(crate) attempted: std::collections::BTreeSet<String>,
    /// Designs whose automatic reopen failed too and whose manual reopen was already asked for.
    pub(crate) reported: std::collections::BTreeSet<String>,
    /// Pre-install reads still running for this checkout; their completion is not install 2.
    pub(crate) stale: std::collections::BTreeSet<String>,
}

impl State {
    /// Queue a checkout's installed files for a reload, replacing the sessions that predate
    /// this install and clearing an earlier Keep for the same checkout.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn queue_reload_paths(
        &mut self, root: &std::path::Path, paths: Vec<String>, sessions: BTreeMap<String, u64>,
        stale: std::collections::BTreeSet<String>,
    ) {
        let root = canonical_root(root);
        let entry = self.pending_reloads.entry(root).or_insert_with(|| PendingReload {
            paths: Vec::new(),
            sessions: BTreeMap::new(),
            attempted: std::collections::BTreeSet::new(),
            reported: std::collections::BTreeSet::new(),
            stale: std::collections::BTreeSet::new(),
        });
        entry.sessions = sessions;
        entry.stale.extend(stale);
        for path in paths {
            entry.attempted.remove(&path);
            entry.reported.remove(&path);
            if !entry.paths.contains(&path) {
                entry.paths.push(path);
            }
        }
    }
}

/// Queue installed design paths for the checkout that admitted the write, remembering which
/// open sessions predate the install and which reads were already running before it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn queue_reload_paths(app: &mut SolveApp, root: &std::path::Path, paths: Vec<String>) {
    queue_installed_reload(app, root, paths, true);
}

/// An archived save replaces only the listed files, unlike a checkout-wide publication.
#[cfg(not(target_arch = "wasm32"))]
fn queue_archive_reload_paths(app: &mut SolveApp, root: &std::path::Path, paths: Vec<String>) {
    queue_installed_reload(app, root, paths, false);
}

#[cfg(not(target_arch = "wasm32"))]
fn queue_installed_reload(app: &mut SolveApp, root: &std::path::Path, paths: Vec<String>, include_siblings: bool) {
    if paths.is_empty() {
        return;
    }
    let key = canonical_root(root);
    let previous = app.tickets.pending_reloads.get(&key).cloned();
    let installed: Vec<_> = paths.iter().map(|path| root.join(path)).collect();
    let installed_at = |path: &str| {
        installed.iter().any(|file| crate::documents::same_path(&file.to_string_lossy(), path))
    };
    let mut sessions: BTreeMap<String, u64> = crate::documents::open_sessions(app).into_iter()
        .filter_map(|session| {
            let path = session.path.clone()?;
            (intcad_project::path::relative_within(std::path::Path::new(&path), root).is_some()
                && (include_siblings || installed_at(&path))).then_some((path, session.uid))
        })
        .collect();
    if let Some(entry) = previous {
        // A tab the pre-install load already closed is still an admitted session for install 2.
        for (path, uid) in entry.sessions {
            sessions.entry(path).or_insert(uid);
        }
    }
    // Only a read that could reopen a design this install owns is stale. An unrelated read (or
    // an insert or export) must neither be marked stale nor cancelled by the admission.
    let owned = |path: &str| {
        sessions.keys().any(|open| crate::documents::same_path(open, path))
            || installed_at(path)
    };
    let reloads: std::collections::BTreeSet<String> = app.file_load.reload_paths().map(str::to_string).collect();
    let busy: Vec<String> = app.file_load.busy_paths()
        .filter(|path| intcad_project::path::relative_within(std::path::Path::new(path), root).is_some())
        .map(str::to_string)
        .collect();
    let busy_total = app.file_load.busy_paths().count();
    let stale: std::collections::BTreeSet<String> = app.file_load.reload_paths()
        .filter(|path| intcad_project::path::relative_within(std::path::Path::new(path), root).is_some() && owned(path))
        .map(str::to_string)
        .collect();
    // A pre-install read is superseded only when every active read is one this install owns.
    let cancel = !busy.is_empty()
        && busy.len() == busy_total
        && busy.iter().all(|path| reloads.contains(path) && owned(path));
    crate::file_tree::admit_reload_install(app, root, cancel);
    app.tickets.queue_reload_paths(root, paths, sessions, stale);
}

/// Whether a save would write a design that a publication, recovery or its queued reload owns.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_save_blocked(app: &SolveApp, command: &str, params: &serde_json::Value) -> bool {
    work_items_save_block_reason(app, command, params).is_some()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_save_block_reason(app: &SolveApp, command: &str, params: &serde_json::Value) -> Option<&'static str> {
    let explicit = params.get("path").and_then(serde_json::Value::as_str).filter(|path| !path.trim().is_empty());
    let target = if command == "file.save_as" {
        explicit
    } else {
        explicit.or(app.session.path.as_deref())
    }.map(std::path::Path::new);
    let assigned_editor = app.work_item_editor.as_deref().is_some_and(|path| {
        crate::save_job::assigned_editor_save(path, &app.session, command, params)
    });
    if !assigned_editor && let Some(reason) = crate::save_job::destination_refusal(&app.session, command, params) {
        return Some(reason);
    }
    // The two conditions are independent: another checkout's writer must not mask a reload that
    // still owns this save's destination.
    if let Some((_, reason)) = work_items_record::paused_recovery_save_holds(app).find(|(checkout, _)| {
        target.is_some_and(|path| intcad_project::path::relative_within(path, checkout).is_some())
    }) {
        return Some(reason);
    }
    active_save_owner_reason(app, target)
}

/// Before the picker there is no destination to check. Only an owner of the
/// open design can block choosing one; check the chosen path on return.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_as_picker_block_reason(app: &SolveApp) -> Option<&'static str> {
    active_save_owner_reason(app, app.session.path.as_deref().map(std::path::Path::new))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_as_picker_block_reason(_app: &SolveApp) -> Option<&'static str> { None }

#[cfg(not(target_arch = "wasm32"))]
fn active_save_owner_reason(app: &SolveApp, target: Option<&std::path::Path>) -> Option<&'static str> {
    let owners = || work_items_record::unsettled_writes(app).map(|(checkout, _)| checkout)
        .chain(confirmed_change_checkouts(app))
        .filter(|checkout| {
            let active_destination = target.is_none()
                || target == app.session.path.as_deref().map(std::path::Path::new);
            (active_destination && app.tickets.root.as_ref().is_some_and(|project| roots_match(project, checkout)))
                || target.is_some_and(|path| intcad_project::path::relative_within(path, checkout).is_some())
        });
    let unreadable = owners().any(|checkout| work_items_record::unverified(app, checkout));
    if unreadable || (pending_reload_owns(app, target)
        && work_items_record::unverified_reload_destination(app, target))
    {
        return Some("ui.work_items_owner_operation_unreadable");
    }
    (owners().next().is_some() || pending_reload_owns(app, target))
        .then_some("ui.work_items_owner_operation_save")
}

/// Whether a queued design reload covers the project this save would write.
#[cfg(not(target_arch = "wasm32"))]
fn pending_reload_owns(app: &SolveApp, target: Option<&std::path::Path>) -> bool {
    if app.tickets.pending_reloads.is_empty() {
        return false;
    }
    if let Some(path) = target {
        return app.tickets.pending_reloads.keys().any(|checkout| {
            intcad_project::path::relative_within(path, checkout).is_some()
        });
    }
    let target_project = app.tickets.root.as_ref().or(app.file_tree.root.as_ref());
    let Some(target_project) = target_project else { return false };
    let target_project = canonical_root(target_project);
    app.tickets.pending_reloads.contains_key(&target_project)
        || app.tickets.pending_reloads.keys().any(|root| roots_match(root, &target_project))
}

/// Whether a direct UI model edit would change a design that a running publication or recovery
/// owns. Background navigation and discard actions are never blocked by this.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_edit_blocked(app: &SolveApp) -> bool {
    app.session.path.as_deref().is_some_and(|path| {
        work_items_edit_blocked_path(app, std::path::Path::new(path))
    })
}

/// Whether an edit or file write at this exact destination is under an owner or pending reload.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_edit_blocked_path(app: &SolveApp, path: &std::path::Path) -> bool {
    work_items_record::unsettled_writes(app).any(|(checkout, _)| {
        intcad_project::path::relative_within(path, checkout).is_some()
    }) || pending_reload_owns(app, Some(path))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn work_items_edit_blocked(_app: &SolveApp) -> bool { false }

#[cfg(target_arch = "wasm32")]
pub(crate) fn work_items_edit_blocked_path(_app: &SolveApp, _path: &std::path::Path) -> bool { false }

#[cfg(target_arch = "wasm32")]
pub(crate) fn work_items_save_blocked(
    _app: &SolveApp, _command: &str, _params: &serde_json::Value,
) -> bool { false }

#[cfg(target_arch = "wasm32")]
pub(crate) fn work_items_save_block_reason(_app: &SolveApp, _command: &str, _params: &serde_json::Value) -> Option<&'static str> { None }

#[cfg(target_arch = "wasm32")]
pub fn work_items_recovery_busy(_app: &SolveApp) -> bool { false }

/// Stall the next recovery worker before it runs, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stall_next_recovery_worker() -> std::sync::mpsc::Sender<()> {
    work_items_record::test_gate()
}

/// Start the page's recovery worker directly, for a host test of final admission.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_start_recovery_worker(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), String> {
    work_items_record::test_start_recovery(app, ctx)
}

/// Start the page's lock-recovery worker directly.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_start_lock_worker(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), String> {
    work_items_record::test_start_lock(app, ctx)
}

/// Make the next recovery worker return these outcomes for its checkout.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_recovery_worker_outcomes(root: &std::path::Path, outcomes: Vec<intcad_project::work_items::Recovery>) {
    work_items_record::test_set_recovery_outcomes(root, outcomes);
}

/// Make the next lock-recovery worker return these outcomes for its checkout.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_lock_worker_outcomes(root: &std::path::Path, outcomes: Vec<intcad_project::work_items::Recovery>) {
    work_items_record::test_set_lock_outcomes(root, outcomes);
}

/// Set the saved-changes banner's error for a host test.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_record_error(app: &mut SolveApp, error: intcad_project::work_items::PageError) {
    app.tickets.work_items_record.error = Some(error);
}

/// Make the running Inspect job look older than its deadline, for a host test.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_age_inspect_worker(app: &mut SolveApp) {
    work_items_record::test_age_inspect(app);
}

/// The checkouts with a reconciled publication whose design reload is still pending.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_pending_reload_roots(app: &SolveApp) -> Vec<std::path::PathBuf> {
    app.tickets.pending_reloads.keys().cloned().collect()
}

/// Make the next recovery worker stop with an error, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_fail_next_recovery_worker() {
    work_items_record::test_fail_next();
}

/// Stall the next Inspect worker before it runs, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stall_next_inspect_worker() -> std::sync::mpsc::Sender<()> {
    work_items_record::test_inspect_gate()
}

/// Whether the page's Inspect action is running on a worker, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn work_items_inspect_busy(app: &SolveApp) -> bool {
    work_items_record::inspect_busy(app)
}

/// Whether the page's lock Recover action is running on a worker, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn work_items_lock_busy(app: &SolveApp) -> bool {
    work_items_record::lock_busy(app)
}

/// Whether a contribution/checkout read is running on a worker, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn work_items_read_busy(app: &SolveApp) -> bool {
    app.tickets.work_items_read.busy()
}

/// Stall the next contribution read worker before it runs, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stall_next_contribution_read(root: &std::path::Path) -> std::sync::mpsc::Sender<()> {
    work_items_read::test_gate(root)
}

/// Make the next contribution read worker report its typed read-only failure, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_fail_next_contribution_read(root: &std::path::Path) {
    intcad_project::work_items::panel::test_fail_next_contribution_read(root);
}

/// Reset the test count of started Work Items read workers for this checkout.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_reset_work_items_read_starts(root: &std::path::Path) {
    work_items_read::test_reset_starts(root);
}

/// How many Work Items read workers this checkout has started, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_work_items_read_starts(root: &std::path::Path) -> usize {
    work_items_read::test_starts(root)
}

/// Record an uncertain goal decision for this checkout, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_mark_goal_uncertain(app: &mut SolveApp, item: &str) {
    app.tickets.work_items.test_mark_goal_uncertain(item);
}

/// Whether this checkout still holds an uncertain goal decision, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_goal_held(app: &SolveApp, item: &str) -> bool {
    app.tickets.work_items.test_goal_held(item)
}

/// Whether a named checkout still holds an uncertain goal decision, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_goal_held_at(app: &SolveApp, root: &std::path::Path, item: &str) -> bool {
    app.tickets.work_items.test_goal_held_at(root, item)
}

/// Report the next real goal publication as unverifiable, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_force_next_goal_publication_uncertain(root: &std::path::Path) {
    intcad_project::work_items::panel::test_force_next_goal_publication_uncertain(root);
}

/// Report the next real delivery-change publication as unverifiable, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_force_next_delivery_change_uncertain(root: &std::path::Path) {
    intcad_project::work_items::panel::test_force_next_delivery_change_uncertain(root);
}

/// Report the next real delivery-change publication as needing recovery, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_force_next_delivery_change_needs_recovery(root: &std::path::Path) {
    intcad_project::work_items::panel::test_force_next_delivery_change_needs_recovery(root);
}

/// Whether a checkout still holds an uncertain delivery change for `target`, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_delivery_change_held(app: &SolveApp, root: &std::path::Path, target: &str) -> bool {
    app.tickets.work_items.test_delivery_change_held(root, target)
}

/// Make the next admitted publication worker stop without a result, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_lose_next_publication_completion(root: &std::path::Path) {
    goal::test_lose_next_publication_completion(&root.to_path_buf());
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_panic_next_publication_worker(root: &std::path::Path) {
    let root = root.to_owned();
    goal::test_panic_next_publication(&root);
}

/// Whether a reconciled publication is waiting for its queued design reload.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_reload_pending(app: &SolveApp) -> bool {
    !app.tickets.pending_reloads.is_empty()
}

/// Run the file tree's direct dirty-design copy route, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_file_tree_save_copies(app: &mut SolveApp, paths: &[std::path::PathBuf]) -> Result<usize, String> {
    crate::file_tree::save_copies(app, paths)
}

/// Stall this fixture's next Tickets goal or publication worker before it runs.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stall_next_tickets_worker(app: &mut SolveApp) -> std::sync::mpsc::Sender<()> {
    goal::test_gate(&mut app.tickets.work_items_goal)
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_stall_next_contribution_start(app: &mut SolveApp) -> std::sync::mpsc::Sender<()> {
    let (release, gate) = std::sync::mpsc::channel();
    assert!(app.tickets.work_items_contribution.test_start_gate.replace(gate).is_none());
    release
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_after_publication_writer_check(app: &mut SolveApp, callback: impl FnOnce() + Send + 'static) {
    assert!(app.tickets.work_items_goal.test_after_writer_check.replace(Box::new(callback)).is_none());
}

/// Whether a detached contribution plan or start is ready for the native owner.
#[cfg(not(target_arch = "wasm32"))]
pub fn contribution_completion_ready(app: &SolveApp) -> bool {
    app.tickets.work_items_contribution.completion_ready()
}

/// Poll workers while the app is not painting. Only revoked results can be reaped here.
#[cfg(not(target_arch = "wasm32"))]
pub fn poll_goal(app: &mut SolveApp, ctx: &egui::Context) {
    goal::poll(app, ctx, false);
    contribution::poll(app, ctx, false);
}

/// Only this post-layout WebView path may finish a live review request.
#[cfg(not(target_arch = "wasm32"))]
pub fn goal_frame(app: &mut SolveApp, ctx: &egui::Context, visible: bool, inbox_settled: bool) {
    // The page placed in the window for the first time is an opened generation, as a reopen is.
    if visible {
        app.tickets.page_open = true;
    }
    goal::visibility(app, visible);
    contribution::visibility(app, visible);
    goal::poll(app, ctx, inbox_settled && !ctx.will_discard());
    contribution::poll(app, ctx, inbox_settled && !ctx.will_discard());
}

/// Reap Tickets workers and scratch editors even when Tickets is hidden.
/// Switching the checkout never imports or removes an old editor result.
#[cfg(not(target_arch = "wasm32"))]
pub fn poll_background(app: &mut SolveApp, ctx: &egui::Context) {
    use intcad_project::work_items::panel::ThirdEditorStatus;
    // The contribution/header read also finishes while Tickets is hidden.
    work_items_record::poll_identities(app, Some(ctx));
    work_items_read::poll(app, ctx);
    work_items_inbox::poll(app, ctx);
    work_items_delegation::poll(app, ctx);
    // An owner-admitted publication is reaped here even on the Assistant or Home page.
    goal::poll_protected(app, ctx);
    if app.tickets.third_editor.is_none() && app.tickets.work_items_history.is_none()
        && !app.tickets.work_items_contribution.busy()
    {
        return;
    }
    observe_work_items(app);
    contribution::poll_hidden(app);
    if app.tickets.work_items_history.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let Some(editor) = &mut app.tickets.third_editor {
        let current = app.tickets.work_items.comparison_matches(editor.context(), Some(editor.comparison()));
        if !current {
            app.tickets.third_retained = Some(editor.file().display().to_string());
        }
        match editor.status() {
            Ok(ThirdEditorStatus::Running) | Err(_) => ctx.request_repaint_after(std::time::Duration::from_millis(250)),
            Ok(_) if !current => app.tickets.third_editor = None,
            Ok(_) => {}
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn inbox_page(app: &mut SolveApp) -> work_items_inbox::InboxSnapshot {
    work_items_inbox::page(app)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn receive_work_items_request(app: &mut SolveApp, action: &serde_json::Value, from_chat: bool, open: bool) -> Result<(), String> {
    if !enabled(app) {
        return Err(STALE_PAGE.into());
    }
    if from_chat && PageActivation::read(action) != Some(app.tickets.assistant_page_activation.0) {
        return Err(crate::i18n::tr_reading("ui.work_items_inbox_changed").into());
    }
    if !from_chat && action["context"].as_str() != Some(app.tickets.work_items.context().as_str()) {
        return Err(STALE_PAGE.into());
    }
    work_items_inbox::receive_panel(app, action, from_chat, open)
        .map_err(|error| crate::i18n::tr_reading(error.message_key()).to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
fn open_inbox_item(app: &mut SolveApp, item: &str) -> Result<(), work_items_inbox::ResponseError> {
    observe_work_items(app);
    let context = app.tickets.work_items.context();
    app.tickets.work_items.open(&context, item).then_some(())
        .ok_or(work_items_inbox::ResponseError::Changed)
}

#[cfg(not(target_arch = "wasm32"))]
fn start_work_items_history(state: &mut State, context: &str, item: &str, pin: Option<(&str, &str)>) -> Result<(), String> {
    if state.work_items_history.is_some() || state.work_items.has_open_comparison() {
        return Err("another Tickets inspection is already running".into());
    }
    let (send, result) = std::sync::mpsc::channel();
    let builder = std::thread::Builder::new().name("work-item-history".into());
    let (thread, unavailable) = match pin {
        Some((target, tip)) => {
            let job = state.work_items.begin_history(context, item, target, tip)?;
            let unavailable = HistoryCompletion::Scan(job.request().clone().unavailable());
            (builder.spawn(move || { let _ = send.send(HistoryCompletion::Scan(job.run())); }), unavailable)
        }
        None => {
            let job = state.work_items.begin_history_targets(context, item)?;
            let unavailable = HistoryCompletion::Targets(job.request().clone().unavailable());
            (builder.spawn(move || { let _ = send.send(HistoryCompletion::Targets(job.run())); }), unavailable)
        }
    };
    match thread {
        Ok(thread) => state.work_items_history = Some(WorkItemsHistory { thread, result, unavailable }),
        Err(_) => unavailable.apply(&mut state.work_items),
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn begin_third_editor(app: &mut SolveApp, ctx: &egui::Context, context: &str, id: &str, path: &str, stage: u8) -> Result<(), String> {
    use intcad_project::work_items::panel::ThirdEditorProcess;
    if app.tickets.third_editor.is_some() || !app.account.is_installed() {
        return Err("finish the existing editor and sign in before editing a third result".into());
    }
    pass_host(app);
    let panel = &mut app.tickets.work_items;
    let file = panel.begin_third_edit(&app.tickets.host, context, id, path, stage)?;
    let launch = (|| {
        let storage = panel.third_editor_storage(context, id)?;
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        file.to_str().ok_or("the editor model path is not UTF-8")?;
        storage.to_str().ok_or("the editor storage path is not UTF-8")?;
        std::process::Command::new(exe).arg("--work-item-editor").arg(&file).arg(&storage)
            .current_dir(file.parent().ok_or("the editor has no worktree")?)
            .env("SOLIDCRAFT_SETTINGS_DIR", &storage)
            .env("SOLIDCRAFT_RECOVERY_DIR", storage.join("recovery"))
            .spawn().map_err(|error| format!("could not start the third-result editor: {error}"))
    })();
    match launch {
        Ok(child) => {
            app.tickets.third_editor = Some(ThirdEditorProcess::track(child, context, id, file));
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            Ok(())
        }
        Err(error) => {
            if let Err(cleanup) = panel.cancel_third_edit(context, id) {
                app.tickets.third_retained = Some(file.display().to_string());
                return Err(format!("{error}; {cleanup}"));
            }
            Err(error)
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn finish_third_editor(app: &mut SolveApp, context: &str, id: &str, import: bool) -> Result<(), String> {
    if !app.tickets.work_items.comparison_matches(context, Some(id)) {
        return Err("the third-result comparison is no longer current".into());
    }
    app.tickets.third_editor.as_mut().ok_or("there is no running or saved third-result editor")?
        .require_exit(context, id, import)?;
    if import {
        if !app.account.is_installed() {
            return Err("sign in with the initiating account before importing".into());
        }
        pass_host(app);
        app.tickets.work_items.accept_third_edit(&app.tickets.host, context, id)?;
    } else {
        app.tickets.work_items.cancel_third_edit(context, id)?;
    }
    app.tickets.third_editor = None;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn start_work_items_picture(app: &mut SolveApp, ctx: &egui::Context, context: &str, id: &str, path: &str, stage: u8) -> Result<(), String> {
    if app.tickets.work_items_picture.is_some() {
        return Err("a geometry preview is already running".into());
    }
    let job = app.tickets.work_items.begin_preview(context, id, path, stage)?;
    let (send, result) = std::sync::mpsc::channel();
    let ctx = ctx.clone();
    match std::thread::Builder::new().name("work-item-preview".into()).spawn(move || {
        struct Repaint(egui::Context);
        impl Drop for Repaint {
            fn drop(&mut self) { self.0.request_repaint(); }
        }
        // Declare the repaint guard before the sender, so even a panic wakes
        // the host after disconnecting the receiver.
        let _repaint = Repaint(ctx);
        let send = send;
        let _ = send.send(job.render());
    }) {
        Ok(_) => {
            app.tickets.work_items_picture = Some(WorkItemsPicture { context: context.into(), comparison: id.into(), result });
            Ok(())
        }
        Err(error) => app.tickets.work_items.complete_preview(context, id, Err(error.to_string())),
    }
}

/// Read the tickets again when the store was written or the project changed.
#[cfg(not(target_arch = "wasm32"))]
pub fn refresh(app: &mut SolveApp) {
    let Some(root) = root(app) else {
        app.tickets.tickets.clear();
        app.tickets.record.clear();
        app.tickets.goals.clear();
        app.tickets.goal_record.clear();
        app.tickets.events.clear();
        return;
    };
    let generation = tickets::generation();
    if app.tickets.seen != Some(generation) {
        app.tickets.seen = Some(generation);
        match tickets::list(&root) {
            // A refusal's reason stays until the person's next request, whoever writes meanwhile.
            Ok(list) => app.tickets.tickets = list,
            Err(error) => app.tickets.error = Some(error.to_string()),
        }
        match tickets::goals(&root) {
            Ok(goals) => app.tickets.goals = goals,
            Err(error) => app.tickets.error = Some(error.to_string()),
        }
        app.tickets.record = match &app.tickets.selected {
            Some(id) => tickets::record(&root, id).unwrap_or_default(),
            None => Vec::new(),
        };
        app.tickets.goal_record = match &app.tickets.goal {
            Some(id) => tickets::record(&root, id).unwrap_or_default(),
            None => Vec::new(),
        };
        app.tickets.events = tickets::events(&root, None).unwrap_or_default();
        app.tickets.views = tickets::views_wanted(&root, None).unwrap_or_default();
        app.tickets.rounds_wanted = tickets::round_pictures_wanted(&root).unwrap_or_default();
        app.tickets.reads = app.tickets.reads.wrapping_add(1);
        read_pictures(&mut app.tickets, &root);
    }
}

#[cfg(target_arch = "wasm32")]
pub fn refresh(_app: &mut SolveApp) {}

/// The largest picture attachment the view is served; a larger one shows as a file.
#[cfg(not(target_arch = "wasm32"))]
const MAX_SERVED_PICTURE: u64 = 16 * 1024 * 1024;

/// Whether a project path names a picture the view can show, by its extension.
#[cfg(not(target_arch = "wasm32"))]
fn picture_path(path: &str) -> bool {
    let extension = path.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).unwrap_or_default();
    matches!(extension.as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp")
}

/// Keep the pictures among the live tickets' attachments and the files taken in for a new ticket
/// read, by path: a path read before is kept, one nothing names any more goes, and a file too large
/// or not a picture is left out (it shows as a file).
#[cfg(not(target_arch = "wasm32"))]
fn read_pictures(state: &mut State, root: &std::path::Path) {
    let live = state.tickets.iter().filter(|t| !t.deleted).flat_map(|t| t.attachments.iter());
    let comments = state.record.iter().chain(state.goal_record.iter()).flat_map(|e| e.attachments.iter());
    let goals = state.goals.iter().flat_map(|g| g.attachments.iter().chain(g.rounds.iter().filter_map(|r| r.picture.as_ref())));
    let named: Vec<String> = live
        .chain(state.adding.iter())
        .chain(comments)
        .chain(state.commenting.iter())
        .chain(goals)
        .filter(|path| picture_path(path))
        .cloned()
        .collect();
    let held = &mut state.pictures;
    held.retain(|path, _| named.contains(path));
    for path in &named {
        if held.contains_key(path) {
            continue;
        }
        // The same rules as at creation, again: a saved `..`, an absolute path or a link out of the
        // project is not read, nor served to the page; the app's own `.intcad/rounds/` pictures are.
        let Some(full) = tickets::served_file(root, path) else {
            continue;
        };
        let small = std::fs::metadata(&full).is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_SERVED_PICTURE);
        if let Some(bytes) = small.then(|| std::fs::read(&full).ok()).flatten() {
            held.insert(path.clone(), (crate::agent_chat::web::picture_key(&bytes), Arc::new(bytes)));
        }
    }
}

/// The pictures the tickets view may show now, by the key [`page_state`] gives each; the host
/// serves the bytes itself, and only those that are pictures.
#[cfg(not(target_arch = "wasm32"))]
pub fn pictures(app: &SolveApp) -> Vec<(String, Arc<Vec<u8>>)> {
    app.tickets.pictures.values().map(|(key, bytes)| (key.clone(), Arc::clone(bytes))).collect()
}

/// The conversation's card under a tool call that drafted a part ticket (`ticket.draft`): the
/// ticket's number, title and state as they are now (`{kind: ticket, …}` in host.ts); none for
/// any other call, a ticket deleted since, or with the `part_tickets` preference off.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) fn drafted_card(app: &SolveApp, input: Option<&serde_json::Value>, output: Option<&str>) -> Option<serde_json::Value> {
    if !enabled(app) || !input?.to_string().contains("ticket.draft") {
        return None;
    }
    // The reply names the ticket before anything else that could name one (`{"ticket": {"schemaVersion": 2,
    // "id": "T-3", "parent": …`), whether it comes as JSON or as JSON inside text.
    let output = output?;
    let at = output.find("T-")?;
    let digits: String = output[at + 2..].chars().take_while(char::is_ascii_digit).collect();
    let id = format!("T-{digits}");
    let ticket = app.tickets.tickets.iter().find(|ticket| ticket.id == id && !ticket.deleted)?;
    Some(serde_json::json!({ "kind": "ticket", "id": ticket.id, "title": ticket.title, "state": ticket.state.as_str() }))
}

/// The tree's dot for a part (`kind` component or body, by its name): the state colour of the
/// first ticket by number that bears on it and is neither done, void nor deleted; none without one.
pub(crate) fn part_dot(app: &SolveApp, kind: &str, name: &str) -> Option<egui::Color32> {
    let ticket = app.tickets.tickets.iter().find(|t| {
        !t.deleted && !matches!(t.state, TicketState::Done | TicketState::Void) && t.parts.iter().any(|p| p.kind == kind && p.id == name)
    })?;
    let t = crate::theme::Tokens::get();
    Some(match ticket.state {
        TicketState::InProgress => t.agent_busy,
        TicketState::Waiting => t.agent_ok,
        TicketState::Blocked => t.error,
        TicketState::Draft | TicketState::Confirmed | TicketState::Done | TicketState::Void => t.text_dim,
    })
}

/// Whether an agent is connected, so the Assistant can take a ticket (one starting counts: a
/// message waits for it).
#[cfg(not(target_arch = "wasm32"))]
fn connected(app: &SolveApp) -> bool {
    use crate::agent_chat::State;
    matches!(app.agent_chat.state(), State::Ready | State::Busy | State::Starting)
}

/// The parts selected in the model now, as a ticket names them: a body (or a face or edge of one)
/// by its name, a placed component by its component's name.
#[cfg(not(target_arch = "wasm32"))]
fn selected_parts(app: &SolveApp) -> Vec<tickets::Part> {
    use solidcraft_engine::Sel;
    let doc = &app.session.doc;
    let mut out: Vec<tickets::Part> = Vec::new();
    for sel in &app.session.selection {
        let part = match sel {
            Sel::Body { name } | Sel::Face { body: name, .. } | Sel::Edge { body: name, .. } => {
                tickets::Part { kind: "body".into(), id: name.clone() }
            }
            Sel::Occurrence { path } => {
                let Some(occurrence) = path.last().and_then(|id| doc.occurrences.iter().find(|o| o.id == *id)) else { continue };
                let Some(component) = doc.components.iter().find(|c| c.id == occurrence.component) else { continue };
                tickets::Part { kind: "component".into(), id: component.name.clone() }
            }
            _ => continue,
        };
        if !part.id.is_empty() && !out.contains(&part) {
            out.push(part);
        }
    }
    out
}

/// The ticket in progress with the Assistant: the one the agent works on (not one a person works,
/// nor a deleted one).
pub fn current(app: &SolveApp) -> Option<&Ticket> {
    app.tickets
        .tickets
        .iter()
        .find(|ticket| ticket.state == TicketState::InProgress && ticket.worker == Some(tickets::Worker::Assistant) && !ticket.deleted)
}

/// Run a person's or the app's step on the store and read it again; a refusal is kept as the view's
/// error.
#[cfg(not(target_arch = "wasm32"))]
fn apply<T>(app: &mut SolveApp, step: impl FnOnce(&std::path::Path) -> Result<T, tickets::TicketError>) -> Option<T> {
    let root = root(app)?;
    match step(&root) {
        Ok(ticket) => {
            app.tickets.error = None;
            app.tickets.refusal = None;
            refresh(app);
            Some(ticket)
        }
        Err(error) => {
            app.tickets.refusal = refusal_of(&error);
            app.tickets.error = Some(error.to_string());
            None
        }
    }
}

/// A refusal a person can meet, as the page words it: its kind and what it names. Any other keeps
/// only the store's words (`error`).
#[cfg(not(target_arch = "wasm32"))]
fn refusal_of(error: &tickets::TicketError) -> Option<serde_json::Value> {
    use serde_json::json;
    use tickets::{NotDone, TicketError};
    Some(match error {
        TicketError::Stale { id, .. } => json!({ "kind": "stale", "id": id }),
        TicketError::NotDone { why: NotDone::Subs(ids), .. } => json!({ "kind": "subs", "ids": ids }),
        TicketError::Waits { open, .. } => json!({ "kind": "waits", "ids": open }),
        _ => return None,
    })
}

/// Confirm (接受): a person's step on a draft they saw at revision `seen`; `with_subs`: its
/// sub-tickets that are still drafts go with it.
#[cfg(not(target_arch = "wasm32"))]
pub fn confirm(app: &mut SolveApp, id: &str, seen: u64, with_subs: bool) {
    let by = app.tickets.host.person();
    apply(app, |root| tickets::confirm(root, id, seen, with_subs, &by));
}

/// Done: a person finishes a ticket seen at revision `seen`, past the store's gate.
#[cfg(not(target_arch = "wasm32"))]
pub fn done(app: &mut SolveApp, id: &str, seen: u64) {
    let (by, limit) = (app.tickets.host.person(), app.tickets.host.limit.clone());
    apply(app, |root| tickets::done(root, id, seen, &by, &limit));
}

/// New ticket: a person's own ticket, confirmed from the start. The files taken in for it are its
/// attachments; they are let go once it is made.
#[cfg(not(target_arch = "wasm32"))]
pub fn create(app: &mut SolveApp, mut draft: tickets::Draft) -> Option<Ticket> {
    let (by, limit) = (app.tickets.host.person(), app.tickets.host.limit.clone());
    let design = app.session.path.clone();
    let made = apply(app, |root| {
        draft.design = draft.design.or_else(|| tickets::relative_design(root, std::path::Path::new(design.as_deref()?)));
        tickets::create(root, draft, &by, &limit)
    });
    if made.is_some() {
        app.tickets.adding.clear();
    }
    made
}

/// Edit: a person changes a ticket seen at revision `seen`, in any state.
#[cfg(not(target_arch = "wasm32"))]
pub fn edit(app: &mut SolveApp, id: &str, seen: u64, edit: tickets::Edit) {
    let by = app.tickets.host.person();
    apply(app, |root| tickets::edit(root, id, Some(seen), edit, &by, None));
}

/// Delete: a person deletes a ticket seen at revision `seen`, its sub-tickets with it (kept,
/// restorable); its page closes.
#[cfg(not(target_arch = "wasm32"))]
pub fn delete(app: &mut SolveApp, id: &str, seen: u64) {
    let by = app.tickets.host.person();
    if apply(app, |root| tickets::delete(root, id, seen, &by)).is_some() && app.tickets.selected.as_deref() == Some(id) {
        app.tickets.selected = None;
        app.tickets.expanded = false;
        app.tickets.record.clear();
    }
}

/// Delete for good (永久删除): a person removes a ticket seen at revision `seen`, its sub-tickets
/// with it; nothing restores it. Its page closes.
#[cfg(not(target_arch = "wasm32"))]
pub fn purge(app: &mut SolveApp, id: &str, seen: u64) {
    let by = app.tickets.host.person();
    if let Some(gone) = apply(app, |root| tickets::purge(root, id, seen, &by))
        && app.tickets.selected.as_ref().is_some_and(|open| gone.contains(open))
    {
        app.tickets.selected = None;
        app.tickets.expanded = false;
        app.tickets.record.clear();
    }
}

/// Start: the ticket (seen at revision `seen`) goes in progress and the Assistant gets one message
/// to work on it alone, with the ticket's chip. Only one ticket is worked on at a time, and only
/// while an agent is connected: the ticket is not moved for nobody to work it.
#[cfg(not(target_arch = "wasm32"))]
pub fn start(app: &mut SolveApp, ctx: &egui::Context, id: &str, seen: u64) {
    if !connected(app) {
        app.tickets.error = Some(tr("ui.tickets_why_offline").to_string());
        app.tickets.refusal = Some(serde_json::json!({ "kind": "offline" }));
        return;
    }
    if let Some(other) = current(app).filter(|ticket| ticket.id != id).map(|ticket| ticket.id.clone()) {
        app.tickets.refusal = Some(serde_json::json!({ "kind": "busy", "id": other }));
        app.tickets.error = Some(trf("ui.tickets_one_at_a_time", &[("id", &other)]));
        return;
    }
    let by = app.tickets.host.person();
    let Some(ticket) = apply(app, |root| tickets::start(root, id, seen, &by)) else { return };
    let (said, said_files) = root(app).map(|root| comments(&root, &ticket.id)).unwrap_or_default();
    let chip = crate::agent_chat::attach::Attachment {
        id: 0,
        name: format!("{} · {}", ticket.id, ticket.title.chars().take(40).collect::<String>()),
        content: crate::agent_chat::attach::Content::Text(std::sync::Arc::new(format!("{}{said}", summary(&ticket)))),
        thumb: None,
    };
    if let Err(reason) = crate::agent_chat::attach_ready(app, chip) {
        crate::agent_chat::notify(app, reason, true);
    }
    // Its attachments and its comments' files go with the message, as files dropped on the
    // Assistant go: pictures and PDFs whole where the agent takes them, any other file pointed to.
    if let Some(root) = root(app) {
        let mut files = ticket.attachments.clone();
        files.extend(said_files.into_iter().filter(|file| !ticket.attachments.contains(file)));
        for path in &files {
            let Some(full) = tickets::in_project(&root, path) else {
                continue;
            };
            if let Err(reason) = crate::agent_chat::attach::read(&full).and_then(|file| crate::agent_chat::attach_ready(app, file)) {
                crate::agent_chat::notify(app, reason, true);
            }
        }
    }
    let text = trf("ui.tickets_start_message", &[("id", &ticket.id), ("title", &ticket.title)]);
    if let Err(reason) = send(app, ctx, text)
        && !reason.is_empty()
    {
        app.tickets.error = Some(reason.reading());
    }
}

/// The conversation's card of a ticket the agent drafted: the right rail's Tickets panel opens on
/// that ticket through the same reactivation as the rail's row and a chat request.
pub fn show(app: &mut SolveApp, id: &str) {
    if !enabled(app) { return; }
    #[cfg(not(target_arch = "wasm32"))]
    show_page(app);
    #[cfg(target_arch = "wasm32")]
    {
        app.preferences.right_rail_open = crate::right_rail::Item::Tickets.id().to_string();
    }
    app.tickets.selected = Some(id.to_string());
    app.tickets.goal = None;
    app.tickets.expanded = false;
    app.tickets.error = None;
    app.tickets.seen = None;
}

/// The most comments a hand-over carries, and their characters in all.
#[cfg(not(target_arch = "wasm32"))]
const HANDED_COMMENTS: usize = 10;
#[cfg(not(target_arch = "wasm32"))]
const HANDED_CHARACTERS: usize = 4000;

/// A ticket's comments as the agent reads them when the ticket is handed to it: the newest
/// [`HANDED_COMMENTS`], oldest first, each with who wrote it, within [`HANDED_CHARACTERS`] (an older
/// one that does not fit is left out, the newest is cut); a person's reason for moving it back
/// counts as a comment. With them, the files they carry.
#[cfg(not(target_arch = "wasm32"))]
fn comments(root: &std::path::Path, id: &str) -> (String, Vec<String>) {
    let record = tickets::record(root, id).unwrap_or_default();
    let said: Vec<&Event> =
        record.iter().filter(|e| e.action == "comment" || (e.action == "moved" && e.actor == tickets::Actor::Person && e.note.is_some())).collect();
    let mut kept: Vec<String> = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let mut left = HANDED_CHARACTERS;
    for event in said.iter().rev().take(HANDED_COMMENTS) {
        let who = match event.actor {
            tickets::Actor::Person => "the person",
            tickets::Actor::Agent => "the Assistant",
            tickets::Actor::App => "the app",
        };
        let moved =
            if event.action == "moved" { format!(", moving it to {}", event.to.map(|to| to.as_str()).unwrap_or_default()) } else { String::new() };
        let mut line = format!("- {who}{moved}, {}: {}", event.at, event.note.as_deref().unwrap_or_default());
        if !event.attachments.is_empty() {
            line += &format!(" [files: {}]", event.attachments.join(", "));
        }
        let length = line.chars().count();
        if length > left {
            if kept.is_empty() {
                kept.push(line.chars().take(left).collect());
                files.extend(event.attachments.iter().cloned());
            }
            break;
        }
        left -= length;
        kept.push(line);
        files.extend(event.attachments.iter().cloned());
    }
    if kept.is_empty() {
        return (String::new(), Vec::new());
    }
    kept.reverse();
    let text = format!("\nComments, oldest first (what the person wrote is what they ask of you now):\n{}", kept.join("\n"));
    (text, files)
}

/// A ticket in full, as the agent reads it.
#[cfg(not(target_arch = "wasm32"))]
fn summary(ticket: &Ticket) -> String {
    let mut out = format!("{} \"{}\" ({})", ticket.id, ticket.title, ticket.state.as_str());
    if !ticket.parts.is_empty() {
        let parts: Vec<String> = ticket.parts.iter().map(|part| format!("{} {}", part.kind, part.id)).collect();
        out += &format!("\nParts: {}", parts.join(", "));
    }
    if let Some(parent) = &ticket.parent {
        out += &format!("\nUnder: {parent}");
    }
    if !ticket.text.is_empty() {
        out += &format!("\n{}", ticket.text);
    }
    if !ticket.requirements.is_empty() {
        out += "\nRequirement lines:";
        for line in &ticket.requirements {
            out += &format!("\n- {line}");
        }
    }
    out
}

/// A stored layout choice (including an upgrade from a preview) is not a release opt-in.
pub(crate) fn enabled(app: &SolveApp) -> bool {
    crate::unreleased::shown(app) && app.preferences.part_tickets
}

/// The Tickets block of the system note, while part tickets are on (INT-1514's prompt study, its words):
/// the rules, which stay the same for the whole chat. `{DONE_RULE}` follows the project's setting
/// (`.intcad/tickets.toml`, `after_finished`). Off: none.
pub fn session_block(app: &mut SolveApp) -> Option<String> {
    if !enabled(app) {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let wait = root(app)
        .and_then(|root| intcad_project::project::ticket_settings(&root).ok())
        .is_some_and(|settings| settings.after_finished == intcad_project::project::AfterFinished::Wait);
    #[cfg(target_arch = "wasm32")]
    let wait = false;
    Some(TICKETS_BLOCK.replace("{DONE_RULE}", if wait { DONE_WAITS } else { DONE_AT_ONCE }))
}

/// `{DONE_RULE}` with the project's default: done at once.
pub const DONE_AT_ONCE: &str = "move it to done yourself.";
/// `{DONE_RULE}` when the project keeps a finished ticket waiting for the person.
pub const DONE_WAITS: &str = "move it to done; it then waits for the person's acceptance.";

/// The Tickets block, before `{DONE_RULE}` is filled.
pub const TICKETS_BLOCK: &str = r#"## Tickets
Tickets are this project's shared work list. You run them; the person reads them.
- A request with two or more pieces of work: first a goal, then one ticket per piece under it,
  in working order, with `waits` where one needs another. One piece: one ticket, no goal.
  A question, or a change finished within this reply: no ticket.
- Work them in order, one at a time: in_progress, build, measure, {DONE_RULE} Then take the next
  ready ticket in the same reply. Do not ask the person to confirm a ticket or to say "go on".
- A detail the request does not give: choose a reasonable value, write it on the ticket as an
  assumption, go on. This replaces "ask and wait" for ticket work. If a later ticket shows an
  earlier assumption of yours was wrong, open a change ticket for the earlier part and go on.
- A tool call refused or failed for a reason that is not about the requirements (the bridge
  refused it for now, a time-out, "not run"): make the same call again, at most twice, before
  you block anything.
- Stop only when two things the person wrote contradict each other, the part cannot be made as
  asked, or a tool call still fails after two retries: move that ticket to blocked, saying what
  you need (for a tool call, quote the tool's error); do every ticket that does not wait for it;
  list the blocked ones at the end.
- A ticket no longer needed: void it with the reason.
- While a goal is open, a change the person asks for becomes change tickets under it, in the
  current round. A new round starts only after the goal is closed.
- Write tickets in the person's language."#;

/// The first and last lines of the tickets' state a message carries: said to be the app's, not the
/// person's, and the answer's language named.
pub const STATE_OPENS: &str =
    "[Intcad ticket state, written by the app with this message. It replaces earlier ticket states in this chat. These are not the person's words.]";
pub const STATE_CLOSES: &str = "[The person's message follows. Answer in the language of that message.]";
/// The most characters the tickets' state takes (about 600 tokens).
pub const STATE_BUDGET: usize = 2400;
/// The most characters of the ticket in progress it carries; a cut line points at the ticket
/// itself, never at a tool name: a session may have been offered different ones.
#[cfg(not(target_arch = "wasm32"))]
const IN_PROGRESS_CHARS: usize = 1200;
/// The other tickets it names one by one, at most; more are counted by state.
#[cfg(not(target_arch = "wasm32"))]
const OTHERS_NAMED: usize = 10;
/// The characters of a title it keeps for another ticket, and of a goal's.
#[cfg(not(target_arch = "wasm32"))]
const TITLE_CHARS: usize = 40;
/// The goals it names, at most.
#[cfg(not(target_arch = "wasm32"))]
const GOALS_NAMED: usize = 5;

/// A title cut to `n` characters, with an ellipsis when cut.
#[cfg(not(target_arch = "wasm32"))]
fn cut(text: &str, n: usize) -> String {
    if text.chars().count() <= n { text.to_string() } else { format!("{}…", text.chars().take(n).collect::<String>()) }
}

/// The tickets' state every message carries while part tickets are on and the design is in a
/// project (INT-1514's prompt study): only the state, between two bracketed lines that say it is the
/// app's and which language to answer in, within [`STATE_BUDGET`]. The rules are the Tickets block
/// of the system note ([`session_block`]). Off, or outside a project: none.
pub fn note(app: &mut SolveApp) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = app;
        None
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !enabled(app) {
            return None;
        }
        let root = root(app)?;
        refresh(app);
        let goals = tickets::goals(&root).unwrap_or_default();
        let by = app.tickets.host.assistant();
        let mut state = state_note(&app.tickets.tickets, &goals, &by);
        if let Some(line) = bound_work_items_goal(app) {
            state = state.replacen(STATE_CLOSES, &format!("{line}\n{STATE_CLOSES}"), 1);
        }
        Some(state)
    }
}

/// The goal this chat is bound to, for the model's own context: its title, key and the id the
/// Work Items tools take, so a model never has to guess one from another tool's example.
#[cfg(not(target_arch = "wasm32"))]
fn bound_work_items_goal(app: &mut SolveApp) -> Option<String> {
    let goal = app.work_items_session.active_binding()?.goal().to_owned();
    let root = root(app)?;
    let found = intcad_project::work_items::WorkItems::open(&root).ok()?.load(&goal).ok()?;
    let item = found.item?;
    let key = item.key.as_deref().unwrap_or_default();
    let title = cut(&item.title, TITLE_CHARS);
    let named = if key.is_empty() { format!("\"{title}\"") } else { format!("{key} \"{title}\"") };
    let line = format!(
        "Work Items goal in hand: {named}, and the id the Work Items tools take is {goal}; it is this chat's bound goal."
    );
    // Only a session offered the Work Items catalog gets the lane's own rules: the controlled
    // design reads are refused there and the app measures through the Work Items gate.
    let chain = app.agent_chat.model_tools_offered().and_then(|tools| work_items_measured_chain(&tools));
    Some(match chain {
        Some(chain) => format!("{line} {chain}"),
        None => line,
    })
}

/// Model-only guidance for a goal-bound packaged Assistant session offered the Work Items catalog:
/// the controlled design reads are refused on this lane, and the app measures through the gate.
/// Tool names come from the offered catalog, never a second hard-coded list.
#[cfg(not(target_arch = "wasm32"))]
fn work_items_measured_chain(tools: &[String]) -> Option<String> {
    // The packaged lane's exact spelling of a catalog name, so `execute` never picks another
    // tool that merely ends in `_execute`.
    let find = |bare: &str| {
        let name = format!("{}_{bare}", crate::agent_chat::acp::BRIDGE_NAME);
        tools.iter().find(|offered| **offered == name).cloned()
    };
    let measure = find("measure")?;
    let inspect = find("inspect_design")?;
    let execute = find("execute")?;
    // INT-1651: a charged session is no longer offered `batch`; the rules name it only when it is.
    let checked = match find("batch") {
        Some(batch) => format!("`{execute}`/`{batch}`"),
        None => format!("`{execute}`"),
    };
    let set_parameter = find("set_parameter")?;
    let save = find("work_item_save")?;
    let integrate = find("work_item_integrate")?;
    let publish = find("work_item_integrate_publish")?;
    let gate = find("work_item_gate")?;
    let check = find("work_item_check")?;
    Some(format!(
        "Work Items turn: `{measure}`, `{inspect}` and `expect` on {checked} are not available here — do not call or retry them. Read sizes with `{execute}` `parameters.list` and change geometry with `{set_parameter}` (or `parameters.change` / timeline edits) in your own contribution copy. After editing, call `{save}` with `{{}}`. Then for the copy → ticket: `{integrate}` with `{{\"item\":\"<ticket>\"}}`, then `{publish}` with `{{}}`. Then for ticket → goal: `{integrate}` with `{{\"item\":\"<ticket>\"}}`, then `{publish}` with `{{}}`. Then call `{integrate}` with `{{}}` for the goal review, and `{gate}` with `{{}}`: it returns the app's verdict for each requirement (pass or not yet, measured by the app) and any open decisions, not measured numbers — compute expected sizes from the parameters you set. A verdict of `uncovered` comes with a `reason`, and no tool call changes it — do not call `{check}`, edit links or repeat the chain for it. If the reason says the requirement has no measurable limit, the person checks it themselves. Any other reason means the app could not measure this design for that limit: stop and tell the person which requirement the app could not measure and that they need to change it or decide about it, and do not say the goal is ready for review. Repeat the chain only while a requirement the app measures is not yet met. You cannot confirm requirements, accept or deliver: only when `current` is true, `openDecisions` and `unintegratedTickets` are both empty, and every requirement is `pass`, `waived`, `pending`, or `uncovered` for having no measurable limit, stop and tell the person the goal is ready for review, naming the requirements they must check themselves. Any other verdict (`miss`, `not_in_candidate`, `missing_task_branch`) is not ready."
    ))
}

/// [`note`] for these tickets and goals, seen by the Assistant `by`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn state_note(all: &[Ticket], goals: &[tickets::Goal], by: &Who) -> String {
    let live: Vec<&Ticket> = all.iter().filter(|t| !t.deleted).collect();
    let mut lines: Vec<String> = vec![STATE_OPENS.to_string()];
    let shown_goals: Vec<&tickets::Goal> =
        goals.iter().filter(|g| matches!(g.state, tickets::GoalState::Open | tickets::GoalState::Blocked)).collect();
    if live.is_empty() && shown_goals.is_empty() {
        lines.push("This project has no tickets yet.".into());
        lines.push(STATE_CLOSES.into());
        return lines.join("\n");
    }
    for goal in shown_goals.iter().take(GOALS_NAMED) {
        let progress = tickets::progress(&goal.id, all);
        let round = goal.rounds.last().map_or(1, |round| round.number);
        let mut line =
            format!("Goal {} \"{}\", round {round}: {} of {} tickets done.", goal.id, cut(&goal.title, TITLE_CHARS), progress.done, progress.total);
        if let Some(why) = &goal.blocked {
            line += &format!(" Blocked: {}", cut(why, 80));
        }
        lines.push(line);
    }
    if shown_goals.len() > GOALS_NAMED {
        lines.push(format!("And {} more open goals.", shown_goals.len() - GOALS_NAMED));
    }
    let working = live.iter().copied().find(|t| t.state == TicketState::InProgress && t.worker == Some(tickets::Worker::Assistant));
    match working {
        Some(ticket) => {
            let full = format!("In progress with you: {}", summary(ticket));
            let mut line = cut(&full, IN_PROGRESS_CHARS);
            if full.chars().count() > IN_PROGRESS_CHARS {
                line += " (cut: open the ticket for the rest)";
            }
            lines.push(line);
        }
        None => lines.push("In progress with you: none.".into()),
    }
    let next = tickets::next_ready(all, by, working.and_then(|t| t.goal.as_deref()));
    let blocked: Vec<&str> = live.iter().filter(|t| t.state == TicketState::Blocked).map(|t| t.id.as_str()).collect();
    lines.push(format!(
        "Ready next: {}. Blocked: {}.",
        next.map_or("none".to_string(), |t| t.id.clone()),
        if blocked.is_empty() { "none".to_string() } else { blocked.join(", ") }
    ));
    let others: Vec<&Ticket> = live.iter().copied().filter(|t| working.is_none_or(|w| w.id != t.id)).collect();
    if !others.is_empty() && others.len() <= OTHERS_NAMED {
        let named: Vec<String> = others.iter().map(|t| format!("{} \"{}\" {}", t.id, cut(&t.title, TITLE_CHARS), t.state.as_str())).collect();
        lines.push(format!("Other tickets: {}.", named.join("; ")));
    } else if !others.is_empty() {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for t in &others {
            match counts.iter_mut().find(|(state, _)| *state == t.state.as_str()) {
                Some((_, n)) => *n += 1,
                None => counts.push((t.state.as_str(), 1)),
            }
        }
        let counted: Vec<String> = counts.iter().map(|(state, n)| format!("{n} {state}")).collect();
        lines.push(format!("Other tickets: {}.", counted.join(", ")));
    }
    lines.push(STATE_CLOSES.into());
    let text = lines.join("\n");
    if text.chars().count() <= STATE_BUDGET {
        return text;
    }
    // A hostile folder (long goal reasons, many goals) still keeps the budget and both frames.
    let room = STATE_BUDGET.saturating_sub(STATE_CLOSES.chars().count() + 1);
    format!("{}\n{STATE_CLOSES}", text.chars().take(room).collect::<String>())
}

/// Hand every open ticket of the project to the Assistant, one after another (全部交给助手): one
/// message, in the app's language, that it works them in order (INT-1514's prompt study).
#[cfg(not(target_arch = "wasm32"))]
pub fn run_all(app: &mut SolveApp, ctx: &egui::Context) {
    ask_assistant(app, ctx, tr("ui.tickets_run_all_message").to_string());
}

/// The person asks for a change to a closed goal: a message that opens its next round with their
/// words and has the Assistant make the change tickets under it and work them.
#[cfg(not(target_arch = "wasm32"))]
pub fn start_round(app: &mut SolveApp, ctx: &egui::Context, goal: &str, words: &str) {
    let Some(root) = root(app) else { return };
    let next = match tickets::load_goal(&root, goal) {
        Ok(found) => found.rounds.last().map_or(1, |round| round.number).saturating_add(1),
        Err(error) => {
            app.tickets.error = Some(error.to_string());
            return;
        }
    };
    let text = trf("ui.tickets_round_message", &[("n", &next.to_string()), ("id", goal), ("words", words.trim())]);
    ask_assistant(app, ctx, text);
}

/// Hand the Assistant a message in the person's voice. What the chat words on the way into what
/// it keeps goes to a web view as well: reading order (#122). Its refusal, which the Tickets page
/// shows, and its notices are phrases, worded where they are shown.
#[cfg(not(target_arch = "wasm32"))]
fn send(app: &mut SolveApp, ctx: &egui::Context, text: String) -> Result<(), crate::i18n::Phrase> {
    let _words = crate::i18n::reading_order();
    crate::agent_chat::send_with(app, ctx, text, None)
}

/// Send the Assistant a message for the person, when an agent is connected.
#[cfg(not(target_arch = "wasm32"))]
fn ask_assistant(app: &mut SolveApp, ctx: &egui::Context, text: String) {
    if !connected(app) {
        app.tickets.error = Some(tr("ui.tickets_why_offline").to_string());
        app.tickets.refusal = Some(serde_json::json!({ "kind": "offline" }));
        return;
    }
    if let Err(reason) = send(app, ctx, text)
        && !reason.is_empty()
    {
        app.tickets.error = Some(reason.reading());
    }
}

/// `tickets` of `ui.agent_chat` on the control channel, for the two buttons the page does not have
/// yet: `{"run_all": true}` or `{"round": {"goal": "G-1", "words": "…"}}`. (Start and the draft
/// from requirements.md are the page's own `ticket_start` and `ticket_ask_draft`.)
#[cfg(not(target_arch = "wasm32"))]
pub fn control(app: &mut SolveApp, ctx: &egui::Context, p: &serde_json::Value) -> Result<(), String> {
    if !enabled(app) { return Err("Tickets are not enabled".into()); }
    use serde_json::Value;
    let _language = crate::i18n::scope(&app.preferences.language);
    app.tickets.error = None;
    if p.get("run_all").and_then(Value::as_bool) == Some(true) {
        run_all(app, ctx);
    } else if let Some(round) = p.get("round") {
        let goal = round.get("goal").and_then(Value::as_str).ok_or("tickets: round needs goal")?;
        let words = round.get("words").and_then(Value::as_str).filter(|w| !w.trim().is_empty()).ok_or("tickets: round needs the person's words")?;
        start_round(app, ctx, goal, words);
    } else {
        return Err("tickets: run_all or round".into());
    }
    app.tickets.error.take().map_or(Ok(()), Err)
}

/// What the host tells the ticket commands, each frame: whether part tickets are on, the signed-in
/// account (its id, which records keep for counting, and a name for people: login gives only the
/// id today, `signed_in_view` in `apps/solidcraft/src/account.rs`, so the computer user's name),
/// the plan (Free until login says which: INT-1505), and the user's projects whose tickets count
/// with this one's (the recent designs' projects and the open one's). With no account port
/// installed (the browser, tests) the account stays as the host set it.
pub fn pass_host(app: &mut SolveApp) {
    app.tickets.host.enabled = enabled(app);
    tickets::note_switch(app.tickets.host.enabled);
    if app.account.is_installed() {
        let view = app.account.view();
        app.tickets.host.account = view
            .account_label
            .as_deref()
            .map(str::trim)
            .filter(|label| view.signed_in && !label.is_empty())
            .map(|label| tickets::Person { account: label.to_string(), name: computer_user_name().unwrap_or_default() });
    }
    app.tickets.host.limit.plan = tickets::Plan::Free;
    if !app.tickets.host.enabled { return; }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let open = root(app);
        if app.tickets.recent_seen.as_ref() != Some(&(app.home.recent.clone(), open.clone())) {
            let mut projects: Vec<PathBuf> = Vec::new();
            for path in &app.home.recent {
                if let Some(project) = intcad_project::project::Project::locate(std::path::Path::new(path))
                    && !projects.contains(&project)
                {
                    projects.push(project);
                }
            }
            if let Some(open) = &open
                && !projects.contains(open)
            {
                projects.push(open.clone());
            }
            app.tickets.projects = projects;
            app.tickets.recent_seen = Some((app.home.recent.clone(), open));
        }
        app.tickets.host.limit.projects.clone_from(&app.tickets.projects);
    }
}

/// The signed-in account id the host records as an actor, when the host is enabled and the id is
/// not empty. Both `workItemsSelfActor.human` and every notice's actor come from here, so the
/// page's exact self comparison cannot drift from what the host writes.
pub(crate) fn self_account(state: &State) -> Option<&str> {
    state.host.account.as_ref().filter(|_| state.host.enabled)
        .map(|person| person.account.as_str()).filter(|account| !account.is_empty())
}

/// The agent the host records Work Items as, when an agent rather than the person acts. Set by
/// native host composition; no page message, control method or tool parameter names it.
#[cfg(not(target_arch = "wasm32"))]
pub fn set_host_agent(app: &mut SolveApp, agent: Option<&str>) {
    app.tickets.host.agent = agent.map(str::to_owned);
}

/// Host tests: the value [`computer_user_name`] returns on this thread, so a fixture can set an
/// account id and a different display name without depending on the machine's user record.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
thread_local! {
    static TEST_COMPUTER_USER_NAME: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Host tests: set or clear the display name [`computer_user_name`] returns on this thread.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_set_computer_user_name(name: Option<&str>) {
    TEST_COMPUTER_USER_NAME.with(|slot| *slot.borrow_mut() = name.map(str::to_owned));
}

/// Host tests: the computer user name the host would already be using for people.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_computer_user_name() -> Option<String> {
    computer_user_name()
}

/// The computer user's full name, read once: the account record's full name on macOS (the source
/// `NSFullUserName` reads) and Linux (its first field), else the login name; the login name on
/// Windows (its full name is not read yet). None in the browser.
pub(crate) fn computer_user_name() -> Option<String> {
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    if let Some(name) = TEST_COMPUTER_USER_NAME.with(|slot| slot.borrow().clone()) {
        return Some(name);
    }
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        #[cfg(unix)]
        let name = nix::unistd::User::from_uid(nix::unistd::Uid::current()).ok().flatten().map(|user| {
            let gecos = user.gecos.to_string_lossy();
            let full = gecos.split(',').next().unwrap_or_default().trim();
            if full.is_empty() { user.name } else { full.to_string() }
        });
        #[cfg(windows)]
        let name = std::env::var("USERNAME").ok();
        #[cfg(not(any(unix, windows)))]
        let name: Option<String> = None;
        name.map(|name| name.trim().to_string()).filter(|name| !name.is_empty())
    })
    .clone()
}

/// The message starts a turn of the Assistant: the design as it is now is what a ticket finished
/// in this turn is compared with, when the ticket was not seen starting.
pub fn turn_started(app: &mut SolveApp) {
    app.tickets.turn_bodies = Some(app.session.model.state());
}

/// The parts that differ between two evaluations: each body made or changed since `before` (a
/// body of a placed component as that component), by name, each once.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn changed_parts(
    before: &solidcraft_engine::doc::ModelState,
    now: &solidcraft_engine::doc::ModelState,
    doc: &solidcraft_engine::doc::Document,
) -> Vec<tickets::Part> {
    let mut out: Vec<tickets::Part> = Vec::new();
    for body in &now.bodies {
        if before.bodies.iter().any(|old| old.name == body.name && old.body.same_shape(&body.body)) {
            continue;
        }
        let component = doc.model_body_component(body);
        let part = match doc.components.iter().find(|c| c.id == component && component != 0) {
            Some(component) => tickets::Part { kind: "component".into(), id: component.name.clone() },
            None => tickets::Part { kind: "body".into(), id: body.name.clone() },
        };
        if !part.id.is_empty() && !out.contains(&part) {
            out.push(part);
        }
    }
    out
}

/// After a read of the store, what the app does about the moves it saw (not on the first read of a
/// project): a ticket the Assistant takes up has the design noted; a ticket the Assistant finished
/// gets the parts its work changed and the design file recorded ([`tickets::record_parts`]); and a
/// ticket that reached done has the design saved when it has a file.
#[cfg(not(target_arch = "wasm32"))]
fn follow_moves(app: &mut SolveApp, root: &std::path::Path, writer: &crate::account::RecordWriter) {
    let now: Vec<(String, TicketState, bool)> =
        app.tickets.tickets.iter().filter(|t| !t.deleted).map(|t| (t.id.clone(), t.state, t.worker == Some(tickets::Worker::Assistant))).collect();
    let Some(before) = app.tickets.last_states.replace(now.clone()) else { return };
    let was = |id: &str| before.iter().find(|(known, _, _)| known == id).map(|(_, state, assistant)| (*state, *assistant));
    let mut closed = false;
    for (id, state, assistant) in &now {
        let earlier = was(id);
        if *state == TicketState::InProgress && *assistant && earlier != Some((TicketState::InProgress, true)) {
            let design = app.session.model.state();
            app.tickets.started_bodies.insert(id.clone(), design);
        }
        let finished = matches!(state, TicketState::Done | TicketState::Waiting) && earlier == Some((TicketState::InProgress, true));
        if finished {
            let base = app.tickets.started_bodies.remove(id).or_else(|| app.tickets.turn_bodies.clone());
            if let Some(base) = base {
                let parts = changed_parts(&base, &app.session.model.state(), &app.session.doc);
                let design = app.session.path.as_deref().and_then(|path| tickets::relative_design(root, std::path::Path::new(path)));
                if !writer.may_start() {
                    page_sign_in_refusal(app);
                } else if let Err(error) = tickets::record_parts(root, id, &parts, design.as_deref()) {
                    log::warn!("the parts {id} changed were not recorded: {error}");
                }
            }
        }
        closed |= *state == TicketState::Done && earlier.is_some_and(|(was, _)| was != TicketState::Done);
    }
    if closed {
        save_on_close(app, writer.clone());
    }
}

/// A ticket reached done: the design is saved when it has a file and unsaved changes, unless it is
/// read-only or changed on disk since it was opened (then the person decides, as for any save).
#[cfg(not(target_arch = "wasm32"))]
fn save_on_close(app: &mut SolveApp, writer: crate::account::RecordWriter) {
    if app.session.path.is_none() || !app.session.is_dirty() || app.session.read_only || app.session.disk_changed() {
        return;
    }
    crate::save_job::start_for_ticket_closure(app, writer);
}

/// A goal's round closed with no picture: the app takes one of the whole design, once per round.
#[cfg(not(target_arch = "wasm32"))]
fn attach_round_pictures(app: &mut SolveApp, writer: &crate::account::RecordWriter, mut picture: impl FnMut(&mut SolveApp) -> Result<Vec<u8>, String>) {
    let Some(root) = root(app) else { return };
    refresh(app);
    for goal in app.tickets.rounds_wanted.clone() {
        if app.tickets.round_pictures_tried.contains(&goal) {
            continue;
        }
        let Some(captured) = capture_for_writer(app, writer, &mut picture) else { return };
        app.tickets.round_pictures_tried.insert(goal.clone());
        match captured.and_then(|png| tickets::attach_round_picture(&root, &goal, &png).map_err(|error| error.to_string())) {
            Ok(_) => refresh(app),
            Err(error) => log::warn!("the picture of {goal}'s round was not taken: {error}"),
        }
    }
}

/// Whether a design edit is still being applied, queued or open in a dialog. Its in-memory
/// change may not have reached `Session::is_dirty` yet, so a delivery that reloads the design
/// would lose it. Conservative on purpose: a pending command or an open feature dialog counts.
#[cfg(not(target_arch = "wasm32"))]
fn edit_in_flight(app: &SolveApp) -> bool {
    // A dialog counts only when it is bound to the active design and can change it. Pickers
    // (chat context), export and view-only dialogs do not.
    let dialog_edits_design = |dialog: &crate::dialogs::Dialog| !matches!(
        dialog.kind,
        crate::dialogs::Kind::ChatContext
            | crate::dialogs::Kind::SaveMesh(_)
            | crate::dialogs::Kind::ViewNavigator(_)
            | crate::dialogs::Kind::ViewDxf { .. }
    );
    app.applying.is_some()
        || app.editing_state.is_some()
        || app.pending_feature_edit.is_some()
        || app.dialog.as_ref().is_some_and(dialog_edits_design)
        || app.params.is_some()
        || app.design_properties.is_some()
        || app.start_after_roll.is_some()
        || app.deferred.is_some()
        || !app.deferred_queue.is_empty()
        || app.delete_check.is_some()
}

/// The active design's path relative to `root`, or its display name for an unsaved design.
#[cfg(not(target_arch = "wasm32"))]
fn editing_file(app: &SolveApp, root: &std::path::Path) -> Option<String> {
    match app.session.path.as_deref() {
        Some(path) => intcad_project::path::relative_within(std::path::Path::new(path), root)
            .map(|relative| relative.display().to_string()),
        None => Some(app.session.doc.name.clone()),
    }
}

/// Why a checked-out delivery, undo or restore must wait: a save or load is writing, an edit is
/// still being applied or queued, or an open design in that checkout has unsaved edits. The
/// caller turns this into its normal refusal; confirmation routes call it again just before
/// publishing so an edit that began after the review opened still stops the write.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub(crate) fn session_update_blocker(app: &SolveApp, root: &std::path::Path, target: &str) -> Option<String> {
    session_update_blocker_error(app, root, target).map(|error| error.details().to_string())
}

/// The typed form of the same guard, so the page can show a closed-set summary that names one
/// design file where the guard already knows it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn session_update_blocker_error(
    app: &SolveApp,
    root: &std::path::Path,
    target: &str,
) -> Option<intcad_project::work_items::PageError> {
    use intcad_project::work_items::{PageError, RefusalReason};
    // One root-pinned command under a one-second deadline. A failed read is not evidence that
    // the target is unrelated; detached or unborn HEAD is.
    let current = match intcad_project::work_items::Git::checkout_symbolic_ref(root) {
        Ok(Some(current)) => current,
        Ok(None) => return None,
        Err(error) => return Some(PageError::of_git_read(&error)),
    };
    if current != target {
        return None;
    }
    if crate::save_job::save_in_progress_within(app, root)
        || crate::save_job::record_busy(app)
        || app.file_load.busy_paths().any(|path| {
            intcad_project::path::relative_within(std::path::Path::new(path), root).is_some()
        })
    {
        return Some(PageError::refused(RefusalReason::WaitForSave, trf("ui.work_items_session_busy", &[])));
    }
    if edit_in_flight(app)
        && let Some(path) = editing_file(app, root)
    {
        let path = path.to_string();
        let detail = trf("ui.work_items_session_editing", &[("path", &format!("\u{2068}{path}\u{2069}"))]);
        return Some(PageError::refused_file(RefusalReason::FinishEditing, &path, detail));
    }
    for session in crate::documents::open_sessions(app) {
        let Some(path) = session.path.as_deref() else { continue };
        let Some(relative) = intcad_project::path::relative_within(std::path::Path::new(path), root) else { continue };
        if session.is_dirty() {
            let path = relative.display().to_string();
            let detail = trf("ui.work_items_session_dirty", &[("path", &format!("\u{2068}{path}\u{2069}"))]);
            return Some(PageError::refused_file(RefusalReason::SaveOrDiscardChanges, &path, detail));
        }
    }
    None
}

/// Clear the neutral reload state once the automatic attempt brought the design back itself.
#[cfg(not(target_arch = "wasm32"))]
fn clear_reload_retry_status(app: &mut SolveApp) {
    if app.status.as_ref().is_some_and(|(text, _, _)| text == &trf("ui.work_items_reload_retrying", &[])) {
        app.status = None;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn reload_after_delivery_entry(app: &mut SolveApp, root: &std::path::Path, entry: &mut PendingReload) {
    let edit_pending = edit_in_flight(app);
    let editing = app.session.path.clone();
    let open: Vec<(String, bool, u64)> = crate::documents::open_sessions(app)
        .into_iter()
        .filter_map(|session| session.path.clone().map(|path| {
            let pending_edit = edit_pending && editing.as_deref()
                .is_some_and(|editing| crate::documents::same_path(editing, &path));
            (path, session.is_dirty() || pending_edit, session.uid)
        }))
        .collect();
    let mut still_open = std::collections::BTreeSet::new();
    for (path, dirty, uid) in open {
        if intcad_project::path::relative_within(std::path::Path::new(&path), root).is_none() {
            continue;
        }
        still_open.insert(path.clone());
        if crate::file_tree::reload_kept(app, &path)
            || crate::file_tree::reload_queued(app, &path)
            || app.file_load.busy_paths().any(|busy| crate::documents::same_path(busy, &path))
        {
            continue;
        }
        // A read that began before install 2 can only produce the previous file. When it has
        // finished, force exactly one reload even if its uid differs from the old admission.
        let stale = entry.stale.iter().any(|stale| crate::documents::same_path(stale, &path));
        if stale {
            entry.stale.retain(|stale| !crate::documents::same_path(stale, &path));
            entry.sessions.insert(path.clone(), uid);
        }
        if !stale {
            // Only the session admitted with this install needs a reload. A clean sibling that
            // already got its new uid must not be closed and reopened on every tick.
            if entry.sessions.get(&path).is_some_and(|admitted| *admitted != uid) {
                // A failed automatic attempt that reopened the design is settled here; its
                // neutral retrying state must not outlive the successful result.
                if entry.attempted.remove(&path) {
                    clear_reload_retry_status(app);
                }
                continue;
            }
            if entry.sessions.get(&path).is_none() {
                // Opened after the install: it already read the installed bytes.
                continue;
            }
        }
        if std::path::Path::new(&path).is_file() {
            crate::file_tree::reload(app, &path, dirty);
        } else if dirty {
            crate::file_tree::reload_removed(app, &path, true);
        } else {
            crate::documents::close_paths(app, std::slice::from_ref(&path));
        }
    }
    // A tab the reload closed disappeared. If the person did not close it, try once to reopen
    // the installed file; a second failure keeps the guard and asks for an explicit reopen.
    for path in entry.paths.clone() {
        let full = if std::path::Path::new(&path).is_absolute() {
            path.clone()
        } else {
            root.join(&path).to_string_lossy().into_owned()
        };
        // A pre-install read is still producing the previous file: do not retire its stale mark
        // yet, or its late result could pass for install 2. Wait for the read to finish.
        if app.file_load.busy_paths().any(|busy| crate::documents::same_path(busy, &full)) {
            continue;
        }
        // Recovery supplies paths relative to the admitted checkout, while sessions are keyed
        // by their absolute open path.
        let stale = entry.stale.iter().any(|stale| crate::documents::same_path(stale, &full));
        if stale {
            entry.stale.retain(|stale| !crate::documents::same_path(stale, &full));
            if !std::path::Path::new(&full).is_file() {
                // The install removed this design; there is no stale model left to reopen.
                entry.sessions.remove(&full);
                continue;
            }
            // Sentinel uid: settlement waits until the reopened session has a different uid.
            entry.sessions.entry(full.clone()).or_insert(u64::MAX);
        }
        let admitted = entry.sessions.keys().any(|open| crate::documents::same_path(open, &full));
        let explicitly_closed = crate::file_tree::reload_was_closed(app, &full)
            && !crate::file_tree::reload_was_automatic(app, &full);
        if explicitly_closed {
            continue;
        }
        if crate::file_tree::reload_was_automatic(app, &full) {
            crate::file_tree::clear_automatic_close(app, &full);
        }
        if !admitted
            || still_open.iter().any(|open| crate::documents::same_path(open, &full))
            || crate::file_tree::reload_kept(app, &full)
            || crate::file_tree::reload_queued(app, &full)
            || app.file_load.busy_paths().any(|busy| crate::documents::same_path(busy, &full))
            || !std::path::Path::new(&full).is_file()
        {
            continue;
        }
        if entry.attempted.contains(&path) {
            // The one automatic reopen failed too: only now ask the person to reopen by hand,
            // once, while the guard stays until they do.
            if entry.reported.insert(path.clone()) {
                app.set_status(trf("ui.work_items_reload_failed", &[]), true);
            }
            continue;
        }
        entry.attempted.insert(path.clone());
        app.set_status(trf("ui.work_items_reload_retrying", &[]), false);
        crate::file_load::begin(app, &full, false);
    }
    // A read that ended without an admitted session cannot be the previous bytes of a design
    // this install has to reload. Keeping its mark would pin the guard and block every save.
    entry.stale.retain(|stale| {
        entry.sessions.keys().any(|open| crate::documents::same_path(open, stale))
            || app.file_load.busy_paths().any(|busy| crate::documents::same_path(busy, stale))
    });
}

/// Run the production pending-reload pump for the current checkout.
#[cfg(not(target_arch = "wasm32"))]
fn pump_current_pending_reload(app: &mut SolveApp) {
    if app.tickets.pending_reloads.is_empty() {
        return;
    }
    let key = match root(app) {
        Some(_) => work_items_record::readable_checkout(app).and_then(|checkout| {
            app.tickets.pending_reloads.keys().find(|path| checkout.matches_path_spelling(path)).cloned()
        }),
        // With no open design, a single pending checkout can still finish its one automatic
        // reopen; several roots wait for an explicit choice to avoid opening another project.
        None if app.tickets.pending_reloads.len() == 1 => app.tickets.pending_reloads.keys().next().cloned(),
        None => None,
    };
    let Some(key) = key else { return };
    if work_items_record::unverified_reload_root(app, &key) {
        return;
    }
    if let Some(mut entry) = app.tickets.pending_reloads.get(&key).cloned() {
        reload_after_delivery_entry(app, &key, &mut entry);
        if let Some(current) = app.tickets.pending_reloads.get_mut(&key) {
            current.attempted = entry.attempted;
            current.reported = entry.reported;
            current.sessions = entry.sessions;
            current.stale = entry.stale;
        }
    }
    settle_pending_reloads(app);
}

/// Whether every open design in `root` already reflects the installed bytes, or its person
/// explicitly kept their edits. A reload prompt, a load in flight or a differing file keeps it.
#[cfg(not(target_arch = "wasm32"))]
fn reload_settled_for_root(app: &SolveApp, root: &std::path::Path, entry: &PendingReload) -> bool {
    if !entry.stale.is_empty() {
        return false;
    }
    if app.file_load.busy_paths().any(|busy| {
        intcad_project::path::relative_within(std::path::Path::new(busy), root).is_some()
    }) {
        return false;
    }
    let open: BTreeMap<String, u64> = crate::documents::open_sessions(app).into_iter()
        .filter_map(|session| {
            let path = session.path.clone()?;
            intcad_project::path::relative_within(std::path::Path::new(&path), root)
                .map(|_| (path, session.uid))
        })
        .collect();
    for (path, admitted_uid) in &entry.sessions {
        if crate::file_tree::reload_kept(app, path) {
            continue;
        }
        match open.get(path) {
            // An admitted session that is still open is only settled by its reload (a new
            // session) or the person's explicit Keep.
            Some(uid) if uid == admitted_uid => return false,
            Some(_) => {}
            // A close the person chose can only excuse a tab that is absent. It never excuses
            // the stale model of a design that is still open.
            None if crate::file_tree::reload_was_closed(app, path)
                && !crate::file_tree::reload_was_automatic(app, path) => {}
            // Absence is not success: a reload that closed the tab and failed stays guarded
            // until the person explicitly closes or reopens the design.
            None => return false,
        }
    }
    true
}

/// Drop pending reloads that no longer guard a stale open design. A checkout with no open design
/// needs no reload, and a kept dirty design was a person's explicit decision.
#[cfg(not(target_arch = "wasm32"))]
fn settle_pending_reloads(app: &mut SolveApp) {
    let roots: Vec<(PathBuf, PendingReload)> = app.tickets.pending_reloads.iter()
        .map(|(root, entry)| (root.clone(), PendingReload {
            paths: entry.paths.clone(), sessions: entry.sessions.clone(),
            attempted: entry.attempted.clone(), reported: entry.reported.clone(),
            stale: entry.stale.clone(),
        }))
        .collect();
    for (root, entry) in roots {
        if !work_items_record::unverified_reload_root(app, &root) && reload_settled_for_root(app, &root, &entry) {
            app.tickets.pending_reloads.remove(&root);
        }
    }
}

/// Queue the same guarded reload for the host tests (for the active checkout).
#[cfg(feature = "test-support")]
pub fn test_reload_after_delivery(app: &mut SolveApp, paths: &[String]) {
    if let Some(root) = root(app) {
        let key = canonical_root(&root);
        if let Some(entry) = app.tickets.pending_reloads.get_mut(&key) {
            // A repeated test call describes the same install, not a new admission.
            for path in paths {
                if !entry.paths.contains(path) {
                    entry.paths.push(path.clone());
                }
            }
        } else {
            queue_reload_paths(app, &root, paths.to_vec());
        }
        pump_current_pending_reload(app);
    }
}

#[cfg(feature = "test-support")]
pub fn test_reload_queue(app: &SolveApp) -> Vec<(String, bool)> {
    crate::file_tree::reload_queue(app).into_iter().map(|request| (request.path, request.missing)).collect()
}

#[cfg(feature = "test-support")]
pub fn test_answer_reload(app: &mut SolveApp, discard: bool) {
    crate::file_tree::answer_reload(app, discard);
}

/// Whether the person's explicit-close marker is set for this design, for host tests.
#[cfg(feature = "test-support")]
pub fn test_reload_closed(app: &SolveApp, path: &str) -> bool {
    crate::file_tree::reload_was_closed(app, path)
}

/// Leave the same explicit-close marker a tab close does, without closing the tab, for host
/// tests of the settle rule.
#[cfg(feature = "test-support")]
pub fn test_mark_reload_closed(app: &mut SolveApp, path: &str) {
    app.file_tree.reload_closed.insert(path.to_string());
}

#[cfg(feature = "test-support")]
pub fn test_discard_reload_modal(app: &mut SolveApp) {
    app.file_tree.modal = Some(crate::file_tree::Modal::DiscardReload);
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_session_update_blocker(app: &SolveApp, root: &std::path::Path, target: &str) -> Option<String> {
    session_update_blocker(app, root, target)
}

/// Run the checkout probe and report its Git spawns, for a host test of the owner budget.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_checkout_probe_spawns(app: &SolveApp, root: &std::path::Path, target: &str) -> (Option<String>, usize) {
    intcad_project::work_items::test_reset_git_spawn_count();
    let blocker = session_update_blocker(app, root, target);
    (blocker, intcad_project::work_items::test_git_spawn_count())
}

/// Open a design path through the Files panel, for a host test of reload recovery.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_open_design(app: &mut SolveApp, path: &std::path::Path) {
    crate::file_tree::open_path(app, path);
}

/// Whether a design path is under a running owner or pending reload, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_edit_blocked_path(app: &SolveApp, path: &std::path::Path) -> bool {
    work_items_edit_blocked_path(app, path)
}

/// Hold the next real file load after its worker starts, for a mixed-root queue test.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_hold_next_file_load(
    app: &mut SolveApp,
) -> (
    std::sync::mpsc::Receiver<std::thread::ThreadId>,
    std::sync::mpsc::Sender<()>,
) {
    let (started_tx, started) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    app.file_load.worker_gate = Some((started_tx, release_rx));
    (started, release)
}

/// Hold the next real file load after its worker computes the result, before the window gets it.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_hold_next_file_load_result(
    app: &mut SolveApp,
) -> (
    std::sync::mpsc::Receiver<std::thread::ThreadId>,
    std::sync::mpsc::Sender<()>,
) {
    let (computed_tx, computed) = std::sync::mpsc::channel();
    let (release, release_rx) = std::sync::mpsc::channel();
    app.file_load.result_gate = Some((computed_tx, release_rx));
    (computed, release)
}

/// Whether the save gate would refuse this command, for host tests.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_save_blocked(app: &SolveApp, command: &str, params: &serde_json::Value) -> bool {
    work_items_save_blocked(app, command, params)
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_reload_modal_open(app: &SolveApp) -> bool {
    matches!(app.file_tree.modal, Some(crate::file_tree::Modal::DiscardReload))
}

#[cfg(feature = "test-support")]
pub fn test_clear_file_tree_modal(app: &mut SolveApp) {
    app.file_tree.modal = None;
}

#[cfg(feature = "test-support")]
pub fn test_pending_recovery(app: &mut SolveApp, outcomes: Vec<intcad_project::work_items::Recovery>) {
    app.tickets.work_items_record.test_recovery = Some(outcomes);
    work_items_record::read_again(app);
}

#[cfg(feature = "test-support")]
pub fn test_recovery_pending(app: &SolveApp) -> bool {
    app.tickets.work_items_record.test_recovery.is_some()
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_write_recovery_admitted(app: &SolveApp) -> bool {
    work_items_record::test_write_recovery_admitted(app)
}

#[cfg(feature = "test-support")]
pub fn test_set_file_tree_root(app: &mut SolveApp, root: Option<std::path::PathBuf>) {
    app.file_tree.set_root(root);
}

#[cfg(feature = "test-support")]
pub fn test_file_load_busy(app: &mut SolveApp, path: Option<&str>) {
    app.file_load.test_busy_path = path.map(str::to_string);
}

#[cfg(feature = "test-support")]
pub fn test_web_placements_at(app: &mut SolveApp, ctx: &egui::Context, assistant: egui::Rect, tickets: egui::Rect) -> (Option<egui::Rect>, Option<egui::Rect>) {
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("test-web"));
    app.agent_chat.web_place = Some((assistant, layer));
    app.tickets.web_place = Some((tickets, layer));
    (crate::agent_chat::web::placement(app, ctx), placement(app, ctx))
}

#[cfg(feature = "test-support")]
pub fn test_web_placements(app: &mut SolveApp, ctx: &egui::Context) -> (Option<egui::Rect>, Option<egui::Rect>) {
    let rect = ctx.content_rect();
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("test-web"));
    app.agent_chat.web_place = Some((rect, layer));
    app.tickets.web_place = Some((rect, layer));
    (crate::agent_chat::web::placement(app, ctx), placement(app, ctx))
}

#[cfg(feature = "test-support")]
pub fn test_age_recovery_wait(app: &mut SolveApp) {
    work_items_record::test_age_recovery_wait(app);
}

#[cfg(feature = "test-support")]
pub fn test_recovery_page(app: &SolveApp) -> serde_json::Value {
    work_items_record::page(app)
}

#[cfg(feature = "test-support")]
pub fn test_apply_recovery(app: &mut SolveApp, outcomes: Vec<intcad_project::work_items::Recovery>) {
    let (notice, paths) = work_items_record::apply_recovery(&mut app.tickets.work_items_record, outcomes);
    app.tickets.work_items_record.recovered = notice;
    if !paths.is_empty()
        && let Some(root) = root(app)
    {
        queue_reload_paths(app, &root, paths);
    }
}

/// Queue recovery-installed paths for an explicit checkout, for host tests with two projects.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_apply_recovery_for_root(
    app: &mut SolveApp, root: &std::path::Path, outcomes: Vec<intcad_project::work_items::Recovery>,
) {
    let (notice, paths) = work_items_record::apply_recovery(&mut app.tickets.work_items_record, outcomes);
    app.tickets.work_items_record.recovered = notice;
    queue_reload_paths(app, root, paths);
}

/// Each frame: the tickets read again when the store was written, and the pictures of the 3D view
/// the agent asked for taken.
#[cfg(not(target_arch = "wasm32"))]
pub fn tick(app: &mut SolveApp) {
    tick_with_picture(app, |app, whole_design| {
        if whole_design {
            crate::control::whole_design_png(app, VIEW_PICTURE.0, VIEW_PICTURE.1)
        } else {
            crate::control::view_png(app, VIEW_PICTURE.0, VIEW_PICTURE.1)
        }
    });
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_tick_with_picture(app: &mut SolveApp, mut picture: impl FnMut(&mut SolveApp) -> Result<Vec<u8>, String>) {
    tick_with_picture(app, |app, _| picture(app));
}

#[cfg(not(target_arch = "wasm32"))]
fn tick_with_picture(app: &mut SolveApp, mut picture: impl FnMut(&mut SolveApp, bool) -> Result<Vec<u8>, String>) {
    // A change of account, project or checkout moves the window generation while a session
    // waits, so the next admission sees it.
    crate::work_items_session::tick(app);
    if !enabled(app) { return; }
    pump_current_pending_reload(app);
    observe_work_items(app);
    if app.tickets.work_items.snapshot().is_some() {
        return; // Do not run legacy automation for the read-only Work Items view.
    }
    let Some(root) = root(app) else { return };
    refresh(app);
    if !crate::save_job::signed_in_writer(app) {
        return;
    }
    let Some(writer) = app.account.record_writer() else { return };
    // Moves are looked for only when the store was read again.
    if app.tickets.followed != Some(app.tickets.reads) {
        app.tickets.followed = Some(app.tickets.reads);
        follow_moves(app, &root, &writer);
    }
    attach_wanted_view(app, &writer, |app| picture(app, false));
    attach_comment_views(app, &writer, |app| picture(app, false));
    attach_round_pictures(app, &writer, |app| picture(app, true));
}

#[cfg(target_arch = "wasm32")]
pub fn tick(_app: &mut SolveApp) {}

/// Work Items writes are native-only; the wasm shell keeps the baseline form compiling.
#[cfg(target_arch = "wasm32")]
pub fn work_items_setup_changed(_app: &mut SolveApp, _error: Option<intcad_project::work_items::PageError>) {}

#[cfg(target_arch = "wasm32")]
pub fn work_items_identity_saved(_app: &mut SolveApp, _root: &std::path::Path) {}

#[cfg(target_arch = "wasm32")]
pub fn work_items_record_read_again(_app: &mut SolveApp) {}

/// The agent asked, drafting a ticket, for a picture of the 3D view: `picture` takes it as the view
/// is now, once per ticket (a picture that cannot be taken is not tried again every frame), and the
/// store attaches it under the project's `attachments/`.
#[cfg(not(target_arch = "wasm32"))]
fn attach_wanted_view(app: &mut SolveApp, writer: &crate::account::RecordWriter, picture: impl FnOnce(&mut SolveApp) -> Result<Vec<u8>, String>) {
    let wanted = app.tickets.tickets.iter().find(|t| t.wants_view && !t.deleted && !app.tickets.viewed.contains(&t.id)).map(|t| t.id.clone());
    let Some(id) = wanted else { return };
    let Some(captured) = capture_for_writer(app, writer, picture) else { return };
    app.tickets.viewed.insert(id.clone());
    match captured {
        Ok(png) => {
            apply(app, |root| tickets::attach_view(root, &id, &png));
        }
        Err(error) => log::warn!("the 3D view's picture for {id} was not taken: {error}"),
    }
}

/// The size of the 3D view's picture a ticket gets, in pixels.
#[cfg(not(target_arch = "wasm32"))]
const VIEW_PICTURE: (u32, u32) = (1280, 800);

#[cfg(not(target_arch = "wasm32"))]
fn notice_history_available(app: &SolveApp, item: &str) -> bool {
    let state = &app.tickets;
    state.work_items.can_open_item(&state.work_items.context(), item)
        && !state.work_items_goal.blocking_review()
        && !state.work_items_snapshot.open()
        && !state.work_items_snapshot.busy()
        && !state.work_items_contribution.busy()
        && state.work_items_history.is_none()
        && state.third_editor.is_none()
}

/// The tickets view's state as JSON (`TicketsState` in packages/assistant-web/src/host.ts): the
/// project's tickets as the store keeps them, with what the store says of each (why it cannot be
/// finished, the tickets it still waits for), the open ticket and its record, the last refusal and
/// how the view's last request went, the model's selection and the picked part, and the view's
/// words in the app's language. The page draws the tickets view instead of the conversation when
/// it is pushed this.
#[cfg(not(target_arch = "wasm32"))]
pub fn page_state(app: &mut SolveApp) -> String {
    if !enabled(app) { return "{}".into(); }
    let _language = crate::i18n::scope(&app.preferences.language);
    // For the Tickets page, a web view: reading order, for whatever this words on the way (#122).
    let _words = crate::i18n::reading_order();
    let read_only = !crate::save_job::signed_in_writer(app);
    let inbox = inbox_page(app);
    let account_entry = crate::account::account_entry_shown(app);
    if !read_only && app.tickets.refusal.as_ref().is_some_and(|refusal| refusal["kind"] == "sign_in_to_make_changes") {
        app.tickets.refusal = None;
    }
    observe_work_items(app);
    if app.tickets.work_items_snapshot.open() {
        goal::observe(app);
    }
    let notice = work_items_record::notice_page(app);
    let owner_reason = work_items_record::owner_reason(app);
    let third_editor = app.tickets.third_editor.as_mut()
        .filter(|editor| app.tickets.work_items.comparison_matches(editor.context(), Some(editor.comparison())))
        .map(|editor| editor.status().unwrap_or(intcad_project::work_items::panel::ThirdEditorStatus::Running));
    if let Some(snapshot) = app.tickets.work_items.snapshot() {
        let mut work_items = serde_json::to_value(snapshot).expect("serializable Work Items snapshot");
        let context = app.tickets.work_items.context();
        app.tickets.write_refusals.retain(|refusal| {
            refusal["context"] == context
                && refusal["request"].as_str().is_some_and(|request| {
                    !app.tickets.work_items.has_form_receipt(request)
                })
        });
        if work_items["checkout"].is_object() {
            work_items["checkout"]["root"] = serde_json::json!(work_items_record::checkout_path(app));
        }
        let goal = &app.tickets.work_items_goal;
        let contribution = &app.tickets.work_items_contribution;
        let open_design = app.session.path.as_deref().zip(work_items_record::checkout_path(app))
            .and_then(|(path, root)| intcad_project::path::relative_within(Path::new(path), root));
        let mut designs: Vec<_> = snapshot.delegation_designs().iter().map(String::as_str).collect();
        designs.sort_by_key(|path| open_design.as_deref() != Some(Path::new(path)));
        let designs: Vec<_> = designs.into_iter().map(|path| {
            let name = Path::new(path).file_stem().and_then(|name| name.to_str()).unwrap_or_default();
            serde_json::json!({ "path": path, "name": name })
        }).collect();
        let mut state = serde_json::json!({
            "view": "tickets", "project": true, "dark": crate::theme::is_dark(),
            "language": app.preferences.language, "strings": page_strings(),
            "workItemsContext": app.tickets.work_items.context(),
            "workItemsSetupError": app.tickets.work_items_setup_error,
            "ticketPanelReadOnly": read_only,
            "ticketActivation": app.tickets.page_activation.0.to_string(),
            "ticketWriteRefusals": app.tickets.write_refusals,
            "workItemsCanComment": !read_only && app.tickets.host.enabled && work_items_record::readable_checkout(app).is_some(),
            "workItemsReady": work_items_ready(app),
            "workItemsSelfActor": self_account(&app.tickets).map(|account| serde_json::json!({
                "human": account,
                "agent": app.tickets.host.agent.as_ref().map(|agent| format!("agent {agent} for {account}")),
            })),
            "workItemsCanReturnToMain": app.tickets.work_items_inbox.has_separate_main(),
            "workItemsMainDeliveryTarget": snapshot.main_delivery_target(),
            "workItemsDelegationDesigns": designs,
            "workItemsRequirementWrite": app.tickets.work_items_delegation.requirement(app),
            "workItemsHandoffNotice": app.tickets.work_items_delegation.notice(app),
            "workItemsHandoffAction": app.tickets.work_items_delegation.notice_action(app),
            "workItemsHandoffAttempt": app.tickets.work_items_delegation.attempt_id(),
            "workItemsDelegatedDefinitionPending": app.tickets.work_items_delegation.pending_handoff(app),
            "workItemsAccountEntry": account_entry,
            "workItemsOwned": owner_reason.is_some(),
            "workItemsOwnerReason": owner_reason,
            "workItemsUnrecorded": work_items_record::page(app),
            "workItemsNotice": notice.first,
            "workItemsAdditionalNotices": notice.additional,
            "workItemsRecordedNotice": notice.recorded,
            "expanded": app.tickets.review_open || app.tickets.work_items.has_open_comparison() || app.tickets.work_items_inbox.decision_open() || goal.acceptance_open(),
            "workItemsDecision": work_items_inbox::decision_page(app),
            "workItemsThirdEditor": third_editor, "workItemsThirdRetained": app.tickets.third_retained,
            "workItemsThirdBusy": app.tickets.third_editor.is_some(),
            "workItemsHistoryBusy": app.tickets.work_items_history.is_some(),
            "workItemsGoalPage": goal.page(),
            "workItemsGoalBusy": goal.busy() || work_items_publication_busy(app),
            "workItemsGoal": goal.reply(false),
            "workItemsGoalUncertain": goal.uncertain(&work_items),
            "workItemsContributionPage": contribution.page(),
            "workItemsContributionPlan": contribution.plan(),
            "workItemsContribution": contribution.started(),
            "workItemsContributionOpenError": contribution.open_error(),
            "workItemsDeliveryChange": goal.reply(true),
            "workItemsDeliveryHold": goal.delivery_hold(&work_items),
            "workItemsSnapshot": app.tickets.work_items_snapshot.reply(),
            "workItemsSnapshotRefusals": app.tickets.work_items_snapshot.refusals(),
            "workItemsSnapshotRefusalOverflow": app.tickets.work_items_snapshot.refusal_overflow(),
            "workItemsSnapshotBusy": app.tickets.work_items_snapshot.busy(),
            "answered": app.tickets.answered.iter().map(|(n, ask, ok)| serde_json::json!({"n": n, "ask": ask, "ok": ok})).collect::<Vec<_>>(),
            "workItems": work_items, "tickets": [], "selected": null, "record": [], "error": null,
            "refusal": app.tickets.refusal,
        });
        localize_page_errors(&mut state, &app.preferences.language);
        // Record actions depend on the open design as well as the error classification.
        state["workItemsRecord"] = serde_json::json!(crate::save_job::record_page(app));
        state["workItemsInbox"] = serde_json::json!(inbox);
        return state.to_string();
    }
    let project = root(app).is_some();
    let work_items_setup = setup_available(app);
    refresh(app);
    if app.tickets.selected.as_ref().is_some_and(|id| !app.tickets.tickets.iter().any(|ticket| &ticket.id == id)) {
        app.tickets.selected = None;
        app.tickets.expanded = false;
        app.tickets.record.clear();
    }
    if app.tickets.goal.as_ref().is_some_and(|id| !app.tickets.goals.iter().any(|goal| &goal.id == id)) {
        app.tickets.goal = None;
        app.tickets.expanded = false;
        app.tickets.goal_record.clear();
    }
    let selection = selected_parts(app);
    // Picking one part in the 3D view or the tree lists the tickets that bear on it; picking
    // something else, or nothing, lists them all again. Clearing the filter holds until the next pick.
    if selection != app.tickets.picked {
        app.tickets.picked = selection.clone();
        app.tickets.filter = match selection.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
    }
    let assistant = connected(app);
    let next = current(app).and_then(|working| {
        let by = app.tickets.host.assistant();
        tickets::next_ready(&app.tickets.tickets, &by, working.goal.as_deref()).map(|next| next.id.clone())
    });
    let tickets = &app.tickets;
    let file = |path: &String| attachment(path, &tickets.pictures);
    let names = Names::of(&tickets.events);
    let state = serde_json::json!({
        "view": "tickets",
        "workItemsInbox": inbox,
        "ticketPanelReadOnly": read_only,
        "ticketActivation": tickets.page_activation.0.to_string(),
        "workItemsAccountEntry": account_entry,
        "workItemsContext": tickets.work_items.context(),
        "workItemsOwned": owner_reason.is_some(),
        "workItemsOwnerReason": owner_reason,
        "workItemsAccountEntry": crate::account::account_entry_shown(app),
        "workItemsNotice": notice.first,
        "workItemsAdditionalNotices": notice.additional,
        "workItemsRecordedNotice": notice.recorded,
        "workItemsThirdRetained": tickets.third_retained,
        "workItemsSetup": work_items_setup,
        "workItemsSetupError": tickets.work_items_setup_error,
        "dark": crate::theme::is_dark(),
        "language": app.preferences.language,
        "strings": page_strings(),
        "project": project,
        "tickets": tickets.tickets.iter().map(|ticket| page_ticket(ticket, &tickets.tickets, &tickets.pictures, &names)).collect::<Vec<_>>(),
        "selected": tickets.selected,
        "record": tickets.record.iter().map(|event| page_event(event, &tickets.pictures)).collect::<Vec<_>>(),
        "goals": tickets.goals.iter().map(|goal| page_goal(goal, &tickets.tickets, &tickets.pictures, &names)).collect::<Vec<_>>(),
        "goal": tickets.goal,
        "goalRecord": tickets.goal_record.iter().map(|event| page_event(event, &tickets.pictures)).collect::<Vec<_>>(),
        "next": next,
        "error": tickets.error,
        "refusal": tickets.refusal,
        "answered": tickets.answered.iter().map(|(n, ask, ok)| serde_json::json!({"n": n, "ask": ask, "ok": ok})).collect::<Vec<_>>(),
        "expanded": tickets.expanded && (tickets.selected.is_some() || tickets.goal.is_some()),
        "filter": tickets.filter,
        "selection": selection,
        "adding": tickets.adding.iter().map(file).collect::<Vec<_>>(),
        "commenting": tickets.commenting.iter().map(file).collect::<Vec<_>>(),
        "assistant": assistant,
    });
    page_json(state, &app.preferences.language)
}

/// Fill every typed page error with the summary and next step in the page's language.
fn page_json(mut state: serde_json::Value, language: &str) -> String {
    localize_page_errors(&mut state, language);
    state.to_string()
}

#[cfg(feature = "test-support")]
pub fn localize_for_test(value: &mut serde_json::Value, language: &str) {
    localize_page_errors(value, language);
}

pub(crate) fn page_error_summary(reason: intcad_project::work_items::RefusalReason) -> Option<String> {
    use intcad_project::work_items::RefusalReason;
    match reason {
        RefusalReason::SavedDesignName => Some(crate::i18n::format_reading("ui.work_items_saved_design_name", &[])),
        RefusalReason::PublishOpenTask => Some(crate::i18n::format_reading("ui.work_items_publish_open_task", &[])),
        _ => None,
    }
}

fn localize_page_errors(value: &mut serde_json::Value, language: &str) {
    match value {
        serde_json::Value::Object(map) => {
            if let Some(code) = map.get("situation").and_then(serde_json::Value::as_str)
                && map.contains_key("details")
                && let Some(situation) = intcad_project::work_items::Situation::from_code(code)
            {
                let zh = language.starts_with("zh");
                let refusal = map.get("refusal").and_then(serde_json::Value::as_str)
                    .and_then(intcad_project::work_items::RefusalReason::from_code);
                let file = map.get("file").and_then(serde_json::Value::as_str)
                    .and_then(intcad_project::work_items::FileName::new);
                let (summary_en, summary_zh, next_en, next_zh, action) = if let Some(reason) = refusal {
                    let (summary_en, summary_zh) = reason.summary();
                    let (next_en, next_zh) = reason.next();
                    (summary_en, summary_zh, next_en, next_zh, reason.action())
                } else {
                    let (summary_en, summary_zh) = situation.summary();
                    let (next_en, next_zh) = situation.next();
                    (summary_en, summary_zh, next_en, next_zh, situation.action())
                };
                let summary = if zh { summary_zh } else { summary_en };
                let summary = summary.replace("{file}", &file.as_ref().map_or_else(
                    || if zh { "此文件" } else { "this file" }.to_string(),
                    |file| format!("\u{2068}{}\u{2069}", file.as_str()),
                ));
                let _language = crate::i18n::scope(language);
                let summary = refusal.and_then(page_error_summary).unwrap_or(summary);
                // Never trust a summary, next step, action or file supplied by the page state.
                map.insert("summary".into(), serde_json::Value::from(summary));
                map.insert("next".into(), serde_json::Value::from(if zh { next_zh } else { next_en }));
                map.insert("action".into(), serde_json::Value::from(action.code()));
                match file {
                    Some(file) => { map.insert("file".into(), serde_json::Value::from(file.as_str())); }
                    None => { map.remove("file"); }
                }
            }
            for child in map.values_mut() {
                localize_page_errors(child, language);
            }
        }
        serde_json::Value::Array(items) => {
            for child in items {
                localize_page_errors(child, language);
            }
        }
        _ => {}
    }
}

/// A file of the project as the page reads one (`TicketAttachment` in host.ts): its path, its
/// name, and the key its picture is served by (none for any other file).
#[cfg(not(target_arch = "wasm32"))]
fn attachment(path: &String, pictures: &BTreeMap<String, (String, Arc<Vec<u8>>)>) -> serde_json::Value {
    let name = path.rsplit('/').next().unwrap_or(path);
    serde_json::json!({ "path": path, "name": name, "picture": pictures.get(path).map(|(key, _)| key) })
}

/// A file a ticket or a goal links, marked `missing` when it is not in the project folder now.
#[cfg(not(target_arch = "wasm32"))]
fn linked(paths: &[String], missing: &[String], pictures: &BTreeMap<String, (String, Arc<Vec<u8>>)>) -> serde_json::Value {
    paths
        .iter()
        .map(|path| {
            let mut file = attachment(path, pictures);
            file["missing"] = serde_json::Value::Bool(missing.contains(path));
            file
        })
        .collect()
}

/// Who made a step or a ticket, as a person reads it: the person's name, 「<name> 的助手」 for a
/// person's Assistant, the app's name; a line that names nobody (an earlier build's, or one whose
/// name is only the account id) by its kind. Never the account id.
#[cfg(not(target_arch = "wasm32"))]
fn who_name(who: Option<&Who>, actor: Actor) -> String {
    match who.map(|who| (who.kind, who.shown())) {
        Some((Actor::App, _)) => tr("ui.tickets_actor_app").to_string(),
        Some((Actor::Agent, Some(name))) => trf("ui.tickets_whose_assistant", &[("name", name)]),
        Some((_, Some(name))) => name.to_string(),
        _ => match actor {
            Actor::Person => tr("ui.tickets_actor_person").to_string(),
            Actor::Agent => tr("ui.tickets_actor_agent").to_string(),
            Actor::App => tr("ui.tickets_actor_app").to_string(),
        },
    }
}

/// A person as people read them: their name, or 「你」 when the record names nobody but the
/// account id. Never the id.
#[cfg(not(target_arch = "wasm32"))]
fn person_name(person: &tickets::Person) -> String {
    person.shown().map_or_else(|| tr("ui.tickets_actor_person").to_string(), str::to_string)
}

/// What the record says about who did things, read once per state: who took each ticket to done
/// (by the ticket's own id), and who opened each later round of each goal.
#[cfg(not(target_arch = "wasm32"))]
struct Names {
    finished: BTreeMap<String, String>,
    rounds: BTreeMap<String, Vec<String>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Names {
    fn of(events: &[Event]) -> Self {
        let mut finished = BTreeMap::new();
        let mut rounds: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for event in events {
            let key = event.uid.clone().unwrap_or_else(|| event.ticket.clone());
            if event.to == Some(TicketState::Done) {
                finished.insert(key, who_name(event.by.as_ref(), event.actor));
            } else if event.action == "round" {
                let person = event.by.as_ref().and_then(Who::person).map(|person| person_name(&person)).unwrap_or_default();
                rounds.entry(key).or_default().push(person);
            }
        }
        Names { finished, rounds }
    }
}

/// A record line as the page reads it (`TicketEvent` in host.ts): who made it by name (`who`), and
/// its files as `{path, name, picture}`.
#[cfg(not(target_arch = "wasm32"))]
fn page_event(event: &Event, pictures: &BTreeMap<String, (String, Arc<Vec<u8>>)>) -> serde_json::Value {
    let mut value = serde_json::to_value(event).unwrap_or(serde_json::Value::Null);
    value["who"] = serde_json::Value::from(who_name(event.by.as_ref(), event.actor));
    if !event.attachments.is_empty() {
        value["attachments"] = event.attachments.iter().map(|path| attachment(path, pictures)).collect();
    }
    value
}

/// A ticket as the page reads it (`Ticket` in host.ts): the store's own fields, each linked file
/// as `{path, name, picture, missing}`, who made it, who it is assigned to, who works it and, once
/// done, who did it, by name, and the store's reasons: `whyNotDone` (`{kind: subs, ids}`) and
/// `openWaits`.
#[cfg(not(target_arch = "wasm32"))]
fn page_ticket(ticket: &Ticket, all: &[Ticket], pictures: &BTreeMap<String, (String, Arc<Vec<u8>>)>, names: &Names) -> serde_json::Value {
    use serde_json::{Value, json};
    let mut value = serde_json::to_value(ticket).unwrap_or_default();
    let why = tickets::why_not_done(ticket, all).map(|why| match why {
        tickets::NotDone::Subs(ids) => json!({ "kind": "subs", "ids": ids }),
    });
    let worker = ticket.worked_by.as_ref().map(|who| who_name(Some(who), who.kind));
    let done_by = (ticket.state == TicketState::Done).then(|| names.finished.get(&ticket.uid).cloned().or_else(|| worker.clone())).flatten();
    if let Some(fields) = value.as_object_mut() {
        fields.insert("attachments".into(), linked(&ticket.attachments, &ticket.missing, pictures));
        fields.insert("whyNotDone".into(), why.unwrap_or(Value::Null));
        fields.insert("openWaits".into(), json!(tickets::open_waits(ticket, all)));
        fields.insert("creatorName".into(), json!(ticket.creator.as_ref().map(|who| who_name(Some(who), who.kind))));
        fields.insert("assigneeName".into(), json!(ticket.assignee.as_ref().map(person_name)));
        fields.insert("workerName".into(), json!(worker));
        fields.insert("doneBy".into(), json!(done_by));
    }
    value
}

/// How a goal shows: blocked when it is, and also while it is open with a blocked ticket and none
/// in progress (the Assistant's run stopped on that ticket); otherwise its own state.
#[cfg(not(target_arch = "wasm32"))]
fn shown_state(goal: &Goal, all: &[Ticket]) -> GoalState {
    let mine = || all.iter().filter(|t| t.goal.as_deref() == Some(goal.id.as_str()) && !t.deleted);
    let stopped = mine().any(|t| t.state == TicketState::Blocked) && !mine().any(|t| t.state == TicketState::InProgress);
    if goal.state == GoalState::Open && stopped { GoalState::Blocked } else { goal.state }
}

/// A goal as the page reads it (`Goal` in host.ts): the store's request, checks and files, its
/// shown state and progress (done of all its tickets, void and deleted left out), each check with
/// the value the last closed round measured, and each round with who asked for it, its tickets,
/// and once closed its picture, numbers and design copy.
#[cfg(not(target_arch = "wasm32"))]
fn page_goal(goal: &Goal, all: &[Ticket], pictures: &BTreeMap<String, (String, Arc<Vec<u8>>)>, names: &Names) -> serde_json::Value {
    use serde_json::json;
    let requester = goal.creator.as_ref().and_then(Who::person).map(|person| person_name(&person)).unwrap_or_default();
    let progress = tickets::progress(&goal.id, all);
    let last = goal.rounds.iter().rev().find(|round| round.closed.is_some() && !round.results.is_empty());
    let checks: Vec<serde_json::Value> = goal
        .checks
        .iter()
        .map(|line| {
            let measured = last.and_then(|round| round.results.iter().find(|result| &result.check == line).map(|result| (round.number, result)));
            json!({
                "line": line,
                "measured": measured.map(|(_, result)| result.measured.clone()),
                "pass": measured.map(|(_, result)| result.pass),
                "from": measured.map(|(n, _)| trf("ui.tickets_from_round", &[("n", &n.to_string())])),
            })
        })
        .collect();
    let later = names.rounds.get(&goal.uid);
    let first = goal.rounds.first().map_or(1, |round| round.number);
    let rounds: Vec<serde_json::Value> = goal
        .rounds
        .iter()
        .enumerate()
        .map(|(at, round)| {
            let asked = at.checked_sub(1).and_then(|k| later.and_then(|names| names.get(k))).filter(|name| !name.is_empty()).cloned();
            let mine: Vec<&String> = all
                .iter()
                .filter(|t| {
                    t.goal.as_deref() == Some(goal.id.as_str()) && !t.deleted && t.state != TicketState::Void && t.round.unwrap_or(first) == round.number
                })
                .map(|t| &t.id)
                .collect();
            let prefix = format!("{}-round-{}-", goal.id, round.number);
            let design = round.design.as_deref().map(|path| {
                let name = path.rsplit('/').next().unwrap_or(path);
                name.strip_prefix(&prefix).unwrap_or(name).to_string()
            });
            json!({
                "n": round.number,
                "open": round.closed.is_none(),
                "request": round.request,
                "requester": round.request.as_ref().map(|_| asked.unwrap_or_else(|| requester.clone())),
                "opened": round.opened,
                "closed": round.closed,
                "picture": round.picture.as_ref().and_then(|path| pictures.get(path)).map(|(key, _)| key),
                "design": design,
                "numbers": round.results.iter().map(|result| json!({ "line": result.check, "measured": result.measured, "pass": result.pass })).collect::<Vec<_>>(),
                "tickets": mine,
            })
        })
        .collect();
    json!({
        "id": goal.id,
        "title": goal.title,
        "state": goal.state.as_str(),
        "shown": shown_state(goal, all).as_str(),
        "request": goal.request,
        "requester": requester,
        "checks": checks,
        "rounds": rounds,
        "files": linked(&goal.attachments, &goal.missing, pictures),
        "creator": goal.creator.as_ref().map(|who| who_name(Some(who), who.kind)),
        "created": goal.created,
        "blocked": goal.blocked,
        "void": goal.void,
        "revision": goal.revision,
        "progress": { "done": progress.done, "total": progress.total },
    })
}

/// The longest list the page may send (requirement lines, parts, attachments, waits); the store's
/// own limits are lower.
#[cfg(not(target_arch = "wasm32"))]
const MAX_SENT_LINES: usize = 64;

/// The most a message from the tickets view may hold.
#[cfg(not(target_arch = "wasm32"))]
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// The Work Items technical details the page may put on the clipboard in one message.
const MAX_COPY_CHARS: usize = 64 * 1024;

#[cfg(not(target_arch = "wasm32"))]
#[derive(PartialEq, Eq)]
enum PageMessageAccess { Read, Write }

/// Classify at the request boundary, including the delegated handlers. An unclassified
/// message has no signed-out access. Cancels may remove only the tracked scratch for
/// the current comparison/editor; the scratch validators still check ownership.
#[cfg(not(target_arch = "wasm32"))]
fn page_message_access(kind: &str) -> Option<PageMessageAccess> {
    match kind {
        "copy" | "ticket_work_items_sign_in" | "ticket_work_items_open_connections" | "ticket_work_items_notice_dismiss"
        | "ticket_open" | "ticket_goal_open" | "ticket_close" | "ticket_expand"
        | "ticket_collapse" | "ticket_filter_clear" | "ticket_attachment" | "ticket_show_parts"
        // These three only send chat prompts. Assistant execution has its own write guard.
        | "ticket_goal_round" | "ticket_run_all" | "ticket_ask_draft"
        | "ticket_work_items_open" | "ticket_work_items_close" | "ticket_work_items_refresh" | "ticket_work_items_return_to_main"
        | "ticket_work_items_request_open"
        | "ticket_work_items_decision_close" | "ticket_work_items_preview_open"
        | "ticket_work_items_preview_orbit" | "ticket_work_items_preview_close"
        | "ticket_work_items_preview_pan" | "ticket_work_items_preview_zoom" | "ticket_work_items_preview_reset"
        | "ticket_work_items_delegate_goal_check"
        | "ticket_work_items_read_retry" | "ticket_work_items_history_targets"
        | "ticket_work_items_history_read" | "ticket_work_items_history_close"
        | "ticket_work_items_snapshot_open" | "ticket_work_items_snapshot_model" | "ticket_work_items_snapshot_close" | "ticket_work_items_snapshot_camera"
        | "ticket_work_items_result_open" | "ticket_work_items_result_model" | "ticket_work_items_result_close"
        | "ticket_work_items_compare_preview"
        | "ticket_work_items_compare_cancel" | "ticket_work_items_third_cancel"
        | "ticket_work_items_contribution_plan" | "ticket_work_items_contribution_open"
        | "ticket_work_items_goal_review" | "ticket_work_items_goal_history" | "ticket_work_items_goal_close" | "ticket_work_items_goal_acceptance_camera"
        | "ticket_work_items_delivery_change_preview" | "ticket_work_items_delivery_change_close"
        | "ticket_work_items_record_inspect" | "ticket_work_items_review_open" => Some(PageMessageAccess::Read),
        "ticket_confirm" | "ticket_decline" | "ticket_start" | "ticket_work_myself"
        | "ticket_done" | "ticket_set_state" | "ticket_delete" | "ticket_purge" | "ticket_void"
        | "ticket_goal_void" | "ticket_goal_restore" | "ticket_restore" | "ticket_create"
        | "ticket_edit" | "ticket_waits" | "ticket_assign_parts" | "ticket_attach"
        | "ticket_comment" | "ticket_comment_attach"
        // These forms can write after confirmation; opening them is a write action.
        | "ticket_work_items_setup" | "ticket_work_items_identity" | "ticket_work_items_create_project"
        | "ticket_work_items_set_destination"
        | "ticket_work_items_request_respond"
        | "ticket_work_items_decision_choose"
        | "ticket_work_items_delegate_goal" | "ticket_work_items_resume_goal" | "ticket_work_items_requirement_write"
        | "ticket_work_items_continue_goal"
        | "ticket_work_items_create" | "ticket_work_items_edit" | "ticket_work_items_comment"
        | "ticket_work_items_requirement_add" | "ticket_work_items_compare" | "ticket_work_items_compare_choose" | "ticket_work_items_compare_prepare"
        | "ticket_work_items_compare_publish" | "ticket_work_items_delivery_open" | "ticket_work_items_delivery_confirm"
        | "ticket_work_items_third_open" | "ticket_work_items_third_import"
        | "ticket_work_items_contribution_start" | "ticket_work_items_goal_confirm"
        | "ticket_work_items_goal_accept_review" | "ticket_work_items_accept_deliver"
        | "ticket_work_items_accept_later" | "ticket_work_items_accept_decline"
        | "ticket_work_items_delivery_change_confirm" | "ticket_work_items_record_retry" | "ticket_work_items_record_now"
        | "ticket_work_items_recovery_run" | "ticket_work_items_lock_recover" | "ticket_work_items_recovery_force"
        | "ticket_work_items_recovery_restore" | "ticket_work_items_recovery_keep"
        | "ticket_work_items_recovery_discard" => Some(PageMessageAccess::Write),
        _ => None,
    }
}

/// What a `ticket_work_items_*` message from the Tickets page does to the window, as far as the
/// Assistant's running turn is concerned.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PanelEffect {
    /// The person only looks: the handler writes nothing to the project, confirms or approves
    /// nothing, prepares no review a confirmation could be bound to, and changes no account,
    /// project or design. The loaded page stays the one a turn was admitted on (`goal::viewed`).
    View,
    /// Anything else, and anything not proven to be a view. Where the shared dispatch revokes
    /// the page's reviews for such a message, it replaces the admission too (`goal::invalidate`).
    Change,
}

/// Every `ticket_work_items_*` message the page can post, each classified once. A name that is
/// not here is a [`PanelEffect::Change`]: a new message can never be treated as a view by
/// omission, and the host test `every_tickets_panel_message_is_classified` fails until it is
/// listed.
///
/// A row says what the message is, not what state the window is in. Opening a request is a
/// change because it shows Tickets, which reactivates the page when Tickets was not showing;
/// when it already is, `show_page` leaves the loaded page alone and nothing is replaced.
#[cfg(not(target_arch = "wasm32"))]
const WORK_ITEMS_MESSAGES: &[(&str, PanelEffect)] = {
    use PanelEffect::{Change, View};
    &[
        ("ticket_work_items_accept_decline", Change),
        ("ticket_work_items_accept_deliver", Change),
        ("ticket_work_items_accept_later", Change),
        ("ticket_work_items_close", View),
        ("ticket_work_items_comment", Change),
        ("ticket_work_items_compare", Change),
        ("ticket_work_items_compare_cancel", Change),
        ("ticket_work_items_compare_choose", Change),
        ("ticket_work_items_compare_prepare", Change),
        ("ticket_work_items_compare_preview", View),
        ("ticket_work_items_compare_publish", Change),
        ("ticket_work_items_continue_goal", Change),
        ("ticket_work_items_contribution_open", Change),
        ("ticket_work_items_contribution_plan", Change),
        ("ticket_work_items_contribution_start", Change),
        ("ticket_work_items_create", Change),
        ("ticket_work_items_create_project", Change),
        ("ticket_work_items_decision_choose", Change),
        ("ticket_work_items_decision_close", View),
        ("ticket_work_items_delegate_goal", Change),
        ("ticket_work_items_delegate_goal_check", Change),
        ("ticket_work_items_delivery_change_close", View),
        ("ticket_work_items_delivery_change_confirm", Change),
        ("ticket_work_items_delivery_change_preview", Change),
        ("ticket_work_items_delivery_confirm", Change),
        ("ticket_work_items_delivery_open", Change),
        ("ticket_work_items_edit", Change),
        ("ticket_work_items_goal_acceptance_camera", View),
        ("ticket_work_items_goal_accept_review", Change),
        ("ticket_work_items_goal_close", View),
        ("ticket_work_items_goal_confirm", Change),
        ("ticket_work_items_goal_history", View),
        ("ticket_work_items_goal_review", Change),
        ("ticket_work_items_history_close", View),
        ("ticket_work_items_history_read", View),
        ("ticket_work_items_history_targets", View),
        ("ticket_work_items_identity", Change),
        ("ticket_work_items_lock_recover", Change),
        ("ticket_work_items_notice_dismiss", View),
        ("ticket_work_items_open", View),
        ("ticket_work_items_open_connections", View),
        ("ticket_work_items_preview_close", View),
        ("ticket_work_items_preview_open", View),
        ("ticket_work_items_preview_orbit", View),
        ("ticket_work_items_preview_pan", View),
        ("ticket_work_items_preview_reset", View),
        ("ticket_work_items_preview_zoom", View),
        ("ticket_work_items_read_retry", View),
        ("ticket_work_items_record_inspect", Change),
        ("ticket_work_items_record_now", Change),
        ("ticket_work_items_record_retry", Change),
        ("ticket_work_items_recovery_discard", Change),
        ("ticket_work_items_recovery_force", Change),
        ("ticket_work_items_recovery_keep", Change),
        ("ticket_work_items_recovery_restore", Change),
        ("ticket_work_items_recovery_run", Change),
        ("ticket_work_items_refresh", View),
        ("ticket_work_items_request_open", Change),
        ("ticket_work_items_request_respond", Change),
        ("ticket_work_items_requirement_add", Change),
        ("ticket_work_items_requirement_write", Change),
        ("ticket_work_items_result_close", View),
        ("ticket_work_items_result_model", View),
        ("ticket_work_items_result_open", View),
        ("ticket_work_items_resume_goal", Change),
        ("ticket_work_items_return_to_main", Change),
        ("ticket_work_items_review_open", View),
        ("ticket_work_items_set_destination", Change),
        ("ticket_work_items_setup", Change),
        ("ticket_work_items_sign_in", View),
        ("ticket_work_items_snapshot_camera", View),
        ("ticket_work_items_snapshot_close", View),
        ("ticket_work_items_snapshot_model", View),
        ("ticket_work_items_snapshot_open", View),
        ("ticket_work_items_third_cancel", Change),
        ("ticket_work_items_third_import", Change),
        ("ticket_work_items_third_open", Change),
    ]
};

#[cfg(not(target_arch = "wasm32"))]
fn work_items_message_effect(kind: &str) -> PanelEffect {
    WORK_ITEMS_MESSAGES.iter().find(|(name, _)| *name == kind).map_or(PanelEffect::Change, |(_, effect)| *effect)
}

/// Host tests: every classified message, whether it is a view, and whether the page's request
/// boundary admits it signed out as a read (`None`: the boundary does not know the name).
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_work_items_messages() -> Vec<(&'static str, bool, Option<bool>)> {
    WORK_ITEMS_MESSAGES.iter().map(|(name, effect)| {
        (*name, *effect == PanelEffect::View, page_message_access(name).map(|access| access == PageMessageAccess::Read))
    }).collect()
}

/// Host tests: how a message name is treated, listed or not.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_work_items_message_is_view(kind: &str) -> bool {
    work_items_message_effect(kind) == PanelEffect::View
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn page_sign_in_refusal(app: &mut SolveApp) -> String {
    app.tickets.error = None;
    app.tickets.refusal = Some(serde_json::json!({"kind": "sign_in_to_make_changes"}));
    crate::i18n::format_reading("ui.tickets_sign_in_to_change", &[])
}

#[cfg(not(target_arch = "wasm32"))]
fn refuse_page_form(app: &mut SolveApp, kind: &str, action: &serde_json::Value, code: &str) {
    if matches!(kind, "ticket_work_items_comment" | "ticket_work_items_create" | "ticket_work_items_edit" | "ticket_work_items_requirement_add")
        && let (Some(request), Some(context)) = (action["request"].as_str(), action["context"].as_str())
        && context == app.tickets.work_items.context()
        && request.len() <= 128
        && !app.tickets.work_items.has_form_receipt(request)
    {
        let receipts = &mut app.tickets.write_refusals;
        receipts.retain(|reply| reply["request"] != request || reply["type"] != kind || reply["context"] != context);
        if receipts.len() >= 32 {
            receipts.remove(0);
        }
        receipts.push(serde_json::json!({ "type": kind, "request": request, "context": context, "code": code }));
    }
}

/// One message from the tickets view's own web view, as JSON. Only the tickets view's requests are
/// taken here ([`act`]); the Assistant's view has no way to them (its `web::act` refuses them).
/// Every message is answered in the next state (`answered`, the latest few): the page's own number for it (`ask`)
/// and whether the step was taken, so the page shows a success only for a step that was.
/// Reread the Work Items list and the selected item, and retire what the older read supported:
/// the page's Refresh, and an item opened after its branch moved. `false` when the context is
/// no longer current or a comparison is open, and then nothing was reread.
#[cfg(not(target_arch = "wasm32"))]
fn reread_work_items(app: &mut SolveApp, context: &str) -> bool {
    if !app.tickets.work_items.refresh(context) {
        return false;
    }
    snapshot::dismiss(&mut app.tickets);
    goal::after_refresh(&mut app.tickets);
    contribution::after_refresh(&mut app.tickets);
    work_items_record::read_again(app);
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub fn receive(app: &mut SolveApp, ctx: &egui::Context, message: &str) -> Result<(), String> {
    if !enabled(app) { return Err(STALE_PAGE.into()); }
    // For the Tickets page, a web view: reading order, for whatever this words on the way (#122).
    let _words = crate::i18n::reading_order();
    let _language = crate::i18n::scope(&app.preferences.language);
    let n = app.tickets.answered.last().map_or(1, |(n, _, _)| n.saturating_add(1));
    if message.len() > MAX_MESSAGE_BYTES {
        answer(app, (n, None, false));
        return Err("message too long".into());
    }
    let action: serde_json::Value = serde_json::from_str(message).map_err(|error| format!("not JSON: {error}"))?;
    let ask = action.get("ask").and_then(serde_json::Value::as_u64);
    let kind = action.get("type").and_then(serde_json::Value::as_str).ok_or("no type")?;
    let access = page_message_access(kind);
    if access != Some(PageMessageAccess::Read) && !crate::save_job::signed_in_writer(app) {
        refuse_page_form(app, kind, &action, "sign_in_to_make_changes");
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err(page_sign_in_refusal(app));
    }
    if access.is_none() {
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err(format!("unknown action {kind}"));
    }
    let write = access == Some(PageMessageAccess::Write);
    let needs_activation = write || (kind.starts_with("ticket_") && !kind.starts_with("ticket_work_items_"));
    if needs_activation && !PageActivation::read(&action).is_some_and(|activation| {
        if write {
            verify_page_activation(app, activation)
        } else {
            page_activation(app) == activation
        }
    }) {
        refuse_page_form(app, kind, &action, "stale_session");
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err(STALE_PAGE.into());
    }
    // The notice's Sign in action leads to the one account entry: the title-bar panel. It never
    // starts sign-in from a page-originated message; only the panel's own trusted press may.
    if kind == "ticket_work_items_sign_in" {
        crate::account::request_account_panel(ctx);
        return Ok(());
    }
    // The no-model notice opens the Assistant's Connections view: it shows the Assistant, starts
    // the built-in agent's connection listing if needed, and raises the page signal. It never
    // starts a sign-in or touches a key.
    if kind == "ticket_work_items_open_connections" {
        crate::agent_chat::open_connections(app, ctx);
        return Ok(());
    }
    // The Tickets page's Copy control uses the same egui clipboard command as the Assistant.
    if kind == "copy" {
        let body = action.get("text").and_then(serde_json::Value::as_str).ok_or("copy: no text")?;
        let body: String = body.chars().take(MAX_COPY_CHARS).collect();
        ctx.copy_text(body);
        return Ok(());
    }
    // The terminal write notice is local text; dismissing it is not a write or a recovery, so
    // it is allowed while signed out and never clears a pending decision.
    if kind == "ticket_work_items_notice_dismiss" {
        if !work_items_record::verify_shown_checkout(app) {
            return Ok(());
        }
        observe_work_items(app);
        let context = action.get("context").and_then(serde_json::Value::as_str).unwrap_or_default();
        if app.tickets.work_items.context() == context {
            work_items_record::dismiss_notice(app, &action);
        }
        ctx.request_repaint();
        return Ok(());
    }
    // Preview controls own detached data. They must not drive checkout or recovery polling.
    if kind == "ticket_work_items_snapshot_camera" {
        return snapshot::receive(app, ctx, action);
    }
    if kind == "ticket_work_items_goal_acceptance_camera" {
        return goal::acceptance_camera(app, ctx, &action);
    }
    if kind == "ticket_work_items_decision_close"
        || kind == "ticket_work_items_preview_open" || kind == "ticket_work_items_preview_close"
        || kind == "ticket_work_items_preview_orbit" || kind == "ticket_work_items_preview_pan"
        || kind == "ticket_work_items_preview_zoom" || kind == "ticket_work_items_preview_reset"
    {
        let result = work_items_inbox::receive_preview(app, kind, &action)
            .map_err(|error| crate::i18n::tr_reading(error.message_key()).to_owned());
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    let review = goal::Operation::from_wire(kind);
    if kind == "ticket_work_items_review_open" {
        app.tickets.review_open = action["open"].as_bool() == Some(true);
        answer(app, (n, ask, true));
        ctx.request_repaint();
        return Ok(());
    }
    if kind == "ticket_work_items_goal_close" && app.tickets.work_items_goal.dismiss_acceptance(&action) {
        answer(app, (n, ask, true));
        ctx.request_repaint();
        return Ok(());
    }
    if review.is_none() && (kind.starts_with("ticket_work_items_goal_") || kind.starts_with("ticket_work_items_delivery_change_")) {
        return Err("unknown Tickets review action".into());
    }
    if !write && kind.starts_with("ticket_work_items_") && !work_items_record::verify_shown_checkout(app) {
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err("the project checkout could not be verified; check it again".into());
    }
    if work_items_record::owner_gated(kind)
        && let Some(reason) = work_items_record::owner_reason(app)
    {
        // Refuse before dispatch can invalidate the review owned by the running publication.
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err(reason);
    }
    if let Some(operation) = contribution::Operation::from_wire(kind) {
        let result = contribution::receive(app, ctx, operation, &action);
        ctx.request_repaint();
        return result;
    }
    observe_work_items(app);
    if kind == "ticket_work_items_decision_choose" {
        // The same answer message carries a choice or, with `none`, the person's "None of these".
        let result = if action["none"].as_bool() == Some(true) {
            work_items_inbox::decline_decision(app, &action)
        } else {
            work_items_inbox::choose_decision(app, &action)
        }
            .map_err(|error| crate::i18n::tr_reading(error.message_key()).to_owned());
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if kind == "ticket_work_items_request_open" || kind == "ticket_work_items_request_respond" {
        let result = receive_work_items_request(app, &action, false, kind == "ticket_work_items_request_open");
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if kind == "ticket_work_items_delegate_goal" || kind == "ticket_work_items_delegate_goal_check" || kind == "ticket_work_items_resume_goal" || kind == "ticket_work_items_requirement_write" || kind == "ticket_work_items_continue_goal" {
        let result = work_items_delegation::receive(app, ctx, kind, &action);
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if kind == "ticket_work_items_set_destination" {
        let result = if action["context"].as_str() == Some(app.tickets.work_items.context().as_str())
            && work_items_record::verify_shown_checkout(app)
        {
            work_items_inbox::set_destination(app, &action)
                .map_err(|error| crate::i18n::tr_reading(error.message_key()).to_string())
        } else {
            Err(STALE_PAGE.into())
        };
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if kind == "ticket_work_items_return_to_main" {
        // Read navigation may be refused by a live writer. Do not invalidate its review
        // before the same checks used by ordinary window opens have run.
        let result = if action["context"].as_str() == Some(app.tickets.work_items.context().as_str()) {
            return_to_main_design(app)
        } else {
            Err(STALE_PAGE.into())
        };
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if let Some(operation) = review {
        let result = goal::receive(app, ctx, operation, &action);
        answer(app, (n, ask, result.is_ok()));
        ctx.request_repaint();
        return result;
    }
    if kind.starts_with("ticket_work_items_snapshot_") || kind.starts_with("ticket_work_items_result_") {
        let result = snapshot::receive(app, ctx, action);
        ctx.request_repaint();
        return result;
    }
    if (app.tickets.work_items_goal.busy() || app.tickets.work_items_snapshot.busy())
        && matches!(kind, "ticket_work_items_history_targets" | "ticket_work_items_history_read"
            | "ticket_work_items_compare" | "ticket_work_items_delivery_open")
    {
        answer(app, (n, ask, false));
        ctx.request_repaint();
        return Err("a Tickets review is still running".into());
    }
    // Old controls have their own receipts. Do not swallow a queued write;
    // revoke review authority before handling it instead.
    // Refresh keeps a displayed review; `goal::after_refresh` decides what it revokes.
    if kind.starts_with("ticket_work_items_") && kind != "ticket_work_items_refresh"
        && action.get("context").and_then(serde_json::Value::as_str) == Some(app.tickets.work_items.context().as_str())
    {
        match work_items_message_effect(kind) {
            // The person only looks. The reviews go as they always did; the loaded page stays
            // the one the Assistant's turn was admitted on.
            PanelEffect::View => goal::viewed(&mut app.tickets),
            PanelEffect::Change => goal::invalidate(&mut app.tickets),
        }
    }
    app.tickets.error = None;
    app.tickets.refusal = None;
    let done = match kind {
        "ticket_work_items_history_targets" | "ticket_work_items_history_read" | "ticket_work_items_history_close" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            if kind == "ticket_work_items_history_close" {
                app.tickets.work_items.close_history(context);
                Ok(())
            } else {
                let pin = (kind == "ticket_work_items_history_read").then(|| (field("target"), field("tip")));
                start_work_items_history(&mut app.tickets, context, field("item"), pin)
            }
        }
        "ticket_work_items_delivery_open" | "ticket_work_items_delivery_confirm" => {
            use intcad_project::work_items::panel::{ComparisonDeliveryOutcome, ComparisonFailure};
            use work_items_record::{NoticeOperation, NoticeOutcome, NoticeSubject, WriteReport, write_finished};
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            let opening = kind == "ticket_work_items_delivery_open";
            let id = field("comparison");
            let account = work_items_record::account_epoch(app);
            let attempt_root = app.tickets.work_items.comparison_root(context, id).map(WorkItemsRootKey::new);
            let target = if opening {
                field("target").to_string()
            } else {
                app.tickets.work_items.comparison_target_checked_out(context, id).unwrap_or_default()
            };
            let blocked = if target.is_empty() {
                None
            } else {
                root(app).and_then(|root| session_update_blocker_error(app, &root, &target))
            };
            let response_current = app.tickets.work_items.comparison_matches(context, (!opening).then_some(id));
            let mut failure = None;
            let mut blocked_error = None;
            let mut recorded_root = None;
            let mut subject = None;
            let mut completed = None;
            let result = if let Some(blocker) = blocked {
                let details = blocker.details().to_string();
                blocked_error = Some(blocker);
                Err(details)
            } else if app.account.is_installed() {
                pass_host(app);
                if !opening {
                    subject = app.tickets.work_items.comparison_item(context, id).map(|item| {
                        NoticeSubject::capture(&app.tickets, NoticeOperation::Delivered, item.to_owned(), None)
                    });
                }
                let host = &app.tickets.host;
                let panel = &mut app.tickets.work_items;
                if opening {
                    match panel.start_delivery(host, context, field("target"), field("targetTip")) {
                        Ok(()) => Ok(()),
                        Err(error) => {
                            let details = error.details().to_string();
                            failure = Some(ComparisonFailure::from_page(error));
                            Err(details)
                        }
                    }
                } else {
                    let outcome = panel.confirm_delivery_outcome(host, context, id, field("targetTip"), field("tree"));
                    let result = match &outcome {
                        Ok(ComparisonDeliveryOutcome::Recorded { root }) => {
                            recorded_root = Some(root.clone());
                            Ok(())
                        }
                        Ok(ComparisonDeliveryOutcome::Replayed) => Ok(()),
                        Err(refused) => {
                            let details = refused.error.details().to_string();
                            failure = Some(refused.clone());
                            Err(details)
                        }
                    };
                    completed = Some(outcome);
                    result
                }
            } else {
                Err("sign in to review a formal delivery".into())
            };
            let notice = if let Some(subject) = subject {
                if recorded_root.is_some() {
                    app.tickets.work_items.comparison_delivery(context, id).map(|delivery| {
                        subject.finish(NoticeOutcome::Recorded,
                            delivery.target, delivery.commit, delivery.receipt, delivery.paths, None)
                    })
                } else {
                    failure.as_ref().and_then(|failure| {
                        failure.delivery_attempt.as_ref().map(|delivery| {
                            subject.finish(NoticeOutcome::Uncertain, delivery.target.clone(),
                                delivery.commit.clone(), delivery.receipt.clone(), Vec::new(), Some(failure.error.clone()))
                        })
                    })
                }
            } else {
                None
            };
            if response_current {
                if failure.is_some() {
                    app.tickets.work_items.comparison_refused(context, failure);
                } else {
                    app.tickets.work_items.comparison_error(context, blocked_error.or_else(|| {
                        result.as_ref().err().cloned().map(|message| intcad_project::work_items::PageError::refused(
                            intcad_project::work_items::RefusalReason::SignIn, message,
                        ))
                    }));
                }
            }
            if let Some(root) = recorded_root
                && let Some(paths) = app.tickets.work_items.delivered_paths_in_window(context, id)
            {
                queue_reload_paths(app, &root, paths);
            }
            if let (Some(root), Some(outcome)) = (attempt_root, completed) {
                write_finished(app, WriteReport::comparison(root, &outcome, account, notice));
            } else if !opening {
                work_items_record::read_again(app);
            }
            result
        }
        "ticket_work_items_third_open" | "ticket_work_items_third_import" | "ticket_work_items_third_cancel" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            let id = field("comparison");
            let result = if kind == "ticket_work_items_third_open" {
                let stage = action.get("stage").and_then(serde_json::Value::as_u64)
                    .and_then(|value| u8::try_from(value).ok()).unwrap_or_default();
                begin_third_editor(app, ctx, context, id, field("path"), stage)
            } else {
                finish_third_editor(app, context, id, kind == "ticket_work_items_third_import")
            };
            if app.tickets.work_items.comparison_matches(context, Some(id)) {
                app.tickets.work_items.comparison_error(context, result.as_ref().err().cloned().map(|message| intcad_project::work_items::PageError::refused(intcad_project::work_items::RefusalReason::TryAgain, message)));
            }
            result
        }
        "ticket_work_items_compare_preview" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            let id = field("comparison");
            let stage = action.get("stage").and_then(serde_json::Value::as_u64)
                .and_then(|value| u8::try_from(value).ok()).unwrap_or_default();
            let result = start_work_items_picture(app, ctx, context, id, field("path"), stage);
            if let Err(error) = &result
                && app.tickets.work_items.comparison_matches(context, Some(id))
            {
                app.tickets.work_items.comparison_error(context, Some(intcad_project::work_items::PageError::unknown(error.clone())));
            }
            result
        }
        "ticket_work_items_compare" | "ticket_work_items_compare_choose"
        | "ticket_work_items_compare_prepare" | "ticket_work_items_compare_publish" | "ticket_work_items_compare_cancel" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            let id = field("comparison");
            let account = work_items_record::account_epoch(app);
            let blocked = if matches!(kind, "ticket_work_items_compare_prepare" | "ticket_work_items_compare_publish") {
                app.tickets.work_items.comparison_target_checked_out(context, id)
                    .and_then(|target| root(app).and_then(|root| session_update_blocker_error(app, &root, &target)))
            } else {
                None
            };
            let response_current = app.tickets.work_items.comparison_matches(context,
                (kind != "ticket_work_items_compare").then_some(id));
            let mut failure = None;
            let mut blocked_error = None;
            let mut typed_error = None;
            let mut wrote = None;
            let result = if let Some(blocker) = blocked {
                let details = blocker.details().to_string();
                blocked_error = Some(blocker);
                Err(details)
            } else if kind == "ticket_work_items_compare_cancel" {
                app.tickets.work_items.close_comparison(context, id).map_err(|error| {
                    let details = error.details().to_string();
                    typed_error = Some(error);
                    details
                })
            } else if app.account.is_installed() {
                pass_host(app);
                let panel = &mut app.tickets.work_items;
                let host = &app.tickets.host;
                match kind {
                    "ticket_work_items_compare" => match if !field("checkpoint").is_empty() {
                        panel.open_saved_comparison(host, context, field("checkpoint"), action["abandon"].as_bool() == Some(true))
                    } else if action["updateGoal"].as_bool() == Some(true) {
                        panel.start_goal_update(host, context, field("source"), field("tip"))
                    } else {
                        panel.start_comparison(host, context, field("source"), field("tip"))
                    } {
                        Ok(()) => Ok(()),
                        Err(error) => {
                            let details = error.details().to_string();
                            failure = Some(intcad_project::work_items::panel::ComparisonFailure::from_page(error));
                            Err(details)
                        }
                    },
                    "ticket_work_items_compare_choose" => panel.choose_comparison(host, context, id, field("path"), field("choice"))
                        .map_err(|error| {
                            let details = error.details().to_string();
                            typed_error = Some(error);
                            details
                        }),
                    "ticket_work_items_compare_publish" => match panel.publish_comparison_outcome(host, context, id, field("candidate")) {
                        Ok(root) => {
                            wrote = root;
                            Ok(())
                        }
                        Err(refused) => {
                            let details = refused.error.details().to_string();
                            failure = Some(refused);
                            Err(details)
                        }
                    },
                    _ => match panel.prepare_comparison_failure(host, context, id) {
                        Ok(()) => Ok(()),
                        Err(refused) => {
                            let details = refused.error.details().to_string();
                            failure = Some(refused);
                            Err(details)
                        }
                    },
                }
            } else {
                Err("sign in to prepare a local comparison".into())
            };
            if response_current {
                if failure.is_some() {
                    app.tickets.work_items.comparison_refused(context, failure);
                } else {
                    app.tickets.work_items.comparison_error(context, typed_error.or(blocked_error).or_else(|| {
                        result.as_ref().err().cloned().map(|message| intcad_project::work_items::PageError::refused(
                            intcad_project::work_items::RefusalReason::TryAgain, message,
                        ))
                    }));
                }
            }
            work_items_record::report_new_notice_only_write(app, wrote, account);
            result
        }
        "ticket_work_items_record_retry" | "ticket_work_items_record_now"
        | "ticket_work_items_record_inspect" | "ticket_work_items_recovery_run" | "ticket_work_items_lock_recover"
        | "ticket_work_items_recovery_force"
        | "ticket_work_items_recovery_restore" | "ticket_work_items_recovery_keep"
        | "ticket_work_items_recovery_discard" => {
            work_items_record::receive(app, ctx, kind, &action)
        }
        "ticket_work_items_create" | "ticket_work_items_edit" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            if app.tickets.work_items.snapshot().is_none() || app.tickets.work_items.context() != context {
                return Ok(()); // Delayed IPC from a different activation.
            }
            let account = work_items_record::account_epoch(app);
            let signed_in_host = app.account.is_installed();
            if signed_in_host {
                pass_host(app);
            }
            // The browser/test host must never substitute an identity for an absent native port.
            let unavailable = tickets::Host::default();
            let host = if signed_in_host { &app.tickets.host } else { &unavailable };
            let panel = &mut app.tickets.work_items;
            let draft = action.get("draft").cloned().unwrap_or_default();
            let outcome = if kind == "ticket_work_items_create" {
                serde_json::from_value(draft).map(|draft| panel.submit_create_outcome(host, context, field("request"), draft))
            } else {
                serde_json::from_value(draft).map(|draft| panel.submit_edit_outcome(host, context, field("request"), draft))
            }.map_err(|error| format!("invalid Work Item definition draft: {error}"))?;
            work_items_record::report_new_notice_only_write(app, outcome, account);
            Ok(())
        }
        "ticket_work_items_requirement_add" => {
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let context = field("context");
            if app.tickets.work_items.snapshot().is_none() || app.tickets.work_items.context() != context {
                return Ok(()); // Delayed IPC from a different activation.
            }
            let account = work_items_record::account_epoch(app);
            let signed_in_host = app.account.is_installed();
            if signed_in_host {
                pass_host(app);
            }
            let unavailable = tickets::Host::default();
            let host = if signed_in_host { &app.tickets.host } else { &unavailable };
            let panel = &mut app.tickets.work_items;
            let draft = action.get("draft").cloned().unwrap_or_default();
            let outcome = serde_json::from_value(draft)
                .map(|draft| panel.submit_requirement_outcome(host, context, field("request"), draft))
                .map_err(|error| format!("invalid Work Item requirement draft: {error}"))?;
            work_items_record::report_new_notice_only_write(app, outcome, account);
            Ok(())
        }
        "ticket_work_items_comment" if app.account.is_installed() => {
            // Re-read the native signed-in identity at dispatch. No account,
            // ref, or file path is accepted from the embedded page.
            pass_host(app);
            let account = work_items_record::account_epoch(app);
            let field = |key| action.get(key).and_then(serde_json::Value::as_str).unwrap_or_default();
            let outcome = app.tickets.work_items.submit_comment_outcome(&app.tickets.host, field("context"), field("id"),
                field("tip"), field("request"), field("text"));
            work_items_record::report_new_notice_only_write(app, outcome, account);
            Ok(())
        }
        "ticket_work_items_setup" => {
            let Some(root) = crate::tickets::root(app) else {
                return Err("the open design is not in a project".into());
            };
            crate::new_project_baseline::open_from_tickets(app, &root, false);
            Ok(())
        }
        // The view offers "Set Git name and email" when a Work Items write or a save record is
        // refused for a missing identity. It opens the same baseline form; on a repository that
        // already has a baseline the form writes `user.name` and `user.email` locally only.
        "ticket_work_items_identity" => {
            let Some(root) = crate::tickets::root(app) else {
                return Err("the open design is not in a project".into());
            };
            crate::new_project_baseline::open_from_tickets(app, &root, true);
            Ok(())
        }
        "ticket_work_items_create_project" => {
            if !enabled(app) || root(app).is_some() {
                return Err(STALE_PAGE.into());
            }
            if let Some(path) = app.session.path.clone() {
                crate::new_project::open_beside(app, &path);
            } else {
                crate::new_project::open(app);
            }
            Ok(())
        }
        "ticket_work_items_open" | "ticket_work_items_refresh" | "ticket_work_items_close" => {
            let context = action.get("context").and_then(serde_json::Value::as_str).unwrap_or_default();
            let accepted = match kind {
                "ticket_work_items_open" => action.get("id").and_then(serde_json::Value::as_str)
                    .is_some_and(|id| {
                        // The item's branch moved since the list was read (the Assistant
                        // integrated into it, say): reread exactly as Refresh does, so the item
                        // opens as it is now and what the person does next is pinned to that.
                        if app.tickets.work_items.item_moved(context, id) {
                            reread_work_items(app, context);
                        }
                        app.tickets.work_items.open(context, id)
                    }),
                "ticket_work_items_refresh" => {
                    // The legacy board and the unavailable view have no Work Items snapshot.
                    // Refresh is still a real read there: reread the tickets and the saved-changes
                    // banner. A snapshot keeps its pinned comparison open, only rereading the rest.
                    if app.tickets.work_items.snapshot().is_none() {
                        app.tickets.seen = None;
                        refresh(app);
                        work_items_record::read_again(app);
                        true
                    } else if reread_work_items(app, context) {
                        true
                    } else {
                        // A stale context or an open comparison refuses the full reread. It is
                        // still a rejected read retry: do not invalidate the banner scan or
                        // dismiss a pending decision, and never let it admit recovery.
                        false
                    }
                }
                _ => app.tickets.work_items.close(context),
            };
            accepted.then_some(()).ok_or_else(|| "the Work Items selection is no longer current".into())
        }
        "ticket_work_items_read_retry" => {
            let context = action.get("context").and_then(serde_json::Value::as_str).unwrap_or_default();
            let comparison = action.get("comparison").and_then(serde_json::Value::as_str).unwrap_or_default();
            app.tickets.work_items.retry_read(context, comparison).map_err(|error| error.details().to_string())
        }
        _ if app.tickets.work_items.snapshot().is_some() => Err("the Work Items view is read-only".into()),
        _ if kind.starts_with("ticket_") => act(app, ctx, kind, &action),
        _ => Err(format!("unknown action {kind}")),
    };
    // Open, refresh and close have just changed the read request; start the latest one now.
    work_items_read::poll(app, ctx);
    answer(app, (n, ask, done.is_ok() && app.tickets.error.is_none()));
    ctx.request_repaint();
    done
}

/// The most answers the view is told at once: more than the page sends between two states.
#[cfg(not(target_arch = "wasm32"))]
const MAX_ANSWERS: usize = 16;

/// Keep a request's answer among the latest ones the view is told.
#[cfg(not(target_arch = "wasm32"))]
fn answer(app: &mut SolveApp, answered: (u64, Option<u64>, bool)) {
    app.tickets.answered.push(answered);
    if app.tickets.answered.len() > MAX_ANSWERS {
        app.tickets.answered.remove(0);
    }
}

/// A list of text sent by the page, at most [`MAX_SENT_LINES`] long.
#[cfg(not(target_arch = "wasm32"))]
fn texts(kind: &str, name: &str, value: Option<&serde_json::Value>) -> Result<Vec<String>, String> {
    use serde_json::Value;
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) if items.len() <= MAX_SENT_LINES => {
            items.iter().map(|item| item.as_str().map(str::to_string).ok_or(format!("{kind}: an item of {name} is not text"))).collect()
        }
        Some(_) => Err(format!("{kind}: {name} must be at most {MAX_SENT_LINES} items of text")),
    }
}

/// A message of the tickets view, `{"type": "ticket_…", "ask"?: n}` ([`receive`]). Each name in
/// `TicketAction` (host.ts) has an arm here, and a test keeps the two equal:
/// - choosing what is shown: `ticket_open` (`id`), `ticket_goal_open` (`id` of a goal),
///   `ticket_close`, `ticket_expand` (`id` of a ticket or a goal), `ticket_collapse`,
///   `ticket_filter_clear`;
/// - a person's steps on a ticket seen at `revision`: `ticket_confirm` (`with_subs`, default
///   true), `ticket_decline`, `ticket_start`, `ticket_work_myself`, `ticket_done`,
///   `ticket_set_state` (`to`), `ticket_void` (`reason`), `ticket_delete`, `ticket_purge`
///   (for good), and `ticket_restore` (no revision: a void or a deleted ticket);
/// - a person's steps on a goal: `ticket_goal_void` (`reason`), `ticket_goal_restore`,
///   `ticket_goal_round` (`words`: a message that opens its next round);
/// - a person's changes: `ticket_create` (`title`, `text`, `requirements`, `parts`, `attachments`,
///   `parent`), `ticket_edit` (any of `title`, `text`, `requirements`), `ticket_waits`
///   (`waits`), `ticket_assign_parts` (the model's selection), `ticket_attach` (`id`, or null for
///   the ticket being created: the app asks for the file), `ticket_comment` (`id`, `text`,
///   `attachments`), `ticket_comment_attach` (`id`, `view`: a file the app asks for, or a picture
///   of the 3D view now, for the comment being written); `ticket_set_state` may carry `reason`;
/// - the app: `ticket_attachment` (`path`: a picture in the picture viewer, any other file in the
///   system's program), `ticket_show_parts` (`id`), `ticket_ask_draft` and `ticket_run_all`
///   (messages to the Assistant).
///
/// The store checks each step against the ticket's state and the revision the person saw; a
/// refusal is the view's error. Anything else is refused with the reason.
#[cfg(not(target_arch = "wasm32"))]
fn act(app: &mut SolveApp, ctx: &egui::Context, kind: &str, action: &serde_json::Value) -> Result<(), String> {
    use serde_json::Value;
    let text = |name: &str| action.get(name).and_then(Value::as_str);
    let id = || text("id").map(str::trim).filter(|id| tickets::number(id).is_some()).ok_or(format!("{kind}: no ticket id"));
    let goal = || text("id").map(str::trim).filter(|id| tickets::goal_number(id).is_some()).ok_or(format!("{kind}: no goal id"));
    let reason = || text("reason").map(str::trim).filter(|reason| !reason.is_empty()).map(str::to_string).ok_or(format!("{kind}: no reason"));
    let seen = || action.get("revision").and_then(Value::as_u64).ok_or(format!("{kind}: no revision"));
    let list = |name: &str| texts(kind, name, action.get(name));
    let parts = || -> Result<Vec<tickets::Part>, String> {
        match action.get("parts") {
            None | Some(Value::Null) => Ok(Vec::new()),
            Some(Value::Array(items)) if items.len() <= MAX_SENT_LINES => {
                serde_json::from_value(Value::Array(items.clone())).map_err(|error| format!("{kind}: parts: {error}"))
            }
            Some(_) => Err(format!("{kind}: parts must be at most {MAX_SENT_LINES} parts")),
        }
    };
    match kind {
        "ticket_open" => {
            let id = id()?.to_string();
            if app.tickets.selected.as_ref() != Some(&id) {
                app.tickets.commenting.clear();
            }
            app.tickets.selected = Some(id);
            app.tickets.goal = None;
            app.tickets.goal_record.clear();
            app.tickets.error = None;
            // The open ticket's record is read with the tickets.
            app.tickets.seen = None;
            refresh(app);
        }
        "ticket_goal_open" => {
            app.tickets.goal = Some(goal()?.to_string());
            app.tickets.selected = None;
            app.tickets.record.clear();
            app.tickets.commenting.clear();
            app.tickets.error = None;
            app.tickets.seen = None;
            refresh(app);
        }
        "ticket_close" => {
            app.tickets.selected = None;
            app.tickets.goal = None;
            app.tickets.commenting.clear();
            app.tickets.expanded = false;
            app.tickets.record.clear();
            app.tickets.goal_record.clear();
            app.tickets.error = None;
        }
        "ticket_expand" => {
            match goal() {
                Ok(goal) => {
                    app.tickets.goal = Some(goal.to_string());
                    app.tickets.selected = None;
                }
                Err(_) => {
                    app.tickets.selected = Some(id()?.to_string());
                    app.tickets.goal = None;
                }
            }
            app.tickets.expanded = true;
            app.tickets.seen = None;
            refresh(app);
        }
        "ticket_collapse" => app.tickets.expanded = false,
        "ticket_filter_clear" => app.tickets.filter = None,
        "ticket_confirm" => {
            let with_subs = action.get("with_subs").and_then(Value::as_bool).unwrap_or(true);
            confirm(app, id()?, seen()?, with_subs);
        }
        "ticket_decline" => {
            let (id, seen, by) = (id()?, seen()?, app.tickets.host.person());
            apply(app, |root| tickets::decline(root, id, seen, &by));
        }
        "ticket_start" => start(app, ctx, id()?, seen()?),
        "ticket_work_myself" => {
            let (id, seen, by) = (id()?, seen()?, app.tickets.host.person());
            apply(app, |root| tickets::work_myself(root, id, seen, &by));
        }
        "ticket_done" => done(app, id()?, seen()?),
        "ticket_set_state" => {
            let to = text("to").ok_or(format!("{kind}: no state"))?;
            let to: TicketState = serde_json::from_value(Value::from(to)).map_err(|_| format!("{kind}: `{to}` is not a state"))?;
            let (id, seen, by, limit) = (id()?, seen()?, app.tickets.host.person(), app.tickets.host.limit.clone());
            let reason = text("reason").map(str::to_string);
            apply(app, |root| tickets::set_state(root, id, seen, to, reason, &by, &limit));
        }
        "ticket_delete" => delete(app, id()?, seen()?),
        "ticket_purge" => purge(app, id()?, seen()?),
        "ticket_void" => {
            let (id, seen, why) = (id()?, seen()?, reason()?);
            let (by, limit) = (app.tickets.host.person(), app.tickets.host.limit.clone());
            apply(app, |root| tickets::set_state(root, id, seen, TicketState::Void, Some(why), &by, &limit));
        }
        "ticket_goal_void" => {
            let (id, why, by) = (goal()?, reason()?, app.tickets.host.person());
            apply(app, |root| tickets::goal_state(root, id, GoalState::Void, Some(&why), &by));
        }
        "ticket_goal_restore" => {
            let (id, by) = (goal()?, app.tickets.host.person());
            apply(app, |root| tickets::restore_goal(root, id, &by));
        }
        "ticket_goal_round" => {
            let (id, words) = (goal()?.to_string(), text("words").map(str::trim).filter(|w| !w.is_empty()).ok_or(format!("{kind}: no words"))?);
            start_round(app, ctx, &id, words);
        }
        "ticket_run_all" => run_all(app, ctx),
        "ticket_restore" => {
            let (id, by, limit) = (id()?, app.tickets.host.person(), app.tickets.host.limit.clone());
            apply(app, |root| tickets::restore(root, id, &by, &limit));
        }
        "ticket_create" => {
            let title = text("title").ok_or(format!("{kind}: no title"))?.to_string();
            let parent = text("parent").map(str::to_string);
            let draft = tickets::Draft {
                title,
                text: text("text").unwrap_or_default().to_string(),
                requirements: list("requirements")?,
                parts: parts()?,
                attachments: list("attachments")?,
                parent,
                ..tickets::Draft::default()
            };
            create(app, draft);
        }
        "ticket_edit" => {
            let requirements = match action.get("requirements") {
                None => None,
                lines => Some(texts(kind, "requirements", lines)?),
            };
            let change = tickets::Edit {
                title: text("title").map(str::to_string),
                text: text("text").map(str::to_string),
                requirements,
                ..tickets::Edit::default()
            };
            if change == tickets::Edit::default() {
                return Err(format!("{kind}: nothing to save"));
            }
            edit(app, id()?, seen()?, change);
        }
        "ticket_waits" => {
            let change = tickets::Edit { waits: Some(list("waits")?), ..tickets::Edit::default() };
            edit(app, id()?, seen()?, change);
        }
        "ticket_assign_parts" => {
            let (id, seen) = (id()?, seen()?);
            let selection = selected_parts(app);
            if selection.is_empty() {
                app.tickets.error = Some(tr("ui.tickets_select_first").to_string());
                return Ok(());
            }
            // 指定 adds the selection to the parts the ticket bears on.
            let mut parts = app.tickets.tickets.iter().find(|ticket| ticket.id == id).map(|ticket| ticket.parts.clone()).unwrap_or_default();
            parts.extend(selection.into_iter().filter(|part| !parts.contains(part)).collect::<Vec<_>>());
            edit(app, id, seen, tickets::Edit { parts: Some(parts), ..tickets::Edit::default() });
        }
        "ticket_attach" => {
            let to = match action.get("id") {
                None | Some(Value::Null) => None,
                Some(_) => Some(id()?.to_string()),
            };
            attach(app, to.map(Target::Ticket));
        }
        "ticket_comment" => {
            let id = id()?;
            let body = text("text").unwrap_or_default();
            let files = list("attachments")?;
            let Some(root) = root(app) else { return Err(format!("{kind}: no project")) };
            match tickets::comment(&root, id, &app.tickets.host.person(), body, &files, false) {
                Ok(_) => {
                    app.tickets.commenting.clear();
                    refresh(app);
                }
                Err(error) => app.tickets.error = Some(error.to_string()),
            }
        }
        "ticket_comment_attach" => {
            let id = id()?.to_string();
            if action.get("view").and_then(Value::as_bool).unwrap_or(false) {
                comment_view_now(app, &id, |app| crate::control::view_png(app, VIEW_PICTURE.0, VIEW_PICTURE.1));
            } else {
                attach(app, Some(Target::Comment(id)));
            }
        }
        "ticket_attachment" => open_attachment(app, text("path").ok_or(format!("{kind}: no path"))?)?,
        "ticket_show_parts" => show_parts(app, id()?),
        "ticket_ask_draft" => {
            if !connected(app) {
                app.tickets.error = Some(tr("ui.tickets_why_offline").to_string());
                app.tickets.refusal = Some(serde_json::json!({ "kind": "offline" }));
                return Ok(());
            }
            if let Err(reason) = send(app, ctx, tr("ui.tickets_ask_draft_message").to_string())
                && !reason.is_empty()
            {
                app.tickets.error = Some(reason.reading());
            }
        }
        other => return Err(format!("unknown action {other}")),
    }
    Ok(())
}

/// Where a file chosen with 加附件 goes besides a new ticket.
#[cfg(not(target_arch = "wasm32"))]
enum Target {
    Ticket(String),
    /// The comment being written on that ticket.
    Comment(String),
}

/// 加附件: the app asks for a file, takes it into the project ([`tickets::take_in`]: a file of the
/// project stays where it is, any other is copied under `attachments/`) and adds it to ticket `to`
/// as it is when the file is chosen, to the comment being written on it, or to the files of the
/// ticket being created (`None`).
#[cfg(not(target_arch = "wasm32"))]
fn attach(app: &mut SolveApp, to: Option<Target>) {
    let Some(writer) = app.account.record_writer() else {
        page_sign_in_refusal(app);
        return;
    };
    let activation = page_activation(app);
    app.pick_file(
        tr("ui.tickets_attachments"),
        &["pdf", "png", "jpg", "jpeg", "gif", "webp", "step", "stp", "dxf", "txt", "md"],
        move |app, path| {
            let (Some(path), Some(root)) = (path, root(app)) else { return };
            if !crate::save_job::signed_in_writer(app) || !writer.may_start() {
                page_sign_in_refusal(app);
                return;
            }
            if !verify_page_activation(app, activation) {
                app.tickets.error = Some(STALE_PAGE.into());
                return;
            }
            let comment = match to {
                Some(Target::Ticket(id)) => {
                    let by = app.tickets.host.person();
                    apply(app, |root| tickets::attach_file(root, &id, std::path::Path::new(&path), &by));
                    return;
                }
                Some(Target::Comment(id)) => Some(id),
                None => None,
            };
            let taken = match tickets::take_in(&root, std::path::Path::new(&path)) {
                Ok(taken) => taken,
                Err(error) => {
                    app.tickets.error = Some(error.to_string());
                    return;
                }
            };
            match comment {
                None => {
                    if !app.tickets.adding.contains(&taken) {
                        app.tickets.adding.push(taken);
                    }
                    read_pictures(&mut app.tickets, &root);
                }
                Some(id) => {
                    // Only while that ticket is still the open one: its box is where the file goes.
                    if app.tickets.selected.as_ref() == Some(&id) {
                        take_for_comment(app, &root, taken);
                    }
                }
            }
        },
    );
}

/// Add a file taken into the project to the comment being written, at most
/// [`tickets::MAX_COMMENT_FILES`].
#[cfg(not(target_arch = "wasm32"))]
fn take_for_comment(app: &mut SolveApp, root: &std::path::Path, taken: String) {
    if app.tickets.commenting.contains(&taken) {
        return;
    }
    if app.tickets.commenting.len() >= tickets::MAX_COMMENT_FILES {
        app.tickets.error = Some(format!("a comment carries at most {} files", tickets::MAX_COMMENT_FILES));
        return;
    }
    app.tickets.commenting.push(taken);
    read_pictures(&mut app.tickets, root);
}

/// 当前 3D 视图 in the comment box: `picture` takes the view as it is now, saved under the project's
/// `attachments/` and added to the comment being written on ticket `id`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn comment_view_now(app: &mut SolveApp, id: &str, picture: impl FnOnce(&SolveApp) -> Result<Vec<u8>, String>) {
    if !crate::save_job::signed_in_writer(app) {
        page_sign_in_refusal(app);
        return;
    }
    let Some(writer) = app.account.record_writer() else { return };
    let Some(root) = root(app) else { return };
    let stored = picture(app).and_then(|png| {
        check_attachment_writer(app, &writer)?;
        tickets::store_view(&root, id, &png).map_err(|error| error.to_string())
    });
    match stored {
        Ok(path) => take_for_comment(app, &root, path),
        Err(error) if writer.may_start() => app.tickets.error = Some(error),
        Err(_) => {}
    }
}

/// The agent asked, with a comment or with "finished", for a picture of the 3D view: `picture`
/// takes it as the view is now, once per line, and the store adds it to that line.
#[cfg(not(target_arch = "wasm32"))]
fn attach_comment_views(app: &mut SolveApp, writer: &crate::account::RecordWriter, picture: impl FnOnce(&mut SolveApp) -> Result<Vec<u8>, String>) {
    let Some(wanted) = app.tickets.views.iter().find(|line| !app.tickets.views_tried.contains(line)).cloned() else { return };
    let Some(root) = root(app) else { return };
    let Some(captured) = capture_for_writer(app, writer, picture) else { return };
    app.tickets.views_tried.insert(wanted.clone());
    let (id, at) = wanted;
    match captured.and_then(|png| tickets::comment_view(&root, &id, &at, &png).map_err(|error| error.to_string())) {
        Ok(_) => refresh(app),
        Err(error) => log::warn!("the 3D view's picture for a line of {id} was not added: {error}"),
    }
}

/// A revoked capture leaves the stored request pending for the next live writer.
#[cfg(not(target_arch = "wasm32"))]
fn capture_for_writer(
    app: &mut SolveApp, writer: &crate::account::RecordWriter, picture: impl FnOnce(&mut SolveApp) -> Result<Vec<u8>, String>,
) -> Option<Result<Vec<u8>, String>> {
    if !writer.may_start() {
        return None;
    }
    let captured = picture(app);
    check_attachment_writer(app, writer).ok()?;
    Some(captured)
}

#[cfg(not(target_arch = "wasm32"))]
fn check_attachment_writer(app: &mut SolveApp, writer: &crate::account::RecordWriter) -> Result<(), String> {
    writer.may_start().then_some(()).ok_or_else(|| page_sign_in_refusal(app))
}

/// Open an attachment the view names: only a path one of the live tickets carries. A picture opens
/// in the picture viewer over the app with that ticket's other pictures; any other file in the
/// system's program for it.
#[cfg(not(target_arch = "wasm32"))]
fn open_attachment(app: &mut SolveApp, path: &str) -> Result<(), String> {
    let root = root(app).ok_or("ticket_attachment: no project")?;
    // The files of the ticket, comment or line that carries it, in their order.
    let carried: Vec<String> = match app.tickets.tickets.iter().find(|ticket| !ticket.deleted && ticket.attachments.iter().any(|file| file == path)) {
        Some(ticket) => ticket.attachments.clone(),
        None => app
            .tickets
            .record
            .iter()
            .map(|event| &event.attachments)
            .chain(std::iter::once(&app.tickets.commenting))
            .find(|files| files.iter().any(|file| file == path))
            .cloned()
            .ok_or("ticket_attachment: no ticket or comment carries that file")?,
    };
    let shown: Vec<(Arc<Vec<u8>>, String)> = carried
        .iter()
        .filter_map(|file| app.tickets.pictures.get(file).map(|(_, bytes)| (Arc::clone(bytes), file.rsplit('/').next().unwrap_or(file).to_string())))
        .collect();
    if app.tickets.pictures.contains_key(path) {
        let at = carried.iter().filter(|file| app.tickets.pictures.contains_key(*file)).position(|file| file == path).unwrap_or(0);
        crate::agent_chat::show_pictures(app, shown, at);
        return Ok(());
    }
    // The file as it is now: still in the project folder, not a link out of it, not the app's own
    // folder.
    let Some(full) = tickets::in_project(&root, path) else {
        app.tickets.error = Some(format!("{path}: the file is no longer in the project"));
        return Ok(());
    };
    match &app.services.open_file {
        Some(open) => open(&full.to_string_lossy()),
        None => app.tickets.error = Some(format!("{path}: no program opens files here")),
    }
    Ok(())
}

/// A placement's path from the root: its own id after those of the placements it sits in.
#[cfg(not(target_arch = "wasm32"))]
fn placement_path(doc: &solidcraft_engine::doc::Document, id: u64) -> Option<Vec<u64>> {
    let mut path = vec![id];
    let mut at = doc.occurrences.iter().find(|o| o.id == id)?;
    for _ in 0..16 {
        if at.parent == 0 {
            return Some(path);
        }
        at = doc.occurrences.iter().find(|outer| outer.component == at.parent)?;
        path.insert(0, at.id);
    }
    None
}

/// 点票上的件: the parts ticket `id` bears on, selected together in the model, so the 3D view
/// highlights them and the tree shows them. A part the model no longer has is said, not guessed.
#[cfg(not(target_arch = "wasm32"))]
fn show_parts(app: &mut SolveApp, id: &str) {
    use solidcraft_engine::Sel;
    let Some(parts) = app.tickets.tickets.iter().find(|ticket| ticket.id == id && !ticket.deleted).map(|ticket| ticket.parts.clone()) else { return };
    let doc = &app.session.doc;
    let world = crate::open_meshing::session_world(&app.session);
    let mut items: Vec<Sel> = Vec::new();
    let mut missing: Vec<String> = Vec::new();
    for part in &parts {
        let found: Vec<Sel> = match part.kind.as_str() {
            "body" => world.body(&part.id).is_some().then(|| Sel::Body { name: part.id.clone() }).into_iter().collect(),
            _ => {
                let components: Vec<u64> = doc.components.iter().filter(|c| c.name == part.id).map(|c| c.id).collect();
                doc.occurrences
                    .iter()
                    .filter(|o| components.contains(&o.component))
                    .filter_map(|o| placement_path(doc, o.id))
                    .map(|path| Sel::Occurrence { path })
                    .collect()
            }
        };
        if found.is_empty() {
            missing.push(part.id.clone());
        }
        items.extend(found);
    }
    if !items.is_empty() {
        let _ = app.run("select.set", serde_json::json!({ "items": items }));
        crate::browser::reveal_pick(app);
    }
    if !missing.is_empty() {
        app.tickets.error = Some(trf("ui.tickets_parts_missing", &[("parts", &missing.join(", "))]));
    }
}

/// The tickets view's words, by the names the page gives them (`TicketStringKey` in
/// packages/assistant-web/src/host.ts; a test keeps the two equal).
#[cfg(not(target_arch = "wasm32"))]
fn page_strings() -> serde_json::Map<String, serde_json::Value> {
    [
        ("ticketsSignInToChange", "ui.tickets_sign_in_to_change"),
        ("ticketsSignInAction", "account.prompt_sign_in"),
        ("ticketsProjectChanged", "ui.tickets_project_changed"),
        ("workItemsRecoverySignInWait", "ui.work_items_recovery_sign_in_wait"),
        ("workItemsTitle", "ui.work_items_title"),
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
        ("workItemsCopyRegion", "ui.work_items_copy_region"),
        ("workItemsCopyEditingContribution", "ui.work_items_copy_editing_contribution"),
        ("workItemsCopyEditingUnnamed", "ui.work_items_copy_editing_unnamed"),
        ("workItemsCopyEditingResult", "ui.work_items_copy_editing_result"),
        ("workItemsCopyDetached", "ui.work_items_copy_detached"),
        ("workItemsCopyReading", "ui.work_items_copy_reading"),
        ("workItemsContributionUnnamed", "ui.work_items_contribution_unnamed"),
        ("workItemsContributionBy", "ui.work_items_contribution_by"),
        ("workItemsContributionReading", "ui.work_items_contribution_reading"),
        ("workItemsContributionStart", "ui.work_items_contribution_start"),
        ("workItemsContributionHeading", "ui.work_items_contribution_heading"),
        ("workItemsContributionLabel", "ui.work_items_contribution_label"),
        ("workItemsContributionLabelHint", "ui.work_items_contribution_label_hint"),
        ("workItemsContributionFolder", "ui.work_items_contribution_folder"),
        ("workItemsContributionFolderHint", "ui.work_items_contribution_folder_hint"),
        ("workItemsContributionCreate", "ui.work_items_contribution_create"),
        ("workItemsContributionCheck", "ui.work_items_contribution_check"),
        ("workItemsContributionCancel", "ui.work_items_contribution_cancel"),
        ("workItemsContributionPlanning", "ui.work_items_contribution_planning"),
        ("workItemsContributionStarting", "ui.work_items_contribution_starting"),
        ("workItemsContributionStarted", "ui.work_items_contribution_started"),
        ("workItemsContributionOpen", "ui.work_items_contribution_open"),
        ("workItemsContributionInWindow", "ui.work_items_contribution_in_window"),
        ("workItemsContributionStale", "ui.work_items_contribution_stale"),
        ("workItemsContributionRefused", "ui.work_items_contribution_refused"),
        ("workItemsSetupAction", "ui.work_items_setup_action"),
        ("workItemsSetupHint", "ui.work_items_setup_hint"),
        ("workItemsRecordRecording", "ui.work_items_record_recording"),
        ("workItemsRecordFileSaved", "ui.work_items_record_file_saved"),
        ("workItemsRecordVersionMissing", "ui.work_items_record_version_missing"),
        ("workItemsRecordVersionUnverified", "ui.work_items_record_version_unverified"),
        ("workItemsRecordRecorded", "ui.work_items_record_recorded_plain"),
        ("workItemsRecordNoChange", "ui.work_items_record_no_change"),
        ("workItemsRecordCheckSettled", "ui.work_items_record_check_settled"),
        ("workItemsRecordSuperseded", "ui.work_items_record_superseded"),
        ("workItemsRecordSupersededSaveAgain", "ui.work_items_record_superseded_save_again"),
        ("workItemsRecordNotRecorded", "ui.work_items_record_not_recorded_plain"),
        ("workItemsRecordRetry", "ui.work_items_record_retry"),
        ("workItemsRecordIdentity", "ui.work_items_record_identity"),
        ("workItemsRecordUnrecordedTitle", "ui.work_items_record_unrecorded_title"),
        ("workItemsRecordUnrecordedHint", "ui.work_items_record_unrecorded_hint_plain"),
        ("workItemsRecordNow", "ui.work_items_record_now"),
        ("workItemsRecordInspect", "ui.work_items_record_inspect"),
        ("workItemsRecordInspectChanges", "ui.work_items_record_inspect_changes"),
        ("workItemsCreateProjectForDesign", "ui.work_items_create_project_for_design"),
        ("workItemsCopyEditingGoal", "ui.work_items_copy_editing_goal"),
        ("workItemsCopyEditing", "ui.work_items_copy_editing"),
        ("workItemsCopyReturnMain", "ui.work_items_copy_return_main"),
        ("workItemsCopyMainUnavailable", "ui.work_items_copy_main_unavailable"),
        ("workItemsGoalHomeEmpty", "ui.work_items_goal_home_empty"),
        ("workItemsGoalHomeLoading", "ui.work_items_goal_home_loading"),
        ("workItemsGoalNew", "ui.work_items_goal_new"),
        ("workItemsGoalManual", "ui.work_items_goal_manual"),
        ("workItemsManualDescription", "ui.work_items_manual_description"),
        ("workItemsManualBack", "ui.work_items_manual_back"),
        ("workItemsManualDestination", "ui.work_items_manual_destination"),
        ("workItemsManualMerge", "ui.work_items_manual_merge"),
        ("workItemsManualMergeCopy", "ui.work_items_manual_merge_copy"),
        ("workItemsManualCopyNumber", "ui.work_items_manual_copy_number"),
        ("workItemsManualOtherNumber", "ui.work_items_manual_other_number"),
        ("workItemsManualUpdate", "ui.work_items_manual_update"),
        ("workItemsManualSaved", "ui.work_items_manual_saved"),
        ("workItemsManualResume", "ui.work_items_manual_resume"),
        ("workItemsManualAbandon", "ui.work_items_manual_abandon"),
        ("workItemsManualHandBack", "ui.work_items_manual_hand_back"),
        ("workItemsAcceptDestinationChanged", "ui.work_items_accept_destination_changed"),
        ("workItemsAcceptAskAssistant", "ui.work_items_accept_ask_assistant"),
        ("workItemsGoalCompleted", "ui.work_items_goal_completed"),
        ("workItemsGoalHere", "ui.work_items_goal_here"),
        ("workItemsGoalLegacy", "ui.work_items_goal_legacy"),
        ("workItemsGoalStopped", "ui.work_items_goal_stopped"),
        ("workItemsGoalContinue", "ui.work_items_goal_continue"),
        ("workItemsGoalContinueMissed", "ui.work_items_goal_continue_missed"),
        ("workItemsGoalContinueUnavailable", "ui.work_items_goal_continue_unavailable"),
        ("workItemsGoalWorking", "ui.work_items_goal_working"),
        // The goal card says the bound Assistant waits for the person with the chat's own words.
        ("workItemsGoalWaiting", "ui.agent_chat_waiting"),
        ("workItemsGoalProgress", "ui.work_items_goal_progress"),
        ("workItemsGoalConfirmRequirements", "ui.work_items_goal_confirm_requirements"),
        ("workItemsGoalDecide", "ui.work_items_goal_decide"),
        ("workItemsGoalReviewWork", "ui.work_items_goal_review_work"),
        ("workItemsDecisionReview", "ui.work_items_decision_review"),
        ("workItemsDecisionChoose", "ui.work_items_decision_choose"),
        ("workItemsDecisionLater", "ui.work_items_decision_later"),
        ("workItemsDecisionNone", "ui.work_items_decision_none"),
        ("workItemsDecisionReason", "ui.work_items_inbox_reason"),
        ("workItemsDecisionNoPicture", "ui.work_items_decision_no_picture"),
        ("workItemsDecisionUnverified", "ui.work_items_decision_unverified"),
        ("workItemsDecisionRequirementChanged", "ui.work_items_decision_requirement_changed"),
        ("workItemsDecisionCheckChanged", "ui.work_items_decision_check_changed"),
        ("workItemsDecisionRecording", "ui.work_items_decision_recording"),
        ("workItemsDecisionWaiver", "ui.work_items_decision_waiver"),
        ("workItemsDecisionPreview", "ui.work_items_decision_preview"),
        ("workItemsDecisionBack", "ui.work_items_decision_back"),
        ("workItemsDecisionOrbit", "ui.work_items_decision_orbit"),
        ("workItemsDecisionCamera", "ui.work_items_decision_camera"),
        ("workItemsDecisionResetView", "ui.work_items_decision_reset_view"),
        ("workItemsGoalViewResult", "ui.work_items_goal_view_result"),
        ("workItemsGoalDelivered", "ui.work_items_goal_delivered"),
        ("workItemsGoalUndone", "ui.work_items_goal_undone"),
        ("workItemsGoalProblem", "ui.work_items_goal_problem"),
        ("workItemsGoalFetched", "ui.work_items_goal_fetched"),
        ("workItemsGoalDestinationMissing", "ui.work_items_goal_destination_missing"),
        ("workItemsGoalChooseDestination", "ui.work_items_goal_choose_destination"),
        ("workItemsGoalDestinationUnverified", "ui.work_items_goal_destination_unverified"),
        ("workItemsGoalNoAvailableDestination", "ui.work_items_goal_no_available_destination"),
        ("workItemsInboxIncomplete", "ui.work_items_inbox_incomplete"),
        ("workItemsGoalReviewReady", "ui.work_items_goal_review_ready"),
        ("workItemsGoalReadyToClose", "ui.work_items_goal_ready_to_close"),
        ("workItemsGoalRequirementsStep", "ui.work_items_goal_requirements_step"),
        ("workItemsGoalTasksStep", "ui.work_items_goal_tasks_step"),
        ("workItemsGoalChecksStep", "ui.work_items_goal_checks_step"),
        ("workItemsGoalDeliveryStep", "ui.work_items_goal_delivery_step"),
        ("workItemsGoalRequirementsLater", "ui.work_items_goal_requirements_later"),
        ("workItemsGoalTasksLater", "ui.work_items_goal_tasks_later"),
        ("workItemsGoalChecksLater", "ui.work_items_goal_checks_later"),
        ("workItemsGoalDeliveryLater", "ui.work_items_goal_delivery_later"),
        ("workItemsGoalRequirementsMet", "ui.work_items_goal_requirements_met"),
        ("workItemsGoalTaskCount", "ui.work_items_goal_task_count"),
        ("workItemsGoalWaiverCount", "ui.work_items_goal_waiver_count"),
        ("workItemsGoalCheckPending", "ui.work_items_goal_check_pending"),
        ("workItemsGoalCheckPass", "ui.work_items_goal_check_pass"),
        ("workItemsGoalCheckMiss", "ui.work_items_goal_check_miss"),
        ("workItemsGoalCheckWaived", "ui.work_items_goal_check_waived"),
        ("workItemsGoalCheckUncovered", "ui.work_items_goal_check_uncovered"),
        ("workItemsGoalCheckUnknown", "ui.work_items_goal_check_unknown"),
        ("workItemsGoalNoDestination", "ui.work_items_goal_no_destination"),
        ("workItemsGoalRecordedClosure", "ui.work_items_goal_recorded_closure"),
        ("workItemsGoalActivityChecked", "ui.work_items_goal_activity_checked"),
        ("workItemsGoalActivityDecided", "ui.work_items_goal_activity_decided"),
        ("workItemsRecordCloseInspection", "ui.work_items_record_close_inspection"),
        ("workItemsRecordInspectClose", "ui.work_items_record_inspect_close"),
        ("workItemsRecordBase", "ui.work_items_record_base"),
        ("workItemsRecordCurrent", "ui.work_items_record_current"),
        ("workItemsRecordManual", "ui.work_items_record_manual"),
        ("workItemsRecordRecoveryError", "ui.work_items_record_recovery_error"),
        ("workItemsRecoveryCompleted", "ui.work_items_recovery_completed"),
        ("workItemsRecoveryNotApplied", "ui.work_items_recovery_not_applied"),
        ("workItemsRecoveryUndone", "ui.work_items_recovery_undone"),
        ("workItemsRecoveryWaiting", "ui.work_items_recovery_waiting"),
        ("workItemsRecoveryForce", "ui.work_items_recovery_force"),
        ("workItemsRecoveryForceWarning", "ui.work_items_recovery_force_warning"),
        ("workItemsRecoveryRestore", "ui.work_items_recovery_restore"),
        ("workItemsRecoveryKeep", "ui.work_items_recovery_keep"),
        ("workItemsRecoveryKept", "ui.work_items_recovery_kept"),
        ("workItemsPublishOpenTask", "ui.work_items_publish_open_task"),
        ("workItemsRecoveryReplace", "ui.work_items_recovery_replace"),
        ("workItemsRecoveryDiffer", "ui.work_items_recovery_differ"),
        ("workItemsRecoveryManualOnly", "ui.work_items_recovery_manual_only"),
        ("workItemsRecoveryRunning", "ui.work_items_recovery_running"),
        ("workItemsRecoveryDiscard", "ui.work_items_recovery_discard"),
        ("workItemsRecoveryDiscardConfirm", "ui.work_items_recovery_discard_confirm"),
        ("workItemsRecoveryDiscardAction", "ui.work_items_recovery_discard_action"),
        ("workItemsRecoveryDiscardCancel", "ui.work_items_recovery_discard_cancel"),
        ("workItemsRecordSignIn", "ui.work_items_record_sign_in"),
        ("workItemsRecordSignInSummary", "ui.work_items_record_sign_in_summary"),
        ("workItemsRecordSignInNext", "ui.work_items_record_sign_in_next"),
        ("workItemsSignInUnavailable", "ui.work_items_sign_in_unavailable"),
        ("workItemsLockNotice", "ui.work_items_lock_notice"),
        ("workItemsLockRecover", "ui.work_items_lock_recover"),
        ("workItemsSessionEditing", "ui.work_items_session_editing"),
        ("workItemsTechnicalDetails", "ui.work_items_technical_details"),
        ("workItemsTechnicalCopy", "ui.work_items_technical_copy"),
        ("workItemsErrorIncomplete", "ui.work_items_error_incomplete"),
        ("workItemsErrorIncompleteNext", "ui.work_items_error_incomplete_next"),
        ("workItemsErrorLegacyWrite", "ui.work_items_error_legacy_write"),
        ("workItemsErrorLegacyWriteNext", "ui.work_items_error_legacy_write_next"),
        ("workItemsRetryRead", "ui.work_items_retry_read"),
        ("workItemsNew", "ui.work_items_new"),
        ("workItemsEdit", "ui.work_items_edit"),
        ("workItemsCreate", "ui.work_items_create"),
        ("workItemsSave", "ui.work_items_save"),
        ("workItemsKind", "ui.work_items_kind"),
        ("workItemsKindGoal", "ui.work_items_kind_goal"),
        ("workItemsKindTicket", "ui.work_items_kind_ticket"),
        ("workItemsKindRequirement", "ui.work_items_kind_requirement"),
        ("workItemsKindDecision", "ui.work_items_kind_decision"),
        ("workItemsDescription", "ui.work_items_description"),
        ("workItemsBase", "ui.work_items_base"),
        ("workItemsEditTarget", "ui.work_items_edit_target"),
        ("workItemsUpdatedPin", "ui.work_items_updated_pin"),
        ("workItemsUseUpdated", "ui.work_items_use_updated"),
        ("workItemsDefStale", "ui.work_items_def_stale"),
        ("workItemsDefExclusive", "ui.work_items_def_exclusive_plain"),
        ("workItemsDefRecording", "ui.work_items_def_recording"),
        ("workItemsDefRecorded", "ui.work_items_def_recorded"),
        ("workItemsDefAdmission", "ui.work_items_def_admission"),
        ("workItemsDefRefused", "ui.work_items_def_refused"),
        ("workItemsDefUncertain", "ui.work_items_def_uncertain_plain"),
        ("workItemsDefMissingReceipt", "ui.work_items_def_missing_receipt_plain"),
        ("workItemsDefNativeDetail", "ui.work_items_def_native_detail"),
        ("workItemsDefRetainedDraft", "ui.work_items_def_retained_draft"),
        ("workItemsRefresh", "ui.work_items_refresh"),
        ("workItemsReadOnly", "ui.work_items_read_only"),
        ("workItemsEmpty", "ui.work_items_empty"),
        ("workItemsNoProject", "ui.work_items_no_project"),
        ("workItemsFieldTitle", "ui.work_items_field_title"),
        ("workItemsHandoffIntent", "ui.work_items_handoff_intent"),
        ("workItemsHandoffDesign", "ui.work_items_handoff_design"),
        ("workItemsHandoffRequirements", "ui.work_items_handoff_requirements"),
        ("workItemsHandoffExtract", "ui.work_items_handoff_extract"),
        ("workItemsHandoffSubmit", "ui.work_items_handoff_submit"),
        ("workItemsHandoffRecording", "ui.work_items_handoff_recording"),
        ("workItemsHandoffRecorded", "ui.work_items_handoff_recorded"),
        ("workItemsHandoffOpen", "ui.work_items_handoff_open"),
        ("workItemsHandoffOpenConnections", "ui.work_items_handoff_open_connections"),
        ("workItemsHandoffBound", "ui.work_items_handoff_bound"),
        ("workItemsHandoffUnverified", "ui.work_items_handoff_unverified"),
        ("workItemsHandoffUnlinked", "ui.work_items_handoff_unlinked"),
        ("workItemsHandoffPartial", "ui.work_items_handoff_partial"),
        ("workItemsHandoffFinish", "ui.work_items_handoff_finish"),
        ("workItemsHandoffRecheck", "ui.work_items_handoff_recheck"),
        ("workItemsHandoffChecks", "ui.work_items_handoff_checks"),
        ("workItemsHandoffChecksHint", "ui.work_items_handoff_checks_hint"),
        ("workItemsHandoffVolumeInvalid", "ui.work_items_handoff_volume_invalid"),
        ("workItemsHandoffEnvelopeInvalid", "ui.work_items_handoff_envelope_invalid"),
        ("workItemsHandoffLimitTooLarge", "ui.work_items_handoff_limit_too_large"),
        ("workItemsHandoffLimitsCleared", "ui.work_items_handoff_limits_cleared"),
        ("workItemsActivity", "ui.work_items_activity"),
        ("workItemsComment", "ui.work_items_comment"),
        ("workItemsCancel", "ui.work_items_cancel"),
        ("workItemsRepair", "ui.work_items_repair"),
        ("workItemsDivergent", "ui.work_items_divergent"),
        ("workItemsLocations", "ui.work_items_locations"),
        ("workItemsRelationParent", "ui.work_items_relation_parent"),
        ("workItemsRelationRequires", "ui.work_items_relation_requires"),
        ("workItemsRelationResolves", "ui.work_items_relation_resolves"),
        ("workItemsRelationOther", "ui.work_items_relation_other"),
        ("workItemsUnverified", "ui.work_items_unverified"),
        ("workItemsSubmitComment", "ui.work_items_submit_comment"),
        ("workItemsCommentStale", "ui.work_items_comment_stale"),
        ("workItemsCommentRecorded", "ui.work_items_comment_recorded"),
        ("workItemsCommentRecording", "ui.work_items_comment_recording"),
        ("workItemsCommentRecovery", "ui.work_items_comment_recovery"),
        ("workItemsCommentUncertain", "ui.work_items_comment_uncertain_plain"),
        ("workItemsOrphanDraft", "ui.work_items_orphan_draft"),
        ("workItemsCopyDraft", "ui.work_items_copy_draft"),
        ("workItemsCompare", "ui.work_items_compare"),
        ("workItemsAncestor", "ui.work_items_ancestor"),
        ("workItemsCurrent", "ui.work_items_current"),
        ("workItemsIncoming", "ui.work_items_incoming"),
        ("workItemsKeepCurrent", "ui.work_items_keep_current"),
        ("workItemsTakeIncoming", "ui.work_items_take_incoming"),
        ("workItemsUnresolved", "ui.work_items_unresolved"),
        ("workItemsFileAbsent", "ui.work_items_file_absent"),
        ("workItemsPrepare", "ui.work_items_prepare"),
        ("workItemsCandidate", "ui.work_items_candidate_plain"),
        ("workItemsPublishTask", "ui.work_items_publish_task"),
        ("workItemsTaskPublished", "ui.work_items_task_published_plain"),
        ("workItemsPublishScope", "ui.work_items_publish_scope_plain"),
        ("workItemsCloseComparison", "ui.work_items_close_comparison"),
        ("workItemsDeliveryTarget", "ui.work_items_delivery_target"),
        ("workItemsDeliveryOpenInWindow", "ui.work_items_delivery_open_in_window"),
        ("workItemsDeliveryWindowUpdate", "ui.work_items_delivery_window_update_plain"),
        ("workItemsDeliverySource", "ui.work_items_delivery_source_plain"),
        ("workItemsDeliveryOpen", "ui.work_items_delivery_open"),
        ("workItemsDeliveryHeading", "ui.work_items_delivery_heading"),
        ("workItemsDeliveryPrepare", "ui.work_items_delivery_prepare"),
        ("workItemsDeliveryFrozen", "ui.work_items_delivery_frozen"),
        ("workItemsDeliveryScope", "ui.work_items_delivery_scope_plain"),
        ("workItemsDeliveryConfirm", "ui.work_items_delivery_confirm"),
        ("workItemsDeliveryConfirmTo", "ui.work_items_delivery_confirm_to"),
        ("workItemsActorYou", "ui.work_items_actor_you"),
        ("workItemsActorAssistantForYou", "ui.work_items_actor_assistant_for_you"),
        ("workItemsActorAnother", "ui.work_items_actor_another"),
        ("workItemsActorAnAccount", "ui.work_items_actor_an_account"),
        ("workItemsActorNotRecorded", "ui.work_items_actor_not_recorded"),
        ("workItemsDeliveryRecorded", "ui.work_items_delivery_recorded_plain"),
        ("workItemsDeliveryBlocked", "ui.work_items_delivery_blocked"),
        ("workItemsDeliveryNoChanges", "ui.work_items_delivery_no_changes"),
        ("workItemsDeliveryModels", "ui.work_items_delivery_models"),
        ("workItemsDeliveryValidated", "ui.work_items_delivery_validated"),
        ("workItemsHistoryOpen", "ui.work_items_history_open"),
        ("workItemsHistoryClose", "ui.work_items_history_close"),
        ("workItemsHistoryScope", "ui.work_items_history_scope"),
        ("workItemsHistoryBranch", "ui.work_items_history_branch"),
        ("workItemsHistoryChoose", "ui.work_items_history_choose"),
        ("workItemsHistoryReload", "ui.work_items_history_reload"),
        ("workItemsHistoryInspect", "ui.work_items_history_inspect"),
        ("workItemsHistoryTargetsPending", "ui.work_items_history_targets_pending_plain"),
        ("workItemsHistoryTargetsLimited", "ui.work_items_history_targets_limited_plain"),
        ("workItemsHistoryTargetsUnavailable", "ui.work_items_history_targets_unavailable_plain"),
        ("workItemsHistoryTargetsEmpty", "ui.work_items_history_targets_empty_plain"),
        ("workItemsHistoryPending", "ui.work_items_history_pending"),
        ("workItemsHistoryStale", "ui.work_items_history_stale_plain"),
        ("workItemsHistoryLimited", "ui.work_items_history_limited"),
        ("workItemsHistoryIncomplete", "ui.work_items_history_incomplete"),
        ("workItemsHistoryEmpty", "ui.work_items_history_empty_plain"),
        ("workItemsHistoryCommit", "ui.work_items_history_commit"),
        ("workItemsHistoryPath", "ui.work_items_history_path"),
        ("workItemsHistoryActor", "ui.work_items_history_actor"),
        ("workItemsHistoryTarget", "ui.work_items_history_target"),
        ("workItemsHistorySource", "ui.work_items_history_source"),
        ("workItemsHistoryCandidate", "ui.work_items_history_candidate"),
        ("workItemsHistoryDecision", "ui.work_items_history_decision"),
        ("workItemsHistoryPresent", "ui.work_items_history_present"),
        ("workItemsHistoryAbsent", "ui.work_items_history_absent"),
        ("workItemsHistoryUndone", "ui.work_items_history_undone"),
        ("workItemsHistoryNotUndone", "ui.work_items_history_not_undone"),
        ("workItemsSnapshotOpen", "ui.work_items_snapshot_open"),
        ("workItemsSnapshotHeading", "ui.work_items_snapshot_heading"),
        ("workItemsSnapshotClose", "ui.work_items_snapshot_close"),
        ("workItemsSnapshotScope", "ui.work_items_snapshot_scope"),
        ("workItemsSnapshotCommit", "ui.work_items_snapshot_commit"),
        ("workItemsSnapshotModel", "ui.work_items_snapshot_model"),
        ("workItemsSnapshotChoose", "ui.work_items_snapshot_choose"),
        ("workItemsSnapshotPath", "ui.work_items_snapshot_path"),
        ("workItemsSnapshotPicture", "ui.work_items_snapshot_picture"),
        ("workItemsSnapshotReading", "ui.work_items_snapshot_reading"),
        ("workItemsSnapshotBuilding", "ui.work_items_snapshot_building"),
        ("workItemsSnapshotReady", "ui.work_items_snapshot_ready"),
        ("workItemsSnapshotEmpty", "ui.work_items_snapshot_empty"),
        ("workItemsSnapshotStale", "ui.work_items_snapshot_stale"),
        ("workItemsSnapshotBusy", "ui.work_items_snapshot_busy"),
        ("workItemsSnapshotLimited", "ui.work_items_snapshot_limited"),
        ("workItemsSnapshotIncomplete", "ui.work_items_snapshot_incomplete"),
        ("workItemsSnapshotUnsupported", "ui.work_items_snapshot_unsupported"),
        ("workItemsSnapshotRefused", "ui.work_items_snapshot_refused"),
        ("workItemsSnapshotRequestLimit", "ui.work_items_snapshot_request_limit"),
        ("workItemsSnapshotRenderFailed", "ui.work_items_snapshot_render_failed"),
        ("workItemsSnapshotDefinition", "ui.work_items_snapshot_definition"),
        ("workItemsSnapshotActivity", "ui.work_items_snapshot_activity"),
        ("workItemsSnapshotNoActivity", "ui.work_items_snapshot_no_activity"),
        ("workItemsSnapshotNotices", "ui.work_items_snapshot_notices"),
        ("workItemsSnapshotNoticesOverflow", "ui.work_items_snapshot_notices_overflow"),
        ("workItemsSnapshotJsonBlobSize", "ui.work_items_snapshot_json_blob_size"),
        ("workItemsSnapshotJsonParserLimit", "ui.work_items_snapshot_json_parser_limit"),
        ("workItemsSnapshotJsonUnreadable", "ui.work_items_snapshot_json_unreadable"),
        ("workItemsResultInspect", "ui.work_items_result_inspect"),
        ("workItemsResultHeading", "ui.work_items_result_heading"),
        ("workItemsResultClose", "ui.work_items_result_close"),
        ("workItemsResultScope", "ui.work_items_result_scope"),
        ("workItemsResultOperation", "ui.work_items_result_operation"),
        ("workItemsResultUndo", "ui.work_items_result_undo"),
        ("workItemsResultPartial", "ui.work_items_result_partial"),
        ("workItemsResultRestorePath", "ui.work_items_result_restore_path"),
        ("workItemsResultRestoreVersion", "ui.work_items_result_restore_version"),
        ("workItemsResultVersionDelivery", "ui.work_items_result_version_delivery"),
        ("workItemsResultVersionParent", "ui.work_items_result_version_parent"),
        ("workItemsResultParent", "ui.work_items_result_parent"),
        ("workItemsResultCommit", "ui.work_items_result_commit"),
        ("workItemsResultChangedPaths", "ui.work_items_result_changed_paths"),
        ("workItemsResultEvidence", "ui.work_items_result_evidence"),
        ("workItemsResultEvidenceOverflow", "ui.work_items_result_evidence_overflow"),
        ("workItemsResultNoEvidence", "ui.work_items_result_no_evidence"),
        ("workItemsResultActorNote", "ui.work_items_result_actor_note"),
        ("workItemsResultDefinitionAbsent", "ui.work_items_result_definition_absent_plain"),
        ("workItemsResultDefinitionAbsentRestore", "ui.work_items_result_definition_absent_restore_plain"),
        ("workItemsResultDefinition", "ui.work_items_result_definition"),
        ("workItemsResultActivity", "ui.work_items_result_activity"),
        ("workItemsResultNoActivity", "ui.work_items_result_no_activity"),
        ("workItemsResultCheckClaim", "ui.work_items_result_check_claim"),
        ("workItemsResultClosureClaim", "ui.work_items_result_closure_claim"),
        ("workItemsResultRecomputedPass", "ui.work_items_result_recomputed_pass"),
        ("workItemsResultRecomputedMiss", "ui.work_items_result_recomputed_miss"),
        ("workItemsResultRecomputedUnmeasured", "ui.work_items_result_recomputed_unmeasured"),
        ("workItemsResultEvidenceStale", "ui.work_items_result_evidence_stale"),
        ("workItemsResultEvidenceUnverified", "ui.work_items_result_evidence_unverified"),
        ("workItemsResultReading", "ui.work_items_result_reading"),
        ("workItemsResultBuilding", "ui.work_items_result_building"),
        ("workItemsResultReady", "ui.work_items_result_ready"),
        ("workItemsResultEmpty", "ui.work_items_result_empty"),
        ("workItemsResultStale", "ui.work_items_result_stale"),
        ("workItemsResultBusy", "ui.work_items_result_busy"),
        ("workItemsResultLimited", "ui.work_items_result_limited"),
        ("workItemsResultIncomplete", "ui.work_items_result_incomplete"),
        ("workItemsResultUnsupported", "ui.work_items_result_unsupported"),
        ("workItemsResultRefused", "ui.work_items_result_refused"),
        ("workItemsResultRequestLimit", "ui.work_items_result_request_limit"),
        ("workItemsResultRenderFailed", "ui.work_items_result_render_failed"),
        ("workItemsResultModel", "ui.work_items_result_model"),
        ("workItemsResultChoose", "ui.work_items_result_choose"),
        ("workItemsResultPath", "ui.work_items_result_path"),
        ("workItemsChangeUndo", "ui.work_items_change_undo"),
        ("workItemsChangeRestore", "ui.work_items_change_restore"),
        ("workItemsChangeClose", "ui.work_items_change_close"),
        ("workItemsChangePreviewRestore", "ui.work_items_change_preview_restore"),
        ("workItemsChangeConfirmUndo", "ui.work_items_change_confirm_undo"),
        ("workItemsChangeConfirmRestore", "ui.work_items_change_confirm_restore"),
        ("workItemsChangeUndoScope", "ui.work_items_change_undo_scope_plain"),
        ("workItemsChangeWindowUpdate", "ui.work_items_change_window_update_plain"),
        ("workItemsChangeRestoreScope", "ui.work_items_change_restore_scope"),
        ("workItemsChangeRestoreWriteScope", "ui.work_items_change_restore_write_scope_plain"),
        ("workItemsChangeVersion", "ui.work_items_change_version"),
        ("workItemsChangeChooseVersion", "ui.work_items_change_choose_version"),
        ("workItemsChangeDeliveryVersion", "ui.work_items_change_delivery_version"),
        ("workItemsChangeParentVersion", "ui.work_items_change_parent_version"),
        ("workItemsChangePath", "ui.work_items_change_path"),
        ("workItemsChangePathTooLong", "ui.work_items_change_path_too_long"),
        ("workItemsChangeTip", "ui.work_items_change_tip"),
        ("workItemsChangeParents", "ui.work_items_change_parents"),
        ("workItemsChangeParent", "ui.work_items_change_parent"),
        ("workItemsChangeMainline", "ui.work_items_change_mainline"),
        ("workItemsChangeChooseMainline", "ui.work_items_change_choose_mainline"),
        ("workItemsChangeExclusive", "ui.work_items_change_exclusive_plain"),
        ("workItemsChangeReading", "ui.work_items_change_reading"),
        ("workItemsChangeReady", "ui.work_items_change_ready"),
        ("workItemsChangePreparing", "ui.work_items_change_preparing"),
        ("workItemsChangeRecorded", "ui.work_items_change_recorded_plain"),
        ("workItemsChangeCommit", "ui.work_items_change_commit"),
        ("workItemsChangeNoChange", "ui.work_items_change_no_change"),
        ("workItemsChangeConflict", "ui.work_items_change_conflict"),
        ("workItemsChangeStale", "ui.work_items_change_stale_plain"),
        ("workItemsChangeLimited", "ui.work_items_change_limited"),
        ("workItemsChangeRefused", "ui.work_items_change_refused"),
        ("workItemsChangeUncertain", "ui.work_items_change_uncertain_plain"),
        ("workItemsChangeCheckout", "ui.work_items_change_checkout"),
        ("workItemsChangeDetached", "ui.work_items_change_detached_plain"),
        ("workItemsChangeCheckoutTip", "ui.work_items_change_checkout_tip"),
        ("workItemsChangePaths", "ui.work_items_change_paths"),
        ("workItemsChangeBefore", "ui.work_items_change_before"),
        ("workItemsChangeAfter", "ui.work_items_change_after"),
        ("workItemsChangeActualSource", "ui.work_items_change_actual_source"),
        ("workItemsGoalReview", "ui.work_items_goal_review"),
        ("workItemsGoalHeading", "ui.work_items_goal_heading"),
        ("workItemsGoalClose", "ui.work_items_goal_close"),
        ("workItemsOpenStale", "ui.work_items_open_stale"),
        ("workItemsAcceptReview", "ui.work_items_accept_review"),
        ("workItemsAcceptReviewBlocked", "ui.work_items_accept_review_blocked"),
        ("workItemsAcceptDeliver", "ui.work_items_accept_deliver"),
        ("workItemsAcceptLater", "ui.work_items_accept_later"),
        ("workItemsAcceptDecline", "ui.work_items_accept_decline"),
        ("workItemsAcceptAppChecks", "ui.work_items_accept_app_checks"),
        ("workItemsAcceptManualChecks", "ui.work_items_accept_manual_checks"),
        ("workItemsAcceptMain", "ui.work_items_accept_main"),
        ("workItemsAcceptRedirected", "ui.work_items_accept_redirected"),
        ("workItemsAcceptDestinationAmbiguous", "ui.work_items_accept_destination_ambiguous"),
        ("workItemsAcceptFeedbackRecorded", "ui.work_items_accept_feedback_recorded"),
        ("workItemsAcceptUpdate", "ui.work_items_accept_update"),
        ("workItemsAcceptBlocked", "ui.work_items_accept_blocked"),
        ("workItemsAcceptReason", "ui.work_items_accept_reason"),
        ("workItemsAcceptReturn", "ui.work_items_accept_return"),
        ("workItemsAcceptStopped", "ui.work_items_accept_stopped"),
        ("workItemsAcceptSent", "ui.work_items_accept_sent"),
        ("workItemsAcceptLaterRecorded", "ui.work_items_accept_later_recorded"),
        ("workItemsAcceptMenu", "ui.work_items_accept_menu"),
        ("workItemsDeliveryViewModel", "ui.work_items_delivery_view_model"),
        ("workItemsDeliveryUndoThis", "ui.work_items_delivery_undo_this"),
        ("workItemsDeliveryEvidenceUnavailable", "ui.work_items_delivery_evidence_unavailable"),
        ("workItemsDeliveryAccepted", "ui.work_items_delivery_accepted"),
        ("workItemsDeliveryUnchecked", "ui.work_items_delivery_unchecked"),
        ("workItemsDeliveryWaivedBy", "ui.work_items_delivery_waived_by"),
        ("workItemsDeliveryWaiverUnavailable", "ui.work_items_delivery_waiver_unavailable"),
        ("workItemsDeliveryContinue", "ui.work_items_delivery_continue"),
        ("workItemsDeliveryReviewAgain", "ui.work_items_delivery_review_again"),
        ("workItemsDeliveryReviewLaterWork", "ui.work_items_delivery_review_later_work"),
        ("workItemsDeliveryPreviousVersion", "ui.work_items_delivery_previous_version"),
        ("workItemsGoalConfirm", "ui.work_items_goal_confirm"),
        ("workItemsGoalHistory", "ui.work_items_goal_history"),
        ("workItemsGoalHistoryHeading", "ui.work_items_goal_history_heading"),
        ("workItemsGoalHistoryClose", "ui.work_items_goal_history_close"),
        ("workItemsGoalReading", "ui.work_items_goal_reading"),
        ("workItemsGoalConfirming", "ui.work_items_goal_confirming"),
        ("workItemsGoalHistoryReading", "ui.work_items_goal_history_reading_plain"),
        ("workItemsGoalPass", "ui.work_items_goal_pass"),
        ("workItemsGoalMiss", "ui.work_items_goal_miss"),
        ("workItemsGoalUncovered", "ui.work_items_goal_uncovered"),
        ("workItemsGoalStale", "ui.work_items_goal_stale"),
        ("workItemsGoalRefused", "ui.work_items_goal_refused"),
        ("workItemsGoalRecorded", "ui.work_items_goal_recorded"),
        ("workItemsGoalUncertain", "ui.work_items_goal_uncertain_plain"),
        ("workItemsGoalHistoryEmpty", "ui.work_items_goal_history_empty_plain"),
        ("workItemsGoalHistoryFailed", "ui.work_items_goal_history_failed"),
        ("workItemsGoalHistoryStale", "ui.work_items_goal_history_stale_plain"),
        ("workItemsGoalScope", "ui.work_items_goal_scope"),
        ("workItemsGoalProcedure", "ui.work_items_goal_procedure_plain"),
        ("workItemsGoalReference", "ui.work_items_goal_reference"),
        ("workItemsGoalTip", "ui.work_items_goal_tip"),
        ("workItemsGoalTree", "ui.work_items_goal_tree"),
        ("workItemsGoalActor", "ui.work_items_goal_actor"),
        ("workItemsGoalActorUnverified", "ui.work_items_goal_actor_unverified"),
        ("workItemsGoalModel", "ui.work_items_goal_model"),
        ("workItemsGoalRequirement", "ui.work_items_goal_requirement"),
        ("workItemsGoalBlob", "ui.work_items_goal_blob"),
        ("workItemsGoalSelection", "ui.work_items_goal_selection"),
        ("workItemsGoalMethod", "ui.work_items_goal_method"),
        ("workItemsGoalVersion", "ui.work_items_goal_version"),
        ("workItemsGoalUnits", "ui.work_items_goal_units"),
        ("workItemsGoalMeasured", "ui.work_items_goal_measured"),
        ("workItemsGoalMaximum", "ui.work_items_goal_maximum"),
        ("workItemsGoalCommit", "ui.work_items_goal_commit"),
        ("workItemsGoalCheckPath", "ui.work_items_goal_check_path"),
        ("workItemsGoalClosurePath", "ui.work_items_goal_closure_path"),
        ("workItemsGoalHistoricalCheck", "ui.work_items_goal_historical_check"),
        ("workItemsGoalApplicable", "ui.work_items_goal_applicable"),
        ("workItemsGoalNotApplicable", "ui.work_items_goal_not_applicable"),
        ("workItemsGoalPresent", "ui.work_items_goal_present"),
        ("workItemsGoalAbsent", "ui.work_items_goal_absent"),
        ("workItemsGoalRefresh", "ui.work_items_goal_refresh"),
        ("workItemsGoalCurrentTip", "ui.work_items_goal_current_tip"),
        ("workItemsRequirementAdd", "ui.work_items_requirement_add"),
        ("workItemsRequirementHeading", "ui.work_items_requirement_heading"),
        ("workItemsRequirementTitle", "ui.work_items_requirement_title"),
        ("workItemsStandaloneRequirement", "ui.work_items_standalone_requirement"),
        ("workItemsRequirementEdit", "ui.work_items_requirement_edit"),
        ("workItemsRequirementCarry", "ui.work_items_requirement_carry"),
        ("workItemsRequirementCarryNeeded", "ui.work_items_requirement_carry_needed"),
        ("workItemsRequirementSaved", "ui.work_items_requirement_saved"),
        ("workItemsRequirementVolume", "ui.work_items_requirement_volume"),
        ("workItemsRequirementPath", "ui.work_items_requirement_path"),
        ("workItemsRequirementPathHint", "ui.work_items_requirement_path_hint"),
        ("workItemsRequirementMaximum", "ui.work_items_requirement_maximum"),
        ("workItemsRequirementMaximumHint", "ui.work_items_requirement_maximum_hint"),
        ("workItemsRequirementCreate", "ui.work_items_requirement_create"),
        ("workItemsRequirementCancel", "ui.work_items_requirement_cancel"),
        ("workItemsRequirementRecording", "ui.work_items_requirement_recording"),
        ("workItemsRequirementRecorded", "ui.work_items_requirement_recorded"),
        ("workItemsRequirementStale", "ui.work_items_requirement_stale"),
        ("workItemsRequirementRefused", "ui.work_items_requirement_refused"),
        ("workItemsRequirementUncertain", "ui.work_items_requirement_uncertain"),
        ("workItemsRequirementUnavailable", "ui.work_items_requirement_unavailable"),
        ("workItemsRequirementRequires", "ui.work_items_requirement_requires"),
        ("workItemsNoConflicts", "ui.work_items_no_conflicts"),
        ("workItemsPreviewGeometry", "ui.work_items_preview_geometry"),
        ("workItemsPreviewUnavailable", "ui.work_items_preview_unavailable_plain"),
        ("workItemsPreviewPending", "ui.work_items_preview_pending"),
        ("workItemsThirdOpen", "ui.work_items_third_open"),
        ("workItemsThirdImport", "ui.work_items_third_import"),
        ("workItemsThirdCancel", "ui.work_items_third_cancel"),
        ("workItemsThirdRunning", "ui.work_items_third_running"),
        ("workItemsThirdReady", "ui.work_items_third_ready"),
        ("workItemsThirdFailed", "ui.work_items_third_failed"),
        ("workItemsThirdRetained", "ui.work_items_third_retained"),
        ("workItemsThirdChoice", "ui.work_items_third_choice"),
        ("title", "ui.tickets_title"),
        ("newTicket", "ui.tickets_new"),
        ("empty", "ui.tickets_empty"),
        ("noProject", "ui.tickets_no_project"),
        ("previous", "ui.tickets_previous"),
        ("next", "ui.tickets_next"),
        ("more", "ui.tickets_more"),
        ("stateDraft", "ui.tickets_state_draft"),
        ("stateConfirmed", "ui.tickets_state_confirmed"),
        ("stateInProgress", "ui.tickets_state_in_progress"),
        ("stateWaiting", "ui.tickets_state_waiting"),
        ("stateDone", "ui.tickets_state_done"),
        ("stateBlocked", "ui.tickets_state_blocked"),
        ("properties", "ui.tickets_properties"),
        ("part", "ui.tickets_part"),
        ("noPart", "ui.tickets_no_part"),
        ("requirements", "ui.tickets_requirements"),
        ("activity", "ui.tickets_activity"),
        ("actorPerson", "ui.tickets_actor_person"),
        ("actorAgent", "ui.tickets_actor_agent"),
        ("actorApp", "ui.tickets_actor_app"),
        ("didDrafted", "ui.tickets_did_drafted"),
        ("didCreated", "ui.tickets_did_created"),
        ("didEdited", "ui.tickets_did_edited"),
        ("didConfirmed", "ui.tickets_did_confirmed"),
        ("didStarted", "ui.tickets_did_started"),
        ("didBlocked", "ui.tickets_did_blocked"),
        ("didUnblocked", "ui.tickets_did_unblocked"),
        ("didDone", "ui.tickets_did_done"),
        ("confirm", "ui.tickets_confirm"),
        ("start", "ui.tickets_start"),
        ("done", "ui.tickets_done"),
        ("delete", "ui.delete"),
        ("cancel", "ui.cancel"),
        ("create", "ui.tickets_create"),
        ("fieldTitle", "ui.tickets_field_title"),
        ("fieldText", "ui.tickets_field_text"),
        ("fieldLines", "ui.tickets_field_lines"),
        ("decline", "ui.tickets_decline"),
        ("proposed", "ui.tickets_proposed"),
        ("state", "ui.tickets_state"),
        ("waitsFor", "ui.tickets_waits_for"),
        ("setWaits", "ui.tickets_set_waits"),
        ("worker", "ui.tickets_worker"),
        ("workerNone", "ui.tickets_worker_none"),
        ("workMyself", "ui.tickets_work_myself"),
        ("whyOffline", "ui.tickets_why_offline"),
        ("whyBusy", "ui.tickets_why_busy"),
        ("whyWaits", "ui.tickets_why_waits"),
        ("stillWaits", "ui.tickets_still_waits"),
        ("whySubs", "ui.tickets_why_subs"),
        ("attachments", "ui.tickets_attachments"),
        ("attach", "ui.tickets_attach"),
        ("subTickets", "ui.tickets_sub_tickets"),
        ("addSub", "ui.tickets_add_sub"),
        ("parent", "ui.tickets_parent"),
        ("assign", "ui.tickets_assign"),
        ("useSelection", "ui.tickets_use_selection"),
        ("selectFirst", "ui.tickets_select_first"),
        ("filterPart", "ui.tickets_filter_part"),
        ("clear", "ui.clear"),
        ("askDraft", "ui.tickets_ask_draft"),
        ("deleted", "ui.tickets_deleted"),
        ("noDeleted", "ui.tickets_no_deleted"),
        ("restore", "ui.tickets_restore"),
        ("deletedToast", "ui.tickets_deleted_toast"),
        ("undo", "ui.undo"),
        ("expand", "ui.tickets_expand"),
        ("collapse", "ui.tickets_collapse"),
        ("addText", "ui.tickets_add_text"),
        ("didDeclined", "ui.tickets_did_declined"),
        ("didDeleted", "ui.tickets_did_deleted"),
        ("didRestored", "ui.tickets_did_restored"),
        ("didTaken", "ui.tickets_did_taken"),
        ("didMoved", "ui.tickets_did_moved"),
        ("didFinished", "ui.tickets_did_finished"),
        ("didViewAttached", "ui.tickets_did_view_attached"),
        ("deleteWithSubs", "ui.tickets_delete_with_subs"),
        ("confirmWithSubs", "ui.tickets_confirm_with_subs"),
        ("together", "ui.tickets_together"),
        ("onlyThis", "ui.tickets_only_this"),
        ("withTicket", "ui.tickets_with_ticket"),
        ("whyStale", "ui.tickets_why_stale"),
        ("comment", "ui.tickets_comment"),
        ("commentPlaceholder", "ui.tickets_comment_placeholder"),
        ("backTitle", "ui.tickets_back_title"),
        ("backWhy", "ui.tickets_back_why"),
        ("backConfirm", "ui.tickets_back_confirm"),
        ("attachFile", "ui.tickets_attach_file"),
        ("attachViewNow", "ui.tickets_attach_view_now"),
        ("removeFile", "ui.tickets_remove_file"),
        ("goals", "ui.tickets_goals"),
        ("standalone", "ui.tickets_standalone"),
        ("round", "ui.tickets_round"),
        ("progress", "ui.tickets_progress"),
        ("nextUp", "ui.tickets_next_up"),
        ("checks", "ui.tickets_checks"),
        ("pass", "ui.tickets_pass"),
        ("fail", "ui.tickets_fail"),
        ("notMeasured", "ui.tickets_not_measured"),
        ("rounds", "ui.tickets_rounds"),
        ("roundOpen", "ui.tickets_round_open"),
        ("roundClosed", "ui.tickets_round_closed"),
        ("version", "ui.tickets_version"),
        ("files", "ui.tickets_files"),
        ("missing", "ui.tickets_missing"),
        ("linkFile", "ui.tickets_link_file"),
        ("assignee", "ui.tickets_assignee"),
        ("creator", "ui.tickets_creator"),
        ("goal", "ui.tickets_goal"),
        ("inDesign", "ui.tickets_in_design"),
        ("doneBy", "ui.tickets_done_by"),
        ("request", "ui.tickets_request"),
        ("requestOf", "ui.tickets_request_of"),
        ("changeTickets", "ui.tickets_change_tickets"),
        ("voidIt", "ui.tickets_void_it"),
        ("voidTitle", "ui.tickets_void_title"),
        ("voidWhy", "ui.tickets_void_why"),
        ("voided", "ui.tickets_voided"),
        ("deleteForever", "ui.tickets_delete_forever"),
        ("purgeTitle", "ui.tickets_purge_title"),
        ("purgeWithSubs", "ui.tickets_purge_with_subs"),
        ("purgeBody", "ui.tickets_purge_body"),
        ("setAside", "ui.tickets_set_aside"),
        ("noSetAside", "ui.tickets_no_set_aside"),
        ("runAll", "ui.tickets_run_all"),
        ("nextRound", "ui.tickets_next_round"),
        ("roundWords", "ui.tickets_round_words"),
        ("didVoided", "ui.tickets_did_voided"),
        ("didParts", "ui.tickets_did_parts"),
        ("didGoalCreated", "ui.tickets_did_goal_created"),
        ("didRound", "ui.tickets_did_round"),
        ("didClosed", "ui.tickets_did_closed"),
        ("didRoundPicture", "ui.tickets_did_round_picture"),
    ]
    .into_iter()
    .map(|(name, key)| (name.to_string(), serde_json::Value::from(tr(key))))
    .collect()
}

#[cfg(test)]
#[path = "tickets_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "tickets_e2e.rs"]
mod e2e;

#[cfg(test)]
mod localizer_tests {
    use serde_json::json;

    #[test]
    fn a_forged_summary_next_action_and_file_are_overwritten_from_typed_codes() {
        let mut state = json!({
            "error": {
                "situation": "refused",
                "refusal": "save_or_discard_changes",
                "details": "raw git -c core.hooksPath=/tmp/x add -- Box.sc",
                "summary": "forged summary",
                "next": "forged next",
                "action": "recover",
                "file": "C:\\x\\evil\u{202E}.sc"
            }
        });
        super::localize_page_errors(&mut state, "en");
        let error = &state["error"];
        assert_eq!(error["summary"], "Your changes to \u{2068}evil.sc\u{2069} have not been saved.");
        assert_eq!(error["next"], "Save or discard them, then try again.");
        assert_eq!(error["action"], "none");
        assert_eq!(error["file"], "evil.sc");
        assert!(error["summary"].as_str().unwrap().find("forged").is_none());
    }
}
