//! Read-only Tickets snapshot workers. Only the native owner can render a
//! completed scene, and only while its original page and selection are live.
use std::{collections::BTreeSet, sync::mpsc, thread, time::Duration};

use intcad_project::work_items::panel::{
    DeliverySnapshotCompletion, DeliverySnapshotError, DeliverySnapshotModelCompletion,
    DeliverySnapshotModelRequest, DeliverySnapshotRequest, DeliverySnapshotView,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{SolveApp, goal};

const MAX_REQUESTS: usize = 512;
const MAX_CAPACITY_REFUSALS: usize = 16;

#[derive(Default)]
pub(super) struct State {
    worker: Option<Worker>,
    accepted: BTreeSet<String>,
    reply: Option<Reply>,
    refusals: Vec<Refusal>,
    capacity_refusals: usize,
    refusal_overflow: bool,
}

impl State {
    pub(super) fn busy(&self) -> bool { self.worker.is_some() }
    pub(super) fn open(&self) -> bool { self.reply.is_some() }
    pub(super) fn reply(&self) -> Option<&Reply> { self.reply.as_ref() }
    pub(super) fn refusals(&self) -> &[Refusal] { &self.refusals }
    pub(super) fn refusal_overflow(&self) -> bool { self.refusal_overflow }

    // Admission responses cannot replace a live view or occupy its worker slot.
    fn refuse(&mut self, page: String, request: String, snapshot: Option<String>, reason: RefusalReason) {
        self.refusals.push(Refusal { page, request, snapshot, reason });
    }

    fn admit(&mut self, page: &str, request: &str, snapshot: Option<&str>) -> Result<bool, String> {
        if request.is_empty() || request.len() > 128 {
            return Err("invalid delivery snapshot request ID".into());
        }
        if self.accepted.contains(request) {
            return Ok(false);
        }
        if self.accepted.len() == MAX_REQUESTS {
            // These IDs were never admitted. Keep their receipts through Close
            // so a replay cannot displace another refusal in the same inbox.
            if self.refusals.iter().rev().take(self.capacity_refusals).any(|reply| reply.request == request) {
                return Ok(false);
            }
            if self.capacity_refusals < MAX_CAPACITY_REFUSALS {
                self.capacity_refusals += 1;
                self.refuse(page.into(), request.into(), snapshot.map(str::to_owned), RefusalReason::RequestLimit);
            } else {
                // No new request can run on this page; uncached attempts can
                // still show recovery instead of waiting for a receipt.
                self.refusal_overflow = true;
            }
            return Ok(false);
        }
        Ok(self.accepted.insert(request.into()))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    item: String,
    generation: String,
    commit: String,
    receipt_path: String,
}

#[derive(Deserialize)]
struct Action {
    page: String,
    context: String,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Operation {
    #[serde(rename = "ticket_work_items_snapshot_open")]
    Open { request: String, #[serde(flatten)] receipt: Receipt },
    #[serde(rename = "ticket_work_items_snapshot_model")]
    Model { request: String, snapshot: String, path: String },
    #[serde(rename = "ticket_work_items_snapshot_close")]
    Close { snapshot: String },
}

#[derive(Serialize)]
pub(super) struct Reply {
    page: String,
    request: String,
    #[serde(flatten)]
    inventory: Inventory,
    model: Option<ModelReply>,
}

#[derive(Serialize)]
pub(super) struct Refusal {
    page: String,
    request: String,
    // A model refusal also names the native inventory, not just the page.
    snapshot: Option<String>,
    #[serde(flatten)]
    reason: RefusalReason,
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum RefusalReason {
    RequestLimit,
    #[serde(untagged)]
    Native(DeliverySnapshotError),
}

#[derive(Serialize)]
#[serde(untagged)]
enum Inventory {
    Read(InventoryRead),
    Failed(DeliverySnapshotError),
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum InventoryRead {
    Pending { pin: DeliverySnapshotRequest },
    Ready { view: Box<DeliverySnapshotView> },
}

#[derive(Serialize)]
struct ModelReply {
    request: String,
    pin: DeliverySnapshotModelRequest,
    #[serde(flatten)]
    outcome: ModelOutcome,
}

#[derive(Serialize)]
#[serde(untagged)]
enum ModelOutcome {
    Read(ModelRead),
    Failed(DeliverySnapshotError),
}

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum ModelRead {
    Pending,
    Ready { png: String },
    RenderFailed { error: String },
}

enum Completion {
    Inventory(DeliverySnapshotCompletion),
    Model(DeliverySnapshotModelCompletion),
}

struct Worker {
    thread: thread::JoinHandle<()>,
    result: mpsc::Receiver<Completion>,
    unavailable: Completion,
    page: String,
    request: String,
}

/// Close or Refresh revokes view ownership, not the worker slot, the page's
/// request IDs or the recorded refusals used to answer queued IPC.
pub(super) fn dismiss(state: &mut super::State) {
    let context = state.work_items.context();
    state.work_items.close_delivery_snapshot(&context);
    state.work_items_snapshot.reply = None;
}

pub(super) fn invalidate(state: &mut super::State) {
    dismiss(state);
    let snapshot = &mut state.work_items_snapshot;
    snapshot.accepted.clear();
    snapshot.refusals.clear();
    snapshot.capacity_refusals = 0;
    snapshot.refusal_overflow = false;
}

pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context, shown: bool, settled: bool) {
    let state = &mut app.tickets;
    if !shown && state.work_items_snapshot.open() {
        dismiss(state);
    }
    let snapshot = &mut state.work_items_snapshot;
    let Some(worker) = &snapshot.worker else { return };
    if !worker.thread.is_finished() {
        ctx.request_repaint_after(Duration::from_millis(50));
        return;
    }
    // Keep even a finished worker in its slot until a visible frame drains
    // queued close, page reload or selection messages and lays out the rail.
    if snapshot.open() && !settled {
        ctx.request_repaint();
        return;
    }
    let worker = snapshot.worker.take().expect("observed delivery snapshot worker");
    if snapshot.reply.as_ref().is_some_and(|reply| reply.page == worker.page && reply.request == worker.request) {
        complete(state, worker.result.try_recv().unwrap_or(worker.unavailable));
    }
    ctx.request_repaint();
}

fn complete(state: &mut super::State, result: Completion) {
    let Some(reply) = &mut state.work_items_snapshot.reply else { return };
    match result {
        Completion::Inventory(result) => {
            reply.inventory = match state.work_items.complete_delivery_snapshot(result) {
                Ok(view) => Inventory::Read(InventoryRead::Ready { view: Box::new(view) }),
                Err(error) => Inventory::Failed(error),
            };
        }
        Completion::Model(result) => {
            let Some(model) = &mut reply.model else { return };
            model.outcome = match state.work_items.complete_delivery_snapshot_model(result) {
                Ok(geometry) if geometry.request == model.pin => match geometry.picture() {
                    Ok(picture) => ModelOutcome::Read(ModelRead::Ready { png: picture.png }),
                    Err(error) => ModelOutcome::Read(ModelRead::RenderFailed { error }),
                },
                Ok(_) => ModelOutcome::Failed(DeliverySnapshotError::Stale),
                Err(error) => ModelOutcome::Failed(error),
            };
        }
    }
}

fn spawn(state: &mut super::State, ctx: &egui::Context, unavailable: Completion, run: impl FnOnce() -> Completion + Send + 'static) {
    let (send, result) = mpsc::channel();
    let ctx = ctx.clone();
    match thread::Builder::new().name("delivery-snapshot".into()).spawn(move || {
        let _ = send.send(run());
        ctx.request_repaint();
    }) {
        Ok(thread) => {
            let snapshot = &mut state.work_items_snapshot;
            let reply = snapshot.reply.as_ref().expect("delivery snapshot worker has a reply");
            snapshot.worker = Some(Worker { thread, result, unavailable, page: reply.page.clone(), request: reply.request.clone() });
        }
        Err(_) => complete(state, unavailable),
    }
}

pub(super) fn receive(app: &mut SolveApp, ctx: &egui::Context, action: Value) -> Result<(), String> {
    let Action { page, context, operation } = serde_json::from_value(action).map_err(|_| "invalid delivery snapshot action")?;
    goal::observe(app);
    let state = &mut app.tickets;
    if state.work_items_goal.page().as_deref() != Some(&page) || state.work_items.context() != context {
        return Ok(());
    }
    if let Operation::Close { snapshot } = &operation {
        if state.work_items_snapshot.reply.as_ref().is_some_and(|reply| reply.request == *snapshot) {
            dismiss(state);
        }
        return Ok(());
    }
    if !goal::visible(app) || goal::closing(app, ctx) {
        return Ok(());
    }
    let state = &mut app.tickets;
    let blocked = state.work_items_goal.busy() || state.work_items_goal.reply(true).is_some()
        || state.work_items_goal.reply(false).is_some() || state.work_items_history.is_some() || state.third_editor.is_some()
        || state.work_items_picture.is_some() || state.work_items.has_open_comparison();
    let snapshot = &mut state.work_items_snapshot;
    match operation {
        Operation::Open { request, receipt } => {
            if !snapshot.admit(&page, &request, None)? {
                return Ok(());
            }
            let result = if blocked || snapshot.busy() || snapshot.open() {
                Err(DeliverySnapshotError::Busy)
            } else {
                let selected = state.work_items.snapshot().and_then(|view| serde_json::to_value(view).ok())
                    .is_some_and(|view| view["detail"]["id"].as_str() == Some(&receipt.item));
                if !selected {
                    Err(DeliverySnapshotError::Stale)
                } else {
                    state.work_items.begin_delivery_snapshot(&context, &receipt.generation, &receipt.commit, &receipt.receipt_path)
                }
            };
            match result {
                Ok(job) => {
                    let pin = job.request().clone();
                    let unavailable = Completion::Inventory(pin.clone().unavailable());
                    snapshot.reply = Some(Reply { page, request, inventory: Inventory::Read(InventoryRead::Pending { pin }), model: None });
                    spawn(state, ctx, unavailable, || Completion::Inventory(job.run()));
                }
                Err(error) => snapshot.refuse(page, request, None, RefusalReason::Native(error)),
            }
        }
        Operation::Model { request, snapshot: id, path } => {
            if !snapshot.reply.as_ref().is_some_and(|reply| {
                matches!(&reply.inventory, Inventory::Read(InventoryRead::Ready { view }) if view.request.id == id)
            }) || !snapshot.admit(&page, &request, Some(&id))? {
                return Ok(());
            }
            match if blocked || snapshot.busy() {
                Err(DeliverySnapshotError::Busy)
            } else {
                state.work_items.begin_delivery_snapshot_model(&context, &id, &path)
            } {
                Ok(job) => {
                    let pin = job.request().clone();
                    let unavailable = Completion::Model(pin.clone().unavailable());
                    let reply = snapshot.reply.as_mut().expect("live delivery snapshot");
                    reply.model = Some(ModelReply { request, pin, outcome: ModelOutcome::Read(ModelRead::Pending) });
                    spawn(state, ctx, unavailable, || Completion::Model(job.run()));
                }
                Err(error) => snapshot.refuse(page, request, Some(id), RefusalReason::Native(error)),
            }
        }
        Operation::Close { .. } => unreachable!(),
    }
    Ok(())
}
