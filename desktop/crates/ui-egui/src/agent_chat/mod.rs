//! Agent chat: a side panel that talks to a coding agent the user already has (Claude Code,
//! Codex, Antigravity, OpenCode, …) over the Agent Client Protocol, and gives that agent
//! SolidCraft's MCP server, bridged to this window, as its way to read and change the open design
//! (docs/agent-chat.md, docs/design/in-app-agent-chat.md).
//!
//! Desktop only: the agent is a child process. Off unless turned on in Preferences. SolidCraft
//! never handles the agent's credentials: an agent that needs a login says so, and the panel
//! shows the agent's own login command for the user to run.
//!
//! - `backend.rs`: the [`backend::ChatBackend`] seam; `acp_client.rs` is the ACP backend.
//! - `gate.rs`: what the agent's tool requests may do (run, ask the user first, or never).
//! - `panel.rs`: the panel itself (docking, minimising, the picker, the conversation).
//! - Here: the conversation, turns (each one undoes as one step), and the requests waiting for
//!   Allow or Deny.

// The web build shows only a note: the process side is desktop only.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports))]

pub mod acp;
#[cfg(not(target_arch = "wasm32"))]
mod acp_client;
pub mod agents;
#[cfg(not(target_arch = "wasm32"))]
mod api_client;
pub mod ask_here;
pub mod attach;
pub mod backend;
pub mod connections;
pub mod context;
pub(crate) mod dfm_runtime;
#[cfg(not(target_arch = "wasm32"))]
pub mod discover;
pub mod gate;
pub(crate) mod ghost;
#[cfg(not(target_arch = "wasm32"))]
pub mod host_ai;
#[cfg(not(target_arch = "wasm32"))]
mod host_bridge;
mod markdown;
mod markdown_view;
#[cfg(not(target_arch = "wasm32"))]
mod mastra_backend;
pub mod mastra_protocol;
pub mod object_ref;
#[cfg(not(target_arch = "wasm32"))]
pub mod packaged_runtime;
mod panel;
#[cfg(not(target_arch = "wasm32"))]
pub mod paste;
pub mod predict;
#[cfg(not(target_arch = "wasm32"))]
mod process;
pub mod project_brief;
pub mod read_file;
pub mod review;
#[cfg(not(target_arch = "wasm32"))]
pub mod runtime_client;
pub mod settings;
pub mod skill;
pub mod summary;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod task_runtime;
#[cfg(not(target_arch = "wasm32"))]
pub mod web;
mod words;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};

use serde_json::{Value, json};

use context::Context;

use crate::i18n::{Phrase, format as trf, tr};
use crate::{ControlRequest, SolveApp};
use backend::{ChatBackend, Event, PermissionOption, PromptPart, ToolStatus};

pub(crate) use panel::{centre_preferred, centred, left_inset, owns_keyboard_input, tool_space};
pub use panel::{show, tip as panel_tip, toggle, toggle_shortcut};

/// Most entries kept in the conversation; older ones are dropped.
const MAX_ITEMS: usize = 2000;
/// Longest message the page may send, in characters; a selected command name also fits it.
/// Defined here, not in `web`, because the ACP parser is compiled for wasm too.
pub(crate) const MAX_MESSAGE: usize = 100_000;
/// Longest page action, in bytes: the web view's IPC payload bound.
pub(crate) const MAX_MESSAGE_BYTES: usize = MAX_MESSAGE * 4;
/// Longest message sent.
const MAX_PROMPT: usize = MAX_MESSAGE;
/// Room kept in a message for the files' names and the words around their text.
const FILE_NAMES_ROOM: usize = 2_000;
/// How long a request waits for Allow or Deny before it is declined (the agent's MCP server gives
/// up on a request after five minutes).
const APPROVAL_TIMEOUT_MS: f64 = 240_000.0;
/// Size of the picture of the view sent with a message.
const VIEW_IMAGE: (u32, u32) = (960, 600);
/// A picture kept for the user to open later, at most this big.
const MAX_PICTURE_BYTES: usize = 4 << 20;
/// A tool call's arguments kept for its card, at most this big (as JSON text).
const MAX_TOOL_INPUT: usize = 64 << 10;
/// How many pictures handed back by tool calls are kept, the newest ones.
const MAX_TOOL_PICTURES: usize = 16;
/// How many files read by tool calls keep a card, the newest ones.
const MAX_TOOL_FILES: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    Starting,
    Ready,
    Busy,
    NeedsAuth,
    Exited,
    /// The agent never got ready: none to start, it could not start, or it ended while starting.
    /// Connect reads Retry.
    Failed,
}

impl State {
    fn id(self) -> &'static str {
        match self {
            State::Off => "off",
            State::Starting => "starting",
            State::Ready => "ready",
            State::Busy => "busy",
            State::NeedsAuth => "auth",
            State::Exited => "exited",
            State::Failed => "failed",
        }
    }
    fn label(self) -> &'static str {
        tr(match self {
            State::Off => "ui.agent_chat_state_off",
            State::Starting => "ui.agent_chat_state_starting",
            State::Ready => "ui.agent_chat_state_ready",
            State::Busy => "ui.agent_chat_state_busy",
            State::NeedsAuth => "ui.agent_chat_state_auth",
            State::Exited => "ui.agent_chat_state_exited",
            State::Failed => "ui.agent_chat_state_failed",
        })
    }
    fn running(self) -> bool {
        matches!(self, State::Starting | State::Ready | State::Busy | State::NeedsAuth)
    }
}

/// The Mastra runtime's own lifecycle, kept apart from [`State`] (the conversation) and from the
/// AI connection's authentication. A ready runtime authenticates nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeStatus {
    Starting,
    Ready,
    Stopped,
}

impl RuntimeStatus {
    pub fn label(self) -> &'static str {
        tr(match self {
            RuntimeStatus::Starting => "ui.mastra_runtime_starting",
            RuntimeStatus::Ready => "ui.mastra_runtime_ready",
            RuntimeStatus::Stopped => "ui.mastra_runtime_stopped",
        })
    }
}

/// A picture shown with a message: what the agent got (a picture of the view, or a file the user
/// attached) as the encoded bytes it was sent in (PNG, JPEG, GIF, WebP…), and a note shown with it
/// (the file's name). The thumbnail and the viewer share one texture, decoded off the window
/// thread the first time the picture is drawn.
#[derive(Clone)]
pub struct Picture {
    bytes: Arc<Vec<u8>>,
    note: String,
    /// The picture of the view that Attach view sends, not a file.
    view: bool,
    decode: Arc<Decode>,
}

/// A picture's decoding: started once, and the texture (`None`: not a picture) once it is in.
#[derive(Default)]
struct Decode {
    started: std::sync::atomic::AtomicBool,
    texture: std::sync::OnceLock<Option<egui::TextureHandle>>,
}

/// How a picture can be drawn now.
#[cfg(not(target_arch = "wasm32"))]
pub enum Shown {
    /// Still being decoded: a repaint comes when it is in.
    Loading,
    Ready(egui::TextureHandle),
    /// The bytes are not a picture the app can read.
    Failed,
}

impl Picture {
    pub fn new(bytes: Vec<u8>, note: impl Into<String>) -> Self {
        Self::shared(Arc::new(bytes), note, false)
    }

    fn shared(bytes: Arc<Vec<u8>>, note: impl Into<String>, view: bool) -> Self {
        Self { bytes, note: note.into(), view, decode: Arc::default() }
    }

    /// The picture as a texture, decoded in the background on first use.
    #[cfg(not(target_arch = "wasm32"))]
    fn texture(&self, ctx: &egui::Context) -> Shown {
        use std::sync::atomic::Ordering;
        if let Some(done) = self.decode.texture.get() {
            return done.clone().map_or(Shown::Failed, Shown::Ready);
        }
        if !self.decode.started.swap(true, Ordering::AcqRel) {
            let (bytes, decode, ctx) = (Arc::clone(&self.bytes), Arc::clone(&self.decode), ctx.clone());
            let spawned = std::thread::Builder::new().name("agent-chat-picture".into()).spawn(move || {
                let texture = decode_picture(&bytes).map(|image| ctx.load_texture("sc_agent_chat_picture", image, egui::TextureOptions::LINEAR));
                let _ = decode.texture.set(texture);
                ctx.request_repaint();
            });
            if spawned.is_err() {
                let _ = self.decode.texture.set(None);
                return Shown::Failed;
            }
        }
        Shown::Loading
    }
}

/// Decode a picture in any format the app reads, within limits (it came through the attachment
/// checks already; a hostile header still can't ask for gigabytes here).
#[cfg(not(target_arch = "wasm32"))]
fn decode_picture(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(20_000);
    limits.max_image_height = Some(20_000);
    limits.max_alloc = Some(1 << 30);
    reader.limits(limits);
    let rgba = reader.decode().ok()?.to_rgba8();
    let size = [usize::try_from(rgba.width()).ok()?, usize::try_from(rgba.height()).ok()?];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({} bytes, {:?})", self.bytes.len(), self.note)
    }
}

/// A text file open in the panel: its name, the start of its text, and whether that is drawn as
/// Markdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePreview {
    pub name: String,
    pub text: String,
    pub markdown: bool,
}

/// The viewer: the pictures of one message, and the one shown.
#[derive(Clone, Debug)]
pub struct Gallery {
    pictures: Vec<Picture>,
    at: usize,
}

/// Show `pictures` (bytes and a name each) in the picture viewer over the app, from the one at
/// `at`: a ticket's picture attachments.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn show_pictures(app: &mut SolveApp, pictures: Vec<(Arc<Vec<u8>>, String)>, at: usize) {
    let pictures: Vec<Picture> = pictures.into_iter().map(|(bytes, name)| Picture::shared(bytes, name, false)).collect();
    if !pictures.is_empty() {
        app.agent_chat.gallery = Some(Gallery { at: at.min(pictures.len() - 1), pictures });
    }
}

/// Whether the picture viewer is open over the app.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn gallery_open(app: &SolveApp) -> bool {
    app.agent_chat.gallery.is_some()
}

#[derive(Clone, Debug)]
pub enum Item {
    User {
        text: String,
        image: bool,
        /// The view's picture, kept once it is taken (when the agent starts on the message).
        pictures: Vec<Picture>,
        /// What was selected or picked in the model when it was sent ("Attach selection", Pick context).
        context: Context,
        /// The names of the files that went with it.
        files: Vec<String>,
    },
    Agent {
        thought: bool,
        text: String,
    },
    /// An Anatomy answer with the host object references frozen when the turn ended.
    AgentRefs {
        text: String,
        refs: Vec<object_ref::ObjectRef>,
    },
    Tool {
        id: String,
        title: String,
        kind: String,
        status: Option<ToolStatus>,
        /// The arguments it was called with, when the agent says (shown under Details, and read
        /// for the card's summary, #1457).
        input: Option<Value>,
        output: Option<String>,
    },
    Plan(Vec<(String, String)>),
    /// A built-in skill turn: the frozen descriptor, document revision, model and its terminal.
    Skill {
        title: String,
        version: String,
        document_id: String,
        revision: u64,
        model: String,
        selection: usize,
        support: skill::SkillSupport,
        /// The turn's end as the host says it, worded where it is shown (#122).
        terminal: Option<Phrase>,
    },
    /// The agent asks before running something of its own (its options, its words). `answer`:
    /// the option's name, or the app's "Cancelled", worded where it is shown (#122).
    Permission {
        key: u64,
        title: String,
        /// The agent's exact tool identity, what "Always allow" remembers.
        tool: String,
        options: Vec<PermissionOption>,
        answer: Option<Phrase>,
    },
    /// A request of the agent's that SolidCraft holds for the user (files, replacing the design,
    /// or any change while the mode is "ask"); `tool`: what "Always allow" remembers.
    Approval {
        id: u64,
        title: String,
        tool: String,
        /// The full method and path, shown only under the card's expandable details.
        details: Option<String>,
        allow_always: bool,
        answer: Option<bool>,
    },
    /// A message's changes, merged into one undo step; `doc`: the design right after it.
    Changes {
        steps: usize,
        doc: Arc<solidcraft_engine::doc::Document>,
        undone: bool,
    },
    /// Something the app says in the conversation, worded where it is shown (#122).
    Notice {
        text: Phrase,
        error: bool,
    },
    /// A turn the built-in agent's connection refused: why, whose connection and its name. The
    /// sentence is [`connections::TurnKind::words`], and the page offers the way out by the kind.
    Problem {
        kind: connections::TurnKind,
        prefix: String,
        name: String,
    },
    /// A turn whose changes ran on a copy of the design: what it would do, Accept and Reject
    /// ([`review`]).
    Review(review::Card),
}

/// The message being answered: what undo and the limits need.
struct Turn {
    /// This conversation's identity for the message; an accepted preview refers to it after the
    /// reply has ended.
    id: u64,
    /// Deferred requests stop being valid when this turn ends or its tab is left.
    active: Arc<std::sync::atomic::AtomicBool>,
    /// The design and the undo depth before it.
    start_doc: Arc<solidcraft_engine::doc::Document>,
    start_undo: usize,
    /// Requests that ran commands, and requests of any kind.
    changes: u32,
    requests: u32,
    limit_told: bool,
    tools_available: bool,
    tool_called: bool,
    replied: bool,
    edit_requested: bool,
    label: String,
}

/// A message typed while the agent works: shown in the transcript as "Queued" until it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub text: String,
    pub image: bool,
    pub context: Context,
    /// The files attached to it (they go with it).
    pub files: Vec<attach::Attachment>,
}

/// A request held for Allow or Deny.
struct Held {
    id: u64,
    req: ControlRequest,
    since: f64,
}

/// Starts the chat's own control endpoint for the agent's MCP server (the desktop host provides
/// it): requests arriving there go to the sender; the port it listens on.
pub type ControlStarter = Box<dyn FnMut(Sender<ControlRequest>) -> Option<u16>>;

/// A file not yet on the next message: a picture being read off the window thread (so a large one
/// doesn't stop the window), or a CAD file being imported into the design. Its chip shows
/// meanwhile; it keeps the id it was given when attached, so the files stay in the order they
/// were attached in.
pub(crate) struct Loading {
    pub id: u64,
    pub name: String,
    what: Reading,
}

enum Reading {
    /// A picture decoding, or a pasted one encoding: the file, or why not.
    File(Receiver<std::result::Result<attach::Attachment, Phrase>>),
    /// A CAD file's import into the design: its answer, as a control reply.
    Import(Receiver<crate::control::ControlResponse>),
}

impl Loading {
    /// A CAD file being imported (its part lands in the design whatever the message does). The old
    /// egui conversation's loading chip reads it; the page is told the same state in `web::state`.
    #[cfg_attr(all(not(target_arch = "wasm32"), not(test)), allow(dead_code))]
    pub fn importing(&self) -> bool {
        matches!(self.what, Reading::Import(_))
    }
}

/// The model before an ACP agent was sent another, for when it refuses that one.
struct ModelRevert {
    model: String,
    /// The one sent was not listed, so it leaves the list again.
    unlisted: bool,
    /// The model remembered for this agent.
    saved: Option<String>,
}

/// A handoff waiting for the human entry to be ready before its turn starts.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct PendingGoalHandoff {
    binding: crate::work_items_session::Binding,
    /// What the turn says after its first line, one line each: the request to find requirements
    /// in documents, answers kept for the goal, continuations that joined the wait.
    text: String,
    /// A first turn's goal: its first line is chosen when the turn starts, from the goal as the
    /// ready inbox of this session reads it. Earlier, a released conversation's inbox may have
    /// been cleared for a rescan, and a finished goal would be handed over as work. None for a
    /// continuation, whose text is whole.
    preset_for: Option<String>,
    deadline: std::time::Instant,
    /// The hand-off attempt this first turn belongs to; none for a continuation.
    attempt: Option<String>,
    pub(crate) continuation: bool,
}

#[derive(Default)]
pub struct AgentChat {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) conversation: Arc<()>,
    /// A handoff (or its successor turn) waiting for readiness of its bound session.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) goal_handoff: Option<PendingGoalHandoff>,
    /// One-shot counter the page reads to open the built-in agent's Connections view.
    pub(crate) open_connections: u64,
    /// The panel is shown (View menu, the application bar's chat button, Ctrl+Shift+A).
    pub open: bool,
    /// Only while dispatching this conversation's own admitted tool request. Window state:
    /// creating/opening a design may carry the conversation, but a person's tab switch may not.
    pub(crate) following_document: bool,
    pub items: Vec<Item>,
    pub input: String,
    /// The viewer, open on one message's pictures.
    gallery: Option<Gallery>,
    /// The pictures tool calls handed back (files the agent read), by the call's id, oldest
    /// first. Only the newest [`MAX_TOOL_PICTURES`] are kept: an older call keeps its line.
    tool_pictures: Vec<(String, Picture)>,
    /// The folder the agent was started in: its own files are those inside it.
    work_dir: Option<std::path::PathBuf>,
    /// The project folder the built-in agent's next session is handed ([`handed_project`]), with
    /// the shown design's path and the Files panel's folder it was worked out from.
    project: Option<(Option<String>, Option<std::path::PathBuf>, Option<std::path::PathBuf>)>,
    /// The files tool calls read that get a card ([`read_file`]), by the call's id, oldest first;
    /// the newest [`MAX_TOOL_FILES`] are kept.
    tool_files: Vec<(String, std::path::PathBuf, read_file::Act)>,
    /// A text file open in the panel, from one of those cards.
    file_preview: Option<FilePreview>,
    state: Option<State>,
    agent: String,
    images: bool,
    /// The agent takes documents (PDFs) in a message.
    documents: bool,
    /// The built-in skill selected for the next message; ordinary Chat is the default.
    pub skill: skill::Skill,
    /// The running or latest skill turn's frozen binding. A new turn replaces it.
    pub skill_binding: Option<skill::Binding>,
    /// The host-owned task for a Text-to-CAD skill turn (#67). It observes the existing tool
    /// boundary; it is not a second agent loop, provider, session or tool registry.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) task: Option<task_runtime::Runtime>,
    /// Send a picture of the view with the next message.
    pub attach_view: bool,
    /// Ask Here: the box beside a pick in the model ([`ask_here`]).
    pub ask_box: ask_here::AskBox,
    /// How many things the current selection is by clicks, kept while the selection and the design
    /// stay as they are: (the selection, the design's address, the count).
    selected_count: Option<(Vec<solidcraft_engine::Sel>, usize, usize)>,
    /// How the current selection reads, kept as [`Self::selected_count`] is: (the selection, the
    /// design's address, the description). The host's page shows it as what the agent can see.
    #[cfg(not(target_arch = "wasm32"))]
    selected_context: Option<(Vec<solidcraft_engine::Sel>, usize, Context)>,
    /// What the user picked with Pick context for the next message, and how it reads.
    pub picked: Vec<solidcraft_engine::Sel>,
    pub picked_context: Context,
    auth: Vec<acp::AuthMethod>,
    auth_status: Option<String>,
    /// A message typed before the agent was ready: its text, whether the view goes with it, its
    /// place in the conversation, and its files.
    queued: Option<(String, bool, Option<usize>, Vec<attach::Attachment>)>,
    /// Messages typed while the agent works, in order. They go as one prompt when the turn ends
    /// (or at once with Send now); after Stop they wait for Send.
    pub pending: Vec<Pending>,
    /// The queued message being edited, and its text so far.
    pub pending_edit: Option<(usize, String)>,
    /// Send now was pressed: the queue goes as soon as the cancelled turn has ended.
    steering: bool,
    /// The turn was stopped: its queue is not sent by itself.
    stopped: bool,
    /// Why the last turn ended.
    ended: Option<String>,
    /// New chat while a message ran: its late end is not reported.
    discard_end: bool,
    /// The mode to put back when the fresh session is ready.
    restore_mode: Option<String>,
    /// New chat is waiting for the user's yes (a message is running or queued).
    pub confirm_new: bool,
    /// Where the panel was drawn last (for its shortcuts).
    pub panel_rect: Option<egui::Rect>,
    /// The desktop host can show the Assistant in a web view ([`web::set_host`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_host: bool,
    /// Why the desktop host has no web view, when it should have one ([`web::set_problem`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_problem: Option<web::Problem>,
    /// The panel asked the host to try once more ([`web::request_retry`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_retry: bool,
    /// The place the panel gave up to the host's web view this frame, and the layer it is in.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_place: Option<(egui::Rect, egui::LayerId)>,
    /// The colour of the page's own surface, as the page said it ([`web::act`], `surface`): the
    /// floating panel's frame is filled with it, so the page and the strip beside it are one.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_canvas: Option<egui::Color32>,
    /// Files are being dragged over the host's web view ([`web::dragging`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_drag: bool,
    /// The height the page asked for at the bottom centre of the window, in points ([`web::act`],
    /// `size`), and while it is shown there, the most it may take (`panel::centre`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_height: Option<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_centre: Option<f32>,
    /// The host keeps its view at the bottom centre as tall as `web_centre` and shows and takes
    /// presses in only its foot, `web_reveal` tall ([`web::set_clips`], macOS): the view never
    /// changes size as the page grows, so no frame shows the page's old picture at its new top.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_clips: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_reveal: Option<f32>,
    /// How far the user moved the box at the bottom centre from the window's centre, in points, for
    /// this run only ([`web::act`], `move`); while a move is under way, where it started; and the
    /// least and most it may be in the last frame (`panel::centre`).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_shift: f32,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_shift_from: Option<f32>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_shift_room: Option<(f32, f32)>,
    /// How many of the pointer's screen units the page's point is ([`web::set_zoom`]).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) web_zoom: Option<f32>,
    /// A pointer press in the transcript owns keys just like a focused text editor.
    keyboard_owned: bool,
    /// Unreserved sheet space, shared by the actual dock and its drag preview.
    pub(crate) dock_space: Option<egui::Rect>,
    /// The last message sent, kept to send again after a sign-in (its files too).
    last: Option<(String, bool, Option<usize>, Vec<attach::Attachment>)>,
    /// Files for the next message (pictures, text files, imported parts), shown as chips.
    pub(crate) attachments: Vec<attach::Attachment>,
    /// Pictures pasted so far, to name the next one.
    pasted: usize,
    /// When the last text paste arrived (input time), so the V key coming up after it isn't a second paste.
    pub(crate) text_pasted_at: Option<f64>,
    /// The chips' thumbnails, by the picture they show. The old egui conversation's chips; the
    /// page draws its own pictures.
    #[cfg_attr(all(not(target_arch = "wasm32"), not(test)), allow(dead_code))]
    thumbs: std::collections::HashMap<u64, egui::TextureHandle>,
    /// The last id given to a file added to a message.
    last_file_id: u64,
    /// Files still being read for the next message.
    pub(crate) loading: Vec<Loading>,
    /// Where the chat was drawn last frame (the panel, or its folded strip), for drops; `None`
    /// when it isn't drawn.
    pub(crate) drop_rect: Option<egui::Rect>,
    /// The command the running agent was started with.
    argv: Vec<String>,
    /// The agent picked for this conversation (the header's switcher); `None`: the default.
    pub agent_id: Option<String>,
    /// The agent the running backend is (for permissions and "always allow").
    running_id: String,
    /// The Mastra runtime process this conversation uses (`None`: not a workflow backend), shown
    /// apart from the AI connection's login state.
    pub runtime: Option<RuntimeStatus>,
    /// The runtime version as it reported itself.
    pub runtime_version: Option<String>,
    /// The selected AI connection's authentication as its own distinct state (`None`: not
    /// checked yet). Never inferred from [`Event::RuntimeReady`].
    pub connection_auth: Option<bool>,
    /// The running backend hands turns to a Mastra workflow, so [`Event::Ready`] is not a sign-in.
    mastra: bool,
    /// The built-in agent's connections, while it is the running agent ([`connections`]).
    pub(crate) conn: connections::Conn,
    /// The popped-out chat window was given its saved place (it is open); see `panel::window_builder`.
    pub(crate) window_placed: bool,
    /// The agent's own modes, and the current one.
    modes: Vec<(String, String)>,
    mode: String,
    /// The models the agent offers (none: no picker), and the current one.
    pub models: Vec<acp::ModelInfo>,
    pub model: String,
    /// The provider picked in the header when the models come from several providers (`None`: the
    /// current model's). It only narrows the model list; the agent keeps its model until one is chosen.
    pub model_provider: Option<String>,
    /// Why the running endpoint's models could not be listed, for the picker.
    pub models_note: Option<Phrase>,
    /// What to put back if the running ACP agent refuses the model it was last sent.
    model_revert: Option<ModelRevert>,
    /// The typed model an agent's model option was sent, until it answers.
    typed_model: Option<String>,
    pub config_options: Option<Vec<acp::ConfigOption>>,
    pub config_pending: bool,
    /// A listed choice (a model) picked while the agent replies or while another change is on its
    /// way: shown as chosen at once and sent once the agent is free ([`send_held_config`]), so it
    /// serves the next message. An agent takes it only after the reply anyway (Mastra Code queues
    /// it behind the turn), and waiting on it held the picker busy for the whole reply.
    config_next: Option<(String, String)>,
    /// The slash commands the agent advertised for its open session ([`Event::Commands`]).
    pub commands: Vec<acp::AvailableCommand>,
    /// The session the running agent has open, as the backend named it (`None`: none, or retired).
    session: Option<String>,
    /// An API endpoint's models, kept per endpoint (its base URL) for the next connection.
    models_cache: std::collections::HashMap<String, Vec<acp::ModelInfo>>,
    /// The running API agent's endpoint (empty for other agents).
    running_endpoint: String,
    backend: Option<Box<dyn ChatBackend>>,
    turn: Option<Turn>,
    /// The next message's identity, for the automatic DFM check's commit keys.
    next_turn: u64,
    /// Automatic DFM checks: the host seam and the round de-duplication (PIL-305).
    pub(crate) dfm: dfm_runtime::HostDfm,
    /// The design as the agent last saw it: at the end of its last turn that it answered or worked
    /// in. The next message tells it when the design is no longer that one (#10854).
    seen: Option<Arc<solidcraft_engine::doc::Document>>,
    tools_available: Option<bool>,
    /// The latest completed turn's notice; older notices remain in the transcript.
    turn_warning: Option<Phrase>,
    held: Vec<Held>,
    next_approval: u64,
    /// The turn's copy of the design, while its changes are previewed ([`review`]).
    pub(crate) preview: Option<review::Preview>,
    /// The last preview's id.
    next_preview: u64,
    /// What became of the last previewed changes, for the agent's next message.
    review_note: Option<String>,
    /// The chat's control endpoint: the port, and its requests.
    pub tools_port: Option<u16>,
    tools_rx: Option<Receiver<ControlRequest>>,
    tools_tx: Option<Sender<ControlRequest>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) bridge_admission: Option<crate::control::BridgeAdmission>,
    /// The desktop can currently back the packaged Agent's CAD calls with an account and journal.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) bridge_authorized: bool,
    /// Settings → AI: the Add agent dialog and connection tests.
    pub settings: settings::State,
    /// Latest authentication evidence from a connection test or a chat, per agent; never saved.
    /// It belongs to the window, not to one tab's conversation.
    login_results: std::collections::HashMap<String, bool>,
    /// Desktop host hook: start the endpoint on demand.
    pub control_starter: Option<ControlStarter>,
    /// The picker is unfolded (it folds to one line once an agent is connected).
    picking: Option<bool>,
    /// This launch connects the agent started last once the installed agents are known ([`begin`]).
    connect_at_start: bool,
    #[cfg(not(target_arch = "wasm32"))]
    detection: Option<discover::Detection>,
    #[cfg(not(target_arch = "wasm32"))]
    detecting: Option<Receiver<discover::Detection>>,
    /// `detection` came from a look at this computer (not put there by a test or a caller), so
    /// it is taken again each time the panel opens.
    #[cfg(not(target_arch = "wasm32"))]
    looked: bool,
    /// The panel was open on the last frame.
    #[cfg(not(target_arch = "wasm32"))]
    seen_open: bool,
    /// Next-step suggestions: their own session of the agent, the guess shown and the log of
    /// guesses. It belongs to the window, not to one tab's conversation.
    pub predict: predict::Predictor,
    /// The next turn runs as a preview whatever `agent_chat_preview` says (a next-step guess sent
    /// with Tab). Taken by the turn's start.
    pub(crate) force_preview: bool,
}

impl Drop for AgentChat {
    fn drop(&mut self) {
        self.stop_backend(true);
    }
}

/// Append a text delta to this turn's existing agent item, even when tool items arrived after
/// it. Multi-round answers therefore stay one `Item::Agent`; a different `thought` stream still
/// gets its own item.
fn append_agent_text(items: &mut [Item], thought: bool, text: &str) -> bool {
    let start = items.iter().rposition(|item| matches!(item, Item::User { .. })).unwrap_or(0);
    let last = items[start..].iter_mut().rev().find_map(|item| match item {
        Item::Agent { thought: t, text } if *t == thought => Some(text),
        _ => None,
    });
    if let Some(last) = last {
        last.push_str(text);
        true
    } else {
        false
    }
}

impl AgentChat {
    /// Exchange document state, keeping window services and preferences UI in the window.
    pub(crate) fn swap_document(&mut self, other: &mut Self) {
        std::mem::swap(self, other);
        std::mem::swap(&mut self.open, &mut other.open);
        std::mem::swap(&mut self.open_connections, &mut other.open_connections);
        std::mem::swap(&mut self.following_document, &mut other.following_document);
        std::mem::swap(&mut self.settings, &mut other.settings);
        std::mem::swap(&mut self.predict, &mut other.predict);
        std::mem::swap(&mut self.control_starter, &mut other.control_starter);
        std::mem::swap(&mut self.models_cache, &mut other.models_cache);
        std::mem::swap(&mut self.window_placed, &mut other.window_placed);
        std::mem::swap(&mut self.connect_at_start, &mut other.connect_at_start);
        // A sign-in proven in one tab holds for that agent in every tab (#9293).
        std::mem::swap(&mut self.login_results, &mut other.login_results);
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::mem::swap(&mut self.detection, &mut other.detection);
            std::mem::swap(&mut self.detecting, &mut other.detecting);
            // The web view is the window's, whichever design its conversation is about.
            std::mem::swap(&mut self.web_host, &mut other.web_host);
            std::mem::swap(&mut self.web_problem, &mut other.web_problem);
            std::mem::swap(&mut self.web_canvas, &mut other.web_canvas);
            std::mem::swap(&mut self.web_drag, &mut other.web_drag);
            std::mem::swap(&mut self.web_height, &mut other.web_height);
            std::mem::swap(&mut self.web_centre, &mut other.web_centre);
            std::mem::swap(&mut self.web_clips, &mut other.web_clips);
            std::mem::swap(&mut self.web_reveal, &mut other.web_reveal);
            std::mem::swap(&mut self.web_shift, &mut other.web_shift);
            std::mem::swap(&mut self.web_shift_from, &mut other.web_shift_from);
            std::mem::swap(&mut self.web_shift_room, &mut other.web_shift_room);
            std::mem::swap(&mut self.web_zoom, &mut other.web_zoom);
        }
        // Hit regions must be measured again for the incoming conversation.
        self.panel_rect = None;
        self.keyboard_owned = false;
        self.dock_space = None;
        self.drop_rect = None;
    }

    pub(crate) fn disconnect_document(&mut self, session: &mut solidcraft_engine::Session, wait: bool) {
        finish_turn(self, session);
        self.clear_config();
        self.stop_backend(wait);
        self.runtime = None;
        self.runtime_version = None;
        self.connection_auth = None;
        self.mastra = false;
        // The next agent says what is connected itself; nothing of this one's word is kept.
        self.conn = connections::Conn::default();
        if self.state.is_some() {
            self.state = Some(State::Off);
        }
    }

    fn clear_config(&mut self) {
        // The commands belong to the session that advertised them, so a new or reset chat
        // starts with none until its agent says.
        self.commands.clear();
        self.session = None;
        if self.config_options.take().is_some() {
            self.models.clear();
            self.model.clear();
            self.modes.clear();
            self.mode.clear();
            self.model_provider = None;
        }
        self.config_pending = false;
        self.typed_model = None;
        self.config_next = None;
    }

    fn apply_config_snapshot(&mut self, mut options: Vec<acp::ConfigOption>) {
        // A choice still to be sent stays the one shown.
        if let Some((id, value)) = &self.config_next
            && let Some(option) = options.iter_mut().find(|option| option.id == *id)
        {
            option.current_value = value.clone();
        }
        self.config_options = Some(options.clone());
        let model = options.iter().find(|o| o.category == "model");
        self.models = model
            .map(|o| {
                o.options.iter().map(|x| acp::ModelInfo { id: x.value.clone(), name: x.name.clone(), description: x.description.clone() }).collect()
            })
            .unwrap_or_default();
        let current = model.map_or_else(String::new, |o| o.current_value.clone());
        if current != self.model {
            self.model_provider = None;
        }
        self.model = current;
        let mode = options.iter().find(|o| o.category == "mode");
        self.modes = mode.map(|o| o.options.iter().map(|x| (x.value.clone(), x.name.clone())).collect()).unwrap_or_default();
        self.mode = mode.map_or_else(String::new, |o| o.current_value.clone());
    }
    /// Put a file on the next message with an id of its own; its name back.
    fn add_file(&mut self, file: attach::Attachment) -> String {
        let id = self.next_file_id();
        self.place(id, file)
    }
    fn next_file_id(&mut self) -> u64 {
        self.last_file_id += 1;
        self.last_file_id
    }
    /// A file goes where its id says: the order the files were attached in.
    fn place(&mut self, id: u64, mut file: attach::Attachment) -> String {
        file.id = id;
        let name = file.name.clone();
        let at = self.attachments.partition_point(|f| f.id < id);
        self.attachments.insert(at, file);
        name
    }
    /// Files on the next message, read or still being read.
    fn files(&self) -> usize {
        self.attachments.len() + self.loading.len()
    }
    /// Read a file for the next message on a worker thread, in the window's language.
    #[cfg(not(target_arch = "wasm32"))]
    fn load(
        &mut self,
        name: String,
        job: impl FnOnce() -> std::result::Result<attach::Attachment, Phrase> + Send + 'static,
    ) -> std::result::Result<String, Phrase> {
        let (tx, rx) = std::sync::mpsc::channel();
        let language = crate::i18n::language();
        std::thread::Builder::new()
            .name("chat-file".into())
            .spawn(move || {
                let _language = crate::i18n::scope(language);
                let _ = tx.send(job());
            })
            .map_err(|e| Phrase::format("ui.agent_chat_file_error", &[("name", &name), ("error", &e.to_string())]))?;
        let id = self.next_file_id();
        self.loading.push(Loading { id, name: name.clone(), what: Reading::File(rx) });
        Ok(name)
    }
    /// A CAD file whose import was asked for: it joins the message once the import is in.
    fn importing(&mut self, name: String, rx: Receiver<crate::control::ControlResponse>) -> String {
        let id = self.next_file_id();
        self.loading.push(Loading { id, name: name.clone(), what: Reading::Import(rx) });
        name
    }

    /// The model-facing names of the tools the open session was offered, when the backend knows
    /// them.
    pub(crate) fn model_tools_offered(&self) -> Option<Vec<String>> {
        self.backend.as_ref().and_then(|b| b.offered_model_tools())
    }

    pub fn state(&self) -> State {
        self.state.unwrap_or(State::Off)
    }
    #[cfg(test)]
    pub(crate) fn set_state(&mut self, state: State) {
        self.state = Some(state);
    }
    fn push(&mut self, item: Item) {
        if self.items.len() >= MAX_ITEMS {
            self.items.drain(..MAX_ITEMS / 10);
        }
        self.items.push(item);
    }
    /// Keep the picture just sent with the message at `at` in the conversation (the user can open
    /// it). A message sent again (after a sign-in) has its picture already: nothing is added, and
    /// never to another message.
    fn keep_picture(&mut self, at: Option<usize>, png: Vec<u8>) {
        if let Some(Item::User { image: true, pictures, .. }) = at.and_then(|i| self.items.get_mut(i))
            && !pictures.iter().any(|p| p.view)
            && png.len() <= MAX_PICTURE_BYTES
        {
            pictures.push(Picture::shared(Arc::new(png), "", true));
        }
    }
    /// A read that has finished keeps a card for its file, when that is one of the agent's own
    /// files that has one ([`read_file`]). A call that handed a picture back has that card instead.
    fn keep_read_file(&mut self, id: &str) {
        let file = self.items.iter().rev().find_map(|item| match item {
            Item::Tool { id: shown, kind, status, input, .. } if shown == id => {
                Some(read_file::named(kind, *status == Some(ToolStatus::Completed), input.as_ref()).map(str::to_string))
            }
            _ => None,
        });
        let Some(Some(path)) = file else { return };
        let Some((file, act)) = self.work_dir.as_deref().and_then(|work| read_file::resolve(work, &path)) else { return };
        self.tool_files.retain(|(shown, ..)| shown != id);
        self.tool_files.push((id.to_string(), file, act));
        let over = self.tool_files.len().saturating_sub(MAX_TOOL_FILES);
        self.tool_files.drain(..over);
    }
    /// The file a tool call read that has a card, and what a click on it does. A call with a
    /// picture has none: the picture is its card.
    pub(crate) fn read_file_of(&self, id: &str) -> Option<(&std::path::Path, read_file::Act)> {
        if self.tool_pictures.iter().any(|(call, _)| call == id) {
            return None;
        }
        self.tool_files.iter().find(|(call, ..)| call == id).map(|(_, file, act)| (file.as_path(), *act))
    }
    /// Say that the agent refused a model, and in its words why.
    fn model_refused(&mut self, model: &str, error: &str) {
        let error: String = error.chars().take(MODELS_NOTE_CAP).collect();
        self.notice(Phrase::format("ui.agent_chat_model_rejected", &[("model", model), ("error", &error)]), true);
    }
    fn notice(&mut self, text: Phrase, error: bool) {
        self.push(Item::Notice { text, error });
    }
    /// Requests waiting for Allow or Deny.
    pub fn waiting(&self) -> usize {
        self.held.len() + self.items.iter().filter(|i| matches!(i, Item::Permission { answer: None, .. })).count()
    }

    fn stop_backend(&mut self, wait: bool) {
        self.steering = false;
        // The next agent starts without this one's memory of the design.
        self.seen = None;
        if let Some(mut b) = self.backend.take() {
            b.cancel();
            b.shutdown(wait);
        }
        for h in self.held.drain(..) {
            if let Some(turn) = &h.req.chat_turn {
                turn.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            let _ = h.req.reply.send(json!({"ok": false, "error": "the agent chat stopped"}));
        }
        for i in &mut self.items {
            if let Item::Approval { answer: a @ None, .. } = i {
                *a = Some(false);
            }
            if let Item::Permission { answer: a @ None, .. } = i {
                *a = Some(Phrase::id("ui.agent_chat_cancel"));
            }
        }
    }

    /// Answer the agent's own permission question at `index` (`None`: cancelled).
    pub fn answer(&mut self, index: usize, option: Option<&str>) {
        let Some(Item::Permission { key, options, answer, .. }) = self.items.get_mut(index) else { return };
        if answer.is_some() {
            return;
        }
        let label = option
            .and_then(|o| options.iter().find(|x| x.id == o))
            .map_or_else(|| Phrase::id("ui.agent_chat_cancel"), |o| Phrase::theirs(o.name.as_str()));
        *answer = Some(label);
        let key = *key;
        if let Some(b) = self.backend.as_mut() {
            b.answer_permission(key, option);
        }
    }

    /// Mark the latest open skill item with the turn's terminal. The host owns this line; a model
    /// message cannot replace it with a claim of success.
    fn finish_skill_turn(&mut self, reason: &str) {
        let terminal = match reason {
            "" => Phrase::id("ui.agent_chat_skill_done"),
            "cancelled" => Phrase::id("ui.agent_chat_skill_cancelled"),
            "error" => Phrase::id("ui.agent_chat_skill_error"),
            other => Phrase::theirs(other),
        };
        if let Some(Item::Skill { terminal: open, .. }) = self.items.iter_mut().rev().find(|item| matches!(item, Item::Skill { terminal: None, .. }))
        {
            *open = Some(terminal);
        }
    }

    /// Freeze host object references onto the final Anatomy answer. The names come from the
    /// current document; the model's text cannot add or remove a clickable target.
    fn attach_anatomy_refs(&mut self, session: &mut solidcraft_engine::Session) {
        if !self.skill_binding.as_ref().is_some_and(|binding| binding.skill == skill::Skill::Anatomy) {
            return;
        }
        let last_user = self.items.iter().rposition(|item| matches!(item, Item::User { .. })).unwrap_or(0);
        let Some(index) = self.items.iter().rposition(|item| matches!(item, Item::Agent { thought: false, .. })) else {
            return;
        };
        if index < last_user {
            return;
        }
        let Some(Item::Agent { text, .. }) = self.items.get(index) else {
            return;
        };
        let text = text.clone();
        self.items[index] = Item::AgentRefs { text, refs: object_ref::collect(session) };
    }

    /// Ask the agent to sign in by itself (an "agent" login method: it opens the browser).
    pub fn authenticate(&mut self, method: &str) {
        if let Some(b) = self.backend.as_mut() {
            b.authenticate(method);
            self.state = Some(State::Starting);
        }
    }

    /// Take in what the backend reported.
    fn on_event(&mut self, e: Event) -> Option<Outcome> {
        // A Mastra runtime's readiness says nothing about the AI connection: only the connection's
        // own report (or a direct backend's Ready/AuthRequired) marks it signed in.
        let signed_in = if self.mastra {
            match &e {
                Event::ConnectionAuth { available } => Some(*available),
                _ => None,
            }
        } else {
            match &e {
                Event::Ready { .. } => Some(true),
                Event::AuthRequired { .. } => Some(false),
                _ => None,
            }
        };
        if let Some(signed_in) = signed_in
            && !self.running_id.is_empty()
        {
            self.login_results.insert(self.running_id.clone(), signed_in);
            self.connection_auth = Some(signed_in);
            // A newer chat result supersedes the old test, including one still in flight.
            self.settings.tests.remove(&self.running_id);
        }
        match e {
            Event::Documents(documents) => self.documents = documents,
            Event::ToolsAvailable(available) => self.tools_available = Some(available),
            Event::RuntimeReady { version } => {
                self.runtime = Some(RuntimeStatus::Ready);
                self.runtime_version = Some(version);
            }
            Event::ConnectionAuth { available } => {
                self.connection_auth = Some(available);
                self.auth_status = Some(tr(if available { "ui.mastra_connection_ready" } else { "ui.mastra_connection_signed_out" }).to_string());
            }
            Event::Ready { agent, images } => {
                self.agent = agent;
                self.images = images;
                self.state = Some(State::Ready);
                self.picking = Some(false);
                if self.conn.active {
                    self.conn.session = connections::Session::Open;
                }
                // Keep the mode across a new chat.
                if self.config_options.is_none()
                    && let Some(m) = self.restore_mode.take()
                    && self.modes.iter().any(|(id, _)| *id == m)
                    && let Some(b) = self.backend.as_mut()
                {
                    b.set_mode(&m);
                    self.mode = m;
                }
            }
            Event::Text { thought, text } => {
                if !thought
                    && !text.trim().is_empty()
                    && let Some(turn) = self.turn.as_mut()
                {
                    turn.replied = true;
                }
                if !append_agent_text(&mut self.items, thought, &text) {
                    self.push(Item::Agent { thought, text });
                }
            }
            Event::Tool { id, title, kind, status, input, output } => {
                if let Some(turn) = self.turn.as_mut() {
                    turn.tool_called = true;
                }
                // Arguments too large to show or read are left with the agent.
                let input = input.filter(|v| serde_json::to_string(v).is_ok_and(|s| s.len() <= MAX_TOOL_INPUT));
                let existing = self.items.iter_mut().rev().find(|i| matches!(i, Item::Tool { id: x, .. } if *x == id));
                if let Some(Item::Tool { title: t, kind: k, status: s, input: i, output: o, .. }) = existing {
                    if let Some(v) = title {
                        *t = v;
                    }
                    if let Some(v) = kind {
                        *k = v;
                    }
                    if status.is_some() {
                        *s = status;
                    }
                    if input.is_some() {
                        *i = input;
                    }
                    if output.is_some() {
                        *o = output;
                    }
                } else {
                    self.push(Item::Tool { id: id.clone(), title: title.unwrap_or_default(), kind: kind.unwrap_or_default(), status, input, output });
                }
                self.keep_read_file(&id);
            }
            Event::ToolPicture { id, bytes } => {
                // Named as the first line of the call's result names the file: "<path> (<n> bytes, <type>)".
                let line = self.items.iter().rev().find_map(|item| match item {
                    Item::Tool { id: shown, output, .. } if *shown == id => {
                        Some(output.as_deref().unwrap_or_default().lines().next().unwrap_or_default().to_string())
                    }
                    _ => None,
                });
                if let Some(line) = line.filter(|_| bytes.len() <= MAX_PICTURE_BYTES) {
                    let path = line.rsplit_once(" (").map_or(line.as_str(), |(path, _)| path);
                    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
                    self.tool_pictures.retain(|(shown, _)| *shown != id);
                    self.tool_pictures.push((id, Picture::new(bytes, name)));
                    let over = self.tool_pictures.len().saturating_sub(MAX_TOOL_PICTURES);
                    self.tool_pictures.drain(..over);
                }
            }
            Event::Plan(entries) => {
                // A plan is replaced whole: update this turn's plan where it is.
                let turn = self.items.iter().rposition(|i| matches!(i, Item::User { .. })).unwrap_or(0);
                if let Some(Item::Plan(p)) = self.items.iter_mut().skip(turn).rev().find(|i| matches!(i, Item::Plan(_))) {
                    *p = entries;
                } else {
                    self.push(Item::Plan(entries));
                }
            }
            Event::Permission { key, title, kind, options } => return Some(Outcome::Permission { key, title, kind, options }),
            Event::Modes { current, available } => {
                if self.config_options.is_none() && !available.is_empty() {
                    self.modes = available;
                }
                if self.config_options.is_none() {
                    self.mode = current;
                }
            }
            Event::Models { current, available } => {
                self.model_revert = None;
                if self.config_options.is_none() && !available.is_empty() {
                    if self.models_note.is_some() {
                        // The listing failed: last time's list stays, with the configured model in it.
                        for model in available {
                            if !self.models.iter().any(|m| m.id == model.id) {
                                self.models.insert(0, model);
                            }
                        }
                    } else {
                        if !self.running_endpoint.is_empty() {
                            self.models_cache.insert(self.running_endpoint.clone(), available.clone());
                        }
                        self.models = available;
                    }
                }
                if self.config_options.is_none() {
                    if current != self.model {
                        self.model_provider = None;
                    }
                    self.model = current;
                }
            }
            // Worded where it is shown, in the language and order there.
            Event::ModelsNote(error) => {
                self.models_note = error.map(|error| Phrase::with("ui.agent_chat_models_failed", [("error", error)]));
            }
            Event::ModelRejected(message) => {
                let refused = self.model.clone();
                self.model_refused(&refused, &message);
                if let Some(revert) = self.model_revert.take() {
                    if revert.unlisted {
                        let refused = std::mem::take(&mut self.model);
                        self.models.retain(|m| m.id != refused);
                    }
                    self.model = revert.model;
                    self.model_provider = None;
                }
            }
            Event::ConfigOptions(options) => {
                self.apply_config_snapshot(options);
            }
            Event::Session(id) => {
                // A new session's state starts empty; the old session's commands are not its.
                self.commands.clear();
                self.session = Some(id);
            }
            // A late update from a session retired in this same batch is not this chat's.
            Event::Commands { session, commands } if self.session.as_deref() == Some(session.as_str()) => {
                self.commands = commands;
            }
            Event::Commands { .. } => {}
            Event::ConfigOptionFinished { result, .. } => {
                self.config_pending = false;
                let typed = self.typed_model.take();
                match (result, typed) {
                    (Ok(options), _) => {
                        self.apply_config_snapshot(options);
                    }
                    // An agent's own words may not say what it refused ("Internal error").
                    (Err(message), Some(model)) => self.model_refused(&model, &message),
                    (Err(message), None) => self.notice(Phrase::theirs(message), true),
                }
            }
            Event::AuthRequired { methods } => {
                self.clear_config();
                // The built-in agent's sign-ins are its connections: its own methods are not offered.
                self.auth = if self.conn.active { Vec::new() } else { methods };
                if self.conn.active {
                    self.conn.session = connections::Session::None;
                    self.conn.refused = true;
                }
                self.state = Some(State::NeedsAuth);
                self.picking = Some(false);
                // What was asked goes again once the login is done, unless this turn may already
                // have changed the design: a fresh turn would mint a second operation.
                if !self.stopped && self.queued.is_none() && !self.backend.as_ref().is_some_and(|backend| backend.turn_had_bridge_effect()) {
                    self.queued = self.last.take();
                }
            }
            Event::AuthStatus(s) => self.auth_status = Some(s),
            Event::Connections(snapshot) => self.conn.take_in(snapshot),
            Event::ConnectionsLogout(snapshot) => {
                self.conn.logout_pending = false;
                self.conn.take_in(snapshot);
            }
            Event::PredictionSetup(_) => {}
            Event::ConnectionsFailed { what, code } => {
                if what == connections::What::Logout {
                    self.conn.logout_pending = false;
                }
                // Without the first snapshot the agent cannot be used: starting has failed. Later
                // refusals change nothing here (a second sign-in while one is under way, say).
                if what == connections::What::Setup && self.conn.snapshot.is_none() {
                    self.notice(Phrase::format("ui.agent_chat_failed_start", &[("error", &format!("{} ({code})", what.method()))]), true);
                    self.state = Some(State::Failed);
                } else {
                    // The page waits for an answer to what it asked (a key dialog, the address
                    // form): it is told that this did not work. Never in the agent's words.
                    self.conn.error = Some(connections::REFUSED);
                    log::debug!("the agent refused {} ({code})", what.method());
                }
            }
            Event::TurnProblem(problem) => {
                // The agent's `auth` is a plan's sign-in or a key: the connection says which.
                let problem = problem.as_told(self.conn.snapshot.as_ref());
                if problem.kind.sentence().is_some() {
                    let name = match &self.conn.snapshot {
                        Some(snapshot) => snapshot.name_of(&problem.prefix),
                        None => connections::AGENT_NAME.to_string(),
                    };
                    // A turn whose desktop call may have changed the design is never sent again
                    // by itself: a fresh turn would mint a second operation. The user can send it
                    // again deliberately. A turn proven to have no effect keeps the retry.
                    if !self.backend.as_ref().is_some_and(|backend| backend.turn_had_bridge_effect()) {
                        self.conn.keep(&problem);
                    }
                    self.push(Item::Problem { kind: problem.kind, prefix: problem.prefix, name });
                }
            }
            Event::TurnEnded { reason } => {
                if self.state() == State::Busy {
                    self.state = Some(State::Ready);
                }
                self.ended = Some(reason.clone());
                self.finish_skill_turn(&reason);
                if std::mem::take(&mut self.discard_end) {
                    return Some(Outcome::TurnEnd);
                }
                match reason.as_str() {
                    "" | "auth" | "error" => {}
                    // Not a missing tool: the answer ran out of room, or the model declined (#9495).
                    "max_tokens" => self.notice(Phrase::id("ui.agent_chat_reply_cut_off"), false),
                    "refusal" => self.notice(Phrase::id("ui.agent_chat_reply_declined"), false),
                    _ => self.notice(Phrase::theirs(format!("({reason})")), false),
                }
                return Some(Outcome::TurnEnd);
            }
            Event::Error(e) => {
                self.notice(e, true);
                match self.state() {
                    State::Starting | State::Failed => self.state = Some(State::Failed),
                    s if !s.running() => self.state = Some(State::Exited),
                    _ => {}
                }
            }
            Event::Exited { tail } => {
                self.clear_config();
                self.conn = connections::Conn::default();
                if self.mastra {
                    self.runtime = Some(RuntimeStatus::Stopped);
                }
                self.state = Some(if matches!(self.state(), State::Starting | State::Failed) { State::Failed } else { State::Exited });
                self.steering = false;
                for item in &mut self.items {
                    if let Item::Tool { status, .. } = item
                        && !matches!(status, Some(ToolStatus::Completed | ToolStatus::Failed))
                    {
                        *status = Some(ToolStatus::Failed);
                    }
                }
                let last: Vec<Phrase> = tail.into_iter().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
                let lines = last.into_iter().flat_map(|line| [Phrase::theirs("\n"), line]);
                self.notice(Phrase::joined(std::iter::once(Phrase::id("ui.agent_chat_exited")).chain(lines)), true);
                self.stop_backend(false);
                return Some(Outcome::TurnEnd);
            }
        }
        None
    }
}

/// Bounded, read-only evidence for the desktop control channel.
pub(crate) fn inspect(app: &SolveApp) -> Value {
    #[cfg(not(target_arch = "wasm32"))]
    let (host, surface_ready) = (
        match app.agent_chat.web_problem {
            Some(web::Problem::NativeWayland) => "native_wayland",
            Some(web::Problem::Failed) => "failed",
            None if app.agent_chat.web_host => "available",
            None => "unavailable",
        },
        // A view can only say its surface colour once its page runs. The colour stays
        // after the page is hidden, so a closed page still reports a proven surface;
        // a missing runtime or a failed build never said one.
        app.agent_chat.web_host && app.agent_chat.web_problem.is_none() && app.agent_chat.web_canvas.is_some(),
    );
    #[cfg(target_arch = "wasm32")]
    let (host, surface_ready) = ("unavailable", false);
    #[cfg(not(target_arch = "wasm32"))]
    let centred = app.agent_chat.web_centre.is_some();
    #[cfg(target_arch = "wasm32")]
    let centred = false;
    json!({"open": app.agent_chat.open, "surface_ready": surface_ready, "host": host, "centred": centred})
}

/// What an event asks of the app.
enum Outcome {
    /// A message was answered (or the agent stopped): the turn's bookkeeping ends.
    TurnEnd,
    /// The agent asks before running something of its own: answered by the mode, or asked.
    Permission { key: u64, title: String, kind: Option<String>, options: Vec<PermissionOption> },
}

/// The AI features are on (the master switch in Settings → AI) and this is the desktop app.
pub fn shown(app: &SolveApp) -> bool {
    app.work_item_editor.is_none() && app.preferences.ai_features && cfg!(not(target_arch = "wasm32"))
}

/// The Assistant button in the application bar is shown (honours the existing preference).
pub fn app_bar_button_shown(app: &SolveApp) -> bool {
    shown(app) && app.preferences.ai_toolbar_button
}

/// The application bar's status mark, independent of panel layout and painting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AssistantMark {
    Quiet,
    Ready,
    Busy,
    NeedsAuth,
    Stopped,
    Waiting(usize),
}

impl From<AssistantMark> for crate::ui_kit::AssistantEntryState {
    fn from(mark: AssistantMark) -> Self {
        match mark {
            AssistantMark::Quiet => Self::Quiet,
            AssistantMark::Ready => Self::Ready,
            AssistantMark::Busy => Self::Busy,
            AssistantMark::NeedsAuth => Self::NeedsAuth,
            AssistantMark::Stopped => Self::Stopped,
            AssistantMark::Waiting(count) => Self::Waiting(count),
        }
    }
}

fn assistant_mark_for(state: State, login: &str, configured: bool, waiting: usize, stopped: bool, failed: bool) -> AssistantMark {
    if waiting > 0 {
        return AssistantMark::Waiting(waiting);
    }
    if state == State::NeedsAuth {
        return AssistantMark::NeedsAuth;
    }
    if matches!(state, State::Exited | State::Failed) || stopped || failed {
        return AssistantMark::Stopped;
    }
    match state {
        State::Busy | State::Starting => AssistantMark::Busy,
        // A live session is stronger evidence than an older discovery login probe.
        State::Ready => AssistantMark::Ready,
        State::Off if configured && matches!(login, "signed_in" | "key") => AssistantMark::Ready,
        State::Off if configured && login == "signed_out" => AssistantMark::NeedsAuth,
        _ => AssistantMark::Quiet,
    }
}

pub(crate) fn assistant_mark(app: &SolveApp) -> AssistantMark {
    let chat = &app.agent_chat;
    // A stopped or failed runtime outranks an authentication hint; otherwise runtime readiness
    // is not authentication: a ready workflow runtime whose connection needs a sign-in shows the
    // sign-in state, not a ready one.
    if matches!(chat.state(), State::Exited | State::Failed) || chat.stopped || chat.ended.as_deref() == Some("error") {
        return AssistantMark::Stopped;
    }
    if chat.mastra && chat.connection_auth == Some(false) {
        return AssistantMark::NeedsAuth;
    }
    let current = agents::current(app);
    assistant_mark_for(
        chat.state(),
        current.as_ref().map_or("", |e| e.login),
        current.is_some(),
        chat.waiting(),
        chat.stopped,
        chat.ended.as_deref() == Some("error"),
    )
}

pub(crate) fn assistant_tip(app: &SolveApp, mark: AssistantMark) -> String {
    let state = match mark {
        AssistantMark::Quiet => tr("ui.agent_chat_state_off").to_string(),
        AssistantMark::Ready => tr("ui.agent_chat_state_ready").to_string(),
        AssistantMark::Busy => tr("ui.agent_chat_state_busy").to_string(),
        AssistantMark::NeedsAuth => tr("ui.agent_chat_state_auth").to_string(),
        AssistantMark::Stopped => tr("ui.agent_chat_state_exited").to_string(),
        AssistantMark::Waiting(count) => trf("ui.assistant_waiting", &[("count", &count.to_string())]),
    };
    let name = match crate::keymap::display_for(app, "ui.assistant") {
        Some(key) => format!("{} ({key})", tr("ui.assistant")),
        None => tr("ui.assistant").to_string(),
    };
    format!("{name} — {state}")
}

/// `intcad-cli` next to this program, else on the search path.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn find_cli() -> Option<std::path::PathBuf> {
    let name = if cfg!(windows) { "intcad-cli.exe" } else { "intcad-cli" };
    if let Some(p) = solidcraft_engine::geom::env::var("CLI").map(std::path::PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join(name)))
        .filter(|p| p.is_file())
        .or_else(|| discover::find_in("intcad-cli", &discover::search_dirs()))
}

/// The project folder the built-in agent may work in (INT-1473): the Files panel's folder, when it
/// is the project the shown design belongs to (the nearest folder at or above the design that
/// holds `.intcad/project.toml`). A design in no project, a panel on another folder or on none,
/// hands over nothing, and the agent works as it did before.
pub(crate) fn handed_project(design: Option<&str>, files_root: Option<&std::path::Path>) -> Option<std::path::PathBuf> {
    let root = files_root?;
    let project = intcad_project::project::Project::locate(std::path::Path::new(design?))?;
    let same = |a: &std::path::Path, b: &std::path::Path| match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    same(&project, root).then_some(project)
}

/// Keep the backend's project ([`ChatBackend::set_project`]) on what the window shows now. Worked
/// out again only when the design or the Files panel's folder changes.
fn follow_project(app: &mut SolveApp) {
    let (design, files) = (app.session.path.clone(), app.file_tree.root().map(std::path::Path::to_path_buf));
    let chat = &mut app.agent_chat;
    let stale = chat.project.as_ref().is_none_or(|(d, f, _)| *d != design || *f != files);
    if stale {
        let root = handed_project(design.as_deref(), files.as_deref());
        chat.project = Some((design, files, root));
    }
    let root = chat.project.as_ref().and_then(|(_, _, root)| root.clone());
    if let Some(backend) = chat.backend.as_mut() {
        backend.set_project(root.as_deref());
    }
}

/// The agent's working folder: an empty folder of SolidCraft's own, so an agent's own file tools
/// (where it has them) see nothing of the user's.
fn working_dir() -> std::path::PathBuf {
    let d = solidcraft_engine::recovery::data_dir()
        .map(|d| d.join("agent-chat").join("work"))
        .unwrap_or_else(|| std::env::temp_dir().join("solidcraft-agent-chat"));
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Start the agent: the chat's control endpoint for its MCP bridge if needed, the process.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sync_ai_connections(app: &SolveApp) -> Result<(), host_ai::AiError> {
    app.services.agent_ai.connections().replace(&app.preferences.agents)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn direct_host_ai(app: &SolveApp) -> Result<Arc<host_ai::HostAi>, host_ai::AiError> {
    sync_ai_connections(app)?;
    host_ai::HostAi::direct(Arc::clone(&app.services.agent_ai), app.services.agent_http.clone(), app.services.secrets.clone())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ai_sync_failed(app: &mut SolveApp, error: host_ai::AiError) {
    cancel(app);
    let text = error.phrase();
    if !matches!(app.agent_chat.items.last(), Some(Item::Notice { text: old, error: true }) if old == &text) {
        app.agent_chat.notice(text, true);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn connect(app: &mut SolveApp, ctx: &egui::Context) {
    disconnect(app);
    let Some(entry) = agents::current(app) else {
        let chat = &mut app.agent_chat;
        chat.notice(panel::no_agents_phrase(), true);
        chat.state = Some(State::Failed);
        // The picker lists what to install (and, in the Flatpak, the permissions to grant).
        chat.picking = Some(true);
        return;
    };
    let builtin = agents::is_builtin_entry(app, &entry);
    // The built-in agent answers by itself. The execution choice is not offered with it, so one
    // an older version saved must not apply: nobody could change it back.
    let execution = if builtin { agents::Execution::Direct } else { app.preferences.chat_execution };
    // ACP tasks exist in HostAi, but this panel cannot yet show the agent's sign-in methods or
    // answer its permission requests. Do not offer a Mastra workflow on an ACP agent until that
    // wiring lands; direct chat with the same agent keeps working.
    if execution == agents::Execution::Mastra && entry.kind == agents::Kind::Acp {
        // Codex is discovered, never bundled. Say what is missing before modeling starts;
        // the panel still cannot show an ACP agent's sign-in or permission requests (#4).
        if entry.id == "codex" {
            let detection = app.agent_chat.detection.clone().unwrap_or_default();
            let prerequisite = discover::codex_prerequisite(&detection);
            if !prerequisite.is_ready() {
                app.agent_chat.notice(prerequisite.phrase(), true);
                app.agent_chat.state = Some(State::Failed);
                return;
            }
        }
        app.agent_chat.notice(Phrase::id("ui.mastra_acp_tasks_unavailable"), true);
        app.agent_chat.state = Some(State::Failed);
        return;
    }
    let mastra_command = app.preferences.mastra_runtime_command.clone();
    let mastra_workflow = app.preferences.mastra_workflow_id.clone();
    let instructions = app.preferences.agent_instructions.clone();
    if let Err(error) = sync_ai_connections(app) {
        ai_sync_failed(app, error);
        app.agent_chat.state = Some(State::Failed);
        return;
    }
    // A Mastra workflow uses HostAi for the connection's model calls, so it needs an endpoint
    // connection even though the picker may show an ACP agent.
    let host = if entry.kind.is_api() || execution == agents::Execution::Mastra {
        match direct_host_ai(app) {
            Ok(host) => Some(host),
            Err(error) => {
                ai_sync_failed(app, error);
                app.agent_chat.state = Some(State::Failed);
                return;
            }
        }
    } else {
        None
    };
    let bridge_scope_check = desktop_bridge_scope_check(app);
    // The packaged Agent reaches this window over its own stdio. Its queue needs neither the
    // loopback endpoint nor the external CLI, so a missing listener does not disable its tools.
    // Only the built-in entry may take this route: an added ACP agent with a two-word command is
    // still an ordinary agent and keeps its listener and MCP bridge.
    let packaged_route = packaged_chat_route(app, &entry, execution);
    let tickets_enabled = crate::tickets::enabled(app);
    let chat = &mut app.agent_chat;
    if !packaged_route
        && chat.tools_port.is_none()
        && let Some(start) = chat.control_starter.as_mut()
    {
        let (tx, rx) = std::sync::mpsc::channel();
        if let Some(port) = start(tx.clone()) {
            chat.tools_port = Some(port);
            chat.tools_rx = Some(rx);
            chat.tools_tx = Some(tx);
        }
    }
    let cli = find_cli();
    if packaged_route {
        if chat.tools_tx.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            chat.tools_tx = Some(tx);
            chat.tools_rx = Some(rx);
        }
    } else if chat.tools_port.is_none() {
        chat.notice(Phrase::id("ui.agent_chat_no_control"), true);
    } else if cli.is_none() {
        chat.notice(Phrase::id("ui.agent_chat_no_cli"), true);
    }
    // Found, but it failed when asked its version (#9034): say why and how to reinstall it before
    // the system's own message arrives. It is still started, in case it only lacks `--version`.
    if let Some(hint) = entry.problem_hint() {
        chat.notice(hint, true);
    }
    let bridge = if packaged_route { None } else { cli.zip(chat.tools_port).map(|(cli, port)| acp::McpBridge { cli, port }) };
    chat.tools_available = Some(packaged_route || bridge.is_some());
    let wake = ctx.clone();
    let start = backend::StartContext { cwd: working_dir(), bridge, tools: chat.tools_tx.clone(), wake: Box::new(move || wake.request_repaint()) };
    chat.work_dir = Some(start.cwd.clone());
    let started: Result<Box<dyn ChatBackend>, Phrase> = match (execution, entry.kind) {
        (agents::Execution::Mastra, agents::Kind::Acp) => Err(Phrase::id("ui.mastra_acp_tasks_unavailable")),
        (agents::Execution::Mastra, agents::Kind::Api | agents::Kind::Anthropic) => (|| -> Result<Box<dyn ChatBackend>, Phrase> {
            let host_ai = host.ok_or_else(|| Phrase::id("ui.ai_no_http"))?;
            let backend::StartContext { cwd, bridge, tools, wake, .. } = start;
            // Installed packages always use the validated application-relative runtime. A source
            // checkout may still name a development command while debugging; it is never used as
            // a fallback by an installed package or a release build.
            let launch = match packaged_runtime::resolve_current_metadata(&packaged_runtime::expectations()) {
                Ok(launch) => (launch.executable, launch.args, launch.cwd),
                Err(error) => {
                    let development = (cfg!(debug_assertions) && !mastra_command.trim().is_empty())
                        .then(|| acp::split_command(&mastra_command))
                        .filter(|argv| !argv.is_empty());
                    if let Some(mut argv) = development {
                        let executable = std::path::PathBuf::from(argv.remove(0));
                        (executable, argv.into_iter().map(std::ffi::OsString::from).collect(), cwd.clone())
                    } else {
                        return Err(Phrase::format("ui.mastra_runtime_unusable", &[("reason", &error.to_string())]));
                    }
                }
            };
            let workflow_id =
                if mastra_workflow.trim().is_empty() { mastra_backend::DEFAULT_WORKFLOW.to_string() } else { mastra_workflow.trim().to_string() };
            if mastra_protocol::Id::parse(&workflow_id).is_err() {
                return Err(Phrase::id("ui.mastra_workflow_invalid"));
            }
            let config = mastra_backend::MastraConfig {
                connection_id: entry.id.clone(),
                model: entry.model.clone(),
                workflow_id,
                bridge,
                tools,
                // Only the installed, provable desktop authority can bind charged bridge tools.
                // Without it the bridge retains its closed MCP authority.
                bridge_scope_check,
                work_ready: Some(app.work_items_ready.clone()),
                tickets_enabled,
                work_expected: Some(app.work_items_expected.clone()),
                work_account: Some(app.work_items_account.clone()),
                work_expected_account: Some(app.work_items_expected_account.clone()),
                instructions,
                connection_auth: Arc::new(std::sync::Mutex::new(None)),
                frozen_binding: Arc::new(std::sync::Mutex::new(None)),
                validation: mastra_backend::HostValidation::local(),
                locale: crate::i18n::Locale::for_language(&app.preferences.language),
                wake: Arc::from(wake),
            };
            let launch = runtime_client::RuntimeLaunch {
                executable: launch.0,
                args: launch.1,
                cwd: launch.2,
                host_version: env!("CARGO_PKG_VERSION").into(),
                limits: mastra_protocol::Limits::default(),
            };
            let ids: Arc<dyn runtime_client::IdSource> = Arc::new(runtime_client::OsIds);
            let admission = runtime_client::RuntimeAdmission::new(8).map(Arc::new).map_err(|_| Phrase::id("ui.mastra_runtime_failed"))?;
            mastra_backend::MastraBackend::start(config, launch, host_ai, ids, admission).map(|b| Box::new(b) as Box<dyn ChatBackend>)
        })(),
        (agents::Execution::Direct, agents::Kind::Acp) if entry.argv.is_empty() => Err(Phrase::id("ui.agent_chat_none_found")),
        (agents::Execution::Direct, agents::Kind::Acp) if builtin => {
            // Made when the agent first starts, not when the app does: a run that never opens
            // the Assistant leaves no folder behind. Without the folder the agent is not started:
            // it would keep its sign-ins in, and read the agent files of, the user's own home.
            let data = app.builtin_agent.as_ref().and_then(|found| found.data.clone());
            match data.filter(|folder| std::fs::create_dir_all(folder).is_ok()) {
                Some(folder) if packaged_route => acp_client::AcpBackend::start_packaged(&entry.argv, start, &folder)
                    .map(|b| Box::new(b) as Box<dyn ChatBackend>)
                    .map_err(Phrase::theirs),
                Some(folder) => acp_client::AcpBackend::start_builtin(&entry.argv, start, &folder)
                    .map(|b| Box::new(b) as Box<dyn ChatBackend>)
                    .map_err(Phrase::theirs),
                None => Err(Phrase::id("ui.agent_chat_no_data_folder")),
            }
        }
        (agents::Execution::Direct, agents::Kind::Acp) => {
            acp_client::AcpBackend::start(&entry.argv, start).map(|b| Box::new(b) as Box<dyn ChatBackend>).map_err(Phrase::theirs)
        }
        (agents::Execution::Direct, agents::Kind::Api | agents::Kind::Anthropic) => match host {
            Some(host_ai) => api_client::ApiBackend::start(
                api_client::ApiConfig {
                    connection_id: entry.id.clone(),
                    model: entry.model.clone(),
                    host_ai,
                    streaming: app.preferences.agent_direct_streaming,
                },
                start,
            )
            .map(|b| Box::new(b) as Box<dyn ChatBackend>),
            None => Err(Phrase::id("ui.ai_no_http")),
        },
    };
    match started {
        Ok(b) => started_with(app, ctx, b, &entry, execution),
        Err(e) => {
            chat.notice(Phrase::with("ui.agent_chat_failed_start", [("error", e)]), true);
            chat.state = Some(State::Failed);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn desktop_bridge_scope_check(app: &SolveApp) -> Option<intcad_entitlement::BridgeScopeCheck> {
    let scope = app.commit_scope.as_ref().filter(|scope| app.has_commit_authority() && scope.is_provable())?;
    let account = app.commit_account.as_ref()?;
    // Without worker-backed durability, even a live identity cannot open the paid lane.
    account.bridge_journal()?;
    account.bridge_scope_check(scope)
}

/// The packaged Agent's private route: the built-in entry, a direct ACP session, and the
/// package's own two-part program. An agent the user added never takes it, even when its command
/// happens to split into two words; such an agent keeps its listener and MCP bridge.
#[cfg(not(target_arch = "wasm32"))]
fn packaged_chat_route(app: &SolveApp, entry: &agents::Entry, execution: agents::Execution) -> bool {
    agents::is_builtin_entry(app, entry)
        && execution == agents::Execution::Direct
        && entry.kind == agents::Kind::Acp
        && entry.argv.len() == 2
        && app.builtin_agent.as_ref().is_some_and(|found| found.packaged)
}

/// The agent's process is up: the conversation starts on it. The built-in agent is handed its
/// keys and custom addresses first and gets its session once it says something is connected
/// ([`connections::settle`]); every other agent opens its session by itself.
#[cfg(not(target_arch = "wasm32"))]
fn started_with(app: &mut SolveApp, ctx: &egui::Context, mut b: Box<dyn ChatBackend>, entry: &agents::Entry, execution: agents::Execution) {
    let builtin = agents::is_builtin_entry(app, entry);
    b.set_instructions(&app.preferences.agent_instructions);
    b.set_tickets(crate::tickets::session_block(app).as_deref());
    b.set_language(&app.preferences.language);
    // The built-in agent is not what "the agent started last" means to a version without it:
    // what an older version saved there stays for that version to find.
    if !builtin {
        app.preferences.agent_last = entry.id.clone();
    }
    let chat = &mut app.agent_chat;
    chat.backend = Some(b);
    chat.argv = entry.argv.clone();
    chat.running_id = entry.id.clone();
    chat.mastra = execution == agents::Execution::Mastra;
    chat.runtime = chat.mastra.then_some(RuntimeStatus::Starting);
    chat.runtime_version = None;
    chat.connection_auth = None;
    chat.modes.clear();
    chat.mode.clear();
    chat.models.clear();
    chat.model.clear();
    chat.models_note = None;
    chat.model_revert = None;
    chat.running_endpoint = if entry.kind.is_api() && !chat.mastra { entry.base_url.clone() } else { String::new() };
    // An endpoint's models from the last time, until the new list arrives.
    if let Some(list) = chat.models_cache.get(&chat.running_endpoint) {
        chat.models = list.clone();
        chat.model = entry.model.clone();
    }
    chat.state = Some(State::Starting);
    chat.auth.clear();
    chat.auth_status = None;
    chat.agent.clear();
    chat.conn = connections::Conn::default();
    chat.conn.active = builtin;
    connections::begin_setup(app, ctx);
}

/// The launch, once the window is up (the desktop host; not for runs driven over `--control`):
/// Settings → AI can open the panel and connect the agent started last (#7009).
pub fn begin(app: &mut SolveApp) {
    if !shown(app) {
        return;
    }
    if app.preferences.agent_chat_open_at_start {
        app.agent_chat.open = true;
    }
    app.agent_chat.connect_at_start = app.preferences.agent_connect_at_start;
}

/// Connect at start, once the installed agents are known (the one started last may be one of
/// them). A missing agent is not swapped for another: the chat says so and shows Connection
/// failed, whose Retry starts the agent the switcher shows. Nothing waits on it: discovery and
/// the agent run in the background, and an agent connected by hand meanwhile stays.
#[cfg(not(target_arch = "wasm32"))]
fn connect_at_start(app: &mut SolveApp, ctx: &egui::Context) {
    if !app.agent_chat.connect_at_start {
        return;
    }
    // An agent the user started last may be one found on the computer, so that look has to finish
    // before a launch can call it missing; the package's agent is there without a look.
    let builtin = agents::is_builtin(app);
    let last = app.preferences.agent_last.clone();
    let last_is_builtin = builtin && last == connections::AGENT_ID;
    if app.agent_chat.detection.is_none() && (!builtin || (!last.is_empty() && !last_is_builtin)) {
        if app.agent_chat.detecting.is_none() {
            refresh(app, ctx);
        }
        return;
    }
    app.agent_chat.connect_at_start = false;
    if app.agent_chat.state.is_some() || !app.preferences.agent_connect_at_start {
        return;
    }
    // The agent a user started stays the one this launch starts, beside the built-in one too:
    // `agent_last` is never the built-in agent's (it does not set it), so a value there names an
    // agent the user chose, and it starts if it is found.
    if !last.is_empty() {
        if !agents::entries(app).iter().any(|e| e.id == last) {
            app.agent_chat.notice(Phrase::format("ui.agent_chat_last_missing", &[("agent", &last)]), true);
            app.agent_chat.state = Some(State::Failed);
            return;
        }
        app.agent_chat.agent_id = Some(last);
    }
    connect(app, ctx);
}

/// Stop the agent (and everything it started); the conversation stays.
pub fn disconnect(app: &mut SolveApp) {
    crate::edit_in_place::forget_after_turn(app);
    app.agent_chat.disconnect_document(&mut app.session, false);
}

/// Open the Assistant's Connections view: show the Assistant unfolded, start the built-in
/// agent's connection listing when it is not running, and raise the one-shot page signal. It
/// never starts a sign-in or touches a key.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn open_connections(app: &mut SolveApp, ctx: &egui::Context) {
    app.agent_chat.open = true;
    app.preferences.agent_chat_minimized = false;
    if agents::builtin_current(app) && !app.agent_chat.state().running() {
        connect(app, ctx);
    }
    app.agent_chat.open_connections = app.agent_chat.open_connections.wrapping_add(1);
    ctx.request_repaint();
}

/// Read the project's `ci.toml` automatic-check switch.
#[allow(dead_code)]
pub(crate) fn set_dfm_auto_enabled(app: &mut SolveApp, enabled: bool) {
    app.agent_chat.dfm.set_auto_enabled(enabled);
}

/// Re-read the open design's project switch. Call it when the document or the project settings
/// change; the automatic-check path never reads the project itself.
pub(crate) fn refresh_dfm_auto(app: &mut SolveApp) {
    let enabled = app
        .session
        .path
        .as_deref()
        .and_then(|path| intcad_project::project::Project::of(std::path::Path::new(path)).ok().flatten())
        .is_some_and(|project| project.ci().enabled);
    app.agent_chat.dfm.set_auto_enabled(enabled);
}

/// Refuse before minting or admitting anything. The account snapshot can rule out eligibility,
/// not authorize execution. No verified Assistant DFM execution scope exists: neither the
/// turn's authority nor the Review panel's stop bound covers a separate Assistant check.
fn assistant_dfm_refusal(app: &SolveApp) -> intcad_entitlement::RefusalCode {
    use intcad_entitlement::RefusalCode;

    let account = app.account.view();
    if let Some(code) = account.tool_blocked {
        return code;
    }
    if !account.signed_in {
        return RefusalCode::AuthRequired;
    }
    if account.no_credits() {
        return RefusalCode::CreditsExhausted;
    }
    RefusalCode::UnsafeToStart
}

/// A decided automatic trigger is not permission to run the ordinary CAD command.
fn submit_dfm(app: &SolveApp, trigger: dfm_runtime::Trigger) -> bool {
    log::debug!("Assistant DFM not started after {trigger:?}: {:?}", assistant_dfm_refusal(app));
    false
}

/// A manual Assistant trigger, separate from the ordinary CAD command.
#[allow(dead_code)]
pub(crate) fn run_dfm(app: &mut SolveApp) -> bool {
    let stamp = app.session.document_stamp();
    match app.agent_chat.dfm.manual(&stamp.document_id, stamp.revision) {
        Some(trigger) => submit_dfm(app, trigger),
        None => false,
    }
}

/// Cancel the live check (the result, if it still commits, can never take `latest` back).
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub(crate) fn cancel_dfm(app: &mut SolveApp) -> bool {
    let _ = app;
    intcad_client_dfm::dfm::service::cancel()
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
pub(crate) fn cancel_dfm(_app: &mut SolveApp) -> bool {
    false
}

/// The live check's `(run_id, document_id)`, if one is running.
#[cfg(not(target_arch = "wasm32"))]
#[allow(dead_code)]
pub(crate) fn running_dfm(app: &SolveApp) -> Option<String> {
    let _ = app;
    intcad_client_dfm::dfm::service::status().active_run
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
pub(crate) fn running_dfm(_app: &SolveApp) -> Option<String> {
    None
}

/// What the live check's service reports, for the Review panel: whether it runs, the last run it
/// finished, that run's outcome, and the last error. The browser build has no worker, so it is
/// idle with nothing finished.
pub(crate) struct DfmState {
    pub running: bool,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn dfm_state() -> DfmState {
    DfmState { running: intcad_client_dfm::dfm::service::status().running }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn dfm_state() -> DfmState {
    DfmState { running: false }
}

/// Install a scripted agent that is ready to take a message (other areas' tests, and the
/// integration tests that check what a message to the agent says).
#[doc(hidden)]
pub fn install_test_backend(app: &mut SolveApp, backend: Box<dyn ChatBackend>) {
    app.agent_chat.backend = Some(backend);
    app.agent_chat.state = Some(State::Ready);
    // The scripted agent stands in for the Assistant this package ships, so the Work Items route
    // is open to it as it is to the packaged agent.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    test_as_builtin_running(app);
}

/// Host tests: make the running conversation the built-in Assistant this package ships.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_as_builtin_running(app: &mut SolveApp) {
    app.builtin_agent = Some(agents::Builtin {
        packaged: true,
        program: std::path::PathBuf::from("/test/intcad-agent"),
        args: Vec::new(),
        data: None,
    });
    app.agent_chat.running_id = connections::AGENT_ID.to_owned();
}

/// Host tests: install a ready chat that is not this package's built-in Assistant (a chat on an
/// agent found on the computer, or a Mastra connection): the Work Items route stays closed to it.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn install_test_backend_other(app: &mut SolveApp, backend: Box<dyn ChatBackend>) {
    app.agent_chat.backend = Some(backend);
    app.agent_chat.state = Some(State::Ready);
    app.agent_chat.running_id = "mastra-connection".to_owned();
}

/// The scripted agent's tool port (other areas' tests): requests sent here are judged by the gate
/// as an agent's are.
#[cfg(test)]
pub(crate) fn install_test_tools(app: &mut SolveApp) -> std::sync::mpsc::Sender<ControlRequest> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(rx);
    tx
}

/// Put a ready attachment on the next message and open the Assistant, so the person sees the chip
/// they dropped there. A full message is refused with its reason, as a dropped file is.
pub(crate) fn attach_ready(app: &mut SolveApp, file: attach::Attachment) -> Result<(), Phrase> {
    if app.agent_chat.files() >= attach::MAX_FILES {
        return Err(Phrase::format("ui.agent_chat_files_max", &[("max", &attach::MAX_FILES.to_string())]));
    }
    app.agent_chat.add_file(file);
    app.agent_chat.open = true;
    Ok(())
}

/// Say something in the conversation's own notices, worded where it is shown (#122).
pub fn notify(app: &mut SolveApp, text: Phrase, error: bool) {
    app.agent_chat.notice(text, error);
}

/// Read every attached DFM report again by the run it names, so a message states the report the
/// person chose to send, not whichever check ran last. The report as it was attached stays the
/// fallback when the project no longer holds that run; the person is told which reports came from
/// the copy rather than from the project, and the newest report never stands in for one of them.
fn resolve_reports(app: &mut SolveApp) -> Vec<Phrase> {
    let runs: Vec<String> = app.agent_chat.attachments.iter().filter_map(|file| file.report_run().map(str::to_string)).collect();
    let mut warnings = Vec::new();
    for run in runs {
        let card = crate::dfm_chat::refresh_run(app, Some(&run));
        if card.status == "error" || card.run_id != run || card.run_id.is_empty() {
            warnings.push(Phrase::format("ui.dfm_review_send_unreadable", &[("run", &run)]));
            continue;
        }
        let context = serde_json::to_string(&crate::dfm_chat::model_context(&card)).unwrap_or_default();
        for file in app.agent_chat.attachments.iter_mut() {
            if let attach::Content::DfmReport { run_id, model_version, candidate_digest, context: held, .. } = &mut file.content
                && *run_id == run
            {
                *held = Arc::new(context.clone());
                *model_version = card.model_version.clone();
                *candidate_digest = card.candidate_digest.clone();
            }
        }
    }
    warnings
}

/// PIL-300's accept path calls this after `review::accept` applied the preview and committed it.
///
/// This is the one adapter for the half of PIL-305 that waits for PIL-300 to merge. On develop
/// there is no `review` module, so nothing calls it yet; when that branch lands, add this call to
/// the success branch of `crates/ui-egui/src/agent_chat/review.rs::accept` (after the apply and
/// before returning `Ok`):
///
/// ```ignore
/// crate::agent_chat::preview_accepted(app, id);
/// ```
#[allow(dead_code)]
pub(crate) fn preview_accepted(app: &mut SolveApp, preview: u64) {
    // The design or its project settings may have changed since the switch was last read.
    refresh_dfm_auto(app);
    let stamp = app.session.document_stamp();
    if let Some(trigger) = app.agent_chat.dfm.on_preview_accepted(&stamp.document_id, &format!("preview-{preview}"), stamp.revision) {
        submit_dfm(app, trigger);
    }
}

/// A rejected preview, a failed accept, or an accept refused because the design changed meanwhile.
/// It commits nothing, so it runs nothing; the adapter exists so the accept path has one place to
/// report both outcomes.
#[allow(dead_code)]
pub(crate) fn preview_not_committed(app: &mut SolveApp, preview: u64) {
    let stamp = app.session.document_stamp();
    app.agent_chat.dfm.on_preview_not_committed(&stamp.document_id, &format!("preview-{preview}"));
}

/// The app is quitting: end the agent and its helpers before the window goes.
pub fn shutdown(app: &mut SolveApp) {
    app.agent_chat.disconnect_document(&mut app.session, true);
    crate::documents::disconnect_background_chats(app, true);
}

/// Mark the origin only for this synchronous dispatch. Deferred work carries the same trusted
/// turn flag and enters here when it applies; JSON parameters cannot opt into continuation.
pub(crate) fn with_tool_request<T>(
    app: &mut SolveApp,
    active: Option<&Arc<std::sync::atomic::AtomicBool>>,
    run: impl FnOnce(&mut SolveApp) -> T,
) -> T {
    let own = active.is_some_and(|active| {
        active.load(std::sync::atomic::Ordering::Relaxed) && app.agent_chat.turn.as_ref().is_some_and(|turn| Arc::ptr_eq(active, &turn.active))
    });
    // A batch may replace the design and then roll back to its checkpoint. Keep the turn's
    // original undo boundary when that happens, including edits made before the batch.
    let before = app.agent_chat.turn.as_ref().filter(|_| own).map(|t| (app.session.doc.clone(), t.start_doc.clone(), t.start_undo));
    let previous = std::mem::replace(&mut app.agent_chat.following_document, own);
    let result = run(app);
    app.agent_chat.following_document = previous;
    if let Some((doc, start_doc, start_undo)) = before
        && Arc::ptr_eq(&doc, &app.session.doc)
        && let Some(turn) = app.agent_chat.turn.as_mut()
        && active.is_some_and(|active| Arc::ptr_eq(active, &turn.active))
    {
        turn.start_doc = start_doc;
        turn.start_undo = start_undo;
    }
    result
}

/// The agent's replacement succeeded. Keep its backend, transcript, queue, limits and validity
/// flag; subsequent edits undo in this design and picked geometry belongs to the old one.
pub(crate) fn continue_in_document(app: &mut SolveApp) {
    if let Some(turn) = app.agent_chat.turn.as_mut() {
        turn.start_doc = app.session.doc.clone();
        turn.start_undo = app.session.undo.len();
    }
    app.agent_chat.picked.clear();
    app.agent_chat.picked_context = Context::default();
    app.agent_chat.selected_count = None;
}

/// A newly opened tab has no conversation to displace. Move the initiating chat into it,
/// grouping the previous design's completed edits before its session is parked.
pub(crate) fn follow_new_tab(app: &mut SolveApp, switch: impl FnOnce(&mut SolveApp)) {
    if !app.agent_chat.following_document {
        switch(app);
        return;
    }
    if let Some(turn) = app.agent_chat.turn.as_ref() {
        let steps =
            merge_undo(&mut app.session.undo, &turn.start_doc, turn.start_undo, &trf("ui.agent_chat_undo_label", &[("message", &turn.label)]));
        if steps > 0 {
            app.agent_chat.push(Item::Changes { steps, doc: app.session.doc.clone(), undone: false });
        }
    }
    let mut chat = AgentChat::default();
    app.agent_chat.swap_document(&mut chat);
    switch(app);
    app.agent_chat.swap_document(&mut chat);
    continue_in_document(app);
}

/// A tab switch stops this turn before its session leaves the app. Keep the backend's own
/// conversation, drafts and queue, but do not send that queue automatically on returning.
pub(crate) fn leave_document(app: &mut SolveApp) {
    if app.agent_chat.state() == State::Busy {
        cancel(app);
    }
    end_turn(app);
    // A sign-in left waiting would hold its port while the design is out of sight (INT-1522).
    connections::cancel_sign_in(&mut app.agent_chat);
    let chat = &mut app.agent_chat;
    chat.steering = false;
    chat.last = None;
    chat.conn.kept = None;
    // A prompt waiting for startup or sign-in has not reached the backend yet. Keep it
    // with the explicit queue so a late Ready event cannot send it on returning to the tab.
    if let Some((text, image, at, files)) = chat.queued.take() {
        if let Some(at) = at.filter(|&at| matches!(chat.items.get(at), Some(Item::User { .. }))) {
            chat.items.remove(at);
        }
        // The text already carries the selection, so there is no context to show again.
        chat.pending.insert(0, Pending { text, image, context: Context::default(), files });
    }
    if !chat.pending.is_empty() {
        chat.stopped = true;
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn record_departing_work_approval(app: &mut SolveApp) {
    let origin = app.agent_chat.held.iter().find_map(|held| {
        let pending = held.req.window_work.as_ref()?.as_ref().ok()?;
        pending.cancellation_at(app.session.path.as_deref())
    });
    if let Some((checkout, design, account)) = origin {
        crate::tickets::record_design_notice(app, checkout, design, account, crate::tickets::DesignNotice::UnapprovedRequest);
    }
}

/// Most messages waiting in the queue.
const MAX_PENDING: usize = 20;
/// Said to the agent before a message that interrupted it, so it knows its last step may be
/// incomplete.
const INTERRUPT_NOTE: &str = "[The user interrupted your previous step.]";
/// Most names one list of [`changed_note`] carries; the rest are counted.
const CHANGED_ITEMS: usize = 12;

/// Said to the agent before a message when the design is not the one its last turn left: the user
/// changed it by hand in between (#10854). Names the parameters and features that changed and
/// where the History marker went, so the agent reads the design again instead of reusing
/// positions and picks from before.
fn changed_note(seen: &solidcraft_engine::doc::Document, now: &solidcraft_engine::doc::Document) -> Option<String> {
    use solidcraft_engine::doc::Feature;
    use std::collections::HashMap;
    if seen == now {
        return None;
    }
    let clip = |s: &str| s.chars().take(60).collect::<String>();
    let list = |items: Vec<String>| {
        let more = items.len().saturating_sub(CHANGED_ITEMS);
        let mut text = items.into_iter().take(CHANGED_ITEMS).collect::<Vec<_>>().join(", ");
        if more > 0 {
            text.push_str(&format!(" and {more} more"));
        }
        text
    };
    let mut parts = Vec::new();
    let before: HashMap<&str, &str> = seen.params.iter().map(|p| (p.name.as_str(), p.expr.as_str())).collect();
    let after: HashMap<&str, &str> = now.params.iter().map(|p| (p.name.as_str(), p.expr.as_str())).collect();
    let params: Vec<String> = now
        .params
        .iter()
        .filter_map(|p| match before.get(p.name.as_str()) {
            Some(old) if *old == p.expr => None,
            Some(old) => Some(format!("{} {} -> {}", clip(&p.name), clip(old), clip(&p.expr))),
            None => Some(format!("{} = {} (new)", clip(&p.name), clip(&p.expr))),
        })
        .chain(seen.params.iter().filter(|p| !after.contains_key(p.name.as_str())).map(|p| format!("{} (removed)", clip(&p.name))))
        .collect();
    if !params.is_empty() {
        parts.push(format!("parameters: {}", list(params)));
    }
    let name = |f: &Feature| if f.name.is_empty() { format!("#{}", f.id) } else { clip(&f.name) };
    let before: HashMap<u64, &Feature> = seen.features.iter().map(|f| (f.id, f)).collect();
    let after: HashMap<u64, &Feature> = now.features.iter().map(|f| (f.id, f)).collect();
    let features: Vec<String> = now
        .features
        .iter()
        .filter_map(|f| match before.get(&f.id) {
            Some(old) if *old == f => None,
            Some(_) => Some(format!("{} (edited)", name(f))),
            None => Some(format!("{} (new)", name(f))),
        })
        .chain(seen.features.iter().filter(|f| !after.contains_key(&f.id)).map(|f| format!("{} (removed)", name(f))))
        .collect();
    if !features.is_empty() {
        parts.push(format!("features: {}", list(features)));
    }
    if seen.marker != now.marker {
        parts.push(match now.marker.and_then(|i| now.features.get(i)) {
            Some(f) => format!("the History marker is now before {}, so it and the features after it are rolled back", name(f)),
            None => "the History marker is now at the end".into(),
        });
    }
    let what = if parts.is_empty() { String::new() } else { format!(" ({})", parts.join("; ")) };
    Some(format!(
        "[The user changed the design by hand since your last reply{what}. Read it again before you reuse positions, edge or face picks or sizes from earlier in this chat.]"
    ))
}

/// How many things the selection is, counting what was clicked (the two halves of a rim are one).
pub fn selected_count(app: &mut SolveApp) -> usize {
    let doc = Arc::as_ptr(&app.session.doc) as usize;
    if let Some((selection, at, count)) = &app.agent_chat.selected_count
        && *at == doc
        && *selection == app.session.selection
    {
        return *count;
    }
    let count = context::selection_count(&app.session, &app.session.selection);
    app.agent_chat.selected_count = Some((app.session.selection.clone(), doc, count));
    count
}

/// Open the picker for the next message's context (what is already picked stays in it). Nothing
/// happens while another tool or dialog is open.
pub fn start_pick(app: &mut SolveApp) {
    if app.dialog.is_none() {
        app.dialog = Some(crate::dialogs::Dialog::chat_context(&app.agent_chat.picked));
    }
}

/// The picker's OK: what its inputs hold is the next message's context.
pub(crate) fn pick_done(app: &mut SolveApp, d: &crate::dialogs::Dialog) -> Result<(), String> {
    let mut picked: Vec<solidcraft_engine::Sel> = Vec::new();
    for sel in d.inputs.iter().flat_map(|i| i.items.iter()) {
        if !picked.contains(sel) {
            picked.push(sel.clone());
        }
    }
    app.agent_chat.picked_context = context::describe(&mut app.session, &picked);
    // The tray lists what was described; more than the limit is only counted.
    picked.truncate(context::MAX_ITEMS);
    app.agent_chat.picked = picked;
    Ok(())
}

/// Take one picked item (by its place in the tray) out of what the next message carries.
pub fn remove_picked(app: &mut SolveApp, at: usize) {
    let chat = &mut app.agent_chat;
    if at < chat.picked_context.items.len() {
        chat.picked_context.items.remove(at);
        if at < chat.picked.len() {
            chat.picked.remove(at);
        }
    }
}

/// Send what the user typed: now if the agent is ready, queued behind the running message if it
/// is working, else once it is ready (starting it if needed).
pub fn send(app: &mut SolveApp, ctx: &egui::Context, text: String) {
    let _ = send_with(app, ctx, text, None);
}

/// Host tests: the label the Work Items route would record for the Assistant.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_work_actor_name(app: &SolveApp) -> String {
    work_actor_name(app)
}

/// The Assistant's actor label for a Work Items binding, when this window has an Assistant (a
/// chat backend or a host-composed agent name); `None` for a bind without one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn assistant_binding_label(app: &SolveApp) -> Option<String> {
    (app.agent_chat.backend.is_some() || app.tickets.host.agent.as_deref().is_some_and(|name| !name.trim().is_empty()))
        .then(|| work_actor_name(app))
}

/// The name a Work Items commit records for the Assistant: the agent the chat is running, in
/// the form the actor trailer accepts (one line, no colons, at most 200 bytes). An agent that
/// has not said its name yet records the built-in Assistant's.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_actor_name(app: &SolveApp) -> String {
    // A host that composed its own agent name keeps it; otherwise the agent the chat is running
    // is the one the window records.
    let composed = app.tickets.host.agent.as_deref().map(str::trim).filter(|name| !name.is_empty());
    let mut name = String::new();
    for c in composed.unwrap_or(&app.agent_chat.agent).chars() {
        let c = if c == ':' || c.is_control() { ' ' } else { c };
        // One label for every Work Items use: the actor trailer takes 200 bytes, and a
        // contribution's branch takes 64 characters, so the shorter limit is the one.
        if name.chars().count() >= 64 || name.len() + c.len_utf8() > 200 {
            break;
        }
        name.push(c);
    }
    let name = name.trim();
    if name.is_empty() { "Intcad Assistant".to_owned() } else { name.to_owned() }
}

/// The conversation turn running now, by its own id (the copy transition holds this exact turn).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn active_turn_id(app: &SolveApp) -> Option<u64> {
    app.agent_chat
        .turn
        .as_ref()
        .filter(|turn| turn.active.load(std::sync::atomic::Ordering::Relaxed))
        .map(|turn| turn.id)
}

/// Whether the turn with this id is still the running conversation turn.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn turn_active(app: &SolveApp, id: u64) -> bool {
    app.agent_chat
        .turn
        .as_ref()
        .is_some_and(|turn| turn.id == id && turn.active.load(std::sync::atomic::Ordering::Relaxed))
}

/// Whether this window's conversation may reach Work Items: only the Assistant this package
/// ships, or the app's own control path when no chat is running. Another chat (a Mastra
/// connection or an agent found on the computer) is refused at the lease.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn work_items_lane_allowed(app: &SolveApp) -> bool {
    app.agent_chat.backend.is_none() || agents::builtin_running(app)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn can_start_goal_handoff(app: &SolveApp) -> bool {
    !app.work_items_session.session_active()
        && !new_chat_needs_confirm(app)
        && app.agent_chat.input.trim().is_empty()
        && app.agent_chat.queued.is_none()
        && !app.agent_chat.items.iter().any(|item| matches!(item, Item::User { .. }))
}

/// Whether a goal hand-off could go to this window's chat at all: the chat runs the Assistant
/// this package ships, or runs nothing yet and that Assistant is its agent. Another running chat
/// (a Mastra connection, an agent found on the computer) can never take a goal, so nothing of its
/// conversation is given up to make room for one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handoff_goes_to_builtin(app: &SolveApp) -> bool {
    agents::builtin_running(app) || (!app.agent_chat.state().running() && agents::builtin_current(app))
}

/// Whether the built-in Assistant is the conversation's agent and has no model connected: its
/// state is `NeedsAuth`, or its connection snapshot says nothing is connected.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn builtin_model_missing(app: &SolveApp) -> bool {
    agents::builtin_current(app)
        && (app.agent_chat.state() == State::NeedsAuth
            || app.agent_chat.conn.snapshot.as_ref().is_some_and(|snapshot| !snapshot.connected()))
}

/// Whether a conversation is idle: no turn running, no approval or permission request waiting,
/// no waiting goal hand-off, and nothing queued (neither the pre-connect queue nor messages
/// waiting while the agent worked).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn handoff_idle(chat: &AgentChat) -> bool {
    chat.state() != State::Busy
        && !chat.turn.as_ref().is_some_and(|turn| turn.active.load(std::sync::atomic::Ordering::Relaxed))
        && chat.waiting() == 0
        && !chat.items.iter().any(|item| matches!(item, Item::Approval { answer: None, .. }))
        && chat.goal_handoff.is_none()
        && chat.queued.is_none()
        && chat.pending.is_empty()
        && !review::waiting(chat)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_goal_handoff(app: &mut SolveApp, ctx: &egui::Context, goal: &str, extract: bool, attempt: &str) -> Result<(), Phrase> {
    if !crate::tickets::handoff_attempt_matches(app, attempt) {
        return Err(Phrase::id("ui.work_items_handoff_not_ready"));
    }
    let _language = crate::i18n::scope(&app.preferences.language);
    // Only the Assistant this package ships may take a goal: another chat's bridge is refused
    // before it can bind the window's one session.
    if !agents::builtin_running(app) {
        return Err(Phrase::id("ui.work_items_handoff_not_ready"));
    }
    // The first line is chosen when the turn starts (see `handoff_text`); these lines follow it.
    let mut text = String::new();
    if extract {
        text.push_str(crate::i18n::tr_reading("ui.work_items_handoff_extract_preset"));
    }
    let binding = crate::work_items_session::bind(app, goal)
        .map_err(|_| Phrase::id("ui.work_items_handoff_recorded"))?;
    app.agent_chat.open = true;
    // Keep the Tickets page loaded behind the conversation: the person can answer from the chat
    // card, and the admitted handoff needs the same human entry to stay usable. The turn starts
    // once readiness for this new session is true; until then it waits, then says so plainly.
    app.agent_chat.goal_handoff = Some(PendingGoalHandoff {
        binding,
        text,
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(60),
        attempt: Some(attempt.to_owned()),
        continuation: false,
        preset_for: Some(goal.to_owned()),
    });
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
    Ok(())
}

/// Start one successor turn in the rebound contribution copy, with the same bounded wait the
/// handoff uses for its first turn.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn queue_goal_continuation(app: &mut SolveApp) {
    let text = crate::i18n::tr_reading("ui.work_items_handoff_continue").to_owned();
    let _ = queue_goal_continuation_with(app, text);
}

/// Queue one continuation turn with a specific prompt, through the same waiting-handoff path.
/// A prompt already waiting absorbs this one. Returns whether the choice will continue; a refused
/// queue is reported as stopped, not silent.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn queue_goal_continuation_with(app: &mut SolveApp, text: String) -> bool {
    // One waiting turn carries every choice recorded before it starts: a second choice joins the
    // prompt instead of being dropped, so the assistant sees each of them.
    if let Some(waiting) = app.agent_chat.goal_handoff.as_mut() {
        if !waiting.text.split('\n').any(|line| line == text) {
            waiting.text.push('\n');
            waiting.text.push_str(&text);
        }
        crate::tickets::work_items_inbox::note_continuation_stalled(app, false);
        return true;
    }
    // A continuation needs a live assistant session; a bare page test has none.
    if app.agent_chat.backend.is_none() {
        crate::tickets::work_items_inbox::note_continuation_stalled(app, true);
        return false;
    }
    let Some(binding) = app.work_items_session.active_binding().cloned() else {
        crate::tickets::work_items_inbox::note_continuation_stalled(app, true);
        return false;
    };
    app.agent_chat.goal_handoff = Some(PendingGoalHandoff {
        binding,
        text,
        // A continuation may wait for the assistant's current message to end.
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(30),
        attempt: None,
        continuation: true,
        preset_for: None,
    });
    crate::tickets::work_items_inbox::note_continuation_stalled(app, false);
    true
}

/// Start a waiting handoff turn only once its bound session is ready. A bounded wait ends with a
/// plain notice (Retry from Tickets), never a silent first turn with no tools.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn poll_goal_handoff_frame(app: &mut SolveApp, ctx: &egui::Context) {
    crate::tickets::expire_handoff_attempt(app);
    poll_goal_handoff(app, ctx);
}

/// Release the goal binding a first-turn hand-off still holds while it waits. The timeout, a
/// stop, a sign-out and a session replacement that would lose a message all end it here, so the
/// goal can be offered from Tickets again. A continuation has already handed the goal over.
#[cfg(not(target_arch = "wasm32"))]
fn release_handoff_binding(app: &mut SolveApp, pending: &PendingGoalHandoff) {
    if !pending.continuation {
        let _ = crate::work_items_session::end(app, &pending.binding);
    }
}

/// The attempt a waiting first turn belongs to, while it waits.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pending_handoff_attempt(app: &SolveApp) -> Option<String> {
    app.agent_chat.goal_handoff.as_ref().and_then(|pending| pending.attempt.clone())
}

/// Drop a waiting hand-off (and, before its first turn, its goal binding).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear_waiting_handoff(app: &mut SolveApp) {
    if let Some(pending) = app.agent_chat.goal_handoff.take() {
        release_handoff_binding(app, &pending);
    }
}

/// Whether the conversation is still empty, so replacing its session loses nothing the person
/// can see. The typed box is a draft, not a message; a sent or queued message is not.
#[cfg(not(target_arch = "wasm32"))]
fn handoff_conversation_empty(app: &SolveApp) -> bool {
    app.agent_chat.queued.is_none()
        && app.agent_chat.pending.is_empty()
        && !app.agent_chat.items.iter().any(|item| matches!(item, Item::User { .. }))
}

/// Whether this conversation has a turn running or waiting for the person's answer. A
/// continuation must wait for it and can never report it as stopped.
#[cfg(not(target_arch = "wasm32"))]
fn conversation_turn_live(app: &SolveApp) -> bool {
    app.agent_chat.turn.as_ref().is_some_and(|turn| turn.active.load(std::sync::atomic::Ordering::Relaxed))
        || app.agent_chat.waiting() > 0
}

#[cfg(not(target_arch = "wasm32"))]
/// The text a waiting hand-off sends. A first turn starts with the line for its goal as it is
/// now: a goal whose work is all included and ready for the person's review is not worked on
/// again, so its hand-off says so instead of asking for the work.
fn handoff_text(app: &SolveApp, pending: &PendingGoalHandoff) -> String {
    let Some(goal) = &pending.preset_for else { return pending.text.clone() };
    let _language = crate::i18n::scope(&app.preferences.language);
    let preset = if crate::tickets::work_items_inbox::goal_work_awaits_review(app, goal) {
        "ui.work_items_handoff_ready_preset"
    } else {
        "ui.work_items_handoff_preset"
    };
    let mut text = crate::i18n::tr_reading(preset).to_owned();
    // Answers the person recorded while no conversation was open for the goal are told with the
    // first turn. They stay kept until that turn is sent: a hand-off that times out or is
    // stopped first leaves them for the next one.
    let answers = crate::tickets::work_items_inbox::unannounced_answers(app, goal);
    for line in pending.text.split('\n').chain(answers.into_iter().flat_map(|text| text.split('\n'))).filter(|line| !line.is_empty()) {
        text.push('\n');
        text.push_str(line);
    }
    text
}

fn poll_goal_handoff(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(pending) = app.agent_chat.goal_handoff.as_ref() else { return };
    // A first turn whose attempt ended (Stop, New chat, sign-out, the bound) never starts.
    if pending.attempt.as_ref().is_some_and(|attempt| !crate::tickets::handoff_attempt_matches(app, attempt)) {
        clear_waiting_handoff(app);
        return;
    }
    let continuation = pending.continuation;
    // While this conversation's turn runs or waits for the person, a continuation waits for it:
    // only when no turn runs or waits can an expired continuation report Stopped.
    if continuation && conversation_turn_live(app) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
        return;
    }
    if std::time::Instant::now() >= pending.deadline {
        clear_waiting_handoff(app);
        if continuation {
            crate::tickets::work_items_inbox::note_continuation_stalled(app, true);
        } else {
            crate::tickets::cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
        }
        return;
    }
    let binding = pending.binding.clone();
    let ready = crate::tickets::work_items_ready(app)
        && app.work_items_session.active_binding() == Some(&binding);
    if ready {
        // A hand-off starts in a session that has the Work Items tools. Its conversation is empty
        // by precondition, so one opened signed out or with Tickets off can be replaced (as New
        // chat does) without losing anything the person said; the first turn then goes there.
        let block = crate::tickets::session_block(app);
        let tickets_on = block.is_some();
        let offered = app.agent_chat.backend.as_ref().and_then(|b| b.offered_work_tools());
        if !continuation && offered == Some(false) {
            // The session has no Work Items tools. Open one that does as soon as the window can
            // offer them (Tickets on and the account provable); until then keep waiting, so the
            // first turn never starts without them.
            let check = desktop_bridge_scope_check(app);
            if !tickets_on || check.is_none() || app.agent_chat.state() != State::Ready {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
                return;
            }
            // Replacing the session drops this conversation. If it gained a message after the
            // hand-off began, that message is visible and would be lost: stop instead.
            if !handoff_conversation_empty(app) {
                clear_waiting_handoff(app);
                crate::tickets::cancel_handoff_attempt(app, Some("ui.work_items_handoff_not_ready"));
                return;
            }
            if let Some(b) = app.agent_chat.backend.as_mut() {
                b.set_tickets(block.as_deref());
                b.set_bridge_scope_check(check);
                b.new_session();
            }
            app.agent_chat.state = Some(State::Starting);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
            return;
        }
        // This session's inbox is ready, so the goal is read as it is now.
        let text = handoff_text(app, app.agent_chat.goal_handoff.as_ref().expect("a waiting handoff"));
        let pending = app.agent_chat.goal_handoff.take().expect("a waiting handoff");
        let sent = send_with(app, ctx, text, Some(Context::default())).is_ok();
        if !sent {
            release_handoff_binding(app, &pending);
            app.agent_chat.notice(Phrase::id("ui.work_items_handoff_not_ready"), true);
            if pending.continuation {
                crate::tickets::work_items_inbox::note_continuation_stalled(app, true);
            } else {
                crate::tickets::cancel_handoff_attempt(app, None);
            }
        } else if pending.continuation {
            crate::tickets::work_items_inbox::note_continuation_stalled(app, false);
        } else {
            // The first turn started: the attempt is over and its bound conversation stays. The
            // answers it told are no longer kept.
            if let Some(goal) = &pending.preset_for {
                let _ = crate::tickets::work_items_inbox::take_unannounced_answers(app, goal);
            }
            crate::tickets::handoff_attempt_started(app);
        }
        return;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// [`send`], with `only` as the message's whole context when given (Ask Here: exactly the
/// selection, no files, no picture of the view), instead of what was picked, the files on the
/// next message and, with Attach selection and Attach view, what is selected and the view.
/// `Err`: why nothing went, or nothing for a message with nothing in it (Ask Here keeps its box
/// open with the words).
pub(crate) fn send_with(app: &mut SolveApp, ctx: &egui::Context, text: String, only: Option<Context>) -> Result<(), Phrase> {
    let asked = only.is_some();
    // A backstop the page normally never reaches: while a goal hand-off is under way (the
    // definition recording, the auto-open gap, the open's stages, or the first-turn wait), the
    // person's message would go to the conversation it is about to replace or start. It never
    // sends and never clears what the person typed; the composer itself holds the draft.
    #[cfg(not(target_arch = "wasm32"))]
    if !asked && crate::tickets::handoff_attempt_alive(app) {
        let why = Phrase::id("ui.work_items_handoff_recording");
        app.agent_chat.notice(why.clone(), false);
        return Err(why);
    }
    // The agent's previewed changes wait for Accept or Reject before it gets another message.
    if review::waiting(&app.agent_chat) && app.agent_chat.state() != State::Busy {
        let why = Phrase::id("ui.agent_chat_review_first");
        if asked {
            return Err(why);
        }
        if app.agent_chat.input.trim().is_empty() {
            app.agent_chat.input = text;
        }
        app.agent_chat.notice(why.clone(), false);
        return Err(why);
    }
    // A message waits for its files: the words go back in the box until they are read.
    if !asked && !app.agent_chat.loading.is_empty() {
        if app.agent_chat.input.trim().is_empty() {
            app.agent_chat.input = text;
        }
        let why = Phrase::id("ui.agent_chat_files_loading");
        app.agent_chat.notice(why.clone(), false);
        return Err(why);
    }
    let text: String = text.chars().take(MAX_PROMPT).collect();
    // Files alone make a message.
    if text.trim().is_empty() && (asked || app.agent_chat.attachments.is_empty()) {
        return Err(Phrase::theirs(String::new()));
    }
    // An attached DFM report is read at send time: the newest check never stands in for the run
    // the person dropped in. A report the project no longer holds is sent from the copy taken
    // when it was attached, and the person is told so.
    for warning in resolve_reports(app) {
        app.agent_chat.notice(warning, true);
    }
    let text = if text.trim().is_empty() { String::new() } else { text };
    let image = !asked && app.agent_chat.attach_view && app.agent_chat.images;
    // The selection is read now, when the user sends, not when a queued message finally goes.
    // What was picked goes first, then what is selected (without what was picked twice).
    let context = match only {
        Some(only) => only,
        None => {
            let mut context = std::mem::take(&mut app.agent_chat.picked_context);
            app.agent_chat.picked.clear();
            if app.preferences.agent_chat_attach_selection {
                let mut selected = context::describe_selection(&mut app.session);
                selected.items.retain(|i| !context.items.contains(i));
                context.merge(selected);
            }
            context
        }
    };
    if app.agent_chat.state() == State::Busy {
        let chat = &mut app.agent_chat;
        if chat.pending.len() >= MAX_PENDING {
            // The files stay on the chips for when there is room.
            let why = Phrase::id("ui.agent_chat_queue_full");
            chat.notice(why.clone(), false);
            return Err(why);
        }
        let files = if asked { Vec::new() } else { std::mem::take(&mut chat.attachments) };
        chat.pending.push(Pending { text, image, context, files });
        chat.predict.chat_took_view();
        return Ok(());
    }
    let files = if asked { Vec::new() } else { std::mem::take(&mut app.agent_chat.attachments) };
    // Messages left waiting by Stop go first, in one prompt with this one.
    if !app.agent_chat.pending.is_empty() {
        app.agent_chat.pending.push(Pending { text, image, context, files });
        send_queue(app, ctx, false);
        return Ok(());
    }
    submit(app, ctx, text, image, context, files, false);
    Ok(())
}

/// Put `text` in the conversation and send it with its files (`interrupted`: the agent is told it
/// cut in on its previous step).
fn submit(app: &mut SolveApp, ctx: &egui::Context, text: String, image: bool, context: Context, files: Vec<attach::Attachment>, interrupted: bool) {
    // Attached pictures show as thumbnails with the viewer, as the view's picture does; the other
    // files are listed by name.
    let pictures = files
        .iter()
        .filter_map(|f| match &f.content {
            attach::Content::Picture { bytes, .. } => Some(Picture::shared(Arc::clone(bytes), f.name.clone(), false)),
            _ => None,
        })
        .collect();
    app.agent_chat.push(Item::User {
        text: text.clone(),
        image,
        pictures,
        context: context.clone(),
        files: files.iter().filter(|f| !f.is_picture()).map(|f| f.name.clone()).collect(),
    });
    // A new message takes the place of one kept from a failed turn: that one is not sent again.
    app.agent_chat.conn.kept = None;
    // The message's place in the conversation: its picture is kept there when it is taken.
    let at = app.agent_chat.items.len().checked_sub(1);
    // The agent gets the selection as text after the message; the conversation shows chips.
    let text = context::with_context(&text, &context);
    match app.agent_chat.state() {
        State::Ready => start_turn_with(app, text, image, at, files, interrupted.then_some(INTERRUPT_NOTE)),
        s => {
            app.agent_chat.queued = Some((text, image, at, files));
            app.agent_chat.predict.chat_took_view();
            #[cfg(not(target_arch = "wasm32"))]
            if !s.running() {
                connect(app, ctx);
            }
            #[cfg(target_arch = "wasm32")]
            let _ = (s, ctx);
        }
    }
}

/// Send the queued messages as one prompt, in order.
fn send_queue(app: &mut SolveApp, ctx: &egui::Context, interrupted: bool) {
    let chat = &mut app.agent_chat;
    chat.pending_edit = None;
    if chat.pending.is_empty() {
        return;
    }
    let all = std::mem::take(&mut chat.pending);
    let image = all.iter().any(|p| p.image);
    let mut files = Vec::new();
    let mut context = Context::default();
    let mut texts = Vec::new();
    for p in all {
        files.extend(p.files);
        context.merge(p.context);
        if !p.text.trim().is_empty() {
            texts.push(p.text);
        }
    }
    // One message carries at most MAX_FILES files; the rest are named, not sent.
    if files.len() > attach::MAX_FILES {
        let left: Vec<String> = files.split_off(attach::MAX_FILES).into_iter().map(|f| f.name).collect();
        let max = attach::MAX_FILES.to_string();
        chat.notice(Phrase::format("ui.agent_chat_files_left_out", &[("max", &max), ("files", &left.join(", "))]), true);
    }
    let text = texts.join("\n\n");
    let text: String = text.chars().take(MAX_PROMPT).collect();
    submit(app, ctx, text, image, context, files, interrupted);
}

/// Send now: stop the running step and send the queue as the next prompt once the agent has said
/// it stopped (its note tells the agent it was interrupted). With nothing running, sends the queue.
pub fn send_now(app: &mut SolveApp, ctx: &egui::Context) {
    if app.agent_chat.pending.is_empty() {
        return;
    }
    if app.agent_chat.state() == State::Busy {
        app.agent_chat.steering = true;
        app.agent_chat.stopped = false;
        interrupt(app);
    } else if review::waiting(&app.agent_chat) {
        app.agent_chat.notice(Phrase::id("ui.agent_chat_review_first"), false);
    } else {
        send_queue(app, ctx, false);
    }
}

/// New chat: stop what runs (as Stop does), clear the conversation and the queue, and start a
/// fresh session on the same agent (no restart); the agent and its mode stay, the design's undo
/// history is untouched.
pub fn new_chat(app: &mut SolveApp) {
    new_chat_keeping_handoff(app, false);
}

/// Start a fresh conversation for a goal hand-off that has already made room. It keeps the
/// hand-off's own attempt alive: this replacement is part of that hand-off, not Stop or a
/// person's New chat.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn new_chat_for_handoff(app: &mut SolveApp) {
    new_chat_keeping_handoff(app, true);
}

fn new_chat_keeping_handoff(app: &mut SolveApp, keep_handoff_attempt: bool) {
    #[cfg(target_arch = "wasm32")]
    let _ = keep_handoff_attempt;
    let running = app.agent_chat.state() == State::Busy;
    if running {
        cancel(app);
    }
    decline_all(app, "the chat was cleared");
    end_turn(app);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !keep_handoff_attempt {
            crate::tickets::cancel_handoff_attempt(app, None);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::work_items_session::release_conversation(app);
        app.agent_chat.conversation = Arc::default();
    }
    let block = crate::tickets::session_block(app);
    #[cfg(not(target_arch = "wasm32"))]
    let bridge_scope_check = desktop_bridge_scope_check(app);
    let chat = &mut app.agent_chat;
    review::forget(chat);
    chat.confirm_new = false;
    chat.items.clear();
    chat.tool_pictures.clear();
    chat.tool_files.clear();
    chat.file_preview = None;
    chat.turn_warning = None;
    chat.gallery = None;
    chat.picked.clear();
    chat.picked_context = Context::default();
    chat.pending.clear();
    chat.attachments.clear();
    chat.loading.clear();
    chat.pending_edit = None;
    chat.queued = None;
    chat.last = None;
    chat.steering = false;
    chat.stopped = false;
    chat.ended = None;
    chat.seen = None;
    chat.discard_end = running;
    chat.model_revert = None;
    chat.conn.kept = None;
    if matches!(chat.state(), State::Ready | State::Busy) {
        chat.restore_mode = Some(chat.mode.clone()).filter(|m| !m.is_empty());
        chat.state = Some(State::Starting);
        if let Some(b) = chat.backend.as_mut() {
            // Instructions edited since the last session apply from this one on, and so does the
            // part tickets' switch.
            b.set_instructions(&app.preferences.agent_instructions);
            b.set_tickets(block.as_deref());
            // The session about to open is offered the Work Items tools only if the window can
            // prove the host's account at this moment.
            #[cfg(not(target_arch = "wasm32"))]
            b.set_bridge_scope_check(bridge_scope_check);
            b.new_session();
        }
        if chat.conn.active {
            chat.conn.session = connections::Session::Opening;
        }
    }
    chat.clear_config();
}

/// Whether New chat would throw something away that the user may want (so it asks first).
pub fn new_chat_needs_confirm(app: &SolveApp) -> bool {
    app.agent_chat.state() == State::Busy || !app.agent_chat.pending.is_empty() || app.agent_chat.files() > 0
}

/// Take a queued message out of the queue.
pub fn remove_pending(app: &mut SolveApp, index: usize) {
    let chat = &mut app.agent_chat;
    if index < chat.pending.len() {
        chat.pending.remove(index);
    }
    chat.pending_edit = None;
}

/// The turn ended: the queue goes on its own after a normal end, and after a Send now; not after
/// Stop, a sign-in request or an error.
fn after_turn(app: &mut SolveApp, ctx: &egui::Context) {
    let reason = app.agent_chat.ended.take().unwrap_or_default();
    let steering = std::mem::take(&mut app.agent_chat.steering);
    // Queued messages wait for Send while the turn's changes wait for Accept or Reject.
    if app.agent_chat.state() != State::Ready || app.agent_chat.pending.is_empty() || review::waiting(&app.agent_chat) {
        return;
    }
    if steering && !matches!(reason.as_str(), "auth" | "error") {
        send_queue(app, ctx, reason == "cancelled");
    } else if !app.agent_chat.stopped && reason.is_empty() {
        send_queue(app, ctx, false);
    }
}

fn start_turn(app: &mut SolveApp, text: String, image: bool, at: Option<usize>, files: Vec<attach::Attachment>) {
    start_turn_with(app, text, image, at, files, None);
}

/// The user's words with the app's notes for the agent. The notes go first, except after a slash
/// command of the agent's own that starts the message: an ACP agent runs a command only there
/// (Mastra Code turns `/skill/<name>` into the skill's text only when the whole message starts
/// with it, and takes everything after the name as its arguments), so the notes follow the words.
fn with_notes(text: &str, notes: &[&str], commands: &[acp::AvailableCommand]) -> String {
    if notes.is_empty() {
        return text.to_string();
    }
    let notes = notes.join("\n");
    if starts_with_command(text, commands) { format!("{text}\n\n{notes}") } else { format!("{notes}\n\n{text}") }
}

/// Whether `text` starts with `/` and the name of one of the agent's advertised commands, followed
/// by white space or nothing (`/skill/solidcraft-modeling make a bracket`, as the Assistant's menu
/// leaves it). A name the agent has not advertised, or one in the middle of the words, is not one.
fn starts_with_command(text: &str, commands: &[acp::AvailableCommand]) -> bool {
    let Some(rest) = text.trim_start().strip_prefix('/') else { return false };
    commands.iter().any(|command| {
        !command.name.is_empty() && rest.strip_prefix(command.name.as_str()).is_some_and(|after| after.chars().next().is_none_or(char::is_whitespace))
    })
}

/// Start a message; `note` goes to the agent with the text, not into the conversation, and so
/// does what changed in the design since the agent's last turn ([`changed_note`]): before the
/// text, or after it when it starts with a slash command ([`with_notes`]). The
/// files are named after the text (text files in full), and pictures go as images to an agent
/// that takes them. `at` is the message's place in the conversation, where its picture is kept.
fn start_turn_with(app: &mut SolveApp, text: String, image: bool, at: Option<usize>, files: Vec<attach::Attachment>, note: Option<&str>) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(error) = sync_ai_connections(app) {
        ai_sync_failed(app, error);
        return;
    }
    // A skill is a host mode of this same turn. An unsupported backend is refused before the
    // model call; an untested one runs but is labeled, never presented as verified.
    let skill = app.agent_chat.skill;
    let support = app.agent_chat.backend.as_ref().map_or(skill::SkillSupport::Unsupported, |backend| backend.skill_support(skill));
    if skill != skill::Skill::Plain && support == skill::SkillSupport::Unsupported {
        app.agent_chat.notice(Phrase::id("ui.agent_chat_skill_unsupported"), true);
        return;
    }
    let (pictures, documents) = (app.agent_chat.images, app.agent_chat.documents);
    let changed = app.agent_chat.seen.as_deref().and_then(|seen| changed_note(seen, &app.session.doc));
    let reviewed = app.agent_chat.review_note.take();
    #[cfg(not(target_arch = "wasm32"))]
    let skill_note = skill.prompt_note().map(|note| task_runtime::prompt_note(skill, note));
    #[cfg(target_arch = "wasm32")]
    let skill_note = skill.prompt_note();
    // The project's part tickets' state, last: its closing line says the person's message follows.
    // Only to a backend whose sessions have the Tickets block: the state without its rules is not sent.
    let rules = app.agent_chat.backend.as_ref().is_some_and(|backend| backend.tickets_rules());
    let tickets = if rules { crate::tickets::note(app) } else { None };
    let local = if crate::tickets::enabled(app) {
        crate::tickets::turn_started(app);
        None
    } else if skill == skill::Skill::Plain && (app.preferences.agent_chat_preview || app.agent_chat.force_preview) {
        Some("Work on the preview only. Do not save or publish. The user must accept or reject the preview before saving. Do not repeat refused operations.")
    } else {
        Some("Work in the open design. Leave saving to the user in the window. Report actual changes, not a save or delivery. If an operation is refused, explain why instead of repeating it.")
    };
    let notes: Vec<&str> = skill_note.iter().map(String::as_str).chain(reviewed.as_deref())
        .chain(note).chain(changed.as_deref()).chain(local).chain(tickets.as_deref()).collect();
    let lead = with_notes(&text, &notes, &app.agent_chat.commands);
    // The whole message stays within the cap: the files' text gets what the words leave.
    let budget = MAX_PROMPT.saturating_sub(lead.chars().count() + FILE_NAMES_ROOM);
    let about_files = attach::note(&files, pictures, documents, budget);
    let sent: String = format!("{lead}{about_files}").chars().take(MAX_PROMPT).collect();
    let mut parts = vec![PromptPart::Text(sent)];
    if image {
        match crate::control::view_png(app, VIEW_IMAGE.0, VIEW_IMAGE.1) {
            Ok(png) => {
                parts.push(PromptPart::Image { mime: "image/png".into(), base64: backend::base64(&png) });
                app.agent_chat.keep_picture(at, png);
            }
            Err(e) => log::warn!("the view's picture is left out of the prompt: {e}"),
        }
    }
    parts.extend(attach::parts(&files, pictures, documents));
    // The undo step is named after the message, or its first file when it has no words.
    let first_line = text.lines().find(|l| !l.trim().is_empty()).or_else(|| files.first().map(|f| f.name.as_str())).unwrap_or("");
    let label: String = first_line.chars().take(48).collect();
    app.agent_chat.predict.chat_took_view();
    app.agent_chat.turn_warning = None;
    app.agent_chat.next_turn = app.agent_chat.next_turn.wrapping_add(1);
    let turn_id = app.agent_chat.next_turn;
    app.agent_chat.turn = Some(Turn {
        id: turn_id,
        active: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        start_doc: app.session.doc.clone(),
        start_undo: app.session.undo.len(),
        changes: 0,
        requests: 0,
        limit_told: false,
        label,
        tools_available: app.agent_chat.tools_available.unwrap_or(app.agent_chat.tools_port.is_some()),
        tool_called: false,
        replied: false,
        edit_requested: requests_edit(&text),
    });
    app.agent_chat.last = Some((text, image, at, files));
    app.agent_chat.conn.kept = None;
    app.agent_chat.state = Some(State::Busy);
    app.agent_chat.stopped = false;
    app.agent_chat.steering = false;
    app.agent_chat.ended = None;
    let stamp = app.session.document_stamp();
    if skill == skill::Skill::Plain {
        app.agent_chat.skill_binding = None;
    } else {
        let selection: Vec<String> = at
            .and_then(|index| app.agent_chat.items.get(index))
            .and_then(|item| match item {
                Item::User { context, .. } => Some(context.items.iter().map(|entry| entry.label.clone()).collect()),
                _ => None,
            })
            .unwrap_or_default();
        let binding = skill::Binding::new(
            skill,
            stamp.document_id.clone(),
            stamp.revision,
            app.agent_chat.model.clone(),
            app.agent_chat.running_id.clone(),
            selection,
            support,
        );
        app.agent_chat.push(Item::Skill {
            title: skill.title().into(),
            version: binding.version.clone(),
            document_id: binding.document_id.clone(),
            revision: binding.revision,
            model: binding.model.clone(),
            selection: binding.selection.len(),
            support,
            terminal: None,
        });
        app.agent_chat.skill_binding = Some(binding.clone());
        #[cfg(not(target_arch = "wasm32"))]
        if binding.skill == skill::Skill::TextToCad
            && let Err(error) = task_runtime::begin(app, &binding)
        {
            // An unverified Text-to-CAD turn must not run and look verified: refuse before the
            // model call, tell the user why, and leave the design untouched.
            app.agent_chat.notice(Phrase::format("ui.agent_chat_task_unavailable", &[("error", &error)]), true);
            app.agent_chat.finish_skill_turn("error");
            app.agent_chat.state = Some(State::Ready);
            end_turn(app);
            return;
        }
    }
    // A plain chat turn may run on a copy of the design, for the user to accept or reject.
    if skill == skill::Skill::Plain {
        review::begin(app);
    }
    app.agent_chat.force_preview = false;
    let active = app.agent_chat.turn.as_ref().map(|turn| Arc::clone(&turn.active));
    #[cfg(not(target_arch = "wasm32"))]
    let bridge_scope_check = desktop_bridge_scope_check(app);
    #[cfg(not(target_arch = "wasm32"))]
    crate::tickets::pin_readiness_generation(app);
    if let Some(b) = app.agent_chat.backend.as_mut() {
        b.set_document(&stamp.document_id, stamp.revision);
        #[cfg(not(target_arch = "wasm32"))]
        b.set_bridge_scope_check(bridge_scope_check);
        #[cfg(not(target_arch = "wasm32"))]
        b.set_work_ready(Some(app.work_items_ready.clone()), Some(app.work_items_expected.clone()),
            Some(app.work_items_account.clone()), Some(app.work_items_expected_account.clone()));
        if let Some(active) = active {
            b.set_turn_control(active);
        }
        b.prompt(&parts);
    }
}

/// Add a file to the next message. A picture or text file is read and kept (see [`attach`]); a CAD
/// file is imported into the design at once, as its own component, and the message says so.
pub fn attach_path(app: &mut SolveApp, path: &str) -> std::result::Result<String, Phrase> {
    if app.agent_chat.files() >= attach::MAX_FILES {
        return Err(Phrase::format("ui.agent_chat_files_max", &[("max", &attach::MAX_FILES.to_string())]));
    }
    let p = std::path::Path::new(path);
    let file = if attach::kind(p) == attach::Kind::Cad {
        if !p.is_file() {
            return Err(Phrase::format("ui.agent_chat_file_not_a_file", &[("name", path)]));
        }
        // Imported now, as a dropped file is; it joins the message once the import is in, so the
        // agent is told it was added only when it was. A full queue is refused at once.
        let name = attach::name_of(p);
        let (tx, rx) = std::sync::mpsc::channel();
        let mut request = crate::file_load::Request::new(path, crate::file_load::Kind::Insert);
        request.reply = Some(tx);
        crate::file_load::begin_request(app, request)
            .map_err(|e| Phrase::format("ui.agent_chat_import_failed", &[("name", &name), ("error", &e)]))?;
        return Ok(app.agent_chat.importing(name, rx));
    } else {
        // A picture is decoded and a PDF read off the window thread: a large one takes long enough
        // to stop it.
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(attach::kind(p), attach::Kind::Picture | attach::Kind::Pdf) {
            // A missing file is said at once; reading and decoding wait for the worker.
            if !p.is_file() {
                return Err(Phrase::format("ui.agent_chat_file_not_a_file", &[("name", &attach::name_of(p))]));
            }
            let path = p.to_path_buf();
            return app.agent_chat.load(attach::name_of(p), move || attach::read(&path));
        }
        attach::read(p)?
    };
    Ok(app.agent_chat.add_file(file))
}

/// Add a picture from the clipboard (RGBA rows, as the system gives them) to the next message.
pub fn attach_rgba(app: &mut SolveApp, width: usize, height: usize, rgba: &[u8]) -> std::result::Result<String, Phrase> {
    if app.agent_chat.files() >= attach::MAX_FILES {
        return Err(Phrase::format("ui.agent_chat_files_max", &[("max", &attach::MAX_FILES.to_string())]));
    }
    let n = app.agent_chat.pasted + 1;
    let name = format!("pasted picture {n}.png");
    app.agent_chat.pasted = n;
    // Encoded off the window thread, as a decoded picture is.
    #[cfg(not(target_arch = "wasm32"))]
    {
        let rgba = rgba.to_vec();
        let named = name.clone();
        app.agent_chat.load(name, move || attach::from_rgba(named, width, height, &rgba))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let file = attach::from_rgba(name, width, height, rgba)?;
        Ok(app.agent_chat.add_file(file))
    }
}

/// Attach the picture on the clipboard, if it holds one.
#[cfg(not(target_arch = "wasm32"))]
pub fn paste_picture(app: &mut SolveApp) -> std::result::Result<String, Phrase> {
    let image = arboard::Clipboard::new().and_then(|mut c| c.get_image()).map_err(|_| Phrase::id("ui.agent_chat_no_picture"))?;
    attach_rgba(app, image.width, image.height, &image.bytes)
}

/// Files dropped on the chat attach to the next message; called before the app handles drops, so
/// those taken aren't opened too. A drop is the chat's when the pointer was last seen over it:
/// the platform gives no position during a drag (winit 0.30), so that is the best the chat can
/// know; the + button always works.
pub fn take_drops(app: &mut SolveApp, ctx: &egui::Context) {
    if !drop_is_ours(app, ctx) || !ctx.input(|i| !i.raw.dropped_files.is_empty()) {
        return;
    }
    let files = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
    attach_dropped(app, files.iter().map(|f| f.path().to_path_buf()));
}

/// Whether files dropped now would be the chat's: the pointer was last seen over it.
pub(crate) fn drop_is_ours(app: &SolveApp, ctx: &egui::Context) -> bool {
    let Some(rect) = app.agent_chat.drop_rect else { return false };
    ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| rect.contains(p))
}

/// Attach dropped files; a refused one says why in the conversation.
pub(crate) fn attach_dropped(app: &mut SolveApp, paths: impl Iterator<Item = std::path::PathBuf>) {
    for p in paths {
        if p.as_os_str().is_empty() {
            continue;
        }
        if let Err(e) = attach_path(app, &p.to_string_lossy()) {
            app.agent_chat.notice(e, true);
        }
    }
}

/// Stop: ask the agent to stop the message it is on; requests waiting for approval are declined.
/// Messages queued meanwhile stay queued (they wait for Send).
pub fn cancel(app: &mut SolveApp) {
    // Revoke writes before any provider/permission callback, even if it never reports an end.
    // The terminal event still owns finish_turn and its undo bookkeeping.
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::tickets::cancel_handoff_attempt(app, None);
    }
    if let Some(turn) = &app.agent_chat.turn {
        turn.active.store(false, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(target_arch = "wasm32"))]
    task_runtime::cancel(app, "the user stopped the message");
    app.agent_chat.steering = false;
    app.agent_chat.stopped = true;
    crate::edit_in_place::forget_after_turn(app);
    interrupt(app);
}

/// Ask the agent to stop the message it is on and decline what waits for approval.
fn interrupt(app: &mut SolveApp) {
    decline_all(app, "the user stopped the message");
    if let Some(b) = app.agent_chat.backend.as_mut() {
        b.cancel();
    }
    for i in &mut app.agent_chat.items {
        if let Item::Permission { answer: a @ None, .. } = i {
            *a = Some(Phrase::id("ui.agent_chat_cancel"));
        }
    }
}

fn decline_all(app: &mut SolveApp, why: &str) {
    let ids: Vec<u64> = app.agent_chat.held.iter().map(|h| h.id).collect();
    for id in ids {
        approve_with(app, id, false, why);
    }
}

/// Allow or deny a held request.
pub fn approve(app: &mut SolveApp, id: u64, allow: bool) {
    approve_with(app, id, allow, "the user declined it");
}

/// Allow a held request and remember to allow its tool for this agent from now on.
pub fn approve_always(app: &mut SolveApp, id: u64) {
    let tool = app.agent_chat.items.iter().find_map(|i| match i {
        Item::Approval { id: x, tool, allow_always: true, .. } if *x == id => Some(tool.clone()),
        _ => None,
    });
    if let Some(tool) = tool {
        let agent = app.agent_chat.running_id.clone();
        agents::remember(&mut app.preferences, &agent, &tool);
    }
    approve(app, id, true);
}

/// Answer the agent's own permission question at `index` with one of its options (`None`:
/// cancelled); an "always allow" answer is remembered for this agent and tool.
pub fn answer_permission(app: &mut SolveApp, index: usize, option: Option<&str>) {
    if let (Some(o), Some(Item::Permission { tool, options, answer: None, .. })) = (option, app.agent_chat.items.get(index))
        && options.iter().any(|x| x.id == o && x.kind == "allow_always")
    {
        let (agent, tool) = (app.agent_chat.running_id.clone(), tool.clone());
        agents::remember(&mut app.preferences, &agent, &tool);
    }
    app.agent_chat.answer(index, option);
}

/// What a permission card or its automatic notice says: a Work Items tool the built-in Assistant
/// named under its own spelling (`intcad-app_work_item_create`, or the dotted command) is shown
/// with the same plain sentence the window's Work Items approval uses, never the raw tool name.
/// A title is a string the agent writes, so another agent keeps the name it wrote: only the
/// built-in Assistant gets the Work Items sentence, and only tools the exact
/// [`acp::bridge_tool`] rule calls Intcad's get the plain Intcad title.
#[cfg(not(target_arch = "wasm32"))]
fn plain_permission_title(app: &SolveApp, title: &str, kind: Option<&str>, built_in: bool) -> String {
    use crate::work_items_session::dispatch;
    if built_in {
        let command = title.strip_prefix("intcad-app_").and_then(dispatch::command_of_agent_tool)
            .or_else(|| dispatch::tool_label(title).map(|_| title));
        if let Some(command) = command {
            return dispatch::approval_title(app, command);
        }
    }
    if acp::bridge_tool(title, kind, built_in) {
        if let Some(plain) = plain_intcad_tool_title(title) {
            return plain;
        }
    }
    title.to_owned()
}

/// An Intcad-owned tool under its exact packaged or MCP spelling, in the plain words tool cards
/// show: `intcad-app_set_parameter` reads "Intcad app set parameter".
#[cfg(not(target_arch = "wasm32"))]
fn plain_intcad_tool_title(title: &str) -> Option<String> {
    let tool = title
        .strip_prefix("intcad-app_")
        .or_else(|| title.strip_prefix("mcp__").and_then(|rest| rest.strip_prefix(acp::BRIDGE_NAME)).and_then(|rest| rest.strip_prefix("__")))?;
    if tool.is_empty() || tool.starts_with('_') {
        return None;
    }
    Some(format!("Intcad app {}", tool.replace('_', " ")))
}

/// The browser has no native dispatch; the agent's title is shown as it came.
#[cfg(target_arch = "wasm32")]
fn plain_permission_title(_app: &SolveApp, title: &str, _kind: Option<&str>, _built_in: bool) -> String {
    title.to_owned()
}

/// The agent asks before running something of its own. The chat's own MCP tools are checked by
/// SolidCraft's gate, so they're allowed here (no double question, see [`acp::is_bridge_tool`]);
/// otherwise the mode or an earlier "always allow" may answer, and the chat says so; otherwise the
/// user is asked.
fn on_permission(app: &mut SolveApp, key: u64, title: String, kind: Option<&str>, options: Vec<PermissionOption>) {
    // The agent's own spelling decides that the tool is Intcad's and is the key "always allow"
    // remembers; the plain title is only what the person reads.
    let raw = title;
    let agent = app.agent_chat.running_id.clone();
    let mode = agents::mode_for(&app.preferences, &agent);
    // Judged by the backend that asked, not by the picker: changing the default while an
    // external agent runs must not make its short tool names count as Intcad's.
    let built_in = agents::builtin_running(app);
    let title = plain_permission_title(app, &raw, kind, built_in);
    let remembered = agents::always_allowed(&app.preferences, &agent, &raw);
    let why = if acp::bridge_tool(&raw, kind, built_in) {
        Some("ui.ai_auto_ours")
    } else if remembered {
        Some("ui.ai_auto_remembered")
    } else if mode == agents::Mode::All {
        Some("ui.ai_auto_mode")
    } else {
        None
    };
    let once = options.iter().find(|o| o.kind == "allow_once");
    let always = options.iter().find(|o| o.kind == "allow_always");
    let pick = if remembered { always.or(once) } else { once.or(always) }.map(|o| o.id.clone());
    match (why, pick) {
        (Some(why), Some(option)) => {
            if let Some(b) = app.agent_chat.backend.as_mut() {
                b.answer_permission(key, Some(&option));
            }
            app.agent_chat.push(Item::Notice {
                text: Phrase::with("ui.ai_auto_allowed", [("title", Phrase::theirs(title.as_str())), ("why", Phrase::id(why))]),
                error: false,
            });
        }
        _ => app.agent_chat.push(Item::Permission { key, title, tool: raw, options, answer: None }),
    }
}

fn approve_with(app: &mut SolveApp, id: u64, allow: bool, why: &str) {
    let chat = &mut app.agent_chat;
    let Some(i) = chat.held.iter().position(|h| h.id == id) else { return };
    let h = chat.held.remove(i);
    for item in &mut chat.items {
        if let Item::Approval { id: x, answer, .. } = item
            && *x == id
        {
            *answer = Some(allow);
        }
    }
    if allow {
        hand_over(app, h.req);
    } else {
        #[cfg(not(target_arch = "wasm32"))]
        if h.req.dedicated_window_work && h.req.window_work.is_some() && !crate::control::chat_turn_cancelled(h.req.chat_turn.as_deref()) {
            let message = trf("ui.window_work_action_unapproved", &[]);
            let _ = h.req.reply.send(json!({
                "ok":false, "error":message, "errorDetails":{"code":"APPROVAL_REQUIRED","message":message}
            }));
            return;
        }
        let mut reply = json!({"ok": false, "error": format!("not run: {why}")});
        // The held request owns its trusted revocation flag. Metadata only selects the carrier;
        // declining must neither admit the request nor infer authority from why/the current turn.
        if crate::control::chat_turn_cancelled(h.req.chat_turn.as_deref())
            && let Some(details) =
                crate::control::cancelled_request_response(&h.req.method, &h.req.params, h.req.guarded.is_some()).get("errorDetails")
        {
            reply["errorDetails"] = details.clone();
            reply["errorDetails"]["message"] = reply["error"].clone();
        }
        let _ = h.req.reply.send(reply);
    }
}

/// Run an admitted request of the agent's: on the turn's copy of the design while its changes are
/// previewed ([`review`]), otherwise in the window's queue, as the control channel runs requests.
fn hand_over(app: &mut SolveApp, mut req: ControlRequest) {
    #[cfg(not(target_arch = "wasm32"))]
    if req.window_work.is_some() {
        crate::work_items_session::dispatch::submit(app, req);
        return;
    }
    if let Some(reply) = crate::control::hold_record_write(app, &mut req) {
        let _ = req.reply.send(reply);
        return;
    }
    if review::running(&app.agent_chat) {
        match review::route(&req.method, &req.params) {
            Some(true) => {
                // The preview runs a real agent request on a copy, but its commit happens later
                // on Accept, outside any typed admission/commit path. Controlled entries are
                // refused here pending Task 8/9; ordinary GUI preview cad still runs.
                if !crate::control::free_entry(req.entry) {
                    crate::control::release_unstarted(app, &mut req);
                    let _ = req.reply.send(crate::control::async_controlled_refusal(&req).unwrap_or_else(|| json!({"ok":false,"error":"refused"})));
                    return;
                }
                if let Err(refusal) = crate::control::admit_once(app, &mut req) {
                    let _ = req.reply.send(crate::control::admission_refusal_json(&refusal));
                    return;
                }
                review::hand_over(app, req);
                return;
            }
            None => {
                crate::control::release_unstarted(app, &mut req);
                let _ = req.reply.send(review::refusal());
                return;
            }
            Some(false) => {}
        }
    }
    match crate::execution_guard::admit(app, &mut req) {
        Ok(()) => {
            #[cfg(not(target_arch = "wasm32"))]
            if req.entry() == intcad_entitlement::EntryCategory::GuiBridgeMcp
                && req.helper.is_none()
                && req.admission.is_none()
                && app.commit_account.as_ref().is_some_and(|account| account.bridge_journal().is_some())
            {
                crate::control::queue_bridge_admission(app, req);
                return;
            }
            // The queue and every later seam carry this one typed admission; none may take it
            // again on resumption.
            if let Err(refusal) = crate::control::admit_once(app, &mut req) {
                let _ = req.reply.send(crate::control::admission_refusal_json(&refusal));
                return;
            }
            app.control_held.push_back(req);
        }
        Err(error) => {
            crate::control::release_unstarted_with(app, &mut req, error.release_code());
            let _ = req.reply.send(crate::execution_guard::refusal_json(&error));
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn record_sign_in_notice(app: &mut SolveApp) {
    app.agent_chat.notice(Phrase::theirs(crate::execution_guard::SIGN_IN_TO_CHANGE), true);
}

/// Host tests: start the turn on a copy of the design and hand one request to the preview route
/// exactly as [`hand_over`] does while the preview runs.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn test_preview_hand_over(app: &mut SolveApp, mut req: ControlRequest) {
    if req.chat_turn.is_none() {
        req.chat_turn = Some(std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true)));
    }
    app.agent_chat.force_preview = true;
    review::begin(app);
    hand_over(app, req);
}

/// Recognise only explicit English edit requests; informational questions stay quiet.
/// This checks the user's opening words, never interprets the model's prose as a call.
fn requests_edit(text: &str) -> bool {
    let opening: String = text.trim().chars().take(160).collect::<String>().to_ascii_lowercase();
    let mut words = opening.as_str();
    for prefix in ["please ", "can you ", "could you ", "would you ", "please "] {
        if let Some(rest) = words.strip_prefix(prefix) {
            words = rest;
        }
    }
    [
        "add", "create", "make", "change", "rename", "move", "rotate", "delete", "remove", "sketch", "extrude", "round", "fillet", "chamfer",
        "scale", "cut", "drill",
    ]
    .iter()
    .any(|verb| words.strip_prefix(*verb).is_some_and(|rest| rest.starts_with(char::is_whitespace)))
}

/// The message is answered: its changes become one undo step, and what still waits is declined.
fn end_turn(app: &mut SolveApp) {
    decline_all(app, "the message ended");
    finish_turn(&mut app.agent_chat, &mut app.session);
    review::settle(app);
}

fn finish_turn(chat: &mut AgentChat, session: &mut solidcraft_engine::Session) {
    let Some(turn) = chat.turn.take() else { return };
    turn.active.store(false, std::sync::atomic::Ordering::Relaxed);
    let steps = merge_undo(&mut session.undo, &turn.start_doc, turn.start_undo, &trf("ui.agent_chat_undo_label", &[("message", &turn.label)]));
    // A turn the agent never answered (a sign-in, an error before its reply) showed it nothing.
    if turn.replied || turn.tool_called || turn.requests > 0 {
        chat.seen = Some(session.doc.clone());
    }
    if chat.ended.as_deref() == Some("")
        && !chat.stopped
        && turn.tools_available
        && !turn.tool_called
        && turn.requests == 0
        && turn.changes == 0
        && steps == 0
        && Arc::ptr_eq(&session.doc, &turn.start_doc)
        && (!turn.replied || turn.edit_requested)
    {
        let warning = Phrase::id("ui.agent_chat_no_tool_call");
        chat.turn_warning = Some(warning.clone());
        chat.notice(warning, false);
    }
    if steps > 0 {
        let doc = session.doc.clone();
        chat.push(Item::Changes { steps, doc, undone: false });
    }
    review::end(chat);
}

/// Merge the undo steps made since `start_doc` (at depth `start_undo`) into one, labelled `label`;
/// how many steps it took in (0: none were made, or the history no longer reaches that far).
fn merge_undo(
    undo: &mut Vec<solidcraft_engine::Snapshot>,
    start_doc: &Arc<solidcraft_engine::doc::Document>,
    start_undo: usize,
    label: &str,
) -> usize {
    // The first change of the turn saved the design as it was when the turn began. When the
    // history is full its oldest steps go, so look for it at or below where it was put.
    let Some(first) = (0..undo.len().min(start_undo + 1)).rev().find(|&i| undo.get(i).is_some_and(|s| Arc::ptr_eq(&s.doc, start_doc))) else {
        return 0;
    };
    let steps = undo.len() - first;
    undo.truncate(first + 1);
    if let Some(s) = undo.get_mut(first) {
        s.label = label.to_string();
    }
    steps
}

/// Undo a message's changes from the conversation (only while they are the last thing done).
pub fn undo_changes(app: &mut SolveApp, index: usize) {
    let Some(Item::Changes { doc, undone, .. }) = app.agent_chat.items.get(index) else { return };
    if *undone || !Arc::ptr_eq(doc, &app.session.doc) {
        return;
    }
    if app.run("edit.undo", json!({})).is_ok()
        && let Some(Item::Changes { undone, .. }) = app.agent_chat.items.get_mut(index)
    {
        *undone = true;
    }
}

/// Reconcile the account worker on the owner thread, including while no chat is drawn.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn poll_bridge_admission(app: &mut SolveApp, ctx: &egui::Context) {
    if let Some(bridge) = app.agent_chat.bridge_admission.take() {
        match bridge.result.try_recv() {
            Ok((mut req, save)) => {
                if req.refuse_cancelled_chat() {
                    crate::control::release_unstarted(app, &mut req);
                } else if let Some(save) = save {
                    crate::control::resume_work_save(app, req, save);
                } else if req.dedicated_window_work && req.window_work.is_some() {
                    crate::work_items_session::dispatch::submit(app, req);
                } else {
                    app.control_held.push_back(req);
                }
                app.agent_chat.bridge_admission = Some(bridge);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => app.agent_chat.bridge_admission = Some(bridge),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
        }
    }
    if app.agent_chat.bridge_admission.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub use solidcraft_mcp as test_mcp;

/// Feed one backend request into the real chat pump without starting an external agent.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_pump_work_command(
    app: &mut SolveApp,
    command: &str,
    params: Value,
) -> std::sync::mpsc::Receiver<crate::control::ControlResponse> {
    test_pump_work_request(app, json!({"command": command, "params": params}))
}

/// [`test_pump_work_command`] with the folders an agent's request names (`allow_paths`), as the
/// built-in agent's requests carry them.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_run_work_command_in(
    app: &mut SolveApp,
    ctx: &egui::Context,
    command: &str,
    params: Value,
    allow_paths: &[std::path::PathBuf],
) -> Value {
    app.preferences.ai_permissions = agents::Mode::All;
    let allow: Vec<_> = allow_paths.iter().map(|path| path.to_string_lossy().into_owned()).collect();
    let reply = test_pump_work_request(app, json!({"command": command, "params": params, "allow_paths": allow}));
    test_wait_work_reply(app, ctx, command, reply)
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
fn test_pump_work_request(app: &mut SolveApp, request: Value) -> std::sync::mpsc::Receiver<crate::control::ControlResponse> {
    test_work_turn(app);
    crate::work_items_session::dispatch::test_ready(app);
    // The fixture models a ready local window; the pump still attaches its actual chat turn.
    let (mut req, reply) = ControlRequest::trusted_gui("engine.execute", request);
    req.dedicated_window_work = true;
    #[cfg(not(target_arch = "wasm32"))]
    {
        req.work_admission = Some(crate::tickets::readiness_generation(app));
    }
    let (send, recv) = std::sync::mpsc::channel();
    send.send(req).ok().unwrap();
    app.agent_chat.tools_rx = Some(recv);
    pump_tools(app);
    reply
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
fn test_work_turn(app: &mut SolveApp) -> Arc<std::sync::atomic::AtomicBool> {
    let active = Arc::new(std::sync::atomic::AtomicBool::new(true));
    app.agent_chat.turn = Some(Turn {
        id: 1,
        active: Arc::clone(&active),
        start_doc: app.session.doc.clone(),
        start_undo: app.session.undo.len(),
        changes: 0,
        requests: 0,
        limit_told: false,
        tools_available: true,
        tool_called: false,
        replied: false,
        edit_requested: true,
        label: "Work Items test".into(),
    });
    active
}

/// Host tests: start the real handoff path (waiting for readiness, then its first turn).
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_start_goal_handoff(app: &mut SolveApp, ctx: &egui::Context, goal: &str) -> Result<(), Phrase> {
    let attempt = crate::tickets::test_begin_handoff_attempt(app);
    start_goal_handoff(app, ctx, goal, false, &attempt)
}

/// Host tests: move a waiting hand-off's deadline back as if time had passed, without waiting.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_handoff_elapse(app: &mut SolveApp, millis: u64) {
    if let Some(pending) = app.agent_chat.goal_handoff.as_mut() {
        pending.deadline = pending
            .deadline
            .checked_sub(std::time::Duration::from_millis(millis))
            .unwrap_or_else(std::time::Instant::now);
    }
}

/// Host tests: whether a hand-off is still waiting for its first turn.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_handoff_waiting(app: &SolveApp) -> bool {
    app.agent_chat.goal_handoff.is_some()
}

/// Host tests: run the waiting-handoff poll exactly as the panel does each frame.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_poll_goal_handoff(app: &mut SolveApp, ctx: &egui::Context) {
    poll_goal_handoff(app, ctx);
}

/// Host tests: the text waiting behind the running message.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_queued_text(app: &SolveApp) -> Option<String> {
    app.agent_chat.queued.as_ref().map(|(text, ..)| text.clone())
}

/// Host tests: whether a waiting handoff/continuation exists and whether it is a continuation.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_handoff_pending(app: &SolveApp) -> Option<bool> {
    app.agent_chat.goal_handoff.as_ref().map(|handoff| handoff.continuation)
}

/// Host tests: the text a waiting handoff/continuation will send.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_handoff_text(app: &SolveApp) -> Option<String> {
    app.agent_chat.goal_handoff.as_ref().map(|handoff| handoff_text(app, handoff))
}

/// Host tests: queue a continuation and report whether it was accepted.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_queue_continuation(app: &mut SolveApp, text: &str) -> bool {
    queue_goal_continuation_with(app, text.to_owned());
    app.agent_chat.goal_handoff.is_some()
}

/// Host tests: hold an active turn so a continuation must wait.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_hold_turn(app: &mut SolveApp) {
    let _ = test_work_turn(app);
}

/// Host tests: age the pending handoff past its deadline.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_expire_handoff(app: &mut SolveApp) {
    if let Some(pending) = app.agent_chat.goal_handoff.as_mut() {
        pending.deadline = std::time::Instant::now() - std::time::Duration::from_secs(1);
    }
}

/// Host tests: age the hand-off attempt past its fixed bound.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_expire_handoff_hold(app: &mut SolveApp) {
    crate::tickets::test_expire_handoff_attempt(app);
}

/// Host tests: set the chat's state (a connection that asks for a sign-in, or cannot take the
/// hand-off) without starting a real one.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_set_chat_state(app: &mut SolveApp, state: State) {
    app.agent_chat.state = Some(state);
}

/// Host tests: the current turn's active flag.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_turn_flag(app: &SolveApp) -> Option<std::sync::Arc<std::sync::atomic::AtomicBool>> {
    app.agent_chat.turn.as_ref().map(|turn| std::sync::Arc::clone(&turn.active))
}

/// Host tests: stop the current message without revoking the bridge admission.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_stop_turn(app: &mut SolveApp) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        app.agent_chat.goal_handoff = None;
    }
    if let Some(turn) = &app.agent_chat.turn {
        turn.active.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope, ready: bool, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    if ready {
        crate::work_items_session::dispatch::test_ready(app);
    }
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::from(ready)));
        let expected = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::from(ready)));
        let account = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let expected_account = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let answer = host_bridge::test_in_app_server(tools, active, scope, None, flag, expected, account, expected_account).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The in-app bridge under the expected id a turn pinned earlier (it never re-pins).
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_with_expected(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    let ready = app.work_items_ready.clone();
    let expected = app.work_items_expected.clone();
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = host_bridge::test_in_app_server(tools, active, scope, None, ready, expected, account, expected_account).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The live in-app bridge with an explicit page generation, so a stale pin is driven.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_at_generation(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope, generation: u64, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    let ready = app.work_items_ready.clone();
    let expected = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(generation));
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = host_bridge::test_in_app_server(tools, active, scope, None, ready, expected, account, expected_account).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The in-app bridge as a lane with no host provenance: it cannot prove the desktop account.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_without_provenance(
    app: &mut SolveApp, ready: bool, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    if ready {
        crate::work_items_session::dispatch::test_ready(app);
    }
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let flag = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::from(ready)));
        let expected = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::from(ready)));
        let account = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let expected_account = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let answer = host_bridge::test_in_app_server_without_provenance(
            tools, active, None, flag, expected, account, expected_account,
        ).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The same in-app bridge request, but its Work Items tools follow the live native readiness
/// of the window instead of a caller-supplied flag.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_live(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    crate::tickets::pin_readiness_generation(app);
    let ready = app.work_items_ready.clone();
    let expected = app.work_items_expected.clone();
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = host_bridge::test_in_app_server(tools, active, scope, None, ready, expected, account, expected_account).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The inherited lane as it forwards a call: its document pin is the window stamp the lane last
/// saw, not the one the window has when it captures the call.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_live_at_document(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope,
    document: solidcraft_engine::DocumentStamp, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    crate::tickets::pin_readiness_generation(app);
    let ready = app.work_items_ready.clone();
    let expected = app.work_items_expected.clone();
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(document)));
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = host_bridge::test_in_app_server(
            tools, active, scope, Some(slot), ready, expected, account, expected_account,
        ).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// The inherited lane at a turn: `turn` is the design revision the lane gave the agent for this
/// turn, while `document` is the window stamp UI polling keeps advancing. A Work Items call must
/// be judged against the former.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_in_app_tool_request_at_turn_document(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope,
    turn: solidcraft_engine::DocumentStamp, live: solidcraft_engine::DocumentStamp, request: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    crate::tickets::pin_readiness_generation(app);
    let ready = app.work_items_ready.clone();
    let expected = app.work_items_expected.clone();
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let slot = std::sync::Arc::new(std::sync::Mutex::new(Some(live)));
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let answer = host_bridge::test_in_app_server_at_turn(
            tools, active, scope, Some(turn), Some(slot), ready, expected, account, expected_account,
        ).handle(request);
        let _ = send.send(answer.expect("the fixture sends a request with an id"));
    });
    reply
}

/// Host tests: how many Intcad tool calls of the packaged turn wait behind another.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_packaged_queued_calls(app: &SolveApp) -> usize {
    app.agent_chat.backend.as_ref().map_or(0, |backend| backend.queued_calls())
}

/// One Work Items call over the packaged Assistant's CAD lane: the MCP server `serve_acp_cad`
/// runs on a worker for one `_intcad/cad/tool`, with the turn's pins and document. `name` is the
/// agent's own tool name, a mapped Work Items name (`work_item_list`) included.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_packaged_cad_tool(
    app: &mut SolveApp, scope: intcad_entitlement::AuthenticatedHostScope,
    document: solidcraft_engine::DocumentStamp, name: &str, arguments: Value,
) -> std::sync::mpsc::Receiver<Value> {
    let active = test_work_turn(app);
    let ready = app.work_items_ready.clone();
    let expected = app.work_items_expected.clone();
    let account = app.work_items_account.clone();
    let expected_account = app.work_items_expected_account.clone();
    let working_dir = app.agent_chat.work_dir.clone().unwrap_or_else(std::env::temp_dir);
    let locale = crate::i18n::Locale::for_language(&app.preferences.language);
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let (send, reply) = std::sync::mpsc::channel();
    let name = name.to_owned();
    std::thread::spawn(move || {
        let check: intcad_entitlement::BridgeScopeCheck = Box::new(move || Some(scope.clone()));
        let pin = Some(std::sync::Arc::new(std::sync::Mutex::new(Some(document.clone()))));
        let (result, _) = host_bridge::serve_acp_cad(
            tools, true, Some(check), ready, expected, account, expected_account, active, document, pin, working_dir, locale, name, arguments,
        );
        let answer = match result {
            Ok(value) => json!({"jsonrpc":"2.0","id":1,"result":value}),
            Err(error) => json!({"jsonrpc":"2.0","id":1,"error":{"code":-32603,"message":error}}),
        };
        let _ = send.send(answer);
    });
    reply
}

/// The `session/new` a packaged CAD chat sends, recorded from its own agent process: the agent
/// only accepts `^[a-z][a-z0-9_]{0,63}$` tool names, so this is what it is really offered.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_packaged_session_new(tickets: Option<&str>, guess: bool, provenance: bool) -> Value {
    acp_client::test_packaged_session_new(tickets, guess, provenance)
}

/// Install a packaged Assistant whose agent is a real child on the ACP path; returns the file
/// that records every line either side sends.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat(app: &mut SolveApp, ctx: &egui::Context) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat(&record, tools, wake);
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant whose agent sends a Work Items tool-call update per prompt; for
/// the progress card's title.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_tool_card(app: &mut SolveApp, ctx: &egui::Context) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_tool_card(&record, tools, wake);
    install_test_backend(app, Box::new(backend));
    record
}

/// The same, with an agent that sends two callbacks per prompt (see
/// [`acp_client::test_packaged_chat_pair`]): for a call that waits behind another.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_pair(
    app: &mut SolveApp, ctx: &egui::Context,
    first: &str, first_arguments: &Value, second: &str, second_arguments: &Value,
) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_pair(
        &record, tools, wake, first, &first_arguments.to_string(), second, &second_arguments.to_string(),
    );
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant that runs one `execute` call with the arguments in `arguments`
/// when the call is made, then saves the Work Items design in the same turn.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_explicit_then_save(
    app: &mut SolveApp, ctx: &egui::Context, arguments: &std::path::Path,
) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_explicit_then_save(&record, tools, wake, arguments);
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant that follows a scripted plan of tool calls in one turn.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_plan(
    app: &mut SolveApp, ctx: &egui::Context, calls: &[(u64, &str, Value)],
) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_plan(&record, tools, wake, calls);
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant whose agent asks to save the Work Items design after a pause.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_save_after_a_pause(app: &mut SolveApp, ctx: &egui::Context) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_save_after_a_pause(&record, tools, wake);
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant whose agent asks for the Work Items list twice in one turn, the
/// second after the first was answered and a routine inbox scan had run.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_reading_twice(app: &mut SolveApp, ctx: &egui::Context) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_reading_twice(&record, tools, wake);
    install_test_backend(app, Box::new(backend));
    record
}

/// Install a packaged Assistant whose agent creates two Work Items tickets in one turn, the
/// second after a pause.
#[cfg(all(unix, feature = "test-support"))]
#[doc(hidden)]
pub fn test_install_packaged_chat_two_writes(
    app: &mut SolveApp, ctx: &egui::Context, first: &str, second: &str,
) -> std::path::PathBuf {
    let (record, tools, wake) = packaged_chat_parts(app, ctx);
    let backend = acp_client::test_packaged_chat_two_writes(&record, tools, wake, first, second);
    install_test_backend(app, Box::new(backend));
    record
}

#[cfg(all(unix, feature = "test-support"))]
fn packaged_chat_parts(
    app: &mut SolveApp, ctx: &egui::Context,
) -> (std::path::PathBuf, std::sync::mpsc::Sender<ControlRequest>, std::sync::Arc<dyn Fn() + Send + Sync>) {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let record = std::env::temp_dir().join(format!(
        "intcad-packaged-chat-{}-{}.jsonl",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    let (tools, queue) = std::sync::mpsc::channel();
    app.agent_chat.tools_rx = Some(queue);
    let wake_ctx = ctx.clone();
    let wake: std::sync::Arc<dyn Fn() + Send + Sync> = std::sync::Arc::new(move || wake_ctx.request_repaint());
    (record, tools, wake)
}

/// Host tests: what the approval card or its notice would show for an agent's permission title.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_permission_title(app: &mut SolveApp, title: &str) -> String {
    on_permission(app, 1, title.to_owned(), Some("other"), Vec::new());
    match app.agent_chat.items.last() {
        Some(Item::Permission { title, .. }) => title.clone(),
        Some(Item::Notice { text, .. }) => text.words(),
        _ => String::new(),
    }
}

/// Host tests: what the chat says when it auto-allows a permission question (an answer is offered).
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_permission_notice(app: &mut SolveApp, title: &str) -> String {
    let options = vec![PermissionOption { id: "allow".into(), name: "Allow".into(), kind: "allow_once".into() }];
    on_permission(app, 1, title.to_owned(), Some("other"), options);
    match app.agent_chat.items.last() {
        Some(Item::Notice { text, .. }) => text.words(),
        Some(Item::Permission { title, .. }) => title.clone(),
        _ => String::new(),
    }
}

/// Host tests: offer both Allow once and Always allow and return the card's shown title, or `None`
/// when it was auto-allowed.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_permission_offer(app: &mut SolveApp, title: &str) -> Option<String> {
    let options = vec![
        PermissionOption { id: "once".into(), name: "Allow once".into(), kind: "allow_once".into() },
        PermissionOption { id: "always".into(), name: "Always allow".into(), kind: "allow_always".into() },
    ];
    on_permission(app, 1, title.to_owned(), Some("other"), options);
    match app.agent_chat.items.last() {
        Some(Item::Permission { title, .. }) => Some(title.clone()),
        _ => None,
    }
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_pump_in_app_tools(app: &mut SolveApp) -> Option<u64> {
    pump_tools(app);
    app.agent_chat.held.first().map(|held| held.id)
}

/// Host tests: whether a bridge admission worker is still pending for the window.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_bridge_admission_pending(app: &SolveApp) -> bool {
    app.agent_chat.bridge_admission.is_some()
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
#[doc(hidden)]
pub fn test_run_work_command(app: &mut SolveApp, ctx: &egui::Context, command: &str, params: Value) -> Value {
    app.preferences.ai_permissions = agents::Mode::All;
    let reply = test_pump_work_command(app, command, params);
    test_wait_work_reply(app, ctx, command, reply)
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
fn test_wait_work_reply(
    app: &mut SolveApp,
    ctx: &egui::Context,
    command: &str,
    reply: std::sync::mpsc::Receiver<crate::control::ControlResponse>,
) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.logic(ctx);
        crate::tickets::poll_background(app, ctx);
        match reply.try_recv() {
            Ok(result) => return result,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => panic!("the {command} reply was lost"),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        assert!(std::time::Instant::now() < deadline, "{command} did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// A goal-bound Assistant may change the design only in the goal's own copy. The open design is
/// read live from the window, while Work Items actions keep their own project route (including a
/// window that is not ready yet): only ordinary design writes are refused here, before the gate.
#[cfg(not(target_arch = "wasm32"))]
fn refuses_design_write_outside_goal_copy(app: &mut SolveApp, req: &ControlRequest, window_command: Option<bool>) -> bool {
    if window_command.is_some() {
        return false;
    }
    let Some(goal) = app.work_items_session.active_binding().map(|binding| binding.goal().to_owned()) else {
        return false;
    };
    // Reads never need the Git check below, which costs real time per process start on Windows.
    if !matches!(gate::request(&req.method, &req.params, 0), gate::Verdict::Run { change: true } | gate::Verdict::Ask(_)) {
        return false;
    }
    let live = crate::work_items_session::context(app);
    !live.copy().is_some_and(|copy| goal_copy_cached(copy.root(), copy.branch(), &goal))
}

/// `checkout_is_goal_copy` starts Git, which takes real time on the window thread (each start
/// costs 95–207 ms on Windows, #178). Which goal a checked-out branch belongs to does not change,
/// so a positive answer is kept per checkout, branch and goal; the Assistant's later writes in
/// that copy start no Git. A negative answer is not kept: it refuses the write (fails safe), and
/// a Git error must not leave a real copy refused for the rest of the session.
#[cfg(not(target_arch = "wasm32"))]
fn goal_copy_cached(root: &std::path::Path, branch: Option<&str>, goal: &str) -> bool {
    type Key = (std::path::PathBuf, Option<String>, String);
    thread_local! {
        static KNOWN: std::cell::RefCell<std::collections::HashSet<Key>> = std::cell::RefCell::default();
    }
    let key = (root.to_path_buf(), branch.map(str::to_owned), goal.to_owned());
    if KNOWN.with(|known| known.borrow().contains(&key)) {
        return true;
    }
    let copy = crate::work_items_session::dispatch::checkout_is_goal_copy(root, branch, goal);
    if copy {
        KNOWN.with(|known| known.borrow_mut().insert(key));
    }
    copy
}

/// The requests the agent's tools sent through the chat's endpoint: each one passes the gate.
fn pump_tools(app: &mut SolveApp) {
    let Some(rx) = app.agent_chat.tools_rx.take() else { return };
    let configured = app.preferences.agent_chat_turn_limit;
    let limit = if configured == 0 { u32::MAX } else { configured.clamp(1, 1000) };
    for mut req in rx.try_iter().take(64) {
        let refuse = |req: ControlRequest, e: String| {
            let _ = req.reply.send(json!({"ok": false, "error": e}));
        };
        // One spelling from here on: the id the gate judges, "Always allow" remembers and the
        // engine runs are the registered one, whatever `command`/`id` and casing arrived.
        gate::canonicalize(&req.method, &mut req.params);
        #[cfg(not(target_arch = "wasm32"))]
        // A work tool the bridge forwarded: a bound goal, or a chat the hand-off has not bound
        // yet. The bridge offers these tools when the chat opens, before the hand-off binds;
        // `project_command` is the same command only once the window is ready, so an early call
        // takes the plain refusal below instead of the generic route.
        let window_command = (req.dedicated_window_work && req.method == "engine.execute")
            .then(|| gate::command_of(&req.params))
            .flatten()
            .and_then(crate::work_items_session::dispatch::recognized);
        #[cfg(not(target_arch = "wasm32"))]
        let project_command = window_command
            .filter(|_| crate::work_items_session::dispatch::ready(app));
        #[cfg(target_arch = "wasm32")]
        let project_command: Option<bool> = None;
        let verdict_for = |method: &str, params: &Value, undo_left| {
            project_command.map_or_else(|| gate::request(method, params, undo_left), |change| gate::Verdict::Run { change })
        };
        // Anatomy is read-only for the whole turn: a write request never reaches the gate.
        let skill = app.agent_chat.skill_binding.as_ref().map_or(app.agent_chat.skill, |binding| binding.skill);
        if skill.read_only() && matches!(verdict_for(&req.method, &req.params, 0), gate::Verdict::Run { change: true } | gate::Verdict::Ask(_)) {
            let reason = Phrase::id("ui.agent_chat_skill_read_only");
            app.agent_chat.notice(reason.clone(), true);
            refuse(req, reason.reading());
            continue;
        }
        // A goal-bound Assistant works in the goal's own copy. Ordinary design writes on the
        // delivery destination (or any other checkout) are refused before the gate or an
        // approval card; Work Items actions stay on their own project route below.
        #[cfg(not(target_arch = "wasm32"))]
        if refuses_design_write_outside_goal_copy(app, &req, window_command) {
            let reason = Phrase::id("ui.window_work_action_goal_copy");
            app.agent_chat.notice(reason.clone(), true);
            let message = reason.reading();
            let _ = req.reply.send(json!({
                "ok": false,
                "error": message,
                "errorDetails": {"code": "WORK_NOT_AVAILABLE", "message": message}
            }));
            continue;
        }
        let undo_len = app.session.undo.len();
        let previewing = review::running(&app.agent_chat);
        let Some(turn) = app.agent_chat.turn.as_ref() else {
            refuse(req, "the agent chat has no message in progress".into());
            continue;
        };
        // A bridge backend already attached the exact turn that sent this request. Keep it:
        // overwriting with the current turn would let a replaced turn borrow new permission.
        if req.chat_turn.is_none() {
            req.chat_turn = Some(Arc::clone(&turn.active));
        }
        // The bridge offers the Work Items tools as soon as the chat opens. A call that arrives
        // before the hand-off binds the goal, or while the window cannot take it, is answered
        // here at once with the window's plain refusal: nothing is captured, submitted or
        // billed, and it never takes the generic command route. The bridge answers its own
        // not-ready case the same way.
        #[cfg(not(target_arch = "wasm32"))]
        if window_command.is_some() && project_command.is_none() {
            if previewing {
                let _ = req.reply.send(review::refusal());
                continue;
            }
            let _ = req.reply.send(crate::work_items_session::dispatch::unavailable(app));
            continue;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if project_command.is_some()
            && let Err(error) = crate::execution_guard::check_application(app, &req)
        {
            crate::work_items_session::dispatch::refuse_guard(app, &mut req, error);
            continue;
        }
        let turn = app.agent_chat.turn.as_mut().expect("the guard does not replace the turn");
        turn.requests += 1;
        // Requests without folders of their own stay inside the chat's working folder. A view
        // change names no file (INT-1651): the screenshot helper's `ui.view` must stay exactly
        // `{view}` to be a free helper, and a folder added here only made it refused.
        if req.method != "ui.view"
            && let Some(o) = req.params.as_object_mut()
            && !o.contains_key("allow_paths")
        {
            o.insert("allow_paths".into(), json!([working_dir().to_string_lossy()]));
        }
        let undo_left = undo_len.saturating_sub(turn.start_undo);
        // The permission mode (the agent's own, else the global one) and "always allow" answers.
        let mode = agents::mode_for(&app.preferences, &app.agent_chat.running_id);
        let tool = gate::tool_key(&req.method, &req.params);
        let always = agents::always_allowed(&app.preferences, &app.agent_chat.running_id, &tool);
        let raw = verdict_for(&req.method, &req.params, undo_left);
        if project_command.is_some() && previewing {
            let _ = req.reply.send(review::refusal());
            continue;
        }
        // On a copy, files and new designs would act on the open design or on nothing: refused.
        if matches!(raw, gate::Verdict::Ask(_)) && previewing {
            let _ = req.reply.send(review::refusal());
            continue;
        }
        // Every Work Items call is pinned to the design it was made on, a read too: one answered
        // against a revision the agent never saw would be a new baseline handed over unasked.
        #[cfg(not(target_arch = "wasm32"))]
        let work_document = if project_command.is_some() { req.work_document.clone() } else { None };
        let verdict = match raw {
            gate::Verdict::Run { change: true }
                if project_command == Some(true) && req.entry == intcad_entitlement::EntryCategory::GuiBridgeMcp => {
                    gate::Verdict::Ask(gate::describe(&req.method, &req.params))
                }
            gate::Verdict::Ask(_) if mode == agents::Mode::All || always => gate::Verdict::Run { change: true },
            gate::Verdict::Run { change: true } if mode == agents::Mode::Ask && !always => {
                gate::Verdict::Ask(gate::describe(&req.method, &req.params))
            }
            v => v,
        };
        match verdict {
            gate::Verdict::Run { change } => {
                if change {
                    if turn.changes >= limit {
                        let first = !turn.limit_told;
                        turn.limit_told = true;
                        refuse(req, format!("the limit of {limit} changes for one message is reached: tell the user what is left to do"));
                        if first {
                            app.agent_chat.notice(Phrase::format("ui.agent_chat_limit", &[("limit", &limit.to_string())]), false);
                        }
                        continue;
                    }
                    turn.changes += 1;
                }
                #[cfg(not(target_arch = "wasm32"))]
                if project_command.is_some() {
                    req.window_work = Some(crate::work_items_session::dispatch::capture(
                        app, &req.params, req.work_admission, work_document.clone(),
                    ));
                }
                hand_over(app, req);
            }
            gate::Verdict::Ask(title) => {
                #[cfg(not(target_arch = "wasm32"))]
                let title = if project_command.is_some() {
                    req.window_work = Some(crate::work_items_session::dispatch::capture(
                        app, &req.params, req.work_admission, work_document.clone(),
                    ));
                    crate::work_items_session::dispatch::approval_title(app, &tool)
                } else { title };
                let details = if project_command.is_some() { None } else { gate::details(&req.method, &req.params) };
                let chat = &mut app.agent_chat;
                chat.next_approval += 1;
                let id = chat.next_approval;
                chat.push(Item::Approval { id, title, tool, details, allow_always: project_command.is_none(), answer: None });
                chat.held.push(Held { id, req, since: crate::now_ms() });
            }
            gate::Verdict::Refuse(e) => {
                app.agent_chat.notice(Phrase::format("ui.agent_chat_refused", &[("reason", &e)]), false);
                refuse(req, e);
            }
        }
    }
    app.agent_chat.tools_rx = Some(rx);
    // Questions nobody answered: the agent stopped waiting long ago.
    let now = crate::now_ms();
    let stale: Vec<u64> = app.agent_chat.held.iter().filter(|h| now - h.since > APPROVAL_TIMEOUT_MS).map(|h| h.id).collect();
    for id in stale {
        approve_with(app, id, false, "nobody answered in time");
    }
}

/// Read what the agent sent since the last frame, its tool requests, and the agent search.
/// Files read off the window thread join the message as they are done, where their ids put them;
/// a refused one says why.
pub(crate) fn take_loaded(app: &mut SolveApp, ctx: &egui::Context) {
    use std::sync::mpsc::TryRecvError;
    let chat = &mut app.agent_chat;
    let mut i = 0;
    while i < chat.loading.len() {
        let name = chat.loading[i].name.clone();
        let done = match &chat.loading[i].what {
            Reading::File(rx) => match rx.try_recv() {
                Ok(read) => Some(read),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(Phrase::format("ui.agent_chat_file_error", &[("name", &name), ("error", "stopped")]))),
            },
            Reading::Import(rx) => match rx.try_recv() {
                Ok(answer) if answer["ok"].as_bool() == Some(true) => Some(Ok(attach::Attachment::imported(name))),
                Ok(answer) => {
                    let why = answer["error"].as_str().unwrap_or_default().to_string();
                    Some(Err(Phrase::format("ui.agent_chat_import_failed", &[("name", &name), ("error", &why)])))
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(Phrase::format("ui.agent_chat_import_failed", &[("name", &name), ("error", "stopped")]))),
            },
        };
        match done {
            None => i += 1,
            Some(read) => {
                let l = chat.loading.remove(i);
                match read {
                    Ok(file) => {
                        chat.place(l.id, file);
                    }
                    Err(e) => chat.notice(e, true),
                }
            }
        }
    }
    if !chat.loading.is_empty() {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }
}

pub fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    #[cfg(not(target_arch = "wasm32"))]
    if let Err(error) = sync_ai_connections(app) {
        ai_sync_failed(app, error);
    }
    settings::poll_tests(&mut app.agent_chat);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let detected = app.agent_chat.detecting.as_ref().map(std::sync::mpsc::Receiver::try_recv);
        // A look whose worker is gone is finished with nothing found: a launch must not wait on
        // a thread that will never answer.
        let finished = match detected {
            Some(Ok(d)) => Some(d),
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) | None => None,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => Some(discover::Detection::default()),
        };
        if let Some(d) = finished {
            for found in &d.found {
                app.agent_chat.login_results.remove(found.id);
                app.agent_chat.settings.tests.remove(found.id);
            }
            app.agent_chat.detection = Some(d);
            app.agent_chat.detecting = None;
            app.agent_chat.looked = true;
        }
        // A look whose worker dies sends nothing; keep asking for frames while one is pending,
        // so the branch above runs on an idle window rather than waiting for an unrelated event.
        if app.agent_chat.detecting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }
    // AI features turned off: nothing keeps running, nothing is looked for.
    if !shown(app) {
        // Turned back on later, AI features don't connect as if SolidCraft were starting.
        app.agent_chat.connect_at_start = false;
        crate::documents::disconnect_background_chats(app, false);
        if app.agent_chat.backend.is_some() || app.agent_chat.open {
            disconnect(app);
            app.agent_chat.open = false;
        }
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    poll_goal_handoff(app, ctx);
    take_loaded(app, ctx);
    // The host's current stamp is the final authority for §9.3: a user or turn edit after the
    // captured snapshot must make the passing report historical, even if no new prompt ran.
    let stamp = app.session.document_stamp();
    #[cfg(not(target_arch = "wasm32"))]
    let bridge_scope_check = desktop_bridge_scope_check(app);
    #[cfg(not(target_arch = "wasm32"))]
    let bridge_was_authorized = std::mem::replace(&mut app.agent_chat.bridge_authorized, bridge_scope_check.is_some());
    #[cfg(not(target_arch = "wasm32"))]
    let copy_slot = app.work_items_session.dispatch.copy_transition.clone();
    if let Some(backend) = app.agent_chat.backend.as_mut() {
        #[cfg(not(target_arch = "wasm32"))]
        backend.set_copy_slot(copy_slot);
        backend.set_document(&stamp.document_id, stamp.revision);
        backend.set_language(&app.preferences.language);
        #[cfg(not(target_arch = "wasm32"))]
        match bridge_scope_check {
            Some(check) => {
                // The turn's admission was pinned once when it started; a reload or any other
                // key change revokes it, and the assistant needs a new turn to adopt one.
                backend.set_bridge_scope_check(Some(check));
            }
            // The account or its durable journal is no longer usable: a call already in the turn
            // must not keep the authority it was started with.
            None => {
                backend.set_bridge_scope_check(None);
                backend.set_work_ready(None, None, None, None);
                if bridge_was_authorized {
                    backend.retire_bridge_authority();
                }
            }
        }
    }
    follow_project(app);
    connections::poll(app, ctx);
    let events = app.agent_chat.backend.as_mut().map(|b| b.poll()).unwrap_or_default();
    for e in events {
        let ready = matches!(e, Event::Ready { .. });
        let configured = matches!(e, Event::ConfigOptionFinished { .. });
        let confirmed_model = match &e {
            Event::ConfigOptionFinished { id, result: Ok(options) } => {
                options.iter().find(|o| o.category == "model").filter(|o| o.id == *id).map(|o| o.current_value.clone())
            }
            _ => None,
        };
        let refused = if matches!(e, Event::ModelRejected(_)) { app.agent_chat.model_revert.as_ref().map(|r| r.saved.clone()) } else { None };
        match app.agent_chat.on_event(e) {
            Some(Outcome::TurnEnd) => {
                // Read the round's commit state before the turn is consumed; its final model is
                // what an automatic check uses, and a reply that changed nothing runs nothing.
                let ended = app.agent_chat.turn.as_ref().map(|turn| (turn.id, turn.changes > 0 && !Arc::ptr_eq(&app.session.doc, &turn.start_doc)));
                let pending = app.control_job.is_some() || !app.control_held.is_empty();
                app.agent_chat.attach_anatomy_refs(&mut app.session);
                end_turn(app);
                // A model picked during the reply goes before a queued message.
                send_held_config(app);
                if let Some((turn, changed)) = ended {
                    refresh_dfm_auto(app);
                    let stamp = app.session.document_stamp();
                    app.agent_chat.dfm.on_turn_end(&stamp.document_id, &format!("turn-{turn}"), stamp.revision, changed, pending);
                }
                #[cfg(not(target_arch = "wasm32"))]
                task_runtime::on_turn_end(app);
                after_turn(app, ctx);
            }
            Some(Outcome::Permission { key, .. }) if app.agent_chat.turn.is_none() => {
                if let Some(b) = app.agent_chat.backend.as_mut() {
                    b.answer_permission(key, None);
                }
            }
            Some(Outcome::Permission { key, title, kind, options }) => on_permission(app, key, title, kind.as_deref(), options),
            None => {}
        }
        // What the built-in agent just said may open its session, or end the conversation's
        // readiness: settled before anything below acts on a session being ready.
        connections::settle(app);
        if let Some(model) = confirmed_model {
            app.preferences.agent_models.insert(app.agent_chat.running_id.clone(), model.clone());
            if let Some(a) = app.preferences.agents.iter_mut().find(|a| a.id == app.agent_chat.running_id && a.kind.is_api()) {
                a.model = model;
            }
        }
        match refused {
            Some(Some(saved)) => {
                app.preferences.agent_models.insert(app.agent_chat.running_id.clone(), saved);
            }
            Some(None) => {
                app.preferences.agent_models.remove(&app.agent_chat.running_id);
            }
            None => {}
        }
        if ready {
            apply_saved_model(app);
        }
        // A session of the built-in agent that opened while nothing is connected takes no message.
        let usable = !app.agent_chat.conn.active || app.agent_chat.state() == State::Ready;
        if configured {
            send_held_config(app);
        }
        if (ready || configured) && !app.agent_chat.config_pending && usable {
            if app.agent_chat.config_options.is_some()
                && let Some(mode) = app.agent_chat.restore_mode.take()
                && mode != app.agent_chat.mode
            {
                set_mode(app, &mode);
            }
            if !app.agent_chat.config_pending
                && let Some((text, image, at, files)) = app.agent_chat.queued.take()
            {
                start_turn(app, text, image, at, files);
            }
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        settings::poll_capabilities(app, ctx);
        settings::poll_listing(app, ctx);
        connect_at_start(app, ctx);
    }
    review::poll(app, ctx);
    review::settle(app);
    // The page only exists in a desktop host's web view.
    #[cfg(not(target_arch = "wasm32"))]
    {
        web::adopt_model_check(app);
        web::poll_running_checks(app);
    }
    pump_tools(app);
    // One place decides what automatic checks see: the live model and whether the window still
    // has work in flight. A person's edit or undo only makes the old report stale; it starts
    // nothing by itself.
    {
        let stamp = app.session.document_stamp();
        let idle = app.control_job.is_none() && app.control_held.is_empty() && !app.agent.busy();
        if let Some(trigger) = app.agent_chat.dfm.observe(&stamp.document_id, stamp.revision, idle) {
            submit_dfm(app, trigger);
        }
        // A person's edit makes the old report stale and stops its check; it starts nothing.
        #[cfg(not(target_arch = "wasm32"))]
        intcad_client_dfm::dfm::service::cancel_if_stale(&mut app.session);
    }
    if !app.agent_chat.held.is_empty() || app.agent_chat.state() == State::Busy {
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
}

/// The panel is open this frame: look for installed agents when nothing is known yet, and again
/// each time the panel opens, so what was installed or removed meanwhile shows without Refresh.
/// A detection that did not come from a look (a test's, a caller's) is kept as it was given.
// ponytail: the look on opening is a plain Refresh, so reopening the panel forgets "Signed in"
// until the next connection. If that matters, keep `login_results` for a look begun here.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn look_on_open(app: &mut SolveApp, ctx: &egui::Context) {
    let opened = !std::mem::replace(&mut app.agent_chat.seen_open, true);
    let chat = &app.agent_chat;
    if chat.detecting.is_none() && (chat.detection.is_none() || (opened && chat.looked)) {
        refresh(app, ctx);
    }
}

/// The panel is shown this frame (open, and not folded to its strip): the built-in agent starts
/// by itself, because the Connections page has its rows from what the agent first says, and a
/// conversation that is off would show an empty page. Once per conversation: one whose agent
/// was stopped, could not start or ended is left as it is, for Connect, Retry or the next
/// message to start. No other agent starts this way.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn start_builtin_when_shown(app: &mut SolveApp, ctx: &egui::Context) {
    // `None`: nothing was ever started in this conversation. Stopped, failed and ended are states.
    // Only the conversation whose agent is the package's starts this way: an agent the user
    // picked beside it is not started by opening the panel.
    if agents::builtin_current(app) && app.agent_chat.state.is_none() && !app.preferences.agent_chat_minimized {
        connect(app, ctx);
    }
}

/// Look for installed agents in the background (cached until the panel opens again; Refresh
/// looks at once).
#[cfg(not(target_arch = "wasm32"))]
pub fn refresh(app: &mut SolveApp, ctx: &egui::Context) {
    // The built-in agent is not looked for on the computer, but the agents found there are: they
    // are offered beside it.
    if app.agent_chat.detecting.is_some() {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(discover::detect());
        wake.request_repaint();
    });
    app.agent_chat.detecting = Some(rx);
    // Look again while the look is pending: a worker that dies without sending must not leave
    // the launch waiting until the next unrelated event repaints the window.
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}

/// Choose the model for this chat (the header's model picker): the agent switches to it, and it is
/// remembered for this agent; an API endpoint's agent also keeps it as its default model.
pub fn set_model(app: &mut SolveApp, model: &str) {
    if let Some(options) = app.agent_chat.config_options.as_ref() {
        let Some(option) = options.iter().find(|x| x.category == "model") else {
            return;
        };
        let id = option.id.clone();
        set_config_option(app, &id, model);
        return;
    }
    if app.agent_chat.models.iter().any(|m| m.id == model) {
        send_model(app, model);
    }
}

/// Whether a model the agent did not list can be sent: an endpoint, an ACP agent with a model
/// option, or a legacy ACP agent that listed models.
pub fn custom_models_accepted(app: &SolveApp) -> bool {
    let chat = &app.agent_chat;
    if chat.backend.is_none() || !chat.state().running() {
        return false;
    }
    match chat.config_options.as_ref() {
        Some(options) => options.iter().any(|o| o.category == "model"),
        None => !chat.running_endpoint.is_empty() || !chat.models.is_empty(),
    }
}

/// A typed model (the pickers' custom row). A listed id goes the usual way, others by the agent's
/// kind; an agent that refuses it keeps its model and the chat says so. Returns whether it was sent.
pub fn set_custom_model(app: &mut SolveApp, text: &str) -> bool {
    let model = text.trim();
    if !model_id_valid(model) || !custom_models_accepted(app) {
        return false;
    }
    let option = app.agent_chat.config_options.as_ref().and_then(|options| options.iter().find(|o| o.category == "model"));
    if let Some(id) = option.map(|o| o.id.clone()) {
        let sent = set_config_option_checked(app, &id, model, false);
        if sent {
            app.agent_chat.typed_model = Some(model.to_string());
        }
        return sent;
    }
    send_model(app, model);
    true
}

/// Switch a legacy ACP agent or an endpoint to `model`: it shows as current at once and is
/// remembered for this agent; an endpoint also keeps it as its default model.
fn send_model(app: &mut SolveApp, model: &str) {
    let agent = app.agent_chat.running_id.clone();
    let chat = &mut app.agent_chat;
    let unlisted = !chat.models.iter().any(|m| m.id == model);
    let entry = || acp::ModelInfo { id: model.to_string(), name: model.to_string(), description: String::new() };
    if unlisted {
        chat.models.insert(0, entry());
        chat.models.truncate(MODEL_LIST_CAP);
    }
    if chat.running_endpoint.is_empty() {
        chat.model_revert = Some(ModelRevert { model: chat.model.clone(), unlisted, saved: app.preferences.agent_models.get(&agent).cloned() });
    } else if unlisted {
        let cached = chat.models_cache.entry(chat.running_endpoint.clone()).or_default();
        cached.insert(0, entry());
        cached.truncate(MODEL_LIST_CAP);
    }
    if let Some(b) = chat.backend.as_mut() {
        b.set_model(model);
    }
    chat.model = model.to_string();
    chat.model_provider = None;
    if let Some(a) = app.preferences.agents.iter_mut().find(|a| a.id == agent && a.kind.is_api()) {
        a.model = model.to_string();
    }
    app.preferences.agent_models.insert(agent, model.to_string());
}

/// A new session is ready: put back the model last chosen for this agent, when it offers it.
fn apply_saved_model(app: &mut SolveApp) {
    let chat = &app.agent_chat;
    let Some(saved) = app.preferences.agent_models.get(&chat.running_id).cloned() else { return };
    if saved != chat.model && chat.models.iter().any(|m| m.id == saved) {
        set_model(app, &saved);
    }
}

/// Whether the model picker shows: only for an agent that reports models.
pub fn models_shown(app: &SolveApp) -> bool {
    !app.agent_chat.models.is_empty() && app.agent_chat.state().running()
}

/// Longest provider name kept from an agent's model list.
const PROVIDER_NAME_CAP: usize = 128;
/// Most models kept for a picker, whether listed or typed.
const MODEL_LIST_CAP: usize = 2000;
/// Longest model id kept from a listing or sent to an agent.
pub const MODEL_ID_CAP: usize = 256;
/// Longest words of an agent's kept in the note about a model it refused.
const MODELS_NOTE_CAP: usize = 1024;

/// Whether a model id can go to an agent: not empty, not too long, no control characters.
fn model_id_valid(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= MODEL_ID_CAP && !id.chars().any(char::is_control)
}

/// A model's provider and its name at that provider, when the agent says which provider serves it:
/// a name `Provider · model` (Hermes, OpenCode), a description `Provider: …` (up to a ` • `), or
/// an endpoint's listing whose id reads `vendor/model` and whose description (the endpoint's own
/// name for it) reads `Vendor: Model` (OpenRouter). `None`: the agent names no provider.
pub fn model_provider(m: &acp::ModelInfo) -> Option<(String, String)> {
    let cap = |s: &str| s.trim().chars().take(PROVIDER_NAME_CAP).collect::<String>();
    if let Some((provider, name)) = m.name.split_once(" · ")
        && !provider.trim().is_empty()
        && !name.trim().is_empty()
    {
        return Some((cap(provider), name.trim().to_string()));
    }
    if let Some(rest) = m.description.strip_prefix("Provider:") {
        let provider = rest.lines().next().unwrap_or("").split(" • ").next().unwrap_or("");
        return (!provider.trim().is_empty()).then(|| (cap(provider), m.name.clone()));
    }
    let first_line = m.description.lines().next().unwrap_or("");
    if m.id.contains('/')
        && let Some((vendor, name)) = first_line.split_once(": ")
        && !vendor.trim().is_empty()
        && vendor.chars().count() <= PROVIDER_NAME_CAP
        && !name.trim().is_empty()
    {
        return Some((cap(vendor), name.trim().to_string()));
    }
    None
}

/// How a picker shows `models`: each one's label, the group it folds under and its tooltip. With
/// models from two or more providers the label is the name at the provider, the group the
/// provider and the tooltip the id (or the description where the label already is the id);
/// otherwise the name as it is, no group, and the description.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn model_rows(models: &[acp::ModelInfo]) -> Vec<(String, Option<String>, String)> {
    let mut providers: Vec<String> = Vec::new();
    for m in models {
        let p = provider_of(m);
        if !providers.contains(&p) {
            providers.push(p);
        }
    }
    let grouped = providers.len() >= 2;
    models
        .iter()
        .map(|m| {
            if grouped {
                let (provider, name) = model_provider(m).unwrap_or_else(|| (provider_of(m), m.name.clone()));
                let tip = if name == m.id { m.description.clone() } else { m.id.clone() };
                (name, Some(provider), tip)
            } else {
                (m.name.clone(), None, m.description.clone())
            }
        })
        .collect()
}

/// The provider a model is listed under: its own, or "Other" when the agent names none.
fn provider_of(m: &acp::ModelInfo) -> String {
    model_provider(m).map_or_else(|| tr("ui.agent_chat_provider_other").to_string(), |(p, _)| p)
}

/// The providers of the agent's models in the order the agent lists them, each with how many
/// models it serves. Empty when the models come from fewer than two providers: one list is enough.
pub fn model_providers(app: &SolveApp) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for m in &app.agent_chat.models {
        let p = provider_of(m);
        match out.iter_mut().find(|(n, _)| *n == p) {
            Some(e) => e.1 += 1,
            None => out.push((p, 1)),
        }
    }
    if out.len() < 2 {
        out.clear();
    }
    out
}

/// The provider whose models the header lists: the one picked while the agent still offers it,
/// else the current model's, else the first. `None` when there is no provider picker.
pub fn shown_provider(app: &SolveApp) -> Option<String> {
    let providers = model_providers(app);
    if let Some(p) = &app.agent_chat.model_provider
        && providers.iter().any(|(n, _)| n == p)
    {
        return Some(p.clone());
    }
    let current = app.agent_chat.models.iter().find(|m| m.id == app.agent_chat.model).map(provider_of);
    current.filter(|p| providers.iter().any(|(n, _)| n == p)).or_else(|| providers.first().map(|(n, _)| n.clone()))
}

/// The models the header's model picker lists, each with the name it shows: with a provider picker,
/// the shown provider's models without the provider in front; otherwise every model as it is named.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn listed_models(app: &SolveApp) -> Vec<(acp::ModelInfo, String)> {
    let Some(provider) = shown_provider(app) else {
        return app.agent_chat.models.iter().map(|m| (m.clone(), m.name.clone())).collect();
    };
    app.agent_chat
        .models
        .iter()
        .filter(|m| provider_of(m) == provider)
        .map(|m| (m.clone(), model_provider(m).map_or_else(|| m.name.clone(), |(_, n)| n)))
        .collect()
}

/// Every model the header's picker lists, with its label, the group it folds under and its tooltip
/// ([`model_rows`]).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn grouped_models(app: &SolveApp) -> Vec<(acp::ModelInfo, String, Option<String>, String)> {
    let rows = model_rows(&app.agent_chat.models);
    app.agent_chat.models.iter().cloned().zip(rows).map(|(m, (label, group, tip))| (m, label, group, tip)).collect()
}

/// The provider whose group the header's model picker opens first (the control channel's
/// `provider`). The agent keeps its model until one is chosen. A provider the agent does not offer
/// is ignored.
pub fn set_model_provider(app: &mut SolveApp, provider: &str) {
    if model_providers(app).iter().any(|(n, _)| n == provider) {
        app.agent_chat.model_provider = Some(provider.to_string());
    }
}

/// Switch the agent to one of its own modes (the header's mode picker).
pub fn set_mode(app: &mut SolveApp, mode: &str) {
    if let Some(options) = app.agent_chat.config_options.as_ref() {
        let Some(option) = options.iter().find(|x| x.category == "mode") else {
            return;
        };
        let id = option.id.clone();
        set_config_option(app, &id, mode);
        return;
    }
    if app.agent_chat.modes.iter().any(|(id, _)| id == mode)
        && let Some(b) = app.agent_chat.backend.as_mut()
    {
        b.set_mode(mode);
        app.agent_chat.mode = mode.to_string();
    }
}

/// Change a reported modern ACP configuration option; only acknowledged snapshots change state.
pub fn set_config_option(app: &mut SolveApp, id: &str, value: &str) {
    set_config_option_checked(app, id, value, true);
}

/// [`set_config_option`], with a choice the agent did not list (`listed_only` false: a typed
/// model, which the agent may refuse). Returns whether it was sent.
fn set_config_option_checked(app: &mut SolveApp, id: &str, value: &str, listed_only: bool) -> bool {
    let Some(option) = app.agent_chat.config_options.as_ref().and_then(|xs| xs.iter().find(|x| x.id == id)) else {
        return false;
    };
    if !matches!(app.agent_chat.state(), State::Ready | State::Busy) || (listed_only && !option.options.iter().any(|x| x.value == value)) {
        return false;
    }
    // While the agent replies, or while another change is on its way, a listed choice is held and
    // shown as chosen; it goes once the agent is free, before a queued message. A typed model waits
    // for no one: the agent may refuse it, so it is one request at a time.
    if listed_only && (app.agent_chat.state() == State::Busy || app.agent_chat.config_pending) {
        let chat = &mut app.agent_chat;
        chat.config_next = Some((id.to_string(), value.to_string()));
        if let Some(options) = chat.config_options.take() {
            chat.apply_config_snapshot(options);
        }
        return true;
    }
    if app.agent_chat.config_pending {
        return false;
    }
    let Some(b) = app.agent_chat.backend.as_mut() else { return false };
    b.set_config_option(id, value);
    app.agent_chat.config_pending = true;
    true
}

/// Sends the choice held while the agent replied ([`AgentChat::config_next`]), once it is free.
fn send_held_config(app: &mut SolveApp) {
    if app.agent_chat.state() != State::Ready || app.agent_chat.config_pending {
        return;
    }
    if let Some((id, value)) = app.agent_chat.config_next.take() {
        set_config_option_checked(app, &id, &value, true);
    }
}

/// `ui.agent_chat` on the control channel (tests and screenshots): `enabled`, `command`,
/// `connect_at_start` and `open_at_start` (the launch preferences), `instructions` (the custom
/// instructions, #8220), `open`,
/// `side`, `minimized`, `width`, `refresh`, `connect`, `stop`, `attach` (a file's path, for the
/// next message), `remove_file` (index), `send`, `attach_view`, `attach_selection`, `pick`,
/// `permission` (an option id, or `"cancel"`), `approve` (`true`/`false`, the oldest held
/// request), `cancel` (Stop), `send_now` (steer: stop, then send the queue), `remove_pending` (index), `undo` (the newest message's changes),
/// `connection` (one `conn_*` action of the built-in agent's Connections page, as the page posts
/// it), `tickets` (a part tickets' button: `crate::tickets::control`); returns the panel's state.
pub fn control(app: &mut SolveApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(tickets) = p.get("tickets") {
        crate::tickets::control(app, ctx, tickets)?;
    }
    if let Some(e) = p.get("features").and_then(Value::as_bool) {
        app.preferences.ai_features = e;
    }
    if let Some(b) = p.get("toolbar_button").and_then(Value::as_bool) {
        app.preferences.ai_toolbar_button = b;
    }
    if let Some(b) = p.get("connect_at_start").and_then(Value::as_bool) {
        app.preferences.agent_connect_at_start = b;
    }
    if let Some(b) = p.get("open_at_start").and_then(Value::as_bool) {
        app.preferences.agent_chat_open_at_start = b;
    }
    if let Some(b) = p.get("preview_changes").and_then(Value::as_bool) {
        app.preferences.agent_chat_preview = b;
    }
    if let Some(text) = p.get("instructions") {
        let Some(text) = text.as_str() else { return Err("instructions must be text".into()) };
        app.preferences.agent_instructions = text.chars().take(acp::INSTRUCTIONS_LIMIT).collect();
    }
    if let Some(m) = p.get("permissions") {
        let Some(mode) = m.as_str().and_then(agents::Mode::parse) else { return Err("permissions must be ask, edits or all".into()) };
        app.preferences.ai_permissions = mode;
    }
    // Add an agent (as the Add agent dialog does), for tests and screenshots:
    // {id?, name, kind, command | base_url + model + request_timeout_s?}.
    if let Some(a) = p.get("add_agent") {
        let mut a = a.clone();
        // Seconds are rounded and clamped to 30 s ..= 1 h, not refused for being out of range.
        if let Some(t) = a.as_object_mut().and_then(|o| o.get_mut("request_timeout_s")) {
            let secs = t.as_f64().filter(|s| s.is_finite()).ok_or("add_agent: request_timeout_s must be a number of seconds")?;
            *t = json!(agents::request_timeout_s(secs));
        }
        let mut c: agents::AgentConfig = serde_json::from_value(a).map_err(|e| format!("add_agent: {e}"))?;
        if c.id.is_empty() {
            c.id = agents::new_id(&app.preferences, if c.kind.is_api() { c.kind.id() } else { "custom" });
        }
        c.key = false;
        app.preferences.agents.retain(|x| x.id != c.id);
        app.preferences.agents.push(c);
        #[cfg(not(target_arch = "wasm32"))]
        sync_ai_connections(app).map_err(|error| error.message())?;
    }
    if let Some(id) = p.get("agent").and_then(Value::as_str) {
        if !agents::entries(app).iter().any(|e| e.id == id) {
            return Err(format!("no agent `{id}`"));
        }
        if app.agent_chat.agent_id.as_deref() != Some(id) {
            disconnect(app);
            app.agent_chat.agent_id = Some(id.to_string());
        }
    }
    // The Add agent dialog: open on a kind (`installed`, `custom`, `api`, `anthropic`), or `false`
    // to close. `anthropic` is an API endpoint on the Anthropic-compatible protocol.
    if let Some(d) = p.get("add_dialog") {
        match d.as_str() {
            Some(k) => {
                let (kind, protocol) = match k {
                    "installed" => (settings::AddKind::Installed, None),
                    "custom" => (settings::AddKind::Custom, None),
                    "api" => (settings::AddKind::Api, Some(agents::Protocol::OpenAi)),
                    "anthropic" => (settings::AddKind::Api, Some(agents::Protocol::Anthropic)),
                    _ => return Err("add_dialog must be installed, custom, api, anthropic or false".into()),
                };
                settings::open_add(app);
                if let Some(a) = app.agent_chat.settings.add.as_mut() {
                    a.kind = kind;
                    if kind != settings::AddKind::Api {
                        a.name.clear();
                    }
                    if let Some(protocol) = protocol {
                        settings::choose_preset(a, protocol, 0);
                    }
                }
            }
            None => app.agent_chat.settings.add = None,
        }
    }
    // The same dialog on an agent you added (by id), filled with what it holds; its key stays hidden.
    if let Some(id) = p.get("edit_dialog") {
        let id = id.as_str().ok_or("edit_dialog must be the id of an agent you added")?;
        if !settings::open_edit(app, id) {
            return Err(format!("edit_dialog: no added agent `{id}`"));
        }
    }
    if let Some(id) = p.get("default_agent").and_then(Value::as_str) {
        app.preferences.agent_default = id.to_string();
    }
    if let Some(m) = p.get("mode").and_then(Value::as_str) {
        set_mode(app, m);
    }
    if let Some(m) = p.get("provider").and_then(Value::as_str) {
        set_model_provider(app, m);
    }
    if let Some(m) = p.get("model").and_then(Value::as_str) {
        if app.agent_chat.models.iter().any(|x| x.id == m) {
            set_model(app, m);
        } else {
            set_custom_model(app, m);
        }
    }
    if let Some(option) = p.get("config_option") {
        let id = option.get("id").and_then(Value::as_str).ok_or("config_option.id must be a string")?;
        let value = option.get("value").and_then(Value::as_str).ok_or("config_option.value must be a string")?;
        set_config_option(app, id, value);
    }
    if !shown(app) {
        return Ok(status(app));
    }
    if let Some(o) = p.get("open").and_then(Value::as_bool) {
        app.agent_chat.open = o;
    }
    if let Some(s) = p.get("side").and_then(Value::as_str) {
        if !matches!(s, "left" | "right") {
            return Err("side must be left or right".into());
        }
        app.preferences.agent_chat_side = s.into();
    }
    if let Some(m) = p.get("minimized").and_then(Value::as_bool) {
        app.preferences.agent_chat_minimized = m;
    }
    // `popped` is accepted for older clients and ignored: the Assistant has no own window.
    if let Some(w) = p.get("width").and_then(Value::as_f64).filter(|w| w.is_finite()) {
        app.preferences.agent_chat_width = (w as f32).clamp(panel::MIN_WIDTH, panel::MAX_WIDTH);
        panel::forget_width(ctx);
    }
    if let Some(path) = p.get("attach").and_then(Value::as_str) {
        attach_path(app, path).map_err(|why| why.reading())?;
    }
    if let Some(n) = p.get("remove_file").and_then(Value::as_u64) {
        let n = usize::try_from(n).ok().filter(|n| *n < app.agent_chat.attachments.len()).ok_or("no such file on the next message")?;
        app.agent_chat.attachments.remove(n);
    }
    if let Some(a) = p.get("attach_view").and_then(Value::as_bool) {
        app.agent_chat.attach_view = a;
    }
    if let Some(a) = p.get("attach_selection").and_then(Value::as_bool) {
        app.preferences.agent_chat_attach_selection = a;
    }
    // Next-step suggestions: on or off, and the pause before one (seconds).
    if let Some(on) = p.get("next_step").and_then(Value::as_bool) {
        app.preferences.agent_next_step = on;
    }
    // Trust the saved design's project for this session, so its notes reach the agent (PRD F-6).
    if p.get("trust_project").and_then(Value::as_bool) == Some(true) {
        predict::trust_project(app)?;
    }
    if let Some(s) = p.get("next_step_pause_s").and_then(Value::as_f64) {
        let s = s as f32;
        if !predict::PAUSE_RANGE.contains(&s) {
            return Err(format!("next_step_pause_s must be {} to {} seconds", predict::PAUSE_RANGE.start(), predict::PAUSE_RANGE.end()));
        }
        app.preferences.agent_next_step_pause_s = s;
    }
    if p.get("pick").and_then(Value::as_bool) == Some(true) {
        start_pick(app);
    }
    if let Some(pick) = p.get("picker").and_then(Value::as_bool) {
        app.agent_chat.picking = Some(pick);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if p.get("refresh").and_then(Value::as_bool) == Some(true) {
            refresh(app, ctx);
        }
        if p.get("stop").and_then(Value::as_bool) == Some(true) {
            disconnect(app);
        }
        if p.get("connect").and_then(Value::as_bool) == Some(true) {
            connect(app, ctx);
        }
    }
    // One action of the built-in agent's Connections page (`conn_*`), as the page posts it: it
    // goes through the page's own check and is refused with the page's own reason.
    if let Some(action) = p.get("connection") {
        let kind = action.get("type").and_then(Value::as_str).ok_or("no type")?;
        connections::act(app, ctx, kind, action)?;
    }
    if let Some(text) = p.get("send").and_then(Value::as_str) {
        send(app, ctx, text.to_string());
    }
    // Ask Here: open the box beside the pick, or send a message with exactly the selection.
    if p.get("ask_here").and_then(Value::as_bool) == Some(true) {
        ask_here::open(app)?;
    }
    if let Some(text) = p.get("ask").and_then(Value::as_str) {
        ask_here::submit(app, ctx, text)?;
    }
    if let Some(o) = p.get("permission").and_then(Value::as_str) {
        let Some(n) = app.agent_chat.items.iter().rposition(|i| matches!(i, Item::Permission { answer: None, .. })) else {
            return Err("no permission request is waiting".into());
        };
        answer_permission(app, n, (o != "cancel").then_some(o));
    }
    if let Some(a) = p.get("approve") {
        let Some(id) = app.agent_chat.held.first().map(|h| h.id) else { return Err("no request is waiting for approval".into()) };
        match (a.as_bool(), a.as_str()) {
            (Some(allow), _) => approve(app, id, allow),
            (_, Some("always")) => approve_always(app, id),
            _ => return Err("approve must be true, false or \"always\"".into()),
        }
    }
    if p.get("cancel").and_then(Value::as_bool) == Some(true) {
        cancel(app);
    }
    if p.get("new_chat").and_then(Value::as_bool) == Some(true) {
        new_chat(app);
    }
    if p.get("send_now").and_then(Value::as_bool) == Some(true) {
        send_now(app, ctx);
    }
    if let Some(n) = p.get("remove_pending").and_then(Value::as_u64) {
        remove_pending(app, n as usize);
    }
    if let Some(a) = p.get("review") {
        let Some(id) = app.agent_chat.preview.as_ref().filter(|p| p.phase == review::Phase::Review).map(|p| p.id) else {
            return Err("no previewed changes are waiting".into());
        };
        match a.as_str() {
            Some("accept") => review::accept(app, id).map_err(|why| why.reading())?,
            Some("reject") => review::reject(app, id),
            _ => return Err("review must be \"accept\" or \"reject\"".into()),
        }
    }
    if p.get("undo").and_then(Value::as_bool) == Some(true) {
        let Some(n) = app.agent_chat.items.iter().rposition(|i| matches!(i, Item::Changes { .. })) else { return Err("no changes to undo".into()) };
        undo_changes(app, n);
    }
    Ok(status(app))
}

pub fn status(app: &SolveApp) -> Value {
    // For scripts, not drawn: the catalogs' reading order, as a web view gets it (#122).
    let _words = crate::i18n::reading_order();
    let units = summary::Units { units: &app.session.doc.units, decimals: app.preferences.length_decimals };
    let c = &app.agent_chat;
    let items: Vec<Value> = c
        .items
        .iter()
        .enumerate()
        .map(|(index, i)| match i {
            Item::User { text, image, pictures, context, files } => json!({"user": text, "image": image, "pictures": pictures.len(), "files": files, "context": context.items.iter().map(|i| json!({"label": i.label, "detail": i.detail})).collect::<Vec<_>>(), "context_omitted": context.omitted}),
            Item::Agent { thought, text } => json!({"agent": text, "thought": thought}),
            Item::AgentRefs { text, refs } => json!({"agent": text, "objectRefs": refs.iter().map(|r| json!({"label": r.label, "kind": format!("{:?}", r.kind), "revision": r.revision})).collect::<Vec<_>>()}),
            Item::Tool { id, title, kind, status, input, output } => {
                json!({"tool": id, "title": title, "kind": kind, "status": status.map(|s| format!("{s:?}")), "input": input, "output": output})
            }
            Item::Plan(p) => json!({"plan": p}),
            Item::Skill { title, version, document_id, revision, model, selection, support, terminal } => {
                json!({"skill": title, "version": version, "documentId": document_id, "revision": revision, "model": model, "selection": selection, "support": format!("{support:?}"), "terminal": terminal.as_ref().map(Phrase::words)})
            }
            Item::Permission { title, options, answer, .. } => {
                json!({"permission": title, "index": index, "options": options.iter().map(|o| json!({"id": o.id, "name": o.name, "kind": o.kind})).collect::<Vec<_>>(), "answer": answer.as_ref().map(Phrase::words)})
            }
            Item::Approval { id, title, details, answer, .. } => json!({"approval": title, "details": details, "id": id, "answer": answer}),
            Item::Changes { steps, undone, .. } => json!({"changes": steps, "undone": undone}),
            Item::Notice { text, error } => json!({"notice": text.reading(), "error": error}),
            Item::Problem { kind, name, .. } => json!({"notice": kind.words(name), "error": true}),
            Item::Review(card) => json!({"review": card.id, "steps": card.steps.iter().map(|step| step.words(units)).collect::<Vec<_>>(), "more": card.more,
                "made": card.made.iter().map(|b| json!({"name": b.name, "volume": b.after})).collect::<Vec<_>>(),
                "changed": card.changed.iter().map(|b| json!({"name": b.name, "before": b.before, "after": b.after})).collect::<Vec<_>>(),
                "removed": card.removed.iter().map(|b| json!({"name": b.name, "volume": b.before})).collect::<Vec<_>>(),
                "outcome": format!("{:?}", card.outcome)}),
        })
        .collect();
    #[cfg(not(target_arch = "wasm32"))]
    let detection = c.detection.as_ref().map(|d| {
        json!({
            "found": d.found.iter().map(|f| json!({"id": f.id, "name": f.name, "argv": f.argv, "version": f.version, "login": f.login.id(), "problem": f.problem})).collect::<Vec<_>>(),
            "missing": d.missing.iter().map(|m| json!({"id": m.id, "install": m.install, "basic": m.basic})).collect::<Vec<_>>(),
            "ms": d.took_ms,
        })
    });
    #[cfg(target_arch = "wasm32")]
    let detection: Option<Value> = None;
    let pid = c.backend.as_ref().and_then(|b| b.pid());
    let mut state = json!({
        "features": app.preferences.ai_features,
        "configOptions": c.config_options,
        "configPending": c.config_pending,
        "toolbarButton": app.preferences.ai_toolbar_button,
        "connectAtStart": app.preferences.agent_connect_at_start,
        "openAtStart": app.preferences.agent_chat_open_at_start,
        "lastAgent": app.preferences.agent_last,
        "permissions": app.preferences.ai_permissions.id(),
        "agents": agents::entries(app).iter().map(|e| json!({"id": e.id, "name": e.name, "kind": e.kind.id(), "found": e.found, "version": e.version, "login": e.login, "problem": e.problem, "request_timeout_s": e.kind.is_api().then_some(e.request_timeout_s)})).collect::<Vec<_>>(),
        "currentAgent": agents::current(app).map(|e| e.id),
        "models": c.models.iter().map(|m| json!({"id": m.id, "name": m.name, "description": m.description})).collect::<Vec<_>>(),
        "model": c.model,
        "providers": model_providers(app).iter().map(|(name, count)| json!({"name": name, "count": count})).collect::<Vec<_>>(),
        "provider": shown_provider(app),
        "modelWarning": settings::model_warning(app),
        "modes": c.modes.iter().map(|(id, name)| json!({"id": id, "name": name})).collect::<Vec<_>>(),
        "mode": c.mode,
        "open": c.open,
        "side": app.preferences.agent_chat_side,
        "minimized": app.preferences.agent_chat_minimized,
        // Kept in the reply for older clients; the Assistant never opens a window of its own.
        "popped": false,
        "window": serde_json::Value::Null,
        "width": app.preferences.agent_chat_width,
        "state": c.state().id(),
        "agent": c.agent,
        "images": c.images,
        "documents": c.documents,
        "authStatus": c.auth_status,
        "authMethods": c.auth.iter().map(|m| json!({"id": m.id, "name": m.name, "kind": match &m.kind { acp::AuthKind::Agent => "agent", acp::AuthKind::Terminal { .. } => "terminal", acp::AuthKind::EnvVar { .. } => "env_var" }})).collect::<Vec<_>>(),
        "toolsPort": c.tools_port,
        "pid": pid,
        "waiting": c.waiting(),
        "picked": c.picked_context.items.iter().map(|i| json!({"label": i.label, "detail": i.detail})).collect::<Vec<_>>(),
        "pending": c.pending.iter().map(|p| json!({"text": p.text, "image": p.image, "context": p.context.total(), "files": p.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "attachments": c.attachments.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        "loading": c.loading.iter().map(|f| f.name.clone()).collect::<Vec<_>>(),
        "stopped": c.stopped,
        "turn": c.turn.as_ref().map(|t| json!({"changes": t.changes, "requests": t.requests})),
        "turnWarning": c.turn_warning.as_ref().map(Phrase::reading),
        "detection": detection,
        "items": items,
    });
    // Added apart: `json!` has reached the compiler's recursion limit above.
    if let Some(state) = state.as_object_mut() {
        state.insert("modelsNote".into(), json!(c.models_note.as_ref().map(Phrase::reading)));
        state.insert("customModels".into(), json!(custom_models_accepted(app)));
        state.insert("instructions".into(), json!(app.preferences.agent_instructions));
        // How the desktop app shows the conversation: whether its host has a web view to offer,
        // and whether the page in that view has reported to the app yet. The browser build has
        // no host.
        #[cfg(not(target_arch = "wasm32"))]
        let web_view = json!({"host": c.web_host, "page": c.web_canvas.is_some()});
        #[cfg(target_arch = "wasm32")]
        let web_view = json!({"host": false, "page": false});
        state.insert("webView".into(), web_view);
        #[cfg(not(target_arch = "wasm32"))]
        state.insert(
            "webProblem".into(),
            match c.web_problem {
                Some(web::Problem::NativeWayland) => json!("native-wayland"),
                Some(web::Problem::Failed) => json!("failed"),
                None => serde_json::Value::Null,
            },
        );
        // The built-in agent's connections, as the page is told them; never a key.
        state.insert("connect".into(), connections::told_of(app));
        state.insert("previewChanges".into(), json!(app.preferences.agent_chat_preview));
        state.insert("askHere".into(), json!({"open": c.ask_box.open, "text": c.ask_box.text}));
        state.insert(
            "preview".into(),
            json!(c.preview.as_ref().map(|p| json!({"id": p.id, "phase": format!("{:?}", p.phase), "steps": p.steps, "busy_ms": p.busy_ms,
                "computing": review::computing(c).map(|(since, what)| json!({"what": what, "ms": (crate::now_ms() - since).max(0.0)}))}))),
        );
        state.insert("nextStep".into(), predict::status(app));
    }
    state
}

#[cfg(test)]
mod account_tests;
#[cfg(test)]
mod tests;
