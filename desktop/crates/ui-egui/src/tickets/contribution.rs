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
use serde::Serialize;
use serde_json::Value;

use super::{SolveApp, pass_host, root, tickets};

const MAX_REQUESTS_PER_GENERATION: usize = 512;

#[derive(Default)]
pub(super) struct State {
    epoch: u64,
    ready: bool,
    visible: bool,
    live: Option<Live>,
    worker: Option<Worker>,
    accepted: BTreeSet<String>,
    plan: Option<PlanReply>,
    started: Option<StartReply>,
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
}

struct Worker {
    thread: thread::JoinHandle<()>,
    result: mpsc::Receiver<Completion>,
    epoch: u64,
    request: Request,
}

/// The plan the page is waiting for, or the last one it may show.
#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub(super) enum PlanReply {
    Pending { request: String, item: String },
    Ready { request: String, item: String, plan: ContributionPlan },
    Stale { request: String, item: String },
    Refused { request: String, item: String, error: String, identity: bool },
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
    Refused { request: String, item: String, error: String, identity: bool },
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
    contribution.worker = None;
    contribution.plan = None;
    contribution.started = None;
    contribution.epoch = contribution.epoch.checked_add(1).expect("Tickets page generations exhausted");
    contribution.accepted.clear();
}

pub(super) fn reset(state: &mut super::State, ready: bool) {
    invalidate(state);
    state.work_items_contribution.ready = ready;
}

pub(super) fn visibility(app: &mut SolveApp, shown: bool) {
    let was = std::mem::replace(&mut app.tickets.work_items_contribution.visible, shown);
    if was && !shown {
        invalidate(&mut app.tickets);
    }
}

pub(super) fn account_changed(state: &mut super::State) {
    invalidate(state);
}

pub(super) fn quit_intent(state: &mut super::State) {
    invalidate(state);
}

pub(super) fn after_refresh(state: &mut super::State) {
    // A plan names the task tip the person saw. Refresh revokes it; a started result keeps its
    // exact branch and design until the checkout changes.
    state.work_items_contribution.plan = None;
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
    if !shown && app.tickets.work_items_contribution.busy() {
        invalidate(&mut app.tickets);
    }
    if shown || app.tickets.work_items_contribution.busy() {
        observe(app);
    }
    let contribution = &mut app.tickets.work_items_contribution;
    let Some(worker) = &contribution.worker else { return };
    if !worker.thread.is_finished() {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    if shown && !frame_settled {
        ctx.request_repaint();
        return;
    }
    let worker = contribution.worker.take().expect("observed contribution worker");
    if shown {
        complete(&mut app.tickets, worker);
    } else {
        app.tickets.work_items.cancel_contribution(&worker.request.context);
    }
    ctx.request_repaint();
}

/// Reap a finished worker when Tickets is hidden, without importing its result.
pub(super) fn poll_hidden(app: &mut SolveApp) {
    let contribution = &mut app.tickets.work_items_contribution;
    if contribution.worker.as_ref().is_some_and(|worker| worker.thread.is_finished()) {
        invalidate(&mut app.tickets);
    }
}

fn complete(state: &mut super::State, worker: Worker) {
    let current = state.work_items_contribution.ready
        && state.work_items_contribution.epoch == worker.epoch;
    if !current {
        return;
    }
    let Ok(completion) = worker.result.try_recv() else {
        state.work_items.cancel_contribution(&worker.request.context);
        match worker.request.kind {
            Kind::Plan => state.work_items_contribution.plan = Some(PlanReply::Refused {
                request: worker.request.request,
                item: worker.request.item,
                error: "the contribution worker stopped".into(), identity: false,
            }),
            Kind::Start => state.work_items_contribution.started = Some(StartReply::Refused {
                request: worker.request.request,
                item: worker.request.item,
                error: "the contribution worker stopped".into(), identity: false,
            }),
        }
        return;
    };
    match completion {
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
) {
    let (send, result) = mpsc::channel();
    let repaint = ctx.clone();
    let thread = thread::Builder::new().name("work-item-contribution".into()).spawn(move || {
        let _ = send.send(run());
        repaint.request_repaint();
    });
    let epoch = state.work_items_contribution.epoch;
    match thread {
        Ok(thread) => state.work_items_contribution.worker = Some(Worker { thread, result, epoch, request }),
        Err(_) => {
            state.work_items.cancel_contribution(&request.context);
            match request.kind {
                Kind::Plan => state.work_items_contribution.plan = Some(PlanReply::Refused {
                    request: request.request, item: request.item,
                    error: "the contribution worker could not start".into(), identity: false,
                }),
                Kind::Start => state.work_items_contribution.started = Some(StartReply::Refused {
                    request: request.request, item: request.item,
                    error: "the contribution worker could not start".into(), identity: false,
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
    let page = app.tickets.work_items_contribution.page();
    if !visible(app) || closing(app, ctx)
        || page.as_deref() != Some(field("page"))
        || app.tickets.work_items.context() != context
    {
        return Err("the Tickets view is no longer current".into());
    }
    if request.is_empty() || request.len() > 128 || intcad_project::work_items::format::safe_id(request).is_err() {
        return Err("invalid contribution request ID".into());
    }
    let accepted = &mut app.tickets.work_items_contribution.accepted;
    if operation != Operation::Open {
        if accepted.contains(request) {
            return Ok(());
        }
        if accepted.len() == MAX_REQUESTS_PER_GENERATION {
            return Err("Tickets contribution request limit reached; close and reopen Tickets".into());
        }
        accepted.insert(request.to_string());
    }
    if operation != Operation::Open {
        if app.tickets.work_items_contribution.busy() || app.tickets.work_items_goal.busy()
            || app.tickets.work_items_snapshot.busy() || app.tickets.third_editor.is_some()
            || app.tickets.work_items.has_open_comparison() || app.tickets.work_items_history.is_some()
        {
            return Err("another Tickets operation is running".into());
        }
    }
    let host = live_host(&app.tickets);
    match operation {
        Operation::Plan => {
            let job = match app.tickets.work_items.begin_contribution_plan(&host, &context, &item, field("label"), request) {
                Ok(job) => job,
                Err(error) => {
                    app.tickets.work_items_contribution.plan = Some(PlanReply::Refused {
                        request: request.into(), item: item.into(), error: error.clone(), identity: false,
                    });
                    return Err(error);
                }
            };
            app.tickets.work_items_contribution.plan = Some(PlanReply::Pending {
                request: request.into(), item: item.into(),
            });
            let request = Request {
                context: context.into(), item: item.into(), request: request.into(), kind: Kind::Plan,
            };
            spawn(&mut app.tickets, request, ctx, move || Completion::Plan(job.run()));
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
                    app.tickets.work_items_contribution.started = Some(StartReply::Refused {
                        request: request.into(), item: item.into(), error: error.clone(), identity: false,
                    });
                    return Err(error);
                }
            };
            app.tickets.work_items_contribution.started = Some(StartReply::Pending {
                request: request.into(), item: item.into(),
            });
            let request = Request {
                context: context.into(), item: item.into(), request: request.into(), kind: Kind::Start,
            };
            spawn(&mut app.tickets, request, ctx, move || Completion::Start(job.run()));
            Ok(())
        }
        Operation::Open => {
            let started = app.tickets.work_items
                .contribution_design(&context, &item, request)
                .map_err(|error| error.to_string())?;
            let launch = super::ContributionLaunch::from_environment(&started.design, &started.directory)?;
            match &app.services.launch_contribution {
                Some(open) => open(&launch),
                None => launch.spawn(),
            }
        }
    }
}
