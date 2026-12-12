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
use intcad_project::work_items::Actor;

use crate::SolveApp;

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
    /// A copy the native app has confirmed: a started contribution's worktree, or the window's
    /// live checkout. Never built from a page or a tool parameter.
    pub fn confirmed(root: PathBuf, branch: Option<String>) -> Self {
        Self { root, branch }
    }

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
    /// The identity fields match but the window generation moved: a change and return.
    ContextChanged,
    /// The copy offered to rebind is not an open project checkout on a branch.
    InvalidCopy,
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
            Self::ContextChanged => "the window context changed; bind the conversation again",
            Self::InvalidCopy => "the new copy is not an open project checkout on a branch",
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
}

impl Default for WindowWork {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowWork {
    fn new() -> Self {
        let window = next_generation();
        Self { window, generation: window, observed: None, sessions: 0, active: None }
    }

    /// Whether this window holds a conversation. A second window is a second [`WindowWork`].
    pub fn session_active(&self) -> bool {
        self.active.is_some()
    }

    fn observe(&mut self, identity: Identity) -> u64 {
        if self.observed.as_ref() != Some(&identity) {
            // The window token already separates a fresh window; every later identity change
            // takes a new value, including a change that returns to the same fields.
            if self.observed.is_some() {
                self.generation = next_generation();
            }
            self.observed = Some(identity);
        }
        self.generation
    }

    /// Bind this window's one conversation to its context and goal. A second bind while a
    /// session is active is refused; [`Self::end`] frees the slot.
    pub fn bind(&mut self, context: WindowContext, goal: String) -> Result<Binding, BindError> {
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
        actor_of(account, context.identity.agent.as_deref())?;
        // One bind per conversation; wrapping is unreachable in a real window.
        self.sessions = self.sessions.wrapping_add(1);
        let binding = Binding {
            window: self.window,
            generation: context.generation,
            session: self.sessions,
            goal,
            identity: context.identity.clone(),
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
        if binding.identity.account.is_some() && live.identity.account.is_none() {
            return Err(BindError::SignedOut);
        }
        if binding.identity.account != live.identity.account {
            return Err(BindError::AccountChanged);
        }
        if !live.identity.enabled {
            return Err(BindError::TicketsOff);
        }
        if binding.identity.agent != live.identity.agent {
            return Err(BindError::AgentChanged);
        }
        if binding.identity.project != live.identity.project {
            return Err(BindError::ProjectChanged);
        }
        if binding.identity.copy != live.identity.copy {
            return Err(BindError::CopyChanged);
        }
        let Some(active) = &self.active else {
            return Err(BindError::GoalEnded);
        };
        if active.window != binding.window || active.session != binding.session {
            return Err(BindError::UnknownSession);
        }
        if active.goal != binding.goal {
            return Err(BindError::GoalEnded);
        }
        if binding.generation != live.generation {
            return Err(BindError::ContextChanged);
        }
        let account = live.identity.account.as_deref().ok_or(BindError::SignedOut)?;
        let actor = actor_of(account, live.identity.agent.as_deref())?;
        let project = live.identity.project.clone().ok_or(BindError::ProjectChanged)?;
        let copy = live.identity.copy.clone().ok_or(BindError::CopyChanged)?;
        Ok(WorkLease {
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
            Some(active) if active.session == binding.session => {
                self.active = None;
                Ok(())
            }
            _ => Err(BindError::UnknownSession),
        }
    }

    /// Move the active conversation to a copy the app itself created (Task 6 calls this after
    /// `start_contribution` succeeds). The goal and session generation stay; only the copy, its
    /// project and the window generation move. Native code only: no page message or tool
    /// parameter reaches this function.
    pub fn rebind_to_copy(&mut self, binding: &Binding, new_copy: ActiveCopy) -> Result<Binding, BindError> {
        if binding.window != self.window {
            return Err(BindError::WrongWindow);
        }
        let Some(active) = &self.active else {
            return Err(BindError::UnknownSession);
        };
        if active.session != binding.session
            || active.goal != binding.goal
            || active.identity.project != binding.identity.project
            || active.identity.copy != binding.identity.copy
        {
            return Err(BindError::UnknownSession);
        }
        if new_copy.branch.is_none()
            || intcad_project::project::Project::locate(&new_copy.root).as_deref() != Some(new_copy.root.as_path())
            || read_git_dir(&new_copy.root).is_none()
        {
            return Err(BindError::InvalidCopy);
        }
        let mut next = active.clone();
        next.identity.project = Some(project_root_for(&new_copy.root));
        next.identity.copy = Some(new_copy);
        self.generation = next_generation();
        next.generation = self.generation;
        self.observed = Some(next.identity.clone());
        self.active = Some(next.clone());
        Ok(next)
    }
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
    let context = context(app);
    app.work_items_session.bind(context, goal.into())
}

/// Admit work for a binding, checking the live window context immediately.
pub fn admit(app: &mut SolveApp, binding: &Binding) -> Result<WorkLease, BindError> {
    let live = context(app);
    app.work_items_session.admit(binding, &live)
}

/// End a conversation, freeing the one session slot in this window.
pub fn end(app: &mut SolveApp, binding: &Binding) -> Result<(), BindError> {
    app.work_items_session.end(binding)
}

/// Rebind an active conversation to a copy the app created. Native only.
pub fn rebind_to_copy(app: &mut SolveApp, binding: &Binding, new_copy: ActiveCopy) -> Result<Binding, BindError> {
    app.work_items_session.rebind_to_copy(binding, new_copy)
}

/// Each frame while a session is active, observe the context so a change moves the generation
/// before the next frame's waiting request is answered. Before the first bind there is nothing
/// to invalidate, and bind observes its own live context.
pub fn tick(app: &mut SolveApp) {
    if app.work_items_session.session_active() {
        let _ = context(app);
    }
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    static NEXT_FIXTURE: AtomicUsize = AtomicUsize::new(0);

    struct Fixture {
        root: PathBuf,
        design: PathBuf,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn project(label: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!(
            "intcad-window-work-{label}-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .current_dir(&root)
                .args(args)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "git {args:?}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        git(&["init", "-qb", "main"]);
        git(&["config", "user.name", "Window Work Test"]);
        git(&["config", "user.email", "window-work@example.invalid"]);
        let design = root.join("Box.sc");
        std::fs::write(&design, b"window work test design\n").unwrap();
        intcad_project::project::attach(&design).unwrap();
        git(&["add", "-A"]);
        git(&["commit", "-qm", "baseline"]);
        Fixture { root, design }
    }

    struct Worktree {
        directory: PathBuf,
        main: PathBuf,
    }

    impl Drop for Worktree {
        fn drop(&mut self) {
            let _ = std::process::Command::new("git")
                .current_dir(&self.main)
                .args(["worktree", "remove", "--force", self.directory.to_str().unwrap()])
                .output();
            let _ = std::fs::remove_dir_all(&self.directory);
        }
    }

    fn contribution_copy(fixture: &Fixture, label: &str) -> (Worktree, ActiveCopy) {
        let directory = fixture.root.parent().unwrap().join(format!(
            "intcad-window-work-copy-{label}-{}-{}",
            std::process::id(),
            NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
        ));
        let branch = format!("work/g01/{}", intcad_project::work_items::format::new_id());
        let output = std::process::Command::new("git")
            .current_dir(&fixture.root)
            .args(["worktree", "add", "-q", "-b", &branch, directory.to_str().unwrap(), "main"])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git worktree add: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let copy = ActiveCopy::confirmed(directory.clone(), Some(branch));
        (Worktree { directory, main: fixture.root.clone() }, copy)
    }

    fn identity(
        project: &Path,
        copy_root: &Path,
        branch: Option<&str>,
        account: Option<&str>,
    ) -> Identity {
        Identity {
            enabled: true,
            project: Some(project.to_path_buf()),
            copy: Some(ActiveCopy::confirmed(copy_root.to_path_buf(), branch.map(str::to_owned))),
            account: account.map(str::to_owned),
            agent: None,
        }
    }

    fn context_of(work: &WindowWork, identity: Identity) -> WindowContext {
        WindowContext::new(work.window, work.generation, identity)
    }

    #[test]
    fn window_work_one_session_and_its_lease() {
        let fixture = project("one-session");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live.clone(), "g01".into()).unwrap();
        let lease = work.admit(&binding, &live).unwrap();
        assert_eq!(lease.goal(), "g01");
        assert_eq!(lease.actor().account, "alice");
        assert_eq!(lease.project(), fixture.root.as_path());
        assert_eq!(lease.copy(), fixture.root.as_path());
        assert_eq!(lease.branch(), Some("main"));
        assert_eq!(lease.session(), 1);

        let second = work.bind(live, "g02".into());
        assert!(second.is_err(), "a second session in one window is refused");
        assert_eq!(second.unwrap_err(), BindError::SessionActive);

        work.end(&binding).unwrap();
        assert_eq!(work.admit(&binding, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).unwrap_err(), BindError::GoalEnded);
        assert_eq!(lease.goal(), "g01", "an issued lease carries its own work");
        assert_eq!(lease.actor().account, "alice", "an issued lease keeps its actor");

        let next = work.bind(context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice"))), "g02".into()).unwrap();
        assert_eq!(next.session(), 2);
        assert_eq!(
            work.admit(&binding, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).unwrap_err(),
            BindError::UnknownSession
        );
        assert!(work.admit(&next, &context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")))).is_ok());
    }

    #[test]
    fn window_work_reports_what_changed_before_approval() {
        let fixture = project("changed");
        let other = project("changed-other");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live.clone(), "g01".into()).unwrap();

        let signed_out = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), None));
        assert_eq!(work.admit(&binding, &signed_out).unwrap_err(), BindError::SignedOut);
        let other_account = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("bob")));
        assert_eq!(work.admit(&binding, &other_account).unwrap_err(), BindError::AccountChanged);
        let mut agent = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        agent.agent = Some("claude".into());
        assert_eq!(work.admit(&binding, &context_of(&work, agent)).unwrap_err(), BindError::AgentChanged);
        let other_project = context_of(&work, identity(&other.root, &other.root, Some("main"), Some("alice")));
        assert_eq!(work.admit(&binding, &other_project).unwrap_err(), BindError::ProjectChanged);
        let other_copy = context_of(&work, identity(&fixture.root, &fixture.root, Some("work/alternate"), Some("alice")));
        assert_eq!(work.admit(&binding, &other_copy).unwrap_err(), BindError::CopyChanged);
        let mut off = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        off.enabled = false;
        assert_eq!(work.admit(&binding, &context_of(&work, off)).unwrap_err(), BindError::TicketsOff);

        // Same identity fields, one generation later: a change and return is still stale.
        let same = identity(&fixture.root, &fixture.root, Some("main"), Some("alice"));
        let returned = WindowContext::new(work.window, work.generation + 1, same.clone());
        assert_eq!(work.admit(&binding, &returned).unwrap_err(), BindError::ContextChanged);
        // A fresh window with the same account, project and copy is a different window.
        let restarted = WindowContext::new(work.window + 1, work.generation, same);
        assert_eq!(work.admit(&binding, &restarted).unwrap_err(), BindError::WrongWindow);

        work.end(&binding).unwrap();
        assert_eq!(work.admit(&binding, &live).unwrap_err(), BindError::GoalEnded);
        assert_eq!(work.bind(live, "".into()).unwrap_err(), BindError::InvalidGoal);
    }

    #[test]
    fn window_work_rebinds_only_the_active_copy() {
        let fixture = project("rebind");
        let (_worktree, copy) = contribution_copy(&fixture, "rebind");
        let mut work = WindowWork::default();
        let live = context_of(&work, identity(&fixture.root, &fixture.root, Some("main"), Some("alice")));
        let binding = work.bind(live, "g01".into()).unwrap();
        let rebound = work.rebind_to_copy(&binding, copy.clone()).unwrap();
        assert_eq!(rebound.goal(), "g01");
        assert_eq!(rebound.session(), binding.session());
        assert_eq!(rebound.project(), Some(fixture.root.as_path()), "a contribution copy keeps its project");
        assert_eq!(rebound.copy().unwrap().root(), copy.root());

        let after = context_of(&work, identity(&fixture.root, copy.root(), copy.branch(), Some("alice")));
        assert!(work.admit(&rebound, &after).is_ok());
        assert_eq!(work.admit(&binding, &after).unwrap_err(), BindError::CopyChanged);

        let foreign = Binding { window: work.window + 1, ..binding.clone() };
        assert_eq!(work.rebind_to_copy(&foreign, copy.clone()).unwrap_err(), BindError::WrongWindow);
        let ended = Binding { session: binding.session() + 1, ..binding.clone() };
        assert_eq!(work.rebind_to_copy(&ended, copy.clone()).unwrap_err(), BindError::UnknownSession);
        let bad = ActiveCopy::confirmed(PathBuf::from("/no-such-project"), Some("main".into()));
        assert_eq!(work.rebind_to_copy(&rebound, bad).unwrap_err(), BindError::InvalidCopy);
    }
}
