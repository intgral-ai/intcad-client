//! Native execution of one Work Items operation in its admitting window.
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use intcad_project::{
    command::{self, RecordAccess},
    project::tickets::{Host, Person},
    work_items::{self, ContributionStarted, Delivery, Git, Item, WorkItems},
};
use serde_json::{Map, Value, json};
use solidcraft_engine::Session;

use super::{WorkLease, check_save_lease, rebind_opened_contribution};
use crate::{ControlRequest, SolveApp, control, execution_guard};

#[derive(Debug)]
pub struct WorkFields(Map<String, Value>);

// Keep the request parser and the native result discriminants on the same list. Read/write
// authority comes from the project's command table, independently of the allowed fields here.
macro_rules! work_actions {
    ($($kind:ident => $id:literal [$($field:literal),*]),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Kind { $($kind),+ }

        /// Operations admitted by the native window. Field construction is checked at intake.
        #[derive(Debug)]
        pub enum WorkAction { $($kind(WorkFields)),+ }

        impl Kind {
            fn from_command(command: &str) -> Option<Self> {
                match command.trim().to_ascii_lowercase().as_str() {
                    $(concat!("work_item.", $id) => Some(Self::$kind),)+
                    _ => None,
                }
            }

            fn command(self) -> &'static str {
                match self {
                    $(Self::$kind => concat!("work_item.", $id),)+
                }
            }

            fn parse(self, input: &Value) -> Result<WorkAction, WorkFailure> {
                match self {
                    $(Self::$kind => fields(input, &[$($field),*]).map(WorkAction::$kind),)+
                }
            }
        }

        impl WorkAction {
            fn kind(&self) -> Kind {
                match self {
                    $(Self::$kind(_) => Kind::$kind,)+
                }
            }

            fn into_fields(self) -> Map<String, Value> {
                match self {
                    $(Self::$kind(WorkFields(fields)) => fields,)+
                }
            }
        }
    }
}

work_actions! {
    List => "list" [],
    Inspect => "inspect" ["id"],
    History => "history" ["item"],
    Gate => "gate" [],
    OpenDecisions => "open_decisions" [],
    Create => "create" ["kind", "title", "key", "description", "links", "requirement", "decision"],
    Comment => "comment" ["id", "text", "action"],
    Edit => "edit" ["id", "title", "description", "links", "requirement", "decision", "seen", "why"],
    LinkRequirement => "link_requirement" ["requirement", "seen"],
    OpenDecision => "open_decision" ["title", "description", "resolves", "alternatives"],
    Check => "check" ["item", "inputs", "paths", "revision", "requirements", "result", "measured", "uncovered", "action"],
    Integrate => "integrate" ["item"],
    IntegratePublish => "integrate_publish" [],
    IntegrateCancel => "integrate_cancel" [],
    CloseGoal => "close_goal" [],
    DeliverGoal => "deliver_goal" [],
    Save => "save" [],
    StartContribution => "start_contribution" ["item"],
}

fn fields(input: &Value, allowed: &[&str]) -> Result<WorkFields, WorkFailure> {
    match input {
        Value::Null => Ok(WorkFields(Map::new())),
        Value::Object(params) if params.keys().all(|field| allowed.contains(&field.as_str())) => {
            Ok(WorkFields(params.clone()))
        }
        _ => Err(WorkFailure::new(Reason::Invalid)),
    }
}

impl WorkAction {
    fn parse(command: &str, input: &Value) -> Result<Self, WorkFailure> {
        Kind::from_command(command)
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
            .parse(input)
    }

    fn writes(&self) -> bool {
        command::record_write(self.kind().command()).is_some()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Unavailable,
    Invalid,
    Changed,
    Busy,
    Incomplete,
    NoReview,
    NeedsDecision,
    Dirty,
    Unverified,
}

#[derive(Debug)]
pub struct WorkFailure {
    pub reason: Reason,
    pub requests: Vec<String>,
}

impl WorkFailure {
    fn new(reason: Reason) -> Self {
        Self {
            reason,
            requests: Vec::new(),
        }
    }

    fn response(self, app: &SolveApp) -> Value {
        let (code, message) = match self.reason {
            Reason::Unavailable => ("WORK_NOT_AVAILABLE", "ui.window_work_action_unavailable"),
            Reason::Invalid => ("INVALID_REQUEST", "ui.window_work_action_invalid"),
            Reason::Changed => ("WORK_CHANGED", "ui.window_work_action_changed"),
            Reason::Busy => ("WORK_BUSY", "ui.window_work_action_busy"),
            Reason::Incomplete => ("INCOMPLETE_PROJECT", "ui.window_work_action_incomplete"),
            Reason::NoReview => ("REVIEW_REQUIRED", "ui.window_work_action_review_required"),
            Reason::NeedsDecision => (
                "DECISION_REQUIRED",
                "ui.window_work_action_decision_required",
            ),
            Reason::Dirty => ("SAVE_OR_DISCARD", "ui.window_work_action_save_or_discard"),
            Reason::Unverified => ("RESULT_UNVERIFIED", "ui.window_work_action_unverified"),
        };
        let message =
            crate::i18n::Locale::for_language(&app.preferences.language).format(message, &[]);
        json!({"ok":false, "error":message, "errorDetails":{"code":code,"message":message}, "requests":self.requests})
    }
}

#[derive(Clone, PartialEq, Eq)]
struct Review {
    item: String,
    id: String,
    target: String,
    expected: String,
}

#[derive(Default)]
pub(crate) struct State {
    #[cfg(feature = "test-support")]
    ready: bool,
    worker: Option<Worker>,
    review: Option<(WorkLease, Review)>,
    integration: Option<(WorkLease, String)>,
}

struct Worker {
    lease: WorkLease,
    checkout: crate::tickets::WorkItemsRootKey,
    account: crate::tickets::AccountEpoch,
    document: solidcraft_engine::DocumentStamp,
    turn: Option<Arc<AtomicBool>>,
    writes: bool,
    kind: Kind,
    delivery: Option<crate::tickets::WindowDeliveryNotice>,
    result: mpsc::Receiver<Result<Outcome, WorkFailure>>,
    reply: Option<control::WindowWorkCompletion>,
}

enum Outcome {
    Command(Value),
    Reviewed(Value, Review),
    Integration(Value, String),
    Contribution(ContributionStarted, Session),
    Delivered(Delivery),
}

pub(crate) fn ready(app: &SolveApp) -> bool {
    #[cfg(feature = "test-support")]
    {
        app.work_items_session.dispatch.ready
    }
    #[cfg(not(feature = "test-support"))]
    {
        let _ = app;
        false
    }
}

#[cfg(feature = "test-support")]
pub(crate) fn test_ready(app: &mut SolveApp) {
    app.work_items_session.dispatch.ready = true;
}

pub(crate) fn recognized(command: &str) -> Option<bool> {
    Kind::from_command(command)?;
    Some(command::record_access(command)?.1 == RecordAccess::Write)
}

/// Capture the lease before an approval can outlive the context that displayed it.
pub(crate) struct Pending {
    lease: WorkLease,
    document: solidcraft_engine::DocumentStamp,
    pin: SelectionPin,
}

#[derive(PartialEq, Eq)]
enum SelectionPin {
    None,
    Review(Option<Review>),
    Integration(Option<String>),
}

fn selection_pin(app: &SolveApp, lease: &WorkLease, kind: Kind) -> SelectionPin {
    let state = &app.work_items_session.dispatch;
    match kind {
        Kind::CloseGoal | Kind::DeliverGoal | Kind::IntegratePublish => SelectionPin::Review(
            state
                .review
                .as_ref()
                .filter(|(owner, _)| owner == lease)
                .map(|(_, review)| review.clone()),
        ),
        Kind::IntegrateCancel => SelectionPin::Integration(
            state
                .integration
                .as_ref()
                .filter(|(owner, _)| owner == lease)
                .map(|(_, id)| id.clone()),
        ),
        _ => SelectionPin::None,
    }
}

pub(crate) fn capture(app: &mut SolveApp, params: &Value) -> Result<Pending, WorkFailure> {
    let binding = app
        .work_items_session
        .active
        .clone()
        .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?;
    let lease = super::admit(app, &binding).map_err(|_| WorkFailure::new(Reason::Changed))?;
    let kind = control::execute_command(params)
        .and_then(Kind::from_command)
        .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?;
    Ok(Pending {
        pin: selection_pin(app, &lease, kind),
        lease,
        document: app.session.document_stamp(),
    })
}

pub(crate) fn submit(app: &mut SolveApp, mut req: ControlRequest) {
    if let Err(error) = execution_guard::admit(app, &mut req) {
        refuse_guard(app, &mut req, error);
        return;
    }
    let Some(captured) = req.window_work.take() else {
        return;
    };
    let action = WorkAction::parse(
        control::execute_command(&req.params).unwrap_or_default(),
        req.params.get("params").unwrap_or(&Value::Null),
    );
    let (lease, action) = match captured.and_then(|pending| {
        let action = action?;
        if app.quit_requested || app.docs.quitting.is_some() {
            return Err(WorkFailure::new(Reason::Busy));
        }
        if pending.document != app.session.document_stamp()
            || pending.pin != selection_pin(app, &pending.lease, action.kind())
        {
            return Err(WorkFailure::new(Reason::Changed));
        }
        Ok((pending.lease, action))
    }) {
        Ok(parts) => parts,
        Err(error) => {
            control::release_unstarted(app, &mut req);
            let _ = req.reply.send(error.response(app));
            return;
        }
    };
    if action.kind() == Kind::Save {
        req.params = json!({"command":"file.save","params":{}});
        control::start_work_save(app, req, lease);
        return;
    }
    let turn = req.chat_turn.clone();
    let Some(reply) = control::admit_window_work(app, req) else {
        return;
    };
    match start_with_effect(app, lease, action, Some(reply.started_flag())) {
        Ok(()) => {
            let worker = app
                .work_items_session
                .dispatch
                .worker
                .as_mut()
                .expect("project worker just started");
            worker.turn = turn;
            worker.reply = Some(reply);
        }
        Err(error) => reply.finish(app, error.response(app), false),
    }
}

pub(crate) fn refuse_guard(
    app: &mut SolveApp,
    req: &mut ControlRequest,
    error: execution_guard::GuardRefusal,
) {
    control::release_unstarted_with(app, req, error.release_code());
    if matches!(error, execution_guard::GuardRefusal::SignInRequired { .. }) {
        crate::agent_chat::record_sign_in_notice(app);
    }
    let _ = req.reply.send(execution_guard::refusal_json(&error));
}

pub fn start(app: &mut SolveApp, lease: WorkLease, action: WorkAction) -> Result<(), WorkFailure> {
    start_with_effect(app, lease, action, None)
}

fn start_with_effect(
    app: &mut SolveApp,
    lease: WorkLease,
    action: WorkAction,
    started: Option<Arc<AtomicBool>>,
) -> Result<(), WorkFailure> {
    if !ready(app) {
        return Err(WorkFailure::new(Reason::Unavailable));
    }
    if app.quit_requested || app.docs.quitting.is_some() {
        return Err(WorkFailure::new(Reason::Busy));
    }
    check_save_lease(app, &lease).map_err(|_| WorkFailure::new(Reason::Changed))?;
    if !lease.actor().is_agent() {
        return Err(WorkFailure::new(Reason::Unavailable));
    }
    if app.work_items_session.dispatch.worker.is_some()
        || (action.writes() && crate::tickets::window_work_wait(app))
    {
        return Err(WorkFailure::new(Reason::Busy));
    }
    let review = app
        .work_items_session
        .dispatch
        .review
        .as_ref()
        .filter(|(owner, _)| owner == &lease)
        .map(|(_, review)| review.clone());
    let integration = app
        .work_items_session
        .dispatch
        .integration
        .as_ref()
        .filter(|(owner, _)| owner == &lease)
        .map(|(_, integration)| integration.clone());
    let delivery = if action.kind() == Kind::DeliverGoal {
        let review = review
            .as_ref()
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))?;
        if let Some(error) =
            crate::tickets::session_update_blocker_error(app, lease.project(), &review.target)
        {
            use work_items::RefusalReason;
            let reason = match error.refusal() {
                Some(RefusalReason::SaveOrDiscardChanges | RefusalReason::FinishEditing) => {
                    Reason::Dirty
                }
                Some(RefusalReason::WaitForSave) => Reason::Busy,
                _ => Reason::Incomplete,
            };
            return Err(WorkFailure::new(reason));
        }
        Some(crate::tickets::WindowDeliveryNotice::new(
            app,
            lease.goal(),
            &review.target,
        ))
    } else {
        None
    };
    let writer = if action.writes() {
        Some(
            app.account
                .record_writer()
                .ok_or_else(|| WorkFailure::new(Reason::Changed))?,
        )
    } else {
        None
    };
    let owner = lease.clone();
    let checkout = crate::tickets::WorkItemsRootKey::new(lease.project());
    let copy = crate::tickets::WorkItemsRootKey::new(lease.copy());
    if !checkout.verifies_opened(lease.project()) || !copy.verifies_opened(lease.copy()) {
        return Err(WorkFailure::new(Reason::Incomplete));
    }
    let worker_checkout = checkout.clone();
    let account = crate::tickets::work_items_account_epoch(app);
    let document = app.session.document_stamp();
    let (send, result) = mpsc::channel();
    let (writes, kind) = (action.writes(), action.kind());
    std::thread::Builder::new()
        .name("window-work".into())
        .spawn(move || {
            let answer = execute(
                owner,
                action,
                review,
                integration,
                writer,
                worker_checkout,
                copy,
                started,
            );
            let _ = send.send(answer);
        })
        .map_err(|_| WorkFailure::new(Reason::Unavailable))?;
    let state = &mut app.work_items_session.dispatch;
    if kind == Kind::Integrate {
        state.review = None;
    }
    state.worker = Some(Worker {
        lease,
        checkout,
        account,
        document,
        turn: None,
        writes,
        kind,
        delivery,
        result,
        reply: None,
    });
    Ok(())
}

pub(crate) fn writing_checkout(app: &SolveApp) -> Option<&crate::tickets::WorkItemsRootKey> {
    let worker = app.work_items_session.dispatch.worker.as_ref()?;
    worker.writes.then_some(&worker.checkout)
}

fn read_failure<T>(_: T) -> WorkFailure {
    WorkFailure::new(Reason::Incomplete)
}

fn execute(
    lease: WorkLease,
    action: WorkAction,
    review: Option<Review>,
    integration: Option<String>,
    writer: Option<crate::account::RecordWriter>,
    checkout: crate::tickets::WorkItemsRootKey,
    copy: crate::tickets::WorkItemsRootKey,
    started: Option<Arc<AtomicBool>>,
) -> Result<Outcome, WorkFailure> {
    let root = lease.project();
    if intcad_project::project::Project::locate(root).as_deref() != Some(root) {
        return Err(WorkFailure::new(Reason::Changed));
    }
    command::require_local_record_objects(root).map_err(read_failure)?;
    let git = Git::open_bounded(root, Instant::now() + Duration::from_secs(60), 2048)
        .map_err(read_failure)?;
    let store = WorkItems::open_evidence_read(root).map_err(read_failure)?;
    let goal = lease.goal();
    let load_item = |id: &str| -> Result<Item, WorkFailure> {
        work_items::format::safe_id(id).map_err(|_| WorkFailure::new(Reason::Invalid))?;
        store
            .load_at(id, &WorkItems::task_ref_for(id))
            .map_err(read_failure)
    };
    let goal_item = load_item(goal)?;
    if goal_item.kind != "goal" {
        return Err(WorkFailure::new(Reason::Changed));
    }
    let goal_destination = || {
        work_items::kinds::goal(&work_items::format::item_bytes(&goal_item).map_err(read_failure)?)
            .map_err(read_failure)?
            .delivery_target
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))
    };
    let scoped_item = |id: &str| -> Result<Item, WorkFailure> {
        let item = load_item(id)?;
        if id == goal
            || item
                .links
                .iter()
                .any(|link| link.rel == "parent" && link.id == goal)
        {
            Ok(item)
        } else {
            Err(WorkFailure::new(Reason::Invalid))
        }
    };
    let writes = action.writes();
    let check_writer = || {
        if !checkout.verifies_opened(root)
            || !copy.verifies_opened(lease.copy())
            || !lease
                .branch()
                .is_some_and(|branch| super::save_branch_matches(lease.copy(), branch))
            || writer.as_ref().is_some_and(|writer| !writer.may_start())
        {
            Err(WorkFailure::new(Reason::Changed))
        } else {
            if writes && let Some(started) = &started {
                started.store(true, Ordering::Release);
            }
            Ok(())
        }
    };
    let host = Host {
        enabled: true,
        account: Some(Person {
            account: lease.actor().account.clone(),
            name: String::new(),
        }),
        agent: lease.actor().agent.clone(),
        limit: Default::default(),
    };
    let mut session = Session::default();
    session.path = Some(
        root.to_str()
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
            .to_owned(),
    );
    let kind = action.kind();
    let command = kind.command();
    let mut params = action.into_fields();
    let mut reviewed_item = None;
    let need_review = || {
        review
            .as_ref()
            .ok_or_else(|| WorkFailure::new(Reason::NoReview))
    };
    match kind {
        Kind::Gate => {
            params.insert("goal".into(), json!(goal));
            if let Some(review) = review.as_ref().filter(|review| review.item == goal) {
                params.insert("review".into(), json!(review.id));
            }
        }
        Kind::OpenDecisions => {
            params.insert("ids".into(), json!([goal]));
        }
        Kind::History => {
            params.entry("item").or_insert_with(|| json!(goal));
            params.insert("ref".into(), json!(goal_destination()?));
        }
        Kind::LinkRequirement => {
            params.insert("goal".into(), json!(goal));
        }
        Kind::Integrate | Kind::StartContribution => {
            let id = match params.get("item") {
                None => goal,
                Some(item) => item
                    .as_str()
                    .ok_or_else(|| WorkFailure::new(Reason::Invalid))?,
            };
            let item = scoped_item(id)?;
            if kind == Kind::StartContribution {
                let label = lease
                    .actor()
                    .agent
                    .as_deref()
                    .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?;
                let plan = work_items::contribution::plan_contribution(&git, id, label, None)
                    .map_err(read_failure)?;
                check_writer()?;
                let started =
                    work_items::contribution::start_contribution(&git, lease.actor(), &plan)
                        .map_err(|_| WorkFailure::new(Reason::Unverified))?;
                let design = std::fs::read(&started.design).map_err(read_failure)?;
                let doc = solidcraft_engine::io::read_design(&design).map_err(read_failure)?;
                let mut design_session = Session::default();
                design_session.doc = std::sync::Arc::new(doc);
                design_session.path = started.design.to_str().map(str::to_owned);
                design_session.mark_saved();
                return Ok(Outcome::Contribution(started, design_session));
            }
            let task_ref = WorkItems::task_ref_for(id);
            let branch = lease.branch().map(|name| format!("refs/heads/{name}"));
            let contribution = branch
                .as_deref()
                .filter(|name| name.starts_with(&format!("refs/heads/work/{id}/")));
            let (source, target, review_item) = if let Some(branch) = contribution {
                let work = git.resolve(branch).map_err(read_failure)?;
                let task = git.resolve(&task_ref).map_err(read_failure)?;
                if git
                    .text(&["merge-base", &work, &task])
                    .map_err(read_failure)?
                    != work
                {
                    (branch.to_owned(), task_ref, id)
                } else if item.kind == "goal" {
                    (task_ref, goal_destination()?, id)
                } else {
                    (task_ref, WorkItems::task_ref_for(goal), goal)
                }
            } else if item.kind == "goal" {
                (task_ref, goal_destination()?, id)
            } else {
                (task_ref, WorkItems::task_ref_for(goal), goal)
            };
            reviewed_item = Some(review_item.to_string());
            params = Map::from_iter([
                ("source".into(), json!(source)),
                ("target".into(), json!(target)),
                ("item".into(), json!(review_item)),
            ]);
        }
        Kind::IntegrateCancel => {
            params.insert(
                "integrationId".into(),
                json!(integration.ok_or_else(|| WorkFailure::new(Reason::NoReview))?),
            );
        }
        Kind::CloseGoal | Kind::DeliverGoal | Kind::IntegratePublish => {
            let review = need_review()?;
            if kind == Kind::IntegratePublish {
                if review.target != WorkItems::task_ref_for(&review.item) {
                    return Err(WorkFailure::new(Reason::NoReview));
                }
                params.insert("item".into(), json!(review.item));
            } else {
                if review.item != goal || review.target != goal_destination()? {
                    return Err(WorkFailure::new(Reason::NoReview));
                }
                let gate = command::execute_window_record_read(
                    &mut session,
                    &host,
                    "work_item.gate",
                    &json!({"goal":goal,"review":review.id}),
                )
                .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
                .map_err(read_failure)?;
                check_complete(Kind::Gate, &gate)?;
                if gate["current"] != true {
                    return Err(WorkFailure::new(Reason::Changed));
                }
                if gate["satisfied"] != true {
                    let requests = gate["openDecisions"]
                        .as_array()
                        .ok_or_else(|| WorkFailure::new(Reason::Incomplete))?
                        .iter()
                        .map(|id| {
                            id.as_str()
                                .map(str::to_owned)
                                .ok_or_else(|| WorkFailure::new(Reason::Incomplete))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    return Err(WorkFailure {
                        reason: Reason::NeedsDecision,
                        requests,
                    });
                }
                params.insert("goal".into(), json!(goal));
            }
            params.insert("review".into(), json!(review.id));
            if kind != Kind::CloseGoal {
                params.insert("expectedTarget".into(), json!(review.expected));
            }
        }
        Kind::Save => return Err(WorkFailure::new(Reason::Unavailable)),
        _ => {}
    }
    check_writer()?;
    let params = Value::Object(params);
    if kind == Kind::DeliverGoal {
        return command::execute_native_goal_delivery(&session, &host, &params)
            .map(Outcome::Delivered)
            .map_err(|_| WorkFailure::new(Reason::Unverified));
    }
    let value = if kind == Kind::Create {
        command::execute_window_create(&session, &host, &params, goal)
    } else if writes {
        command::execute(&mut session, &host, command, &params)
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
    } else {
        command::execute_window_record_read(&mut session, &host, command, &params)
            .ok_or_else(|| WorkFailure::new(Reason::Unavailable))?
    }
    .map_err(|_| {
        WorkFailure::new(if writes {
            Reason::Unverified
        } else {
            Reason::Incomplete
        })
    })?;
    check_complete(kind, &value)?;
    if let Some(item) = reviewed_item {
        if let Some(id) = value["integrationId"].as_str() {
            return Ok(Outcome::Integration(
                json!({"needsDecision":true}),
                id.to_owned(),
            ));
        }
        let pin = |key: &str| {
            value[key]
                .as_str()
                .map(str::to_owned)
                .ok_or_else(|| WorkFailure::new(Reason::Incomplete))
        };
        let review = Review {
            item,
            id: pin("review")?,
            target: pin("target")?,
            expected: pin("expectedTarget")?,
        };
        return Ok(Outcome::Reviewed(json!({"review":review.id}), review));
    }
    Ok(Outcome::Command(value))
}

fn check_complete(kind: Kind, value: &Value) -> Result<(), WorkFailure> {
    let rows = |key: &str| {
        value[key]
            .as_array()
            .ok_or_else(|| WorkFailure::new(Reason::Incomplete))
    };
    let incomplete = match kind {
        Kind::List => rows("items")?
            .iter()
            .any(|row| !row["errors"].as_array().is_some_and(Vec::is_empty)),
        Kind::Inspect => {
            !value["malformed"].is_null() || rows("tips")?.iter().any(|row| !row["error"].is_null())
        }
        Kind::History => {
            rows("receipts")?;
            false
        }
        Kind::OpenDecisions => rows("decisions")?.iter().any(|row| !row["error"].is_null()),
        Kind::Gate => {
            !value["current"].is_boolean()
                || !value["satisfied"].is_boolean()
                || !rows("unreadableItems")?.is_empty()
                || rows("requirements")?
                    .iter()
                    .any(|row| row["verdict"] == "malformed")
        }
        _ => false,
    };
    if incomplete {
        Err(WorkFailure::new(Reason::Incomplete))
    } else {
        Ok(())
    }
}

pub(crate) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    let Some(worker) = app.work_items_session.dispatch.worker.as_ref() else {
        return;
    };
    let result = match worker.result.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        Err(mpsc::TryRecvError::Disconnected) => Err(WorkFailure::new(Reason::Unverified)),
    };
    let worker = app
        .work_items_session
        .dispatch
        .worker
        .take()
        .expect("observed worker");
    let current = check_save_lease(app, &worker.lease).is_ok()
        && app.session.document_stamp() == worker.document;
    let effect =
        worker.writes && !matches!(&result, Err(error) if error.reason != Reason::Unverified);
    let delivered = matches!(&result, Ok(Outcome::Delivered(_)));
    let result = match result {
        Ok(Outcome::Delivered(delivery)) => {
            crate::tickets::finish_window_delivery(
                app,
                worker.checkout.clone(),
                worker.account,
                delivery,
                worker.delivery,
            );
            Ok(json!({}))
        }
        Ok(Outcome::Command(value)) => Ok(chat_result(worker.kind, value)),
        Ok(Outcome::Reviewed(value, review)) if current => {
            app.work_items_session.dispatch.review = Some((worker.lease.clone(), review));
            app.work_items_session.dispatch.integration = None;
            Ok(value)
        }
        Ok(Outcome::Integration(value, id)) if current => {
            app.work_items_session.dispatch.integration = Some((worker.lease.clone(), id));
            app.work_items_session.dispatch.review = None;
            Ok(value)
        }
        Ok(Outcome::Contribution(started, session)) if current => {
            crate::agent_chat::with_tool_request(app, worker.turn.as_ref(), |app| {
                crate::documents::open_tab(app, session)
            })
            .map_err(|_| WorkFailure::new(Reason::Unavailable))
            .and_then(|()| {
                rebind_opened_contribution(app, &worker.lease, &started)
                    .map_err(|_| WorkFailure::new(Reason::Changed))
            })
            .map(|()| json!({}))
        }
        Ok(_) => Err(WorkFailure::new(Reason::Changed)),
        Err(error) => Err(error),
    };
    if worker.writes && !delivered {
        crate::tickets::finish_window_write(app, worker.checkout, worker.account, effect);
    }
    if let Some(reply) = worker.reply {
        let value = match result {
            Ok(mut value) => {
                value["ok"] = json!(true);
                value
            }
            Err(error) => error.response(app),
        };
        reply.finish(app, value, effect);
    }
    ctx.request_repaint();
}

fn chat_result(kind: Kind, value: Value) -> Value {
    let item = |item: &Value| {
        let links: Vec<_> = item["links"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|link| json!({"rel":link["rel"], "id":link["id"]}))
            .collect();
        json!({"id":item["id"],"title":item["title"],"kind":item["kind"],"links":links})
    };
    let items = |key: &str| {
        value[key].as_array().map(|items| {
            items
                .iter()
                .map(|row| item(row.get("item").unwrap_or(row)))
                .collect::<Vec<_>>()
        })
    };
    match kind {
        Kind::Create | Kind::Edit | Kind::OpenDecision => {
            json!({"item":item(&value["item"]), "version": value["commit"]})
        }
        Kind::Inspect => {
            let reference = value["item"]["id"].as_str().map(WorkItems::task_ref_for);
            let tip = value["tips"].as_array().and_then(|tips| {
                tips.iter().find(|row| {
                    row["ref"]
                        .as_str()
                        .is_some_and(|name| Some(name) == reference.as_deref())
                })
            });
            json!({"item":item(&value["item"]), "version":tip.map(|tip| &tip["tip"])})
        }
        Kind::List => json!({"items":items("items")}),
        Kind::OpenDecisions => json!({"decisions":items("decisions")}),
        Kind::Gate => {
            let requirements: Vec<_> = value["requirements"].as_array().into_iter().flatten().map(|row|
                json!({"id":row["id"], "verdict":row["verdict"], "decision":row["decision"]})
            ).collect();
            json!({"current":value["current"], "satisfied":value["satisfied"], "openDecisions":value["openDecisions"], "requirements":requirements})
        }
        Kind::History => json!({"receipts":value["receipts"].as_array().map(Vec::len)}),
        _ => json!({"recorded":value["recorded"]}),
    }
}
