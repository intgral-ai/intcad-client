//! R16c: run the open copy's header read and the selected item's contribution scan on one
//! bounded worker. The panel keeps the request; only a completion that still carries the same
//! root, generation, selection and pins is applied on the owner.

use std::{sync::mpsc, thread, time::Duration};

use intcad_project::work_items::panel::{WorkItemsReadCompletion, WorkItemsReadJob, WorkItemsReadRequest};

use super::SolveApp;

#[derive(Default)]
pub(super) struct State {
    worker: Option<Worker>,
    /// The newest read waiting for the slot. An older worker completion is discarded first.
    next: Option<Job>,
}

struct Job {
    job: WorkItemsReadJob,
    request: WorkItemsReadRequest,
}

struct Worker {
    thread: thread::JoinHandle<()>,
    result: mpsc::Receiver<WorkItemsReadCompletion>,
    unavailable: WorkItemsReadCompletion,
}

impl State {
    #[cfg_attr(not(any(test, feature = "test-support")), allow(dead_code))]
    pub(super) fn busy(&self) -> bool {
        self.worker.is_some()
    }
}

/// The always-run and Tickets receive paths both poll this; no idle frame starts a second scan.
pub(super) fn poll(app: &mut SolveApp, ctx: &egui::Context) {
    let current = app.tickets.work_items.pending_read_request().cloned();
    let state = &mut app.tickets.work_items_read;
    if let Some(worker) = state.worker.as_ref() {
        if !worker.thread.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(50));
            return;
        }
        let worker = state.worker.take().expect("observed Work Items read worker");
        let completion = worker.result.try_recv().unwrap_or(worker.unavailable);
        // A completion for a refresh, navigation or another project is dropped here.
        app.tickets.work_items.complete_read(completion);
        ctx.request_repaint();
    }
    if state.worker.is_none() {
        if let Some(job) = app.tickets.work_items.take_read_job() {
            let request = job.request().clone();
            spawn(app, ctx, job, request);
        } else if let Some(pending) = state.next.take() {
            if current.as_ref() != Some(&pending.request) {
                return;
            }
            spawn(app, ctx, pending.job, pending.request);
        }
    }
}

fn spawn(app: &mut SolveApp, ctx: &egui::Context, job: WorkItemsReadJob, request: WorkItemsReadRequest) {
    let unavailable = request.clone().unavailable();
    #[cfg(any(test, feature = "test-support"))]
    let root = request.root().to_path_buf();
    #[cfg(any(test, feature = "test-support"))]
    let gate_root = root.clone();
    let (send, result) = mpsc::channel();
    let repaint = ctx.clone();
    match thread::Builder::new().name("work-items-read".into()).spawn(move || {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(gate) = take_test_gate(&gate_root) {
            let _ = gate.recv();
        }
        let completion = job.run();
        let _ = send.send(completion);
        repaint.request_repaint();
    }) {
        Ok(thread) => {
            #[cfg(any(test, feature = "test-support"))]
            note_start(&root);
            app.tickets.work_items_read.worker = Some(Worker { thread, result, unavailable });
        }
        Err(_) => {
            app.tickets.work_items.complete_read(unavailable);
            ctx.request_repaint();
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
static TEST_STARTS: std::sync::Mutex<Vec<(super::WorkItemsRootKey, usize)>> = std::sync::Mutex::new(Vec::new());

#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_reset_starts(root: &std::path::Path) {
    let mut starts = TEST_STARTS.lock().unwrap();
    let key = super::WorkItemsRootKey::new(root);
    starts.retain(|(known, _)| known != &key);
}

#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_starts(root: &std::path::Path) -> usize {
    let key = super::WorkItemsRootKey::new(root);
    TEST_STARTS.lock().unwrap().iter().find(|(known, _)| known == &key).map_or(0, |(_, count)| *count)
}

#[cfg(any(test, feature = "test-support"))]
fn note_start(root: &std::path::Path) {
    let mut starts = TEST_STARTS.lock().unwrap();
    let key = super::WorkItemsRootKey::new(root);
    if let Some((_, count)) = starts.iter_mut().find(|(known, _)| known == &key) {
        *count += 1;
    } else {
        starts.push((key, 1));
    }
}

#[cfg(any(test, feature = "test-support"))]
static TEST_GATES: std::sync::Mutex<Vec<(super::WorkItemsRootKey, mpsc::Receiver<()>)>> = std::sync::Mutex::new(Vec::new());

/// Host tests: pause the next read of this checkout before it runs.
#[cfg(any(test, feature = "test-support"))]
pub(super) fn test_gate(root: &std::path::Path) -> mpsc::Sender<()> {
    let (send, receive) = mpsc::channel();
    TEST_GATES.lock().unwrap().push((super::WorkItemsRootKey::new(root), receive));
    send
}

#[cfg(any(test, feature = "test-support"))]
fn take_test_gate(root: &std::path::Path) -> Option<mpsc::Receiver<()>> {
    let mut gates = TEST_GATES.lock().unwrap();
    let key = super::WorkItemsRootKey::new(root);
    gates.iter().position(|(gate_root, _)| gate_root == &key).map(|index| gates.remove(index).1)
}
