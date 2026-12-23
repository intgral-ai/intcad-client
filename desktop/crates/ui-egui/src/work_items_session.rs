//! One assistant conversation bound to one desktop window (`WindowWork`): the window's
//! identity context, the conversation's goal, session generations, and the lease that lets
//! admitted work keep the actor and paths it started with. Only native code can rebind the
//! active copy; a page message or a tool parameter can never name a different window.
//!
//! The binding is never persisted: a restart is a fresh [`WindowWork`] on a fresh [`SolveApp`],
//! and a binding from before it is a different window. One window holds one session at a time.
//! [`WindowContext`] is private in its fields and is built only by [`context`] from the window;
//! it has no JSON/page form. Admission compares the exact live context with the binding and
//! returns a [`WorkLease`] only on equality; a lease already issued stays valid for its own work.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use intcad_project::project::tickets::{Host, Person};
use intcad_project::work_items::{Actor, ContributionStarted};

use crate::SolveApp;

#[cfg(not(target_arch = "wasm32"))]
pub mod dispatch;

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_last_worker_spawns(app: &SolveApp) -> usize {
    app.work_items_session.dispatch.last_spawns
}

/// Host tests: run once on the worker thread after its write returns and before it reports.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_after_window_write(callback: impl FnOnce() + Send + 'static) {
    dispatch::test_after_window_write(callback);
}

/// A process-wide counter, never persisted. Each window takes one value for itself and another
/// every time its identity context changes; a restarted window therefore can never reuse a
/// binding's generation.
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// The editing copy the window has open: its checkout folder and the branch it names, if any.
/// The folder is the `.intcad` project root inside that checkout, so a contribution worktree
/// and its main checkout are two copies of one project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveCopy {
    root: PathBuf,
    branch: Option<String>,
}

impl ActiveCopy {
    /// The checkout folder (the `.intcad` project root inside it).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The branch the checkout has checked out, without `refs/heads/`.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }
}

/// What the window's identity is right now. No JSON, no page input.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Identity {
    enabled: bool,
    project: Option<PathBuf>,
    copy: Option<ActiveCopy>,
    account: Option<String>,
    agent: Option<String>,
}

/// The window's identity context as the app built it. Private fields: only [`context`] reads a
/// [`SolveApp`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowContext {
    window: u64,
    generation: u64,
    identity: Identity,
}

impl WindowContext {
    fn new(window: u64, generation: u64, identity: Identity) -> Self {
        Self { window, generation, identity }
    }

    /// The window generation: a value that changes whenever the identity context does.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The open project, if the window is in one.
    pub fn project(&self) -> Option<&Path> {
        self.identity.project.as_deref()
    }

    /// A distinct main checkout can be opened without replacing the editing copy.
    pub(crate) fn separate_main(&self) -> Option<&Path> {
        let copy = self.copy()?.root().to_str()?;
        self.project().filter(|root| root.to_str().is_some_and(|main| !crate::documents::same_path(main, copy)))
    }

    /// The active editing copy, if a design of the project is open.
    pub fn copy(&self) -> Option<&ActiveCopy> {
        self.identity.copy.as_ref()
    }

    /// The signed-in account label, if signed in.
    pub fn account(&self) -> Option<&str> {
        self.identity.account.as_deref()
    }

    /// The originating agent, when an agent rather than the person records the change.
    pub fn agent(&self) -> Option<&str> {
        self.identity.agent.as_deref()
    }
}

/// A conversation's goal and the window it is bound to. Session generations increment on every
/// successful [`WindowWork::bind`]; a binding from an ended session is never admitted again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    window: u64,
    generation: u64,
    session: u64,
    goal: String,
    identity: Identity,
    /// The Assistant's one validated actor label, pinned at binding: every Work Items change of
    /// this session is recorded as that agent for the account, never recomputed per call and
    /// never as the person while the assistant route is bound. `None` for a session bound
    /// without an assistant (the person's own admit path keeps its host identity rule).
    agent: Option<String>,
}

impl Binding {
    /// The goal this conversation was bound to.
    pub fn goal(&self) -> &str {
        &self.goal
    }

    /// The session generation, one per successful bind in this window.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// The project the session was bound in.
    pub fn project(&self) -> Option<&Path> {
        self.identity.project.as_deref()
    }

    /// The active editing copy the session was bound to.
    pub fn copy(&self) -> Option<&ActiveCopy> {
        self.identity.copy.as_ref()
    }
}

/// Admitted work's frozen identity: the actor it records as, and the project and copy paths it
/// acts on. A lease is not revoked when the window context changes; it keeps its own work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkLease {
    window: u64,
    actor: Actor,
    project: PathBuf,
    copy: PathBuf,
    branch: Option<String>,
    goal: String,
    session: u64,
    generation: u64,
}

impl WorkLease {
    /// The person, or the agent acting for the person, this work records as.
    pub fn actor(&self) -> &Actor {
        &self.actor
    }

    /// The project folder frozen at admission.
    pub fn project(&self) -> &Path {
        &self.project
    }

    /// The checkout folder frozen at admission.
    pub fn copy(&self) -> &Path {
        &self.copy
    }

    /// The branch the frozen copy was on, if any.
    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    /// The conversation goal frozen at admission.
    pub fn goal(&self) -> &str {
        &self.goal
    }

    /// The session generation that admitted this work.
    pub fn session(&self) -> u64 {
        self.session
    }

    /// The window generation that admitted this work.
    pub fn generation(&self) -> u64 {
        self.generation
    }
}

/// Why a bind or an admission was refused. Messages are lowercase fragments without a trailing
/// period. Identity differences name what changed, so a person can bind the conversation again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindError {
    /// No project is open in the window.
    NoProject,
    /// No design from the project is open in the window.
    NoCopy,
    /// Part tickets are off in this window.
    TicketsOff,
    /// Nobody is signed in, or the signed-in identity cannot record Work Items.
    NotSignedIn,
    /// The window already holds an assistant session.
    SessionActive,
    /// The goal is not a valid Work Item id.
    InvalidGoal,
    /// The project host rule refused the account or agent name.
    InvalidIdentity(&'static str),
    /// The binding belongs to a different or restarted window.
    WrongWindow,
    /// The signed-in account is gone.
    SignedOut,
    /// A different account is signed in.
    AccountChanged,
    /// The originating agent changed.
    AgentChanged,
    /// The open project changed.
    ProjectChanged,
    /// The active editing copy changed.
    CopyChanged,
    /// The conversation goal ended in this window.
    GoalEnded,
    /// The binding's session is not the active session.
    UnknownSession,
    /// A different binding is now the active session (for example after a copy rebind).
    StaleBinding,
    /// The identity fields match but the window generation moved: a change and return.
    ContextChanged,
    /// The copy offered to rebind is not an open project checkout on a branch.
    InvalidCopy,
    /// This window cannot start another save at the moment.
    SaveUnavailable,
}

impl std::fmt::Display for BindError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = match self {
            Self::NoProject => "open a project before binding an assistant session",
            Self::NoCopy => "open a design in the project before binding an assistant session",
            Self::TicketsOff => "turn on part tickets before binding an assistant session",
            Self::NotSignedIn => "sign in to record Work Items",
            Self::SessionActive => "this window already has an assistant session",
            Self::InvalidGoal => "the session goal is not a valid Work Item id",
            Self::InvalidIdentity(message) => *message,
            Self::WrongWindow => "the window changed; this assistant session belongs to another window",
            Self::SignedOut => "sign in again to record Work Items",
            Self::AccountChanged => "the signed-in account changed; bind the conversation again",
            Self::AgentChanged => "the originating agent changed; bind the conversation again",
            Self::ProjectChanged => "the open project changed; bind the conversation again",
            Self::CopyChanged => "the active editing copy changed; bind the conversation again",
            Self::GoalEnded => "the conversation goal ended; bind the conversation again",
            Self::UnknownSession => "this binding belongs to an ended assistant session",
            Self::StaleBinding => "this binding is no longer the active assistant session",
            Self::ContextChanged => "the window context changed; bind the conversation again",
            Self::InvalidCopy => "the new copy is not an open project checkout on a branch",
            Self::SaveUnavailable => "the window cannot start a save right now",
        };
        f.write_str(message)
    }
}

impl std::error::Error for BindError {}

/// The binding state a window keeps: its window token, generation, the last observed identity,
/// the session counter and the one active session.
pub struct WindowWork {
    window: u64,
    generation: u64,
    observed: Option<Identity>,
    sessions: u64,
    active: Option<Binding>,
    owner: Option<std::sync::Arc<()>>,
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) dispatch: dispatch::State,
}

impl Default for WindowWork {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowWork {
    fn new() -> Self {
        let window = next_generation();
        Self {
            window, generation: window, observed: None, sessions: 0, active: None, owner: None,
            #[cfg(not(target_arch = "wasm32"))]
            dispatch: dispatch::State::default(),
        }
    }

    /// Whether this window holds a conversation. A second window is a second [`WindowWork`].
    pub fn session_active(&self) -> bool {
        self.active.is_some()
    }

    /// The bound conversation, if this window holds one.
    pub fn active_binding(&self) -> Option<&Binding> {
        self.active.as_ref()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn release_owned_by(&mut self, conversation: &std::sync::Arc<()>) -> bool {
        if self.owner.as_ref().is_some_and(|owner| std::sync::Arc::ptr_eq(owner, conversation)) {
            self.active = None;
            self.owner = None;
            true
        } else {
            false
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn inbox_session(&self, live: &WindowContext, conversation: &std::sync::Arc<()>) -> Option<(String, u64)> {
        if !self.owner.as_ref().is_some_and(|owner| std::sync::Arc::ptr_eq(owner, conversation)) {
            return None;
        }
        self.active.as_ref().filter(|binding| {
            binding.window == live.window && binding.generation == live.generation
                && identity_matches(binding, &live.identity)
        }).map(|binding| (binding.goal.clone(), binding.session))
    }

    fn observe(&mut self, identity: Identity) -> u64 {
        // While an Assistant binding pins its own actor label, a different host agent name is
        // not an identity change of this window (the label it records was fixed at binding).
        let pinned = self.active.as_ref().is_some_and(|binding| binding.agent.is_some());
        let same = match &self.observed {
            Some(previous) => *previous == identity || (pinned && {
                let mut a = previous.clone();
                let mut b = identity.clone();
                a.agent = None;
                b.agent = None;
                a == b
            }),
            None => false,
        };
        if !same {
            // The window token already separates a fresh window; every later identity change
            // takes a new value, including a change that returns to the same fields.
            if let Some(previous) = &self.observed {
                self.generation = next_generation();
                // Field names only: which input of the window's identity moved, never its value.
                let changed: Vec<&str> = [
                    ("part tickets", previous.enabled != identity.enabled),
                    ("project", previous.project != identity.project),
                    ("copy", previous.copy != identity.copy),
                    ("account", previous.account != identity.account),
                    ("agent", previous.agent != identity.agent),
                ]
                .into_iter()
                .filter_map(|(name, moved)| moved.then_some(name))
                .collect();
                solidcraft_engine::note!(
                    "work items: new window generation ({} changed; a session was {})",
                    changed.join(", "),
                    if self.active.is_some() { "bound" } else { "not bound" }
                );
            }
            self.observed = Some(identity);
        }
        self.generation
    }

    /// Bind this window's one conversation to its context and goal. A second bind while a
    /// session is active is refused; [`Self::end`] frees the slot.
    pub fn bind(&mut self, context: WindowContext, goal: String) -> Result<Binding, BindError> {
        self.bind_inner(context, goal, None)
    }

    /// Bind the window's one conversation to a goal for the in-app Assistant, pinning `agent` as
    /// the one actor label its changes are recorded under. The label must satisfy the project's
    /// actor rule (one line, no colons, at most 64 characters).
    pub fn bind_assistant(&mut self, context: WindowContext, goal: String, agent: &str) -> Result<Binding, BindError> {
        let account = context.identity.account.as_deref().ok_or(BindError::NotSignedIn)?;
        intcad_project::work_items::Actor::agent(account, agent).map_err(BindError::InvalidIdentity)?;
        self.bind_inner(context, goal, Some(agent.to_owned()))
    }

    fn bind_inner(&mut self, context: WindowContext, goal: String, agent: Option<String>) -> Result<Binding, BindError> {
        if self.active.is_some() {
            return Err(BindError::SessionActive);
        }
        if context.window != self.window {
            return Err(BindError::WrongWindow);
        }
        if context.generation != self.generation {
            return Err(BindError::ContextChanged);
        }
        if !context.identity.enabled {
            return Err(BindError::TicketsOff);
        }
        let Some(account) = context.identity.account.as_deref() else {
            return Err(BindError::NotSignedIn);
        };
        if context.identity.project.is_none() {
            return Err(BindError::NoProject);
        }
        if context.identity.copy.is_none() {
            return Err(BindError::NoCopy);
        }
        intcad_project::work_items::format::safe_id(&goal).map_err(|_| BindError::InvalidGoal)?;
        actor_of(account, agent.as_deref().or(context.identity.agent.as_deref()))?;
        // One bind per conversation; wrapping is unreachable in a real window.
        self.sessions = self.sessions.wrapping_add(1);
        let binding = Binding {
            window: self.window,
            generation: context.generation,
            session: self.sessions,
            goal,
            identity: context.identity.clone(),
            agent,
        };
        self.observed = Some(context.identity);
        self.active = Some(binding.clone());
        Ok(binding)
    }

    /// Admit work for a binding only while the live window is exactly the bound one. Any change
    /// is a typed refusal; an already issued [`WorkLease`] is not affected.
    pub fn admit(&self, binding: &Binding, live: &WindowContext) -> Result<WorkLease, BindError> {
        if binding.window != live.window {
            return Err(BindError::WrongWindow);
        }
        if let Some(error) = identity_changes(binding, live) {
            return Err(error);
        }
        // The active binding is the whole session, not just its number: a rebind keeps the
        // session number, so a stale binding (or a cached older context) must not slip through.
        let Some(active) = &self.active else {
            return Err(BindError::GoalEnded);
        };
        if active != binding {
            return Err(BindError::StaleBinding);
        }
        if self.generation != live.generation || binding.generation != live.generation {
            return Err(BindError::ContextChanged);
        }
        let account = live.identity.account.as_deref().ok_or(BindError::SignedOut)?;
        // A binding with a pinned Assistant label records under that label only; the window's
        // current host agent name never overrides it.
        let actor = match active.agent.as_deref() {
            Some(label) => intcad_project::work_items::Actor::agent(account, label)
                .map_err(BindError::InvalidIdentity)?,
            None => actor_of(account, live.identity.agent.as_deref())?,
        };
        let project = live.identity.project.clone().ok_or(BindError::ProjectChanged)?;
        let copy = live.identity.copy.clone().ok_or(BindError::CopyChanged)?;
        Ok(WorkLease {
            window: live.window,
            actor,
            project,
            copy: copy.root,
            branch: copy.branch,
            goal: active.goal.clone(),
            session: active.session,
            generation: live.generation,
        })
    }

    /// Free the window's session. Only the active binding can end it; the goal's work is over.
    pub fn end(&mut self, binding: &Binding) -> Result<(), BindError> {
        if binding.window != self.window {
            return Err(BindError::WrongWindow);
        }
        match &self.active {
            Some(active) if active == binding => {
                self.active = None;
                self.owner = None;
                Ok(())
            }
            _ => Err(BindError::StaleBinding),
        }
    }

}

/// The copy a confirmed contribution adds to an active binding: a linked worktree of the same
/// project whose actual `HEAD` is the start branch the result names. No Git process; only the
/// checkout's own `.git`, `HEAD` and project files are read.
fn confirmed_contribution_copy(
    binding: &Binding,
    started: &ContributionStarted,
) -> Result<ActiveCopy, BindError> {
    let project = binding.identity.project.as_deref().ok_or(BindError::ProjectChanged)?;
    let current = binding.identity.copy.as_ref().ok_or(BindError::CopyChanged)?;
    let directory = &started.directory;
    if directory == current.root() || !directory.join(".git").is_file() {
        return Err(BindError::InvalidCopy);
    }
    if intcad_project::project::Project::locate(directory).as_deref() != Some(directory.as_path()) {
        return Err(BindError::InvalidCopy);
    }
    if project_root_for(directory) != project {
        return Err(BindError::InvalidCopy);
    }
    let branch = started.reference.strip_prefix("refs/heads/").ok_or(BindError::InvalidCopy)?;
    if !branch.starts_with("work/") {
        return Err(BindError::InvalidCopy);
    }
    let git_dir = read_git_dir(directory).ok_or(BindError::InvalidCopy)?;
    if branch_of(&git_dir).as_deref() != Some(branch) {
        return Err(BindError::InvalidCopy);
    }
    if started.start_commit.is_empty() || !started.design.starts_with(directory) {
        return Err(BindError::InvalidCopy);
    }
    Ok(ActiveCopy { root: directory.clone(), branch: Some(branch.to_owned()) })
}

/// Why the live window no longer matches the bound conversation's identity.
/// The window's identity still belongs to this binding: a binding that pinned the Assistant's
/// own actor label is not tied to the host's current agent name.
fn identity_matches(binding: &Binding, live: &Identity) -> bool {
    binding.identity.enabled == live.enabled
        && binding.identity.project == live.project
        && binding.identity.copy == live.copy
        && binding.identity.account == live.account
        && (binding.agent.is_some() || binding.identity.agent == live.agent)
}

fn identity_changes(binding: &Binding, live: &WindowContext) -> Option<BindError> {
    if binding.identity.account.is_some() && live.identity.account.is_none() {
        return Some(BindError::SignedOut);
    }
    if binding.identity.account != live.identity.account {
        return Some(BindError::AccountChanged);
    }
    if !live.identity.enabled {
        return Some(BindError::TicketsOff);
    }
    // A binding that pinned the Assistant's own label is not tied to the window's current host
    // agent name: its actor was fixed at binding (and validated there).
    if binding.agent.is_none() && binding.identity.agent != live.identity.agent {
        return Some(BindError::AgentChanged);
    }
    if binding.identity.project != live.identity.project {
        return Some(BindError::ProjectChanged);
    }
    if binding.identity.copy != live.identity.copy {
        return Some(BindError::CopyChanged);
    }
    None
}

/// The actor Work Items records: the project's own host rule (agent when named, else the person;
/// neither without an account).
fn actor_of(account: &str, agent: Option<&str>) -> Result<Actor, BindError> {
    let host = Host {
        enabled: true,
        account: Some(Person { account: account.to_string(), name: String::new() }),
        agent: agent.map(str::to_owned),
        limit: Default::default(),
    };
    match intcad_project::work_items::actor::actor(&host) {
        Ok(actor) => Ok(actor),
        Err(error) if error.starts_with("sign in") => Err(BindError::NotSignedIn),
        Err(error) => Err(BindError::InvalidIdentity(error)),
    }
}

/// The window's identity now, read only from the app: the sign-in the host passed in, the open
/// project, and the checkout and branch the window has open.
fn live_identity(app: &mut SolveApp) -> Identity {
    crate::tickets::pass_host(app);
    let (enabled, account, agent) = {
        let host = &app.tickets.host;
        (
            host.enabled,
            host.account.as_ref().map(|person| person.account.trim().to_owned()).filter(|account| !account.is_empty()),
            host.agent.clone(),
        )
    };
    let root = crate::tickets::root(app);
    let (project, copy) = match root {
        Some(root) => {
            let copy = ActiveCopy {
                branch: read_git_dir(&root).as_deref().and_then(branch_of),
                root: root.clone(),
            };
            (Some(project_root_for(&root)), Some(copy))
        }
        None => (None, None),
    };
    Identity { enabled, project, copy, account, agent }
}

/// The window's current context (identity and generation), observed from the app.
pub fn context(app: &mut SolveApp) -> WindowContext {
    let identity = live_identity(app);
    let work = &mut app.work_items_session;
    let generation = work.observe(identity.clone());
    WindowContext::new(work.window, generation, identity)
}

/// Bind this window's one conversation to a goal, after checking its live context.
pub fn bind(app: &mut SolveApp, goal: impl Into<String>) -> Result<Binding, BindError> {
    // Another binding ends any copy transition the previous one held.
    crate::work_items_session::dispatch::invalidate_copy_transition(app);
    let context = context(app);
    // The in-app Assistant pins one validated actor label at binding: its own route never
    // recomputes it per call, and a later host-agent rename cannot change what it records.
    let binding = match crate::agent_chat::assistant_binding_label(app) {
        Some(label) => app.work_items_session.bind_assistant(context, goal.into(), &label)?,
        None => app.work_items_session.bind(context, goal.into())?,
    };
    app.work_items_session.owner = Some(app.agent_chat.conversation.clone());
    Ok(binding)
}

/// Host tests: the active binding's goal and session.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_active_binding(app: &SolveApp) -> Option<(String, u64)> {
    app.work_items_session.active.as_ref().map(|binding| (binding.goal.clone(), binding.session))
}

/// Host tests: end the active binding, as moving the window to another copy does.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_end_active_binding(app: &mut SolveApp) -> bool {
    let Some(binding) = app.work_items_session.active.clone() else { return false };
    end(app, &binding).is_ok()
}

pub(crate) fn release_conversation(app: &mut SolveApp) -> bool {
    let released = app.work_items_session.release_owned_by(&app.agent_chat.conversation);
    if released {
        #[cfg(not(target_arch = "wasm32"))]
        crate::work_items_session::dispatch::invalidate_copy_transition(app);
    }
    released
}

/// Make room in this window for a goal hand-off when doing so loses nothing. A hold owned by a
/// conversation in a background tab is released when that chat is idle (its history stays in the
/// tab), and an orphaned hold (no open tab's chat has that conversation) is released too. The
/// active chat is replaced with a fresh conversation when it holds the session or has earlier
/// messages, is idle, has an empty message box, and nothing queued or waiting for the person.
/// Returns false when the hold belongs to a working chat or the active chat cannot be replaced,
/// leaving every hold and conversation exactly as it was.
///
/// Room is made only for a hand-off that can go ahead: a chat that is not the Assistant this
/// package ships can never take a goal, so its conversation and any hold stay exactly as they
/// are, and the answer is the one the hand-off gave before room could be made (free only while
/// no session is held).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn make_room_for_handoff(app: &mut SolveApp) -> bool {
    if !crate::agent_chat::handoff_goes_to_builtin(app) {
        return !app.work_items_session.session_active();
    }
    let active_conversation = app.agent_chat.conversation.clone();
    let session_active = app.work_items_session.session_active();
    let active_owns = app
        .work_items_session
        .owner
        .as_ref()
        .is_some_and(|owner| std::sync::Arc::ptr_eq(owner, &active_conversation));
    let mut release_hold = false;
    if session_active {
        if active_owns {
            // The active chat holds the session; replacing it below releases the hold.
        } else if let Some(owner) = app.work_items_session.owner.as_ref() {
            match app.docs.background_chat_idle(owner) {
                // A background owning chat that is idle, or no open tab's chat holding it.
                Some(true) | None => release_hold = true,
                // The owning chat in the background tab is working: refuse as today.
                Some(false) => return false,
            }
        } else {
            release_hold = true;
        }
    }
    let active_has_messages = app
        .agent_chat
        .items
        .iter()
        .any(|item| matches!(item, crate::agent_chat::Item::User { .. }));
    let replace_active = (session_active && active_owns) || active_has_messages;
    if replace_active {
        let replaceable = crate::agent_chat::handoff_idle(&app.agent_chat)
            && app.agent_chat.input.trim().is_empty()
            && !crate::agent_chat::new_chat_needs_confirm(app);
        if !replaceable {
            return false;
        }
    }
    if release_hold {
        app.work_items_session.active = None;
        app.work_items_session.owner = None;
        crate::work_items_session::dispatch::invalidate_copy_transition(app);
    }
    if replace_active {
        crate::agent_chat::new_chat_for_handoff(app);
    }
    true
}

/// Admit work for a binding, observing the live window context exactly once.
pub fn admit(app: &mut SolveApp, binding: &Binding) -> Result<WorkLease, BindError> {
    let live = context(app);
    app.work_items_session.admit(binding, &live)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn check_save_lease(app: &mut SolveApp, lease: &WorkLease) -> Result<(), BindError> {
    let live = context(app);
    if live.window != lease.window {
        return Err(BindError::WrongWindow);
    }
    if !live.identity.enabled {
        return Err(BindError::TicketsOff);
    }
    let account = app.account.record_writer_account().ok_or(BindError::SignedOut)?;
    if account != lease.actor.account {
        return Err(BindError::AccountChanged);
    }
    if live.generation != lease.generation
        || !app.work_items_session.active.as_ref().is_some_and(|binding| binding.session == lease.session)
    {
        return Err(BindError::ContextChanged);
    }
    if live.project() != Some(lease.project()) || !live.copy().is_some_and(|copy| {
        copy.root() == lease.copy() && copy.branch() == lease.branch() && copy.branch().is_some()
    }) {
        return Err(BindError::CopyChanged);
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_branch_matches(root: &Path, branch: &str) -> bool {
    read_git_dir(root).as_deref().and_then(branch_of).as_deref() == Some(branch)
}

/// Admit work against the window context the caller captured when an approval began. This
/// always observes the live window itself (no tick is guaranteed between a change and a
/// delayed answer) and refuses a binding that is no longer active. The lease is issued only
/// when the captured authority still equals the live context; an account, project or copy
/// change, or a previous copy rebind, cannot authorize work from before it.
pub fn admit_with(
    app: &mut SolveApp,
    binding: &Binding,
    captured: &WindowContext,
) -> Result<WorkLease, BindError> {
    let live = context(app);
    let lease = app.work_items_session.admit(binding, &live)?;
    if captured != &live {
        return Err(BindError::ContextChanged);
    }
    Ok(lease)
}

/// End a conversation, freeing the one session slot in this window.
pub fn end(app: &mut SolveApp, binding: &Binding) -> Result<(), BindError> {
    let ended = app.work_items_session.end(binding);
    if ended.is_ok() {
        crate::work_items_session::dispatch::invalidate_copy_transition(app);
    }
    ended
}

#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub fn test_rebind_opened_contribution(
    app: &mut SolveApp,
    lease: &WorkLease,
    started: &ContributionStarted,
) -> Result<Binding, BindError> {
    rebind_opened_contribution(app, lease, started)?;
    Ok(app.work_items_session.active.as_ref().expect("the rebound conversation remains active").clone())
}

/// Each frame while a session is active, observe the context so a change moves the generation
/// before the next frame's waiting request is answered. Before the first bind there is nothing
/// to invalidate, and bind observes its own live context.
pub fn tick(app: &mut SolveApp) {
    if app.work_items_session.session_active() {
        let _ = context(app);
    }
}

/// The owner has opened this exact contribution, after checking the original lease.
#[cfg(not(target_arch = "wasm32"))]
fn rebind_opened_contribution(
    app: &mut SolveApp,
    lease: &WorkLease,
    started: &ContributionStarted,
) -> Result<(), BindError> {
    let live = context(app);
    let active = app.work_items_session.active.as_mut().ok_or(BindError::GoalEnded)?;
    if live.window != lease.window || active.session != lease.session || active.generation != lease.generation {
        return Err(BindError::ContextChanged);
    }
    let copy = confirmed_contribution_copy(active, started)?;
    let mut expected = active.identity.clone();
    expected.copy = Some(copy);
    let same = expected.enabled == live.identity.enabled
        && expected.project == live.identity.project
        && expected.account == live.identity.account
        && expected.copy == live.identity.copy
        && (active.agent.is_some() || expected.agent == live.identity.agent);
    if !same || app.session.path.as_deref() != started.design.to_str() {
        return Err(BindError::InvalidCopy);
    }
    active.identity = expected;
    active.generation = live.generation;
    Ok(())
}

/// The checkout's Git directory, read without spawning Git. A linked worktree's `.git` file
/// names its own directory; a plain checkout's `.git` is that directory.
fn read_git_dir(checkout: &Path) -> Option<PathBuf> {
    let dot = checkout.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let line = text.lines().next()?.trim();
    let path = line.strip_prefix("gitdir:")?.trim();
    if path.is_empty() {
        return None;
    }
    let path = Path::new(path);
    Some(if path.is_absolute() { path.to_path_buf() } else { checkout.join(path) })
}

/// The branch the checkout has checked out, from its `HEAD`, without spawning Git.
fn branch_of(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    let head = head.trim_end();
    head.strip_prefix("ref: refs/heads/").map(str::to_owned)
}

/// The project a checkout belongs to: for a linked worktree, the main checkout the shared Git
/// directory lives in; otherwise the checkout itself.
fn project_root_for(checkout: &Path) -> PathBuf {
    let Some(git_dir) = read_git_dir(checkout) else {
        return intcad_project::path::plain_path_or_self(checkout);
    };
    let mut common = git_dir.clone();
    if let Ok(text) = std::fs::read_to_string(git_dir.join("commondir")) {
        let relative = text.trim();
        if !relative.is_empty() {
            let joined = if Path::new(relative).is_absolute() {
                PathBuf::from(relative)
            } else {
                git_dir.join(relative)
            };
            common = joined.canonicalize().unwrap_or(joined);
        }
    }
    if common.file_name().and_then(|name| name.to_str()) == Some(".git")
        && let Some(parent) = common.parent()
    {
        return intcad_project::path::plain_path_or_self(parent);
    }
    intcad_project::path::plain_path_or_self(checkout)
}

/// Whether `path` belongs to a Work Items checkout that is a copy: a goal's task branch, a child
/// ticket's branch, or a contribution branch. The delivery destination and unrelated branches
/// are not copies. Reads `.git`/`HEAD`; it never starts Git.
pub(crate) fn is_copy_checkout(path: &Path) -> bool {
    let root = intcad_project::project::Project::locate(path).or_else(|| {
        let start = path.parent()?;
        start.ancestors().find(|at| at.join(".git").exists()).map(Path::to_path_buf)
    });
    let Some(root) = root else { return false };
    let Some(git_dir) = read_git_dir(&root) else { return false };
    branch_of(&git_dir).is_some_and(|branch| branch.starts_with("task/") || branch.starts_with("work/"))
}
