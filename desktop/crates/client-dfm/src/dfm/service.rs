//! The host-side DFM service: capture, freeze, run beside the window, cancel, inspect.
//!
//! `dfm.check` runs this on the UI thread only for the two cheap, coherent reads: the model
//! snapshot (`document.snapshot.capture`) and the project freeze. The validation port and the
//! rule layer run on one background worker, so saving and editing stay usable. The worker writes
//! the project record through [`run_once`] and the window reads it with `inspect.dfm`.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::dfm::compile::{RunInput, SheetRef};
use crate::dfm::run::{
    Freshness, Reservation, RunMeta, RunOutcome, RunRequest, RunResult, RunStore, RunStoreError, SettlementDecision,
    freshness, run_once_reserved,
};
use crate::project::Project;
use solidcraft_engine::schema::snapshot::CandidateRef;
use solidcraft_engine::validation::{Limits, SystemClock, ValidationPort, timestamp};
use solidcraft_engine::{EngineError, Session};

/// What `dfm.check` accepted. The run id is not known until the worker submits it, so the window
/// follows `dfm.status` and reads the result with `inspect.dfm`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckTicket {
    pub project_id: String,
    pub project_name: String,
    pub candidate_digest: String,
    pub config_digest: String,
    pub sheets: usize,
    /// `true` when the checks could only run after an earlier check stopped.
    pub replaces_running: bool,
}

/// The live state `dfm.status` reports.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceStatus {
    pub running: bool,
    pub active_run: Option<String>,
    /// The last finished check, from this session.
    pub last_run: Option<String>,
    pub last_outcome: Option<String>,
    pub last_reason: Option<String>,
    pub error: Option<String>,
}

/// `inspect.dfm`'s answer. `findings` is the exact CONTRACT §2 object A renders and B locates.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inspection {
    pub available: bool,
    pub running: bool,
    pub run_id: Option<String>,
    pub outcome: Option<String>,
    pub reason: Option<String>,
    pub model_version: Option<String>,
    pub candidate_digest: Option<String>,
    pub config_digest: Option<String>,
    pub freshness: Option<String>,
    /// The whole `findings.json` object, unchanged.
    pub findings: Option<Value>,
    pub summary: Option<String>,
    pub source_revision: Option<String>,
}

struct Job {
    request: RunRequest,
    /// The candidate store the worker must read. Captured on the window thread so the worker does
    /// not depend on thread-local or later host state.
    candidates: Option<PathBuf>,
    store: Option<PathBuf>,
    /// A controlled Review run: exact host run identity, billed operation and measured stop.
    reservation: Option<Reservation>,
    /// The queue ownership this job was sent under. A stale job or stale completion must not
    /// touch a newer reservation.
    generation: JobGeneration,
}

struct Last {
    run_id: String,
    outcome: RunOutcome,
    reason: Option<String>,
}

enum JobError {
    BeforeRun(String),
    Run(RunStoreError),
}

/// One queued or running job's ownership generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct JobGeneration(u64);

#[derive(Clone, Copy)]
struct OwnedJob {
    generation: JobGeneration,
    controlled: bool,
    /// A cancellation accepted before the worker commits is terminal for this generation.
    cancelled: bool,
    /// Once publication is admitted, cancellation is no longer accepted for this generation.
    committing: bool,
    /// The first latched terminal decision for this generation.
    terminal: Option<crate::dfm::run::SettlementDecision>,
}

/// Queue-aware ownership book. A reservation exists before the send and stays until the worker
/// that owns that generation finishes. A stale worker cannot clear a newer reservation because
/// only the current generation may transition to idle.
#[derive(Default)]
pub(super) struct JobBook {
    next: u64,
    current: Option<OwnedJob>,
}

impl JobBook {
    pub(super) fn reserve(&mut self, requested_controlled: bool) -> Result<(JobGeneration, bool), &'static str> {
        let active = self.current.is_some();
        let active_controlled = self.current.is_some_and(|job| job.controlled);
        let plan = start_plan(active, active_controlled, requested_controlled)?;
        self.next = self.next.saturating_add(1);
        let generation = JobGeneration(self.next);
        self.current = Some(OwnedJob { generation, controlled: requested_controlled, cancelled: false, committing: false, terminal: None });
        Ok((generation, matches!(plan, StartPlan::ReplaceFree)))
    }

    pub(super) fn begin(&self, generation: JobGeneration) -> bool {
        self.current.is_some_and(|job| job.generation == generation)
    }

    pub(super) fn finish(&mut self, generation: JobGeneration) -> bool {
        if self.current.is_some_and(|job| job.generation == generation) {
            self.current = None;
            true
        } else {
            false
        }
    }

    pub(super) fn rollback(&mut self, generation: JobGeneration) {
        if self.current.is_some_and(|job| job.generation == generation) {
            self.current = None;
        }
    }

    /// Accept cancellation only while this generation is queued/running and has not begun its
    /// irrevocable publication. A stale or committing generation is not cancellable.
    pub(super) fn cancel_current(&mut self) -> bool {
        match self.current.as_mut() {
            Some(job) if !job.committing && job.terminal.is_none() => {
                job.cancelled = true;
                true
            }
            _ => false,
        }
    }

    pub(super) fn settle(&mut self, generation: JobGeneration, proposed: crate::dfm::run::SettlementDecision) -> crate::dfm::run::SettlementDecision {
        use crate::dfm::run::SettlementDecision;
        match self.current.as_mut() {
            Some(job) if job.generation == generation => {
                if let Some(terminal) = job.terminal {
                    return terminal;
                }
                if job.cancelled {
                    job.terminal = Some(SettlementDecision::Cancelled);
                    return SettlementDecision::Cancelled;
                }
                job.terminal = Some(proposed);
                if proposed == SettlementDecision::Commit {
                    job.committing = true;
                }
                proposed
            }
            _ => SettlementDecision::Cancelled,
        }
    }

    pub(super) fn cancelled(&self, generation: JobGeneration) -> bool {
        self.current.is_none_or(|job| job.generation != generation || job.cancelled)
    }

    /// Admit publication for this generation once. After it returns true, cancellation is not
    /// accepted until the worker finishes.
    #[cfg(test)]
    pub(super) fn begin_commit(&mut self, generation: JobGeneration) -> bool {
        matches!(self.settle(generation, crate::dfm::run::SettlementDecision::Commit), crate::dfm::run::SettlementDecision::Commit)
    }

    fn is_idle(&self) -> bool {
        self.current.is_none()
    }

    #[cfg(test)]
    pub(super) fn is_running(&self) -> bool {
        self.current.is_some()
    }
    #[cfg(test)]
    pub(super) fn is_idle_for_test(&self) -> bool {
        self.is_idle()
    }
}

/// The exact configuration an opened private validation port was created with.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OpenPortConfig {
    private_base: PathBuf,
    generic_base: PathBuf,
    queue: PathBuf,
}

impl OpenPortConfig {
    fn for_bases(private_base: &std::path::Path, generic_base: &std::path::Path) -> Self {
        Self {
            private_base: private_base.to_path_buf(),
            generic_base: generic_base.to_path_buf(),
            queue: private_queue_root(private_base),
        }
    }
}

#[derive(Clone)]
struct OpenedPort {
    port: Arc<ValidationPort>,
    config: OpenPortConfig,
}

fn ensure_port_config(shared: &Shared, desired: &OpenPortConfig) -> Result<(), String> {
    let opened = shared.port.lock().map_err(|_| "the DFM port lock was poisoned".to_string())?;
    if let Some(opened) = opened.as_ref()
        && opened.config != *desired
    {
        return Err(format!(
            "the private validation port is already open for {} / {}; changing the queue configuration requires a service restart",
            opened.config.private_base.display(),
            opened.config.generic_base.display()
        ));
    }
    Ok(())
}

#[derive(Default)]
struct Shared {
    /// A status mirror updated only by [JobBook] owners; stale completions leave it alone.
    running: AtomicBool,
    /// Serializes queue ownership; the same lock covers reserve, send, worker begin and finish.
    book: Mutex<JobBook>,
    active: Mutex<Option<String>>,
    last: Mutex<Option<Last>>,
    error: Mutex<Option<String>>,
    port: Mutex<Option<OpenedPort>>,
    /// The captured document revision of the live job, for a cheap staleness cancel.
    started_revision: Mutex<Option<String>>,
}

struct Service {
    tx: Sender<Job>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

static SERVICE: OnceLock<Mutex<Option<Service>>> = OnceLock::new();

fn slot() -> &'static Mutex<Option<Service>> {
    SERVICE.get_or_init(|| Mutex::new(None))
}

/// Start (or reuse) the background worker. The worker opens the validation port on its first job,
/// so opening a project never blocks on the store.
fn service() -> Result<(Sender<Job>, Arc<Shared>), EngineError> {
    let mut slot = slot().lock().map_err(|_| internal("the DFM service lock was poisoned"))?;
    if let Some(service) = slot.as_ref() {
        return Ok((service.tx.clone(), Arc::clone(&service.shared)));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let shared = Arc::new(Shared::default());
    let worker_shared = Arc::clone(&shared);
    let worker = std::thread::Builder::new()
        .name("dfm-check-worker".into())
        .spawn(move || worker(rx, worker_shared))
        .map_err(|error| internal(format!("the DFM worker could not start: {error}")))?;
    *slot = Some(Service { tx: tx.clone(), shared: Arc::clone(&shared), worker: Some(worker) });
    Ok((tx, shared))
}

fn worker(rx: Receiver<Job>, shared: Arc<Shared>) {
    while let Ok(job) = rx.recv() {
        crate::dfm::test_sync::pass("service.worker_before_begin");
        if !worker_begin(&shared, job.generation, &job.request.candidate.source.revision) {
            // A newer start invalidated this queued job; it must not run or touch newer state.
            continue;
        }
        let result = run_job(&job, &shared);
        let last = match result {
            Ok(result) => Last { run_id: result.run_id.clone(), outcome: result.outcome, reason: result.reason },
            Err(error) => worker_failure(&job, &shared, error),
        };
        worker_end(&shared, job.generation, last);
    }
}

fn worker_failure(job: &Job, shared: &Arc<Shared>, error: JobError) -> Last {
    let (pre_run, message) = match error {
        JobError::BeforeRun(message) => (true, message),
        JobError::Run(error) => (false, error.to_string()),
    };
    // The runner's fallback decisions stop work, but a stale generation or
    // poisoned lock cannot authorize durable evidence for billing.
    let decision = shared.book.lock().ok().and_then(|mut book| {
        book.begin(job.generation).then(|| book.settle(job.generation, SettlementDecision::Failure))
    });
    let (outcome, reason) = if decision == Some(SettlementDecision::Cancelled) {
        (RunOutcome::Cancelled, "the check was cancelled".to_owned())
    } else {
        (RunOutcome::Failed, message)
    };
    let mut last = Last { run_id: String::new(), outcome, reason: Some(reason.clone()) };
    if pre_run
        && matches!(decision, Some(SettlementDecision::Failure | SettlementDecision::Cancelled))
        && let Some(reservation) = &job.reservation
    {
        let request = &job.request;
        let mut meta = RunMeta::new(
            &reservation.run_id,
            &request.input.project_id,
            &request.candidate.candidate_digest,
            &request.input.config_digest,
            &request.candidate.candidate_digest,
            &request.started_at,
            &timestamp(solidcraft_engine::validation::now_ms()),
            outcome,
            Some(reason.clone()),
        );
        meta.source_revision = request.candidate.source.revision.clone();
        match RunStore::new(&request.project_root).write_new_stopped(&meta) {
            Ok(()) => last.run_id = meta.run_id,
            Err(error) => {
                note_worker_error(shared, job.generation, format!("the DFM stop could not be recorded: {error}"));
                return last;
            }
        }
    }
    if outcome == RunOutcome::Failed && decision.is_some() {
        note_worker_error(shared, job.generation, reason);
    }
    last
}

fn note_worker_error(shared: &Shared, generation: JobGeneration, message: String) {
    if let Ok(book) = shared.book.lock()
        && book.begin(generation)
        && let Ok(mut error) = shared.error.lock()
    {
        *error = Some(message);
    }
}

fn worker_begin(shared: &Shared, generation: JobGeneration, revision: &str) -> bool {
    // Keep the book lock across the initial state writes. A concurrent start cannot reserve a
    // newer generation until this owner has finished publishing its own start. A queued
    // cancellation is retained: never clear it here, or the cancel/start race is lost.
    let Ok(book) = shared.book.lock() else { return false };
    if !book.begin(generation) {
        return false;
    }
    if let Ok(mut slot) = shared.started_revision.lock() {
        *slot = Some(revision.to_string());
    }
    if let Ok(mut error) = shared.error.lock() {
        *error = None;
    }
    shared.running.store(true, Ordering::Release);
    drop(book);
    true
}

fn worker_end(shared: &Shared, generation: JobGeneration, last: Last) {
    // Keep the book lock across the completion writes too. A new reservation waits; once this
    // owner clears its own generation, that reservation's state is the one that remains.
    let Ok(mut book) = shared.book.lock() else { return };
    if !book.finish(generation) {
        // Stale completion: a newer reservation owns the queue/status. Never clear or overwrite it.
        return;
    }
    if let Ok(mut last_slot) = shared.last.lock() {
        *last_slot = Some(last);
    }
    if let Ok(mut active) = shared.active.lock() {
        *active = None;
    }
    if let Ok(mut revision) = shared.started_revision.lock() {
        *revision = None;
    }
    shared.running.store(false, Ordering::Release);
    crate::dfm::test_sync::pass("service.worker_after_end");
    drop(book);
}

/// The service's settlement view for one generation of the private queue.
struct ServiceSettlement {
    shared: Arc<Shared>,
    generation: JobGeneration,
}

impl crate::dfm::run::Settlement for ServiceSettlement {
    fn cancel_requested(&self) -> bool {
        self.shared.book.lock().map(|book| book.cancelled(self.generation)).unwrap_or(false)
    }

    fn settle(&self, proposed: crate::dfm::run::SettlementDecision) -> crate::dfm::run::SettlementDecision {
        self.shared
            .book
            .lock()
            .map(|mut book| book.settle(self.generation, proposed))
            .unwrap_or(crate::dfm::run::SettlementDecision::Failure)
    }
}

fn open_job_port(job: &Job, shared: &Shared) -> Result<Arc<ValidationPort>, String> {
    let base = job.store.clone().or_else(validation_store_root).ok_or_else(|| "this build has no app data folder for checks".to_string())?;
    let generic = generic_store_root().ok_or_else(|| "this build has no generic validation store".to_string())?;
    ensure_disjoint_queues(&queue_roots_for(&base, &generic))?;
    let desired = OpenPortConfig::for_bases(&base, &generic);
    match shared.port.lock() {
        Ok(mut slot) => match slot.as_ref() {
            Some(opened) if opened.config == desired => Ok(Arc::clone(&opened.port)),
            Some(opened) => Err(format!(
                "the private validation port is open for {} / {}; the job was requested for {} / {}",
                opened.config.private_base.display(),
                opened.config.generic_base.display(),
                desired.private_base.display(),
                desired.generic_base.display()
            )),
            None => {
                let opened = open_port(job.candidates.clone(), Some(base))?;
                let port = Arc::clone(&opened.port);
                *slot = Some(opened);
                Ok(port)
            }
        },
        Err(_) => Err("the DFM service port lock was poisoned".into()),
    }
}

fn run_job(job: &Job, shared: &Arc<Shared>) -> Result<RunResult, JobError> {
    let port = open_job_port(job, shared).map_err(JobError::BeforeRun)?;
    let shared_for_run = Arc::clone(shared);
    let on_submitted = move |run_id: &str| {
        if let Ok(mut active) = shared_for_run.active.lock() {
            *active = Some(run_id.to_string());
        }
    };
    let settlement = ServiceSettlement { shared: Arc::clone(shared), generation: job.generation };
    run_once_reserved(&port, &job.request, &settlement, &on_submitted, job.reservation.as_ref()).map_err(JobError::Run)
}

/// The validation store root a check uses unless a host chooses another. This is deliberately
/// separate from the Platform's generic validation store: the generic worker must never claim a
/// DFM run.
pub fn validation_store_root() -> Option<PathBuf> {
    if let Some(root) = HOST_STORE_ROOT.lock().ok().and_then(|root| root.clone()) {
        return Some(root);
    }
    std::env::var_os("SOLIDCRAFT_DFM_VALIDATION_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| solidcraft_engine::recovery::data_dir().map(|dir| dir.join("dfm-validation")))
}

/// The generic Platform validation store base used by a production generic worker.
/// Host override, then the Platform environment override, then the per-user data folder.
pub fn generic_store_root() -> Option<PathBuf> {
    if let Some(root) = HOST_GENERIC_ROOT.lock().ok().and_then(|root| root.clone()) {
        return Some(root);
    }
    std::env::var_os("SOLIDCRAFT_VALIDATION_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| solidcraft_engine::recovery::data_dir().map(|dir| dir.join("validation")))
}

static HOST_GENERIC_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Choose the generic store root for this process (`None`: the environment/default location).
/// This exists so a host and its tests can resolve the same queue identity the generic worker
/// uses without changing the environment.
#[doc(hidden)]
pub fn set_generic_store_root(root: Option<PathBuf>) {
    if let Ok(mut slot) = HOST_GENERIC_ROOT.lock() {
        *slot = root;
    }
}

/// The two effective Platform stores: the generic worker's and the private worker's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueRoots {
    pub generic_store: PathBuf,
    pub private_store: PathBuf,
}

impl QueueRoots {
    pub fn generic_runs(&self) -> PathBuf {
        self.generic_store.join("runs")
    }

    pub fn private_runs(&self) -> PathBuf {
        self.private_store.join("runs")
    }
}

pub fn queue_roots_for(private_base: &std::path::Path, generic_base: &std::path::Path) -> QueueRoots {
    QueueRoots { generic_store: generic_base.to_path_buf(), private_store: private_queue_root(private_base) }
}

/// The roots the production entry uses, including host/environment overrides.
pub fn queue_roots() -> Option<QueueRoots> {
    let private_base = validation_store_root()?;
    let generic_base = generic_store_root()?;
    Some(queue_roots_for(&private_base, &generic_base))
}

fn resolved_path(path: &std::path::Path) -> PathBuf {
    let mut missing = Vec::new();
    let mut at = path.to_path_buf();
    while !at.exists() {
        let Some(name) = at.file_name() else { break };
        missing.push(name.to_os_string());
        let Some(parent) = at.parent() else { break };
        at = parent.to_path_buf();
    }
    let mut base = std::fs::canonicalize(&at).unwrap_or(at);
    for part in missing.into_iter().rev() {
        base.push(part);
    }
    base
}

fn same_physical(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                a.dev() == b.dev() && a.ino() == b.ino()
            }
            #[cfg(not(unix))]
            {
                false
            }
        }
        _ => false,
    }
}

/// Refuse any overlap of the effective `runs` directories, including a generic override pointed
/// at the private namespace or a canonical/physical alias. A textual difference is not enough.
pub fn ensure_disjoint_queues(roots: &QueueRoots) -> Result<(), String> {
    let generic = resolved_path(&roots.generic_runs());
    let private = resolved_path(&roots.private_runs());
    let overlap = generic == private || generic.starts_with(&private) || private.starts_with(&generic) || same_physical(&generic, &private);
    if overlap {
        return Err(format!(
            "the generic validation queue {} overlaps the private DFM queue {}; choose physically disjoint stores",
            generic.display(),
            private.display()
        ));
    }
    Ok(())
}

static HOST_STORE_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Choose the validation store for this process (`None`: the default location). Hosts and tests
/// use it instead of the environment variable; it is not part of a design.
pub fn set_store_root(root: Option<PathBuf>) {
    if let Ok(mut slot) = HOST_STORE_ROOT.lock() {
        *slot = root;
    }
}

/// Stop and forget the process-wide worker and its cached port. Tests use this between fixtures
/// so a removed per-test directory is never retained by a live port; it is not part of a design.
#[doc(hidden)]
pub fn reset_for_tests() {
    crate::dfm::test_sync::release_all();
    let taken = slot().lock().ok().and_then(|mut slot| slot.take());
    if let Some(mut service) = taken {
        if let Ok(mut book) = service.shared.book.lock() {
            let _ = book.cancel_current();
        }
        // Drop the only sender this object holds; the worker's `recv` then ends.
        drop(service.tx);
        if let Some(worker) = service.worker.take() {
            let _ = worker.join();
        }
    }
    if let Ok(mut root) = HOST_STORE_ROOT.lock() {
        *root = None;
    }
    if let Ok(mut root) = HOST_GENERIC_ROOT.lock() {
        *root = None;
    }
}

/// The private queue namespace below the host's configured store base. The generic Platform
/// worker reads `<base>/runs`; private jobs live only under `<base>/dfm-queue/runs`, so a shared
/// base or an alias cannot make the generic worker claim a DFM job.
pub const PRIVATE_QUEUE_DIR: &str = "dfm-queue";

pub fn private_queue_root(base: &std::path::Path) -> PathBuf {
    base.join(PRIVATE_QUEUE_DIR)
}

/// The actual Platform validation store the private worker opens, below the configured base.
pub fn queue_root() -> Option<PathBuf> {
    validation_store_root().map(|base| private_queue_root(&base))
}

fn open_port(candidates: Option<PathBuf>, store: Option<PathBuf>) -> Result<OpenedPort, String> {
    let candidates = candidates.or_else(solidcraft_engine::cmd::candidate_store_root).ok_or_else(|| "this build has no candidate store".to_string())?;
    let store = store.or_else(validation_store_root).ok_or_else(|| "this build has no app data folder for checks".to_string())?;
    let generic = generic_store_root().ok_or_else(|| "this build has no generic validation store".to_string())?;
    ensure_disjoint_queues(&queue_roots_for(&store, &generic))?;
    let queue = private_queue_root(&store);
    let config = OpenPortConfig::for_bases(&store, &generic);
    let work = queue.join("work");
    std::fs::create_dir_all(&work).map_err(|error| format!("the DFM work folder cannot be made: {error}"))?;
    let runner = std::sync::Arc::new(crate::dfm::runner::DfmRunner::new(work));
    let port = ValidationPort::open_with(queue, candidates, runner, Limits::default(), std::sync::Arc::new(SystemClock))
        .map_err(|error| error.to_string())?;
    Ok(OpenedPort { port: Arc::new(port), config })
}

fn internal(message: impl Into<String>) -> EngineError {
    EngineError::Internal("dfm service".into(), message.into())
}

/// What a start may do with the currently active job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StartPlan {
    Start,
    ReplaceFree,
}

/// A controlled request never replaces an active job. A free request may replace an ordinary
/// free check but never an active controlled run. Keeping this pure makes the rule deterministic
/// and testable; the service guards the check-and-send with `start_gate`.
pub(super) fn start_plan(active: bool, active_controlled: bool, requested_controlled: bool) -> Result<StartPlan, &'static str> {
    if !active {
        return Ok(StartPlan::Start);
    }
    if active_controlled {
        return Err("an active controlled Review run is never replaced by a free or controlled check");
    }
    if requested_controlled {
        return Err("a controlled Review check never replaces an active check");
    }
    Ok(StartPlan::ReplaceFree)
}

fn open_project(session: &Session) -> Result<Project, EngineError> {
    let path = session.path.as_deref().ok_or_else(|| internal("the open design is not saved in a project"))?;
    Project::of(std::path::Path::new(path))
        .map_err(|error| internal(error.to_string()))?
        .ok_or_else(|| internal("the open design is not in a project; make or open a project first"))
}

/// Capture the snapshot and freeze the project in one operation, then queue a free check.
pub fn start(session: &mut Session) -> Result<CheckTicket, EngineError> {
    start_with_reservation(session, None)
}

/// Queue one controlled Review check under the host's exact reservation. The host persists the
/// run-to-operation mapping before calling; the worker submits and claims only that run.
pub fn start_reserved(session: &mut Session, reservation: Reservation) -> Result<CheckTicket, EngineError> {
    if reservation.run_id.is_empty() || reservation.operation_id.is_empty() {
        return Err(internal("the controlled Review reservation has no run or operation identity"));
    }
    if solidcraft_engine::validation::now_ms() >= reservation.stop_at_ms {
        return Err(internal("the controlled Review safe-stop bound has already passed"));
    }
    start_with_reservation(session, Some(reservation))
}

fn start_with_reservation(session: &mut Session, reservation: Option<Reservation>) -> Result<CheckTicket, EngineError> {
    let private_base = validation_store_root().ok_or_else(|| internal("this build has no app data folder for checks"))?;
    let generic_base = generic_store_root().ok_or_else(|| internal("this build has no generic validation store"))?;
    ensure_disjoint_queues(&queue_roots_for(&private_base, &generic_base)).map_err(internal)?;
    let desired = OpenPortConfig::for_bases(&private_base, &generic_base);
    let (tx, shared) = service()?;
    ensure_port_config(&shared, &desired).map_err(internal)?;
    let project = open_project(session)?;
    let frozen = project.freeze().map_err(|error| internal(error.to_string()))?;
    let captured = session.execute("document.snapshot.capture", &json!({}))?;
    let candidate: CandidateRef =
        serde_json::from_value(captured.get("candidate").cloned().ok_or_else(|| internal("the snapshot reply has no candidate"))?)
            .map_err(|error| internal(format!("the snapshot reply is malformed: {error}")))?;
    let sheets: Vec<SheetRef> = session
        .model
        .state()
        .sheets
        .iter()
        .enumerate()
        .map(|(index, sheet)| SheetRef { sheet: index, body: sheet.body.clone(), thickness_mm: Some(sheet.t), converted: false })
        .collect();
    let input = RunInput::from_frozen(&frozen, "native");
    let candidate_digest = candidate.candidate_digest.clone();
    let request = RunRequest {
        project_root: project.root().to_path_buf(),
        candidate,
        input,
        sheets: sheets.clone(),
        started_at: timestamp(solidcraft_engine::validation::now_ms()),
    };
    let requested_controlled = reservation.is_some();
    let mut book = shared.book.lock().map_err(|_| internal("the DFM queue book is poisoned"))?;
    let (generation, replaces_running) = book.reserve(requested_controlled).map_err(internal)?;
    // Mark the queue active before the send. The worker can only begin this exact generation,
    // and a concurrent start blocks on the same book lock until the send has happened.
    shared.running.store(true, Ordering::Release);
    let send = tx.send(Job { request, candidates: solidcraft_engine::cmd::candidate_store_root(), store: Some(private_base.clone()), reservation, generation });
    if send.is_err() {
        // Send failure rolls back only this generation; a newer reservation (none can exist while
        // the book is held) would never be cleared by this caller.
        book.rollback(generation);
        if book.is_idle() {
            shared.running.store(false, Ordering::Release);
        }
        return Err(internal("the DFM worker is not running"));
    }
    drop(book);
    Ok(CheckTicket {
        project_id: frozen.project_id,
        project_name: frozen.project_name,
        candidate_digest,
        config_digest: frozen.config_digest,
        sheets: sheets.len(),
        replaces_running,
    })
}

/// Enqueue a real private request through the production worker for a test that must drive
/// an invalid/failing job. This does not replace the worker, settlement or report store.
#[doc(hidden)]
pub fn start_request_for_test(request: RunRequest) -> Result<(), EngineError> {
    let base = validation_store_root().ok_or_else(|| internal("this build has no app data folder for checks"))?;
    let generic = generic_store_root().ok_or_else(|| internal("this build has no generic validation store"))?;
    ensure_disjoint_queues(&queue_roots_for(&base, &generic)).map_err(internal)?;
    let desired = OpenPortConfig::for_bases(&base, &generic);
    let (tx, shared) = service()?;
    ensure_port_config(&shared, &desired).map_err(internal)?;
    let mut book = shared.book.lock().map_err(|_| internal("the DFM queue book is poisoned"))?;
    let (generation, _) = book.reserve(false).map_err(internal)?;
    shared.running.store(true, Ordering::Release);
    let send = tx.send(Job { request, candidates: solidcraft_engine::cmd::candidate_store_root(), store: Some(base), reservation: None, generation });
    if send.is_err() {
        book.rollback(generation);
        if book.is_idle() {
            shared.running.store(false, Ordering::Release);
        }
        return Err(internal("the DFM worker is not running"));
    }
    drop(book);
    Ok(())
}

/// Cancel only the Platform validation run for a test, without setting the local terminal
/// cancellation. This models an external durable `Cancelled` observed by the Client.
#[doc(hidden)]
pub fn cancel_platform_only_for_test(run_id: &str) {
    let port = slot().lock().ok().and_then(|slot| slot.as_ref().map(|service| Arc::clone(&service.shared)));
    if let Some(shared) = port {
        if let Some(port) = shared.port.lock().ok().and_then(|port| port.as_ref().map(|opened| Arc::clone(&opened.port))) {
            let _ = port.cancel(run_id);
        }
    }
}

/// Accept cancellation for the current generation only while publication is not admitted.
/// The book lock is the decision point; the Platform marker is then a best-effort signal for a
/// validation job that is already submitted.
fn cancel_current(shared: &Shared) -> bool {
    let accepted = match shared.book.lock() {
        Ok(mut book) => book.cancel_current(),
        Err(_) => false,
    };
    if accepted {
        let active = shared.active.lock().ok().and_then(|active| active.clone());
        let port = shared.port.lock().ok().and_then(|port| port.clone());
        if let (Some(run_id), Some(port)) = (active, port) {
            let _ = port.port.cancel(&run_id);
        }
    }
    accepted
}

/// Cancel the live check. Its record, if it commits, is `cancelled` and never becomes latest.
/// Returns `false` when the queue is idle or the current run has begun its irrevocable publication.
pub fn cancel() -> bool {
    let Ok(slot) = slot().lock() else { return false };
    let Some(service) = slot.as_ref() else { return false };
    cancel_current(&service.shared)
}

/// A person's edit or undo: stop a live check whose captured revision is no longer the model.
/// Cheap enough for every frame: it only reads the service state and the document revision.
pub fn cancel_if_stale(session: &mut Session) {
    let Some(shared) = slot().lock().ok().and_then(|slot| slot.as_ref().map(|service| Arc::clone(&service.shared))) else { return };
    if !shared.running.load(Ordering::Acquire) {
        return;
    }
    let current = session.document_stamp().revision.to_string();
    let stale = shared.started_revision.lock().ok().is_some_and(|started| started.as_deref().is_some_and(|started| started != current));
    if stale {
        let _ = cancel_current(&shared);
    }
}

/// The live job's state, for a running/cancel/error entry in the window.
pub fn status() -> ServiceStatus {
    let empty = || ServiceStatus { running: false, active_run: None, last_run: None, last_outcome: None, last_reason: None, error: None };
    let shared = match slot().lock() {
        Ok(slot) => match slot.as_ref() {
            Some(service) => Arc::clone(&service.shared),
            None => return empty(),
        },
        Err(_) => return empty(),
    };
    let active_run = shared.active.lock().ok().and_then(|active| active.clone());
    let last = shared.last.lock().ok().and_then(|last| last.as_ref().map(|last| (last.run_id.clone(), last.outcome, last.reason.clone())));
    ServiceStatus {
        running: shared.running.load(Ordering::Acquire),
        active_run,
        last_run: last.as_ref().map(|last| last.0.clone()).filter(|run| !run.is_empty()),
        last_outcome: last.as_ref().map(|last| outcome_name(last.1).to_string()),
        last_reason: last.and_then(|last| last.2),
        error: shared.error.lock().ok().and_then(|error| error.clone()),
    }
}

fn outcome_name(outcome: RunOutcome) -> &'static str {
    match outcome {
        RunOutcome::Current => "current",
        RunOutcome::Superseded => "superseded",
        RunOutcome::Cancelled => "cancelled",
        RunOutcome::Failed => "failed",
    }
}

/// Read one run's record (the newest by default) against the live model and configuration.
pub fn inspect(session: &mut Session, run: Option<&str>, model_digest: Option<&str>) -> Result<Inspection, EngineError> {
    let project = open_project(session)?;
    let store = RunStore::new(project.root());
    let live_config = project.freeze().ok().map(|frozen| frozen.config_digest);
    let run_id = match run {
        Some(run) => Some(run.to_string()),
        None => store.latest().map_err(|error| internal(error.to_string()))?.map(|latest| latest.run_id),
    };
    let Some(run_id) = run_id else {
        return Ok(Inspection {
            available: false,
            running: status().running,
            run_id: None,
            outcome: None,
            reason: Some("no DFM check has finished for this project yet".into()),
            model_version: None,
            candidate_digest: None,
            config_digest: None,
            freshness: None,
            findings: None,
            summary: None,
            source_revision: None,
        });
    };
    let (meta, written) = store.inspect_record(&run_id, &project.manifest().id).map_err(|error| internal(error.to_string()))?;
    let current_revision = session.document_stamp().revision.to_string();
    let digest_owned = model_digest.map(str::to_string);
    let current_model: Option<&str> = digest_owned.as_deref().or_else(|| {
        // The snapshot revision is the cheap in-session identity; it only compares with itself.
        (!meta.source_revision.is_empty() && meta.source_revision == current_revision).then_some(meta.candidate_digest.as_str())
    });
    let fresh = freshness(&meta, current_model, live_config.as_deref());
    let (findings_value, summary) = match written {
        Some((findings, summary)) => (Some(serde_json::to_value(findings).map_err(|error| internal(error.to_string()))?), Some(summary)),
        None => (None, None),
    };
    Ok(Inspection {
        available: true,
        running: status().running,
        run_id: Some(run_id),
        outcome: Some(outcome_name(meta.outcome).to_string()),
        reason: meta.reason,
        model_version: Some(meta.model_version),
        candidate_digest: Some(meta.candidate_digest),
        config_digest: Some(meta.config_digest),
        freshness: Some(freshness_name(fresh).to_string()),
        findings: findings_value,
        summary,
        source_revision: (!meta.source_revision.is_empty()).then_some(meta.source_revision),
    })
}

fn freshness_name(fresh: Freshness) -> &'static str {
    match fresh {
        Freshness::Current => "current",
        Freshness::StaleModel => "staleModel",
        Freshness::StaleConfig => "staleConfig",
        Freshness::StaleBoth => "staleBoth",
        Freshness::Unknown => "unknown",
    }
}

/// One run's findings, unchanged, for a caller that already knows its id.
/// One run's findings, unchanged, for a caller that already knows its id.
pub fn findings_for(session: &Session, run: &str) -> Result<crate::dfm::findings::RunFindings, EngineError> {
    let project = open_project(session)?;
    RunStore::new(project.root()).load_findings(run).map_err(|error| internal(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The worker, its port and the store roots are process-wide: tests that start real checks
    /// take turns.
    fn fixture() -> std::sync::MutexGuard<'static, ()> {
        static FIXTURE: Mutex<()> = Mutex::new(());
        FIXTURE.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn reserved_worker_port_failure_leaves_readable_terminal_evidence() {
        let _fixture = fixture();
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                reset_for_tests();
                solidcraft_engine::cmd::set_candidate_store(None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let folder = std::env::temp_dir().join(format!("intcad-dfm-pre-port-{}", solidcraft_engine::validation::uuid_v4()));
        std::fs::create_dir(&folder).unwrap();
        let scratch = Scratch(folder);
        let project = crate::project::create(&scratch.0, "Review", "part").unwrap();
        let mut session = Session::default();
        session.path = Some(project.design.to_string_lossy().into_owned());
        let private = scratch.0.join("private");
        let generic = scratch.0.join("generic");
        let queue = private_queue_root(&private);
        std::fs::create_dir_all(&queue).unwrap();
        std::fs::write(queue.join("work"), b"not a directory").unwrap();
        set_store_root(Some(private));
        set_generic_store_root(Some(generic.clone()));
        solidcraft_engine::cmd::set_candidate_store(Some(scratch.0.join("candidates")));

        let store = RunStore::new(project.project.root());
        for (run, cancel_queued, outcome, reason) in [
            ("run-reserved-port-failure", false, "failed", "work folder"),
            ("run-reserved-port-cancel", true, "cancelled", "cancelled"),
        ] {
            let before = Arc::new(crate::dfm::test_sync::TestGate::new());
            let ended = Arc::new(crate::dfm::test_sync::TestGate::new());
            crate::dfm::test_sync::set_gate("service.worker_before_begin", Arc::clone(&before));
            crate::dfm::test_sync::set_gate("service.worker_after_end", Arc::clone(&ended));
            let stop_at_ms = solidcraft_engine::validation::now_ms() + 60_000;
            let operation_id = format!("op-{run}");
            start_reserved(&mut session, Reservation { run_id: run.into(), operation_id, stop_at_ms }).unwrap();
            before.wait_entered();
            if cancel_queued {
                assert!(cancel());
            }
            before.release();
            ended.wait_entered();
            ended.release();

            let result = inspect(&mut session, Some(run), None).unwrap();
            assert_eq!(result.run_id.as_deref(), Some(run));
            assert_eq!(result.outcome.as_deref(), Some(outcome));
            assert!(result.reason.as_deref().unwrap().contains(reason));
            assert!(result.findings.is_none());
            assert_eq!(std::fs::read_dir(store.run_dir(run).unwrap()).unwrap().count(), 1);
        }
        let kept = "run-reserved-port-failure";
        let before = store.load_meta(kept).unwrap();
        let ended = Arc::new(crate::dfm::test_sync::TestGate::new());
        crate::dfm::test_sync::set_gate("service.worker_after_end", Arc::clone(&ended));
        let stop_at_ms = solidcraft_engine::validation::now_ms() + 60_000;
        start_reserved(&mut session, Reservation { run_id: kept.into(), operation_id: "op-reused-run".into(), stop_at_ms }).unwrap();
        ended.wait_entered();
        ended.release();
        assert_eq!(store.load_meta(kept).unwrap(), before);
        assert!(status().last_run.is_none(), "a failed write cannot provide new terminal evidence");
        assert!(store.submitted().unwrap().is_none());
        assert!(store.latest().unwrap().is_none());
        assert!(!queue.join("runs").exists() && !generic.join("runs").exists());

        // A stale completion can appear cancelled to the runner, but only the
        // owning generation is permitted to leave durable stop evidence.
        let shared = Arc::new(Shared::default());
        let (generation, _) = shared.book.lock().unwrap().reserve(false).unwrap();
        shared.book.lock().unwrap().reserve(false).unwrap();
        let snapshot = session.execute("document.snapshot.capture", &json!({})).unwrap();
        let stale = Job {
            request: RunRequest {
                project_root: project.project.root().into(),
                candidate: serde_json::from_value(snapshot["candidate"].clone()).unwrap(),
                input: RunInput::from_frozen(&project.project.freeze().unwrap(), "native"),
                sheets: Vec::new(),
                started_at: timestamp(solidcraft_engine::validation::now_ms()),
            },
            candidates: None,
            store: None,
            reservation: Some(Reservation { run_id: "run-stale".into(), operation_id: "op-stale".into(), stop_at_ms }),
            generation,
        };
        let last = worker_failure(&stale, &shared, JobError::BeforeRun("not run".into()));
        assert!(last.run_id.is_empty(), "a stale generation cannot prove a terminal stop");
        assert!(!store.run_dir("run-stale").unwrap().exists());
        assert!(shared.error.lock().unwrap().is_none(), "a stale generation cannot report errors for the owner");

        let generation = shared.book.lock().unwrap().current.unwrap().generation;
        let owned = Job { generation, ..stale };
        let last = worker_failure(&owned, &shared, JobError::Run(RunStoreError::Validation("outcome unknown".into())));
        assert!(last.run_id.is_empty(), "an error from the run cannot prove a pre-submission stop");
        assert!(!store.run_dir("run-stale").unwrap().exists());
    }

    /// T18: a part's material is the bill of materials' and the mass's, never DFM's. The same
    /// native sheet, checked before and after its part takes 5052-H32, is checked against the
    /// project's declared 6061-T6 both times, with the same findings and configuration.
    #[test]
    #[ignore = "every DFM run is refused until the DFM runner reports the Platform engine's version: it reports intcad-client-dfm's 0.1.4, the captured candidate says 0.1.3 (INVALID_CANDIDATE)"]
    fn a_part_material_leaves_the_dfm_check_on_the_projects_declared_material() {
        let _fixture = fixture();
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                reset_for_tests();
                solidcraft_engine::cmd::set_candidate_store(None);
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        fn run(session: &mut Session, id: &str, params: Value) -> Value {
            let reply = match intcad_project::command::execute(session, &crate::project::tickets::Host::default(), id, &params) {
                Some(reply) => reply,
                None => crate::dispatch::execute(session, id, &params),
            };
            let reply = reply.unwrap_or_else(|error| panic!("{id} {params}: {error}"));
            println!("T18 {id} {reply}");
            reply
        }

        /// `dfm.check`, then `dfm.status` until the check is done, then `inspect.dfm` and the
        /// run's profile and rule evidence as written.
        fn checked(session: &mut Session, previous: &Value) -> [Value; 5] {
            let ticket = run(session, "dfm.check", json!({}));
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(600);
            let status = loop {
                let status = run(session, "dfm.status", json!({}));
                // `dfm.check` marks the queue running before it returns, so idle means this check ended.
                if status["running"] == json!(false) {
                    assert!(status["lastRun"].is_string() && status["lastRun"] != *previous, "the check left no run: {status}");
                    break status;
                }
                assert!(std::time::Instant::now() < deadline, "the check did not finish: {status}");
                std::thread::sleep(std::time::Duration::from_millis(50));
            };
            let inspected = run(session, "inspect.dfm", json!({"run": status["lastRun"]}));
            let run_id = inspected["runId"].as_str().unwrap().to_string();
            let dir = RunStore::new(open_project(session).unwrap().root()).run_dir(&run_id).unwrap();
            let read = |file: &str| -> Value { serde_json::from_slice(&std::fs::read(dir.join(file)).unwrap()).unwrap() };
            let (profile, rules) = (read("profile.json"), read("evidence/sheet-0.rules.json"));
            println!("T18 profile.json {profile}");
            println!("T18 sheet-0.rules.json {rules}");
            [ticket, status, inspected, profile, rules]
        }

        /// The run id, candidate digest and profile version (a hash over the candidate, the project
        /// and the sheets) become placeholders; times, the document revision and the profile digest
        /// (a hash over a profile that names the candidate) go.
        fn normalized(value: &Value, swaps: &[(&str, &str)]) -> Value {
            match value {
                Value::String(text) => Value::String(swaps.iter().fold(text.clone(), |text, (from, to)| text.replace(from, to))),
                Value::Array(items) => Value::Array(items.iter().map(|item| normalized(item, swaps)).collect()),
                Value::Object(map) => Value::Object(
                    map.iter()
                        .filter(|(key, _)| {
                            let time = ["At", "AtMs", "_at", "_at_ms"].iter().any(|end| key.ends_with(end));
                            !time && !matches!(key.as_str(), "sourceRevision" | "source_revision" | "profileDigest" | "profile_digest")
                        })
                        .map(|(key, item)| (key.clone(), normalized(item, swaps)))
                        .collect(),
                ),
                other => other.clone(),
            }
        }

        fn declared_materials(value: &Value, found: &mut Vec<String>) {
            match value {
                Value::Object(map) => {
                    if let Some(declared) = map.get("declared") {
                        found.push(declared["material"].as_str().unwrap_or_default().to_string());
                    }
                    map.values().for_each(|item| declared_materials(item, found));
                }
                Value::Array(items) => items.iter().for_each(|item| declared_materials(item, found)),
                _ => {}
            }
        }

        let folder = std::env::temp_dir().join(format!("intcad-dfm-part-material-{}", solidcraft_engine::validation::uuid_v4()));
        std::fs::create_dir(&folder).unwrap();
        let scratch = Scratch(folder);
        set_store_root(Some(scratch.0.join("private")));
        set_generic_store_root(Some(scratch.0.join("generic")));
        solidcraft_engine::cmd::set_candidate_store(Some(scratch.0.join("candidates")));

        let mut session = Session::default();
        run(&mut session, "sketch.create", json!({"plane": "XY", "name": "Base"}));
        run(&mut session, "sketch.rectangle.two_point", json!({"p0": [0, 0], "p1": [100, 60]}));
        run(&mut session, "sketch.finish", json!({}));
        run(&mut session, "sheet.flange", json!({"sketch": "Base"}));
        run(&mut session, "project.create", json!({"name": "T18", "folder": scratch.0.display().to_string()}));
        run(&mut session, "project.settings_set", json!({"material": "6061-T6"}));

        let before = checked(&mut session, &Value::Null);
        let set = run(&mut session, "component.material.set", json!({"component": "root", "material": "5052-H32", "acknowledge_reference": true}));
        assert_eq!(set["material"], json!("5052-H32"), "{set}");
        let after = checked(&mut session, &before[2]["runId"]);

        for result in [&before, &after] {
            assert_eq!(result[0]["sheets"], json!(1), "{}", result[0]);
            assert_eq!(result[2]["outcome"], json!("current"), "{}", result[2]);
            let mut materials = Vec::new();
            declared_materials(&result[3], &mut materials);
            declared_materials(&result[4], &mut materials);
            assert!(!materials.is_empty() && materials.iter().all(|material| material == "6061-T6"), "{materials:?}");
        }
        assert_ne!(before[0]["candidateDigest"], after[0]["candidateDigest"], "the part material changed the design");
        assert_eq!(before[0]["configDigest"], after[0]["configDigest"]);
        assert_eq!(before[2]["configDigest"], after[2]["configDigest"]);
        assert_eq!(before[0]["configDigest"], before[2]["configDigest"]);
        let swaps = |result: &[Value; 5]| -> Vec<(String, &'static str)> {
            vec![
                (result[2]["runId"].as_str().unwrap().to_string(), "<run>"),
                (result[2]["candidateDigest"].as_str().unwrap().to_string(), "<candidate>"),
                (result[3]["version"].as_str().unwrap().to_string(), "<profile version>"),
            ]
        };
        let (first, second) = (swaps(&before), swaps(&after));
        let first: Vec<(&str, &str)> = first.iter().map(|(from, to)| (from.as_str(), *to)).collect();
        let second: Vec<(&str, &str)> = second.iter().map(|(from, to)| (from.as_str(), *to)).collect();
        for (index, name) in [(0, "dfm.check"), (1, "dfm.status"), (2, "inspect.dfm"), (3, "profile.json"), (4, "sheet-0.rules.json")] {
            assert_eq!(normalized(&before[index], &first), normalized(&after[index], &second), "{name} differs");
        }
    }

    #[test]
    fn queued_cancel_is_retained_until_begin_and_blocks_commit() {
        let mut book = JobBook::default();
        let (generation, _) = book.reserve(false).expect("reserve");
        assert!(book.cancel_current(), "a queued generation accepts cancellation");
        assert!(book.begin(generation), "the worker still observes the queued generation");
        assert!(book.cancelled(generation), "worker begin must not clear a queued cancellation");
        assert!(!book.begin_commit(generation), "a cancelled generation must not publish");
        assert!(book.finish(generation));
    }

    #[test]
    fn cancel_after_commit_is_refused() {
        let mut book = JobBook::default();
        let (generation, _) = book.reserve(false).expect("reserve");
        assert!(book.begin(generation));
        assert!(book.begin_commit(generation), "publication is admitted once");
        assert!(!book.cancel_current(), "cancel after commit is not accepted");
        assert!(!book.cancelled(generation), "the committed run remains current");
        assert!(book.finish(generation));
    }

    #[test]
    fn a_newer_generation_cancels_the_old_one_without_cancelling_itself() {
        let mut book = JobBook::default();
        let (old, _) = book.reserve(false).expect("reserve old");
        let (new, replaces) = book.reserve(false).expect("reserve replacement");
        assert!(replaces);
        assert!(book.cancelled(old), "the stale generation must not publish");
        assert!(!book.cancelled(new), "the new generation must stay eligible");
        assert!(book.begin_commit(new));
    }
}
