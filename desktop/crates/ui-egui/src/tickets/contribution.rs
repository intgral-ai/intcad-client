//! T5: start a contribution copy from Tickets without the Git CLI.
//!
//! The page names an item, a label and a folder; the native owner validates the displayed task
//! tip and signs in, a worker plans and writes, and only a completion observed on the live
//! checkout and account is shown. The result's design path is the only path this module opens.

use std::{
    collections::BTreeSet,
    sync::mpsc,
    thread,
    time::Duration,
};

use intcad_project::work_items::contribution::{
    ContributionPlan, ContributionPlanCompletion, ContributionStartCompletion,
    ContributionStarted,
};
use intcad_project::work_items::panel::{ContributionPlanOutcome, ContributionStartOutcome};
use intcad_project::work_items::{PageError, RefusalReason};
use serde::Serialize;
use serde_json::Value;

use super::{SolveApp, pass_host, root, tickets};
use super::work_items_record::{AccountEpoch, RootKey};

const MAX_REQUESTS_PER_GENERATION: usize = 512;

#[derive(Default)]
pub(super) struct State {
    #[cfg(feature = "test-support")]
    pub(super) test_start_gate: Option<mpsc::Receiver<()>>,
    epoch: u64,
    ready: bool,
    visible: bool,
    live: Option<Live>,
    worker: Option<Worker>,
    accepted: BTreeSet<String>,
    plan: Option<PlanReply>,
    started: Option<StartReply>,
    /// Why the last Open request could not launch the window; the page shows it beside the form.
    open_error: Option<PageError>,
}

#[derive(Clone, PartialEq, Eq)]
struct Live {
    context: String,
    design: Option<String>,
    actor: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Plan,
    Start,
}

struct Request {
    context: String,
    item: String,
    request: String,
    kind: Kind,
}

enum Completion {
    Plan(ContributionPlanCompletion),
    Start(ContributionStartCompletion),
    WriterRevoked,
}

struct Worker {
    thread: thread::JoinHandle<()>,
    result: mpsc::Receiver<Completion>,
    epoch: u64,
    request: Request,
    write: Option<(RootKey, AccountEpoch)>,
}

/// The plan the page is waiting for, or the last one it may show.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum PlanReply {
    Pending { request: String, item: String },
    Ready { request: String, item: String, plan: ContributionPlan },
    Stale { request: String, item: String },
    Refused { request: String, item: String, error: PageError, identity: bool },
}

/// The start result the page may show. Only a Started receipt can be opened.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum StartReply {
    Pending { request: String, item: String },
    Started {
        request: String,
        item: String,
        #[serde(flatten)]
        started: ContributionStarted,
    },
    Stale { request: String, item: String },
    Refused { request: String, item: String, error: PageError, identity: bool },
}

impl State {
    pub(super) fn page(&self) -> Option<String> {
        self.ready.then(|| self.epoch.to_string())
    }

    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }

    pub(super) fn completion_ready(&self) -> bool {
        self.worker.as_ref().is_some_and(|worker| worker.thread.is_finished())
    }

    pub(super) fn plan(&self) -> Option<&PlanReply> {
        self.plan.as_ref()
    }

    pub(super) fn started(&self) -> Option<&StartReply> {
        self.started.as_ref()
    }

    pub(super) fn open_error(&self) -> Option<&PageError> {
        self.open_error.as_ref()
    }
}

pub(super) fn visible(app: &SolveApp) -> bool {
    app.tickets.web_host == Some(true)
        && crate::right_rail::open(app) == Some(crate::right_rail::Item::Tickets)
}

fn closing(app: &SolveApp, ctx: &egui::Context) -> bool {
    app.quit_requested || app.docs.quitting.is_some() || ctx.input(|input| input.viewport().close_requested())
}

pub(super) fn invalidate(state: &mut super::State) {
    let context = state.work_items.context();
    state.work_items.cancel_contribution(&context);
    let contribution = &mut state.work_items_contribution;
    // A running worker is not detached: it stays busy until it finishes, but its completion
    // belongs to the revoked page/account and is discarded by the epoch check.
    if contribution.worker.is_some() {
        contribution.epoch = contribution.epoch.checked_add(1).expect("Tickets page generations exhausted");
    }
    contribution.plan = None;
    contribution.started = None;
    contribution.open_error = None;
    contribution.accepted.clear();
}

pub(super) fn reset(state: &mut super::State, ready: bool) {
    invalidate(state);
    state.work_items_contribution.ready = ready;
}

pub(super) fn visibility(app: &mut SolveApp, shown: bool) {
    // Hiding is not revocation: a plan or a running start keeps its result so Open is available
    // after re-show. An account or checkout change (observe/account_changed) revokes it.
    app.tickets.work_items_contribution.visible = shown;
}

pub(super) fn account_changed(state: &mut super::State) {
    invalidate(state);
}

pub(super) fn quit_intent(state: &mut super::State) {
    invalidate(state);
}

pub(super) fn after_refresh(state: &mut super::State) {
    // A plan names the task tip the person saw. Refresh revokes it — including a request the
    // page still waits on — while a started result keeps its exact branch and design until the
    // checkout changes.
    let context = state.work_items.context();
    state.work_items.cancel_contribution_plan(&context);
    state.work_items_contribution.plan = None;
    state.work_items_contribution.open_error = None;
}

pub(super) fn observe(app: &mut SolveApp) {
    let checkout = root(app);
    app.tickets.work_items.observe(checkout.as_deref());
    let actor = if app.account.is_installed() {
        pass_host(app);
        app.tickets.host.account.as_ref()
            .filter(|_| app.tickets.host.enabled)
            .map(|person| person.account.clone())
    } else {
        None
    };
    let live = Live {
        context: app.tickets.work_items.context(),
        design: app.session.path.clone(),
        actor,
    };
    let previous = app.tickets.work_items_contribution.live.clone();
    if previous.as_ref() != Some(&live) {
        invalidate(&mut app.tickets);
        app.tickets.work_items_contribution.live = Some(live);
    }
}

fn live_host(state: &super::State) -> tickets::Host {
    if state.work_items_contribution.live.as_ref().is_some_and(|live| live.actor.is_some()) {
        state.host.clone()
    } else {
        tickets::Host::default()
    }
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context, frame_settled: bool) {
    let shown = visible(app) && !closing(app, ctx);
    if shown || app.tickets.work_items_contribution.busy() {
        observe(app);
    }
    let contribution = &mut app.tickets.work_items_contribution;
    let Some(worker) = &contribution.worker else { return };
    if !worker.thread.is_finished() {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    if !shown {
        // `poll_hidden` takes the finished worker while the page is hidden, keeping a started
        // result for the re-shown page instead of detaching the thread here.
        return;
    }
    if !frame_settled {
        ctx.request_repaint();
        return;
    }
    let worker = contribution.worker.take().expect("observed contribution worker");
    complete(app, worker);
    ctx.request_repaint();
}

/// Reap a finished worker when Tickets is hidden, without detaching it early: a plan or start
/// completion is imported while its page generation and checkout are still current, so a
/// started copy's Open button is there when the page is shown again. A revoked result is dropped.
pub(super) fn poll_hidden(app: &mut SolveApp) {
    let worker = {
        let contribution = &mut app.tickets.work_items_contribution;
        let Some(worker) = &contribution.worker else { return };
        if !worker.thread.is_finished() {
            return;
        }
        contribution.worker.take().expect("observed contribution worker")
    };
    complete(app, worker);
    app.tickets.work_items_contribution.open_error = None;
}

fn complete(app: &mut SolveApp, worker: Worker) {
    let result = worker.result.try_recv();
    if matches!(result, Ok(Completion::WriterRevoked)) {
        let same_checkout = worker.write.as_ref().is_some_and(|(root, _)| {
            super::work_items_record::readable_checkout(app) == Some(root)
        });
        let state = &mut app.tickets;
        state.work_items.cancel_contribution(&worker.request.context);
        let contribution = &mut state.work_items_contribution;
        if contribution.ready && same_checkout && state.work_items.context() == worker.request.context
            && (worker.epoch == contribution.epoch || app.account.record_writer_account().is_none())
        {
            contribution.started = Some(StartReply::Refused {
                request: worker.request.request, item: worker.request.item,
                error: PageError::refused(RefusalReason::SignIn, "sign in to start a Work Item contribution"),
                identity: false,
            });
        }
        return;
    }
    if let Some((root, account)) = worker.write {
        use super::work_items_record::{WriteReport, write_finished};
        let reply = match &result {
            Ok(Completion::Start(completion)) => Ok(completion),
            Err(error) => Err(*error),
            Ok(_) => unreachable!("start worker returned an unexpected completion"),
        };
        write_finished(app, WriteReport::contribution(root, reply, account));
    }
    let state = &mut app.tickets;
    let current = state.work_items_contribution.ready
        && state.work_items_contribution.epoch == worker.epoch;
    if !current {
        state.work_items.cancel_contribution(&worker.request.context);
        return;
    }
    let Ok(completion) = result else {
        state.work_items.cancel_contribution(&worker.request.context);
        match worker.request.kind {
            Kind::Plan => state.work_items_contribution.plan = Some(PlanReply::Refused {
                request: worker.request.request,
                item: worker.request.item,
                error: PageError::incomplete("the contribution worker stopped"), identity: false,
            }),
            Kind::Start => state.work_items_contribution.started = Some(StartReply::Refused {
                request: worker.request.request,
                item: worker.request.item,
                error: PageError::incomplete("the contribution worker stopped"), identity: false,
            }),
        }
        return;
    };
    match completion {
        Completion::WriterRevoked => unreachable!("writer refusal was handled before write reporting"),
        Completion::Plan(completion) => {
            let request = worker.request.request;
            let item = worker.request.item;
            let plan = match state.work_items.complete_contribution_plan(completion) {
                ContributionPlanOutcome::Ready(plan) => PlanReply::Ready { request, item, plan },
                ContributionPlanOutcome::Stale => PlanReply::Stale { request, item },
                ContributionPlanOutcome::Refused { error, identity } => PlanReply::Refused { request, item, error, identity },
            };
            state.work_items_contribution.plan = Some(plan);
        }
        Completion::Start(completion) => {
            let item = worker.request.item;
            let started = match state.work_items.complete_contribution_start(completion) {
                ContributionStartOutcome::Started { request, started } => StartReply::Started { request, item, started },
                ContributionStartOutcome::Stale => StartReply::Stale { request: worker.request.request, item },
                ContributionStartOutcome::Refused { error, identity } => StartReply::Refused {
                    request: worker.request.request, item, error, identity,
                },
            };
            state.work_items_contribution.started = Some(started);
        }
    }
}

fn spawn(
    state: &mut super::State,
    request: Request,
    ctx: &egui::Context,
    run: impl FnOnce() -> Completion + Send + 'static,
    write: Option<(RootKey, AccountEpoch)>,
) {
    let (send, result) = mpsc::channel();
    let repaint = ctx.clone();
    let thread = thread::Builder::new().name("work-item-contribution".into()).spawn(move || {
        let _ = send.send(run());
        repaint.request_repaint();
    });
    let epoch = state.work_items_contribution.epoch;
    match thread {
        Ok(thread) => state.work_items_contribution.worker = Some(Worker { thread, result, epoch, request, write }),
        Err(_) => {
            state.work_items.cancel_contribution(&request.context);
            match request.kind {
                Kind::Plan => state.work_items_contribution.plan = Some(PlanReply::Refused {
                    request: request.request, item: request.item,
                    error: PageError::unknown("the contribution worker could not start"), identity: false,
                }),
                Kind::Start => state.work_items_contribution.started = Some(StartReply::Refused {
                    request: request.request, item: request.item,
                    error: PageError::unknown("the contribution worker could not start"), identity: false,
                }),
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Operation {
    Plan,
    Start,
    Open,
}

impl Operation {
    pub(super) fn from_wire(kind: &str) -> Option<Self> {
        Some(match kind {
            "ticket_work_items_contribution_plan" => Self::Plan,
            "ticket_work_items_contribution_start" => Self::Start,
            "ticket_work_items_contribution_open" => Self::Open,
            _ => return None,
        })
    }
}

pub(super) fn receive(
    app: &mut SolveApp,
    ctx: &egui::Context,
    operation: Operation,
    action: &Value,
) -> Result<(), String> {
    observe(app);
    let field = |key| action.get(key).and_then(Value::as_str).unwrap_or_default();
    let context = field("context");
    let item = field("item");
    let request = field("request");
    let reference = field("reference");
    let page = app.tickets.work_items_contribution.page();
    if !visible(app) || closing(app, ctx)
        || page.as_deref() != Some(field("page"))
        || app.tickets.work_items.context() != context
    {
        return Err("the Tickets view is no longer current".into());
    }
    let request_valid = !request.is_empty() && request.len() <= 128
        && intcad_project::work_items::format::safe_id(request).is_ok();
    if operation == Operation::Open {
        // A started receipt names a request; a listed row names its exact branch. Exactly one,
        // and the page never names a path.
        if request.is_empty() == reference.is_empty() {
            return Err("choose a contribution result or a listed copy to open".into());
        }
        if !request.is_empty() && !request_valid {
            return Err("invalid contribution request ID".into());
        }
    } else if !request_valid {
        return Err("invalid contribution request ID".into());
    }
    if operation != Operation::Open {
        if app.tickets.work_items_contribution.accepted.contains(request) {
            return Ok(());
        }
        // Refuse before recording a request: a refused request must not occupy the page's
        // accepted set (a retry with the same ID has to reach the page again).
        let busy = app.tickets.work_items_contribution.busy() || app.tickets.work_items_goal.busy()
            || app.tickets.work_items_snapshot.busy() || app.tickets.third_editor.is_some()
            || app.tickets.work_items.has_open_comparison() || app.tickets.work_items_history.is_some();
        if busy {
            let error = "another Tickets operation is running".to_string();
            refuse_reply(&mut app.tickets.work_items_contribution, operation, request, item, RefusalReason::WaitForOperation, &error);
            return Err(error);
        }
        if app.tickets.work_items_contribution.accepted.len() == MAX_REQUESTS_PER_GENERATION {
            let error = "Tickets contribution request limit reached; close and reopen Tickets".to_string();
            refuse_reply(&mut app.tickets.work_items_contribution, operation, request, item, RefusalReason::TryAgain, &error);
            return Err(error);
        }
        app.tickets.work_items_contribution.accepted.insert(request.to_string());
    }
    app.tickets.work_items_contribution.open_error = None;
    let host = live_host(&app.tickets);
    match operation {
        Operation::Plan => {
            let directory = action.get("directory").and_then(Value::as_str);
            let job = match app.tickets.work_items.begin_contribution_plan(
                &host, &context, &item, field("label"), directory, request,
            ) {
                Ok(job) => job,
                Err(error) => {
                    let message = error.details().to_string();
                    app.tickets.work_items_contribution.plan = Some(PlanReply::Refused {
                        request: request.into(), item: item.into(), error, identity: false,
                    });
                    return Err(message);
                }
            };
            app.tickets.work_items_contribution.plan = Some(PlanReply::Pending {
                request: request.into(), item: item.into(),
            });
            let request = Request {
                context: context.into(), item: item.into(), request: request.into(), kind: Kind::Plan,
            };
            spawn(&mut app.tickets, request, ctx, move || Completion::Plan(job.run()), None);
            Ok(())
        }
        Operation::Start => {
            let directory = field("directory");
            let tip = field("tip");
            let job = match app.tickets.work_items.begin_contribution_start(
                &host, &context, &item, field("label"), directory, tip, request,
            ) {
                Ok(job) => job,
                Err(error) => {
                    let message = error.details().to_string();
                    app.tickets.work_items_contribution.started = Some(StartReply::Refused {
                        request: request.into(), item: item.into(), error, identity: false,
                    });
                    return Err(message);
                }
            };
            app.tickets.work_items_contribution.started = Some(StartReply::Pending {
                request: request.into(), item: item.into(),
            });
            let request = Request {
                context: context.into(), item: item.into(), request: request.into(), kind: Kind::Start,
            };
            let checkout = super::work_items_record::readable_checkout(app).cloned()
                .ok_or("the project checkout could not be verified")?;
            let write = (checkout.clone(), super::work_items_record::account_epoch(app));
            let writer = app.account.record_writer();
            #[cfg(feature = "test-support")]
            let gate = app.tickets.work_items_contribution.test_start_gate.take();
            spawn(&mut app.tickets, request, ctx, move || {
                let admitted = std::cell::Cell::new(None);
                #[cfg(feature = "test-support")]
                let gate = std::cell::Cell::new(gate);
                let result = job.run_verified(|path| {
                    if !checkout.verifies_opened(path) {
                        return false;
                    }
                    // The first verification is just before the writer lock. The
                    // second keeps checking checkout identity without revoking admission.
                    if let Some(admitted) = admitted.get() {
                        return admitted;
                    }
                    #[cfg(feature = "test-support")]
                    if let Some(gate) = gate.take() { let _ = gate.recv(); }
                    let allowed = writer.as_ref().is_some_and(|writer| writer.may_start());
                    admitted.set(Some(allowed));
                    allowed
                });
                if admitted.get() == Some(false) { Completion::WriterRevoked } else { Completion::Start(result) }
            }, Some(write));
            Ok(())
        }
        Operation::Open => {
            let result = (|| -> Result<(), String> {
                let (design, directory) = if !request.is_empty() {
                    let started = app.tickets.work_items
                        .contribution_design(&context, &item, request)
                        .map_err(|error| error.to_string())?;
                    (started.design, started.directory)
                } else {
                    let copy = app.tickets.work_items
                        .contribution_copy(&context, &item, reference)
                        .map_err(|error| error.to_string())?;
                    (copy.design, copy.directory)
                };
                let launch = super::ContributionLaunch::from_environment(&design, &directory)?;
                match &app.services.launch_contribution {
                    Some(open) => open(&launch),
                    None => launch.spawn(),
                }
            })();
            if let Err(error) = &result {
                app.tickets.work_items_contribution.open_error = Some(PageError::unknown(error.clone()));
            }
            result
        }
    }
}

/// A busy or over-limit request still gets a page reply, so the form cannot wait forever.
fn refuse_reply(state: &mut State, operation: Operation, request: &str, item: &str, reason: RefusalReason, error: &str) {
    match operation {
        Operation::Plan => state.plan = Some(PlanReply::Refused {
            request: request.into(), item: item.into(), error: PageError::refused(reason, error), identity: false,
        }),
        Operation::Start => state.started = Some(StartReply::Refused {
            request: request.into(), item: item.into(), error: PageError::refused(reason, error), identity: false,
        }),
        Operation::Open => {}
    }
}
