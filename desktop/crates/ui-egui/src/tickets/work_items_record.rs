//! Saved changes that are not recorded yet, and the Work Items record status (#93).
//!
//! On a project open or an explicit panel refresh this calls `recover` for an interrupted
//! journal, then lists the tracked saved modifications `record_current` can adopt. A new design
//! file never committed is not listed: it records only through the save path. The banner is
//! read-only until the person clicks **Record now**; the record worker re-reads the list right
//! before recording, so no path is accepted from the page or from an older refresh.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};

use intcad_project::work_items::{RefusalReason, PageError,
    DiscardConfirmation, DiscardOutcome, Git, Lock, Presence, Recovery, RecoveryArchive,
    RestoreConflict, RestoreOutcome, Situation, WorkItems, discard_publication_archive_tracked,
    keep_recovery_archive_tracked, recovery_archives, restore_recovery_archive_tracked, snapshot_saved,
    record_banner,
};

use crate::SolveApp;

/// Identity captured at the owner/worker boundary. Preserve the filesystem spelling,
/// while using the project path helper's separator and case rules on Windows.
#[derive(Clone, Debug)]
pub(crate) struct RootKey {
    path: PathBuf,
    project_id: Option<String>,
    #[cfg(windows)]
    identity: PathBuf,
}

impl RootKey {
    pub(crate) fn new(path: &std::path::Path) -> Self {
        let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
        let path = intcad_project::path::canonical_with_missing(&absolute).unwrap_or(absolute);
        Self {
            #[cfg(windows)]
            identity: PathBuf::from(path.to_string_lossy().replace('\\', "/").to_lowercase()),
            project_id: intcad_project::project::Project::manifest_id(&path),
            path,
        }
    }

    fn identity(&self) -> &std::path::Path {
        #[cfg(windows)]
        { &self.identity }
        #[cfg(not(windows))]
        { &self.path }
    }

    pub(crate) fn as_path(&self) -> &std::path::Path { &self.path }

    /// A path-based worker must prove the same valid project after opening it.
    pub(crate) fn verifies_opened(&self, path: &std::path::Path) -> bool {
        self.project_id.is_some() && Self::new(path) == *self
    }

    pub(super) fn matches_path_spelling(&self, path: &std::path::Path) -> bool {
        #[cfg(windows)]
        {
            intcad_project::path::plain_path(path).is_ok_and(|path| {
                self.identity == PathBuf::from(path.to_string_lossy().replace('\\', "/").to_lowercase())
            })
        }
        #[cfg(not(windows))]
        { self.path == path }
    }

    fn verify(&self) -> Identity {
        match intcad_project::project::Project::manifest_id(&self.path) {
            Some(id) if self.project_id.as_ref() == Some(&id) => Identity::Current,
            Some(id) => Identity::Different(id),
            None => Identity::Unknown,
        }
    }
}

pub(super) enum Identity {
    Current,
    Unknown,
    Different(String),
}

type IdentityChecks = Vec<(RootKey, Identity)>;
const IDENTITY_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Default)]
struct CheckoutCache {
    paths: BTreeMap<String, Option<RootKey>>,
    known: BTreeMap<PathBuf, RootKey>,
    unavailable: BTreeSet<RootKey>,
    revision: u64,
    next_check: Option<Instant>,
    probe: Option<(u64, mpsc::Receiver<IdentityChecks>)>,
}

impl std::ops::Deref for RootKey {
    type Target = std::path::Path;
    fn deref(&self) -> &Self::Target { self.as_path() }
}

impl PartialEq for RootKey {
    fn eq(&self, other: &Self) -> bool {
        self.identity() == other.identity() && self.project_id == other.project_id
    }
}

impl Eq for RootKey {}

impl PartialOrd for RootKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}

impl Ord for RootKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.identity().cmp(other.identity()).then_with(|| self.project_id.cmp(&other.project_id))
    }
}

/// One file in **Inspect**: its committed blob and the blob of the bytes in the checkout now.
#[derive(Clone, Debug, Serialize)]
pub struct InspectEntry {
    pub path: String,
    pub base: Option<String>,
    pub current: Option<String>,
}

/// A writer-lock marker this project open did not retire. `pid` is diagnostic only; staleness is
/// decided by the guard's kernel lock, never by the PID.
#[derive(Clone, Debug, Serialize)]
pub struct LockNotice {
    pub pid: Option<u32>,
    pub error: Option<PageError>,
}

/// What an interrupted checked-out publication left for the person to see.
/// A scan waiting for this checkout's writers to settle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RecoveryWait {
    pub waiting: bool,
    #[serde(rename = "canForce")]
    pub can_force: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RecoveryNotice {
    pub completed: bool,
    pub undone: bool,
    /// A confirmed publication was settled without writing anything.
    pub not_applied: bool,
}

/// An interrupted publication recovery running on a worker, so the owner never blocks on Git.
struct RecoveryRun {
    root: RootKey,
    result: std::sync::mpsc::Receiver<RecoveryReply>,
    account: AccountEpoch,
}

struct RecoveryReply {
    result: Result<Vec<Recovery>, PageError>,
    may_have_written: bool,
}

struct RecoverySettlement {
    root: RootKey,
    account: AccountEpoch,
    reply: RecoveryReply,
    stamp: CompletionStamp,
}

/// The Inspect action reading the reported paths on a worker, so the window never waits on Git.
pub struct InspectRun {
    root: RootKey,
    started: std::time::Instant,
    ctx: egui::Context,
    result: std::sync::mpsc::Receiver<InspectReply>,
}

struct InspectReply {
    paths: Vec<String>,
    can_record: bool,
    result: Result<Vec<InspectEntry>, PageError>,
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_RECOVERY_GATE: std::cell::Cell<Option<std::sync::mpsc::Receiver<()>>> = const { std::cell::Cell::new(None) };
    static TEST_FAIL_RECOVERY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Host tests: outcomes a recovery worker returns for a checkout instead of reading a journal.
#[cfg(feature = "test-support")]
static TEST_RECOVERY_OUTCOMES: std::sync::Mutex<std::collections::BTreeMap<RootKey, Vec<Recovery>>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(feature = "test-support")]
pub(super) fn test_set_recovery_outcomes(root: &std::path::Path, outcomes: Vec<Recovery>) {
    TEST_RECOVERY_OUTCOMES.lock().expect("test recovery outcomes").insert(RootKey::new(root), outcomes);
}

#[cfg(feature = "test-support")]
fn take_test_recovery_outcomes(root: &RootKey) -> Option<Vec<Recovery>> {
    TEST_RECOVERY_OUTCOMES.lock().expect("test recovery outcomes").remove(root)
}

/// Host tests: outcomes a lock-recovery worker returns for a checkout.
#[cfg(feature = "test-support")]
static TEST_LOCK_OUTCOMES: std::sync::Mutex<std::collections::BTreeMap<RootKey, Vec<Recovery>>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(feature = "test-support")]
pub(super) fn test_set_lock_outcomes(root: &std::path::Path, outcomes: Vec<Recovery>) {
    TEST_LOCK_OUTCOMES.lock().expect("test lock outcomes").insert(RootKey::new(root), outcomes);
}

#[cfg(feature = "test-support")]
fn take_test_lock_outcomes(root: &RootKey) -> Option<Vec<Recovery>> {
    TEST_LOCK_OUTCOMES.lock().expect("test lock outcomes").remove(root)
}

#[cfg(feature = "test-support")]
thread_local! {
    static TEST_INSPECT_GATE: std::cell::Cell<Option<std::sync::mpsc::Receiver<()>>> = const { std::cell::Cell::new(None) };
}

#[cfg(feature = "test-support")]
pub(super) fn test_inspect_gate() -> std::sync::mpsc::Sender<()> {
    let (send, receive) = std::sync::mpsc::channel();
    TEST_INSPECT_GATE.set(Some(receive));
    send
}

#[cfg(feature = "test-support")]
fn take_inspect_gate() -> Option<std::sync::mpsc::Receiver<()>> {
    TEST_INSPECT_GATE.take()
}

/// Host tests: make the next recovery worker stop with an error instead of reading a journal.
#[cfg(feature = "test-support")]
pub(super) fn test_fail_next() {
    TEST_FAIL_RECOVERY.set(true);
}

#[cfg(feature = "test-support")]
pub(super) fn test_gate() -> std::sync::mpsc::Sender<()> {
    let (send, receive) = std::sync::mpsc::channel();
    TEST_RECOVERY_GATE.set(Some(receive));
    send
}

#[cfg(feature = "test-support")]
fn take_test_gate() -> Option<std::sync::mpsc::Receiver<()>> {
    TEST_RECOVERY_GATE.take()
}

/// Host tests: seed both pending archive decisions for an archive already listed.
#[cfg(feature = "test-support")]
pub fn test_set_pending_archive_decisions(app: &mut SolveApp, action: &str) {
    use intcad_project::work_items::{DiscardConfirmation, RestoreConflict};
    let root = shown_checkout(app).expect("a test decision has a project");
    app.tickets.work_items_record.restore_confirm.insert(root.clone(), vec![RestoreConflict {
        action: action.into(), path: "Box.sc".into(), current_size: Some(1),
        current_sha256: Some("0".repeat(64)), saved_size: 1, saved_sha256: "1".repeat(64),
    }]);
    app.tickets.work_items_record.discard_confirm.insert(root, DiscardConfirmation {
        action: action.into(), paths: vec!["Box.sc".into()],
    });
}

/// The saved changes banner, read once per project open or panel refresh.
#[derive(Default)]
pub struct State {
    scanned: Option<String>,
    scanned_without_writer: bool,
    pub paths: Vec<String>,
    can_record: bool,
    /// Directories `recover` preserved because neither the old nor the new state could be proven.
    pub manual: Vec<String>,
    /// Adoption archives a person can restore or keep from the banner.
    pub archives: Vec<RecoveryArchive>,
    kept_archive: Option<(RootKey, PathBuf)>,
    /// A differing current file waiting for the person's explicit replacement confirmation.
    restore_confirm: BTreeMap<RootKey, Vec<RestoreConflict>>,
    /// An unfinished delivery waiting for the person's explicit discard confirmation.
    discard_confirm: BTreeMap<RootKey, DiscardConfirmation>,
    pub inspect: Option<Vec<InspectEntry>>,
    pub error: Option<PageError>,
    /// Late worker errors kept with the checkout that admitted the work, never shown on another.
    owner_errors: BTreeMap<RootKey, PageError>,
    /// A live or interrupted writer lock the page must show with its **Recover** action.
    pub lock: Option<LockNotice>,
    /// A journal whose writer has not been proved to have stopped.
    journal_recovery_blocked: bool,
    /// A checked-out publication this scan finished or restored.
    pub recovered: Option<RecoveryNotice>,
    /// When a scan first found a save or load still writing.
    deferred_since: Option<std::time::Instant>,
    /// The root the wait belongs to; a project change resets it.
    deferred_root: Option<RootKey>,
    /// The page's visible wait, or `None` when no scan is deferred.
    pub wait: Option<RecoveryWait>,
    /// Every root with at least one design open in this window. A close/reopen is a new open.
    open_roots: BTreeSet<RootKey>,
    /// Roots whose one automatic project-open recovery is still available.
    project_open: BTreeSet<RootKey>,
    /// Roots whose admitted write or explicit recovery waits for the first real scan.
    pending_recovery: BTreeSet<RootKey>,
    /// Checkouts that could not settle a live recovery admission while signed out.
    /// The value says whether an interruption was confirmed (rather than unreadable).
    paused_recovery: BTreeMap<RootKey, bool>,
    account_epoch: AccountEpoch,
    /// The page's Recover action after an incomplete publication, running on a worker.
    recovering: Option<RecoveryRun>,
    /// The page's Inspect action, reading the reported blobs on a worker.
    pub inspecting: Option<InspectRun>,
    /// The page's lock Recover action, proving and retiring a writer marker on a worker.
    locking: Option<RecoveryRun>,
    /// Host tests: outcomes the next allowed scan applies instead of reading a journal.
    #[cfg(feature = "test-support")]
    pub test_recovery: Option<Vec<Recovery>>,
    /// The last terminal result of a write in each project. It outlives the view that reported
    /// it: a reload, a tab switch, a context bump and a hidden panel do not clear it.
    notices: BTreeMap<RootKey, ProjectNotices>,
    shown_root: Option<RootKey>,
    checkout_cache: CheckoutCache,
    next_completion: u64,
    deferred_writes: Vec<(WriteReport, CompletionStamp)>,
    deferred_recoveries: Vec<RecoverySettlement>,
}

/// The account generation that earned a write. A job captures it when it starts; a completion
/// from another account may report its bytes but cannot admit recovery under the new session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct AccountEpoch(u64);

impl AccountEpoch {
    pub(crate) fn value(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct CompletionStamp {
    sequence: u64,
    at: u64,
}

pub(super) fn capture_completion(app: &mut SolveApp) -> CompletionStamp {
    let next = &mut app.tickets.work_items_record.next_completion;
    *next = next.checked_add(1).expect("Work Items completion sequence exhausted");
    CompletionStamp { sequence: *next, at: notice_now() }
}

pub(super) fn changed_checkout() -> PageError {
    PageError::refused(RefusalReason::CheckoutChanged, "the project checkout changed before the recording began")
}

pub(crate) fn account_epoch(app: &SolveApp) -> AccountEpoch {
    app.tickets.work_items_record.account_epoch
}

/// What a write-shaped request actually did. `started` means it was admitted and a worker for
/// `root` began; it may have written. Refusals, spawn failures and read-only replies set false.
pub struct WriteReport {
    root: RootKey,
    started: bool,
    account: AccountEpoch,
    /// The terminal result this write left for the person, set only where the typed outcome is
    /// known. It is text about the project, never an admission: a stale account's completion may
    /// still report its bytes.
    notice: Option<WriteNotice>,
    effect: WriteEffect,
    operation: OwnerOperation,
}

enum WriteEffect {
    JournalCapable,
    WindowDelivery(Vec<String>),
    ResolveJournal,
    NoticeOnly,
    KeptArchive { directory: PathBuf, settled_target: Option<String> },
}

impl WriteReport {
    fn journal(root: RootKey, may_have_written: bool, account: AccountEpoch, notice: Option<WriteNotice>, operation: OwnerOperation) -> Self {
        Self { root, started: may_have_written, account, notice, effect: WriteEffect::JournalCapable, operation }
    }

    pub(super) fn window_action(root: RootKey, account: AccountEpoch, may_have_written: bool) -> Self {
        Self::journal(root, may_have_written, account, None, OwnerOperation::Record)
    }

    pub(crate) fn record(root: RootKey, result: Result<&intcad_project::work_items::RecordOutcome, std::sync::mpsc::RecvError>, account: AccountEpoch) -> Self {
        use intcad_project::work_items::RecordOutcome;
        let wrote = matches!(result, Ok(RecordOutcome::Recorded { .. } | RecordOutcome::NotRecorded { published: true, .. }) | Err(_));
        Self::journal(root, wrote, account, None, OwnerOperation::Record)
    }

    pub(super) fn goal(root: RootKey, publication: &intcad_project::work_items::panel::GoalPublication, account: AccountEpoch) -> Self {
        use intcad_project::work_items::panel::GoalPublication;
        Self::journal(root, matches!(publication, GoalPublication::Recorded { .. } | GoalPublication::Uncertain { .. }), account, None, OwnerOperation::Record)
    }

    pub(super) fn delivery(root: RootKey, result: &intcad_project::work_items::panel::DeliveryChangeOutcome, account: AccountEpoch, notice: Option<WriteNotice>) -> Self {
        use intcad_project::work_items::panel::DeliveryChangeOutcome;
        let wrote = matches!(result, DeliveryChangeOutcome::Recorded { .. } | DeliveryChangeOutcome::Uncertain { .. }
            | DeliveryChangeOutcome::RecordedNeedsRecovery { .. });
        Self::journal(root, wrote, account, notice, OwnerOperation::Delivery)
    }

    pub(super) fn window_delivery(
        root: RootKey, account: AccountEpoch, delivery: intcad_project::work_items::Delivery, notice: Option<WriteNotice>,
    ) -> Self {
        let paths = if delivery.checked_out { delivery.paths } else { Vec::new() };
        Self { effect: WriteEffect::WindowDelivery(paths), ..Self::journal(root, true, account, notice, OwnerOperation::Delivery) }
    }

    pub(super) fn comparison(
        root: RootKey,
        result: &Result<intcad_project::work_items::panel::ComparisonDeliveryOutcome, intcad_project::work_items::panel::ComparisonFailure>,
        account: AccountEpoch,
        notice: Option<WriteNotice>,
    ) -> Self {
        use intcad_project::work_items::panel::ComparisonDeliveryOutcome;
        let wrote = match result {
            Ok(ComparisonDeliveryOutcome::Recorded { .. }) => true,
            Ok(ComparisonDeliveryOutcome::Replayed) => false,
            Err(failure) => failure.may_have_written(),
        };
        Self::journal(root, wrote, account, notice, OwnerOperation::Delivery)
    }

    fn recovery(root: RootKey, may_have_written: bool, account: AccountEpoch) -> Self {
        Self { effect: WriteEffect::ResolveJournal, ..Self::journal(root, may_have_written, account, None, OwnerOperation::Recovery) }
    }

    fn notice_only(root: RootKey, may_have_written: bool, account: AccountEpoch) -> Self {
        Self { effect: WriteEffect::NoticeOnly, ..Self::journal(root, may_have_written, account, None, OwnerOperation::Record) }
    }

    pub(super) fn contribution(
        root: RootKey,
        reply: Result<&intcad_project::work_items::contribution::ContributionStartCompletion, std::sync::mpsc::TryRecvError>,
        account: AccountEpoch,
    ) -> Self {
        let wrote = match reply {
            Ok(reply) => reply.may_have_written(),
            Err(error) => error == std::sync::mpsc::TryRecvError::Disconnected,
        };
        Self::notice_only(root, wrote, account)
    }
}

/// The class of a terminal Work Items write result. `Recorded` is success; the other two keep a
/// hold and must never be retried automatically or shown as success.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeOutcome {
    Recorded,
    Uncertain,
    NeedsRecovery,
}

/// What a terminal write did, in the words the page says it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeOperation {
    Delivered,
    DeliveryUndone,
    FileRestored,
}

/// A terminal write result the host keeps outside the view state that a design reload destroys.
/// It is keyed by project root in [`State::notices`]; the page shows only its own project's.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteNotice {
    pub operation: NoticeOperation,
    pub outcome: NoticeOutcome,
    /// The Work Item id (`goal`), kept for the technical details.
    pub item: String,
    /// Its display key or title, when the panel still knew it. The page falls back to a path.
    pub item_name: Option<String>,
    /// Designs the write installed in this project.
    pub paths: Vec<String>,
    /// The restored file, when the operation is a one-file restore.
    pub file: Option<String>,
    /// The account id the write was recorded for, in the same form as
    /// `workItemsSelfActor.human`, so the page can tell the person's own writes from another's.
    pub actor: Option<String>,
    /// Milliseconds since the Unix epoch, formatted by the page in the reader's language.
    pub at: u64,
    pub commit: String,
    pub receipt_path: String,
    pub target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<PageError>,
}

#[derive(Default)]
struct ProjectNotices {
    warnings: Vec<NoticeEntry>,
    warnings_overflow: bool,
    recorded: Option<NoticeEntry>,
    latest_result: Option<(AccountEpoch, u64)>,
}

const MAX_UNVERIFIED_NOTICES: usize = 4;

impl ProjectNotices {
    fn add_warning(&mut self, entry: NoticeEntry) {
        if let Some(index) = self.warnings.iter().position(|old| old.notice.target == entry.notice.target) {
            if self.warnings[index].order > entry.order {
                self.warnings_overflow = true;
                return;
            }
            self.warnings.remove(index);
        }
        // Display time is distinct from retention priority: keep newer account
        // evidence when space runs out, but list the kept results by completion.
        let index = self.warnings.partition_point(|old| old.order.1 > entry.order.1);
        self.warnings.insert(index, entry);
        if self.warnings.len() > MAX_UNVERIFIED_NOTICES {
            let oldest = self.warnings.iter().enumerate().min_by_key(|(_, entry)| entry.order)
                .expect("the warning list exceeded its limit").0;
            self.warnings.remove(oldest);
            self.warnings_overflow = true;
        }
    }
}

struct NoticeEntry {
    notice: WriteNotice,
    order: (AccountEpoch, u64),
    /// Facts and wording stay stable until the locale changes. Only action availability
    /// is derived from live state each frame.
    cached_page: RefCell<Option<(&'static str, Value)>>,
}

impl NoticeEntry {
    fn new(mut notice: WriteNotice, account: AccountEpoch, stamp: CompletionStamp) -> Self {
        notice.at = stamp.at;
        Self { notice, order: (account, stamp.sequence), cached_page: RefCell::new(None) }
    }
}

impl WriteNotice {
    fn message_ids(&self) -> (&'static str, &'static str) {
        use NoticeOperation::*;
        use NoticeOutcome::*;
        let headline = match (self.operation, self.outcome) {
            (Delivered, Recorded) if !self.paths.is_empty() => "ui.work_items_notice_delivered_designs",
            (Delivered, Recorded) => "ui.work_items_notice_delivered",
            (DeliveryUndone, Recorded) if !self.paths.is_empty() => "ui.work_items_notice_undone_designs",
            (DeliveryUndone, Recorded) => "ui.work_items_notice_undone",
            (FileRestored, Recorded) => "ui.work_items_notice_restored",
            (Delivered, Uncertain | NeedsRecovery) => "ui.work_items_notice_attempt_delivery",
            (DeliveryUndone, Uncertain | NeedsRecovery) => "ui.work_items_notice_attempt_undo",
            (FileRestored, Uncertain | NeedsRecovery) => "ui.work_items_notice_attempt_restore",
        };
        let summary = match self.outcome {
            Recorded => "ui.work_items_notice_recorded",
            Uncertain => "ui.work_items_notice_uncertain",
            NeedsRecovery => "ui.work_items_notice_needs_recovery",
        };
        (headline, summary)
    }
}

/// Display identity of a confirmed operation, pinned before publication can leave the view.
pub(super) struct NoticeSubject {
    operation: NoticeOperation,
    item: String,
    item_name: Option<String>,
    file: Option<String>,
    actor: Option<String>,
}

impl NoticeSubject {
    pub(super) fn capture(state: &super::State, operation: NoticeOperation, item: String, file: Option<String>) -> Self {
        Self {
            operation,
            item_name: state.work_items.item_name(&item),
            item,
            file,
            actor: super::self_account(state).map(str::to_owned),
        }
    }

    /// The actor the change records as, when it is not the person: the Assistant's window work
    /// writes as `agent <name> for <account>`, and its notice says so (INT-1654).
    pub(super) fn recorded_as(mut self, actor: String) -> Self {
        self.actor = Some(actor);
        self
    }

    pub(super) fn finish(
        self, outcome: NoticeOutcome, target: String, commit: String, receipt_path: String,
        paths: Vec<String>, error: Option<PageError>,
    ) -> WriteNotice {
        WriteNotice {
            operation: self.operation, outcome, item: self.item, item_name: self.item_name,
            file: self.file, actor: self.actor, at: notice_now(), target, commit, receipt_path, paths, error,
        }
    }
}

impl NoticeEntry {
    fn page(&self, root: &std::path::Path, primary_action: Option<&str>) -> Value {
        let language = crate::i18n::language();
        let mut cached = self.cached_page.borrow_mut();
        if cached.as_ref().is_none_or(|(written, _)| *written != language) {
            let (headline, summary) = self.notice.message_ids();
            let filename = |path: &str| std::path::Path::new(path).file_name()
                .and_then(|name| name.to_str()).map(str::to_owned);
            let file = self.notice.file.as_deref().and_then(filename);
            let item = self.notice.item_name.clone().or_else(|| self.notice.paths.first().and_then(|path| filename(path)));
            let designs = self.notice.paths.iter().filter_map(|path| filename(path)).collect::<Vec<_>>().join(", ");
            let project = crate::i18n::tr_reading("ui.work_items_notice_project");
            let mut page = serde_json::to_value(&self.notice).expect("serializable write notice");
            page["root"] = json!(root);
            let title = if self.notice.outcome == NoticeOutcome::Recorded {
                "ui.work_items_notice_title"
            } else {
                "ui.work_items_notice_warning_title"
            };
            page["title"] = json!(crate::i18n::tr_reading(title));
            page["headline"] = json!(crate::i18n::format_reading(headline, &[
                ("item", item.as_deref().unwrap_or(project)),
                ("file", file.as_deref().unwrap_or(project)),
                ("designs", &designs),
            ]));
            page["summary"] = json!(crate::i18n::tr_reading(summary));
            *cached = Some((language, page));
        }
        let mut page = cached.as_ref().expect("notice presentation was prepared").1.clone();
        page["primaryAction"] = json!(primary_action);
        page
    }
}

/// The current time a notice records, in milliseconds since the Unix epoch.
pub fn notice_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
}

/// Sign-out, account switch and refused sign-in revoke the old account's write admissions.
/// Signing in does not earn an admission: a signed-out account cannot start a write.
pub fn account_changed(app: &mut SolveApp) {
    let state = &mut app.tickets.work_items_record;
    state.account_epoch = AccountEpoch(state.account_epoch.0.wrapping_add(1));
    state.pending_recovery.clear();
    state.paused_recovery.retain(|root, _| state.project_open.contains(root));
}

#[cfg(feature = "test-support")]
pub(super) fn test_write_recovery_admitted(app: &SolveApp) -> bool {
    !app.tickets.work_items_record.pending_recovery.is_empty()
}

/// A read, retry or refused request: invalidate the scan only. Never admits recovery and never
/// touches a pending decision.
pub fn read_again(app: &mut SolveApp) {
    app.tickets.work_items_record.scanned = None;
    app.tickets.work_items_record.inspect = None;
}

/// The one entry point for a write-shaped result. A started write admits its own root's first
/// real rescan and invalidates only that root's decisions, and only under the account that
/// earned it. Everything else behaves exactly like a read. A started write's terminal notice is
/// kept even when its account has since changed: the bytes are a fact about the project, not an
/// admission to act under the new account.
pub fn write_finished(app: &mut SolveApp, report: WriteReport) {
    let stamp = capture_completion(app);
    match verify_checkout(app, &report.root) {
        Identity::Current => apply_write_report(app, report, stamp),
        Identity::Unknown if report.started => app.tickets.work_items_record.deferred_writes.push((report, stamp)),
        _ => {}
    }
}

pub(super) fn apply_write_report(app: &mut SolveApp, report: WriteReport, stamp: CompletionStamp) {
    let WriteReport { root, started, account, notice, effect, .. } = report;
    if let WriteEffect::WindowDelivery(paths) = &effect && !paths.is_empty() {
        super::queue_reload_paths(app, &root, paths.clone());
    }
    if account != account_epoch(app) {
        if started && let Some(notice) = notice {
            let project = app.tickets.work_items_record.notices.entry(root).or_default();
            let entry = NoticeEntry::new(notice, account, stamp);
            if entry.notice.outcome == NoticeOutcome::Recorded {
                if project.latest_result.is_none_or(|order| order <= entry.order) {
                    project.latest_result = Some(entry.order);
                    project.recorded = Some(entry);
                }
            } else {
                project.add_warning(entry);
            }
        }
        return;
    }
    if !matches!(effect, WriteEffect::NoticeOnly) {
        read_again(app);
    }
    if let WriteEffect::KeptArchive { directory, settled_target } = effect {
        let state = &mut app.tickets;
        if let Some(target) = settled_target {
            state.work_items.clear_delivery_recovery_hold(&root, &target);
            state.work_items_goal.clear_delivery_hold(&root, &target);
            if let Some(project) = state.work_items_record.notices.get_mut(&root) {
                project.warnings.retain(|entry| entry.notice.target != target);
            }
        }
        state.work_items_record.kept_archive = Some((root, directory));
        return;
    }
    if started {
        update_notices(&mut app.tickets.work_items_record, &root, notice, &effect, account, stamp);
    }
    if !started || matches!(effect, WriteEffect::NoticeOnly) {
        return;
    }
    let state = &mut app.tickets.work_items_record;
    state.restore_confirm.remove(&root);
    state.discard_confirm.remove(&root);
    state.pending_recovery.insert(root);
}

pub(super) fn report_new_notice_only_write(
    app: &mut SolveApp, completion: Option<intcad_project::work_items::panel::CompletedPanelWrite>, account: AccountEpoch,
) {
    if let Some(completion) = completion {
        write_finished(app, WriteReport::notice_only(RootKey::new(completion.root()), true, account));
    }
}

fn update_notices(
    state: &mut State, root: &RootKey, notice: Option<WriteNotice>, effect: &WriteEffect,
    account: AccountEpoch, stamp: CompletionStamp,
) {
    if notice.is_none() && matches!(effect, WriteEffect::ResolveJournal) {
        return;
    }
    let project = state.notices.entry(root.clone()).or_default();
    let order = (account, stamp.sequence);
    let notice = notice.map(|notice| NoticeEntry::new(notice, account, stamp));
    let (recorded, warning) = match notice {
        Some(entry) if entry.notice.outcome == NoticeOutcome::Recorded => (Some(entry), None),
        warning => (None, warning),
    };
    if project.latest_result.is_none_or(|latest| latest <= order) {
        project.latest_result = Some(order);
        project.recorded = recorded;
    }
    if let Some(warning) = warning {
        project.add_warning(warning);
    }
}

fn shown_checkout(app: &mut SolveApp) -> Option<RootKey> {
    super::root(app);
    readable_checkout(app).cloned()
}

pub(super) fn readable_checkout(app: &SolveApp) -> Option<&RootKey> {
    let state = &app.tickets.work_items_record;
    state.shown_root.as_ref().filter(|key| {
        key.project_id.is_some() && !state.checkout_cache.unavailable.contains(key)
    })
}

pub(super) fn unverified(app: &SolveApp, checkout: &RootKey) -> bool {
    app.tickets.work_items_record.checkout_cache.unavailable.contains(checkout)
}

pub(super) fn unverified_reload_destination(app: &SolveApp, target: Option<&std::path::Path>) -> bool {
    let state = &app.tickets.work_items_record;
    state.checkout_cache.unavailable.iter().any(|checkout| {
        app.tickets.pending_reloads.keys().any(|path| checkout.matches_path_spelling(path))
            && target.map_or_else(
                || state.shown_root.as_ref() == Some(checkout),
                |path| intcad_project::path::relative_within(path, checkout).is_some(),
            )
    })
}

pub(super) fn unverified_reload_root(app: &SolveApp, path: &std::path::Path) -> bool {
    app.tickets.work_items_record.checkout_cache.unavailable.iter()
        .any(|checkout| checkout.matches_path_spelling(path))
}

pub(super) fn checkout_path(app: &SolveApp) -> Option<&std::path::Path> {
    readable_checkout(app).map(RootKey::as_path)
}

#[cfg(feature = "test-support")]
pub(super) fn test_submit_notice(app: &mut SolveApp, root: &std::path::Path, notice: WriteNotice) {
    let report = WriteReport::journal(RootKey::new(root), true, account_epoch(app), Some(notice), OwnerOperation::Delivery);
    write_finished(app, report);
}

/// Dismiss only the exact recorded result currently displayed in this checkout.
pub(super) fn dismiss_notice(app: &mut SolveApp, request: &Value) {
    let Some(root) = readable_checkout(app).cloned() else { return };
    let state = &mut app.tickets.work_items_record;
    if request["root"].as_str().map(std::path::Path::new).map(RootKey::new).as_ref() != Some(&root) {
        return;
    }
    if let Some(project) = state.notices.get_mut(&root)
        && project.recorded.as_ref().is_some_and(|entry| {
            request["commit"].as_str() == Some(entry.notice.commit.as_str())
                && request["at"].as_u64() == Some(entry.notice.at)
        })
    {
        project.recorded = None;
    }
}

/// Release the panel's retry hold, the history warning and its notice at one settlement point.
fn resolve_recovery_holds(state: &mut super::State, root: &RootKey) {
    state.work_items.clear_recovery_holds(root);
    state.work_items_goal.clear_delivery_holds(root);
    if let Some(project) = state.work_items_record.notices.get_mut(root) {
        project.warnings.clear();
        project.warnings_overflow = false;
    }
}

/// The hold APIs are checkout-wide, so a partial recovery cannot discharge them.
fn settle_verified_recovery(app: &mut SolveApp, root: &RootKey, git: &Git, outcomes: &[Recovery]) {
    if outcomes.iter().any(|outcome| matches!(outcome, Recovery::Manual { .. }))
        || !matches!(journal_exists(git), Ok(false))
        || !recovery_directories(git).is_ok_and(|directories| directories.is_empty())
    {
        return;
    }
    resolve_recovery_holds(&mut app.tickets, root);
    crate::save_job::settle_recovered_record(app, root, git, outcomes);
}

#[derive(Default)]
pub(super) struct NoticePage {
    pub(super) first: Option<Value>,
    pub(super) additional: Vec<Value>,
    pub(super) recorded: Option<Value>,
}

pub(super) fn notice_page(app: &SolveApp) -> NoticePage {
    let state = &app.tickets.work_items_record;
    let Some(root) = readable_checkout(app) else { return NoticePage::default() };
    let Some(project) = state.notices.get(root) else { return NoticePage::default() };
    if let Some((warning, more)) = project.warnings.split_first() {
        // Supply the intended action so the notice can replace it with sign-in or disable
        // it for the shared slot. A save or edit outside that slot still withholds recovery.
        let show_primary = app.tickets.work_items.snapshot().is_some()
            && !state.journal_recovery_blocked
            && (!crate::save_job::panel_write_available(app) || slot_owner(app).is_some()
                || save_or_edit_busy(app, root).is_none());
        let mut additional: Vec<_> = more.iter().map(|notice| notice.page(root, None)).collect();
        let mut first = warning.page(root, show_primary.then_some("recover"));
        if project.warnings_overflow {
            let last = additional.last_mut().unwrap_or(&mut first);
            last["moreUnverified"] = json!(crate::i18n::tr_reading("ui.work_items_notice_more_unverified"));
        }
        return NoticePage {
            first: Some(first),
            additional,
            recorded: project.recorded.as_ref().map(|notice| notice.page(root, None)),
        };
    }
    let recorded = project.recorded.as_ref().map(|notice| {
        notice.page(root, super::notice_history_available(app, &notice.notice.item).then_some("history"))
    });
    NoticePage { first: recorded, ..NoticePage::default() }
}

/// A root's first design opened in this window earns one automatic recovery. A caller cannot
/// grant it by naming a checkout that has no open design.
fn project_opened(state: &mut State, root: &RootKey, roots: &BTreeSet<RootKey>) {
    if !roots.contains(root) {
        return;
    }
    if state.open_roots.insert(root.to_owned()) && root.project_id.is_some() {
        state.project_open.insert(root.to_owned());
    }
}

#[cfg(feature = "test-support")]
pub(super) fn test_request_project_open(app: &mut SolveApp, path: &std::path::Path) -> bool {
    sync_open_roots(app);
    let key = RootKey::new(path);
    let state = &mut app.tickets.work_items_record;
    let roots = state.checkout_cache.paths.values().filter_map(Option::as_ref).cloned().collect();
    project_opened(state, &key, &roots);
    state.project_open.contains(&key)
}

/// Only an observed close of every design of this checkout ends its admissions and decisions.
fn project_closed(state: &mut State, root: &RootKey, roots: &BTreeSet<RootKey>) {
    if roots.contains(root) {
        return;
    }
    state.open_roots.remove(root);
    state.project_open.remove(root);
    state.pending_recovery.remove(root);
    state.paused_recovery.remove(root);
    state.restore_confirm.remove(root);
    state.discard_confirm.remove(root);
}

/// Track designs open in this window by project root. A tab/project switch, a hidden panel and a
/// transient no-snapshot frame are not opens; closing every design of a root and opening it later
/// is. A same-frame close-all + reopen counts as still open (no new admission): no tick observes
/// the closed interval. Also drops stale write admissions when their root closes.
pub(super) fn rediscover_checkout(app: &mut SolveApp) {
    let cache = &mut app.tickets.work_items_record.checkout_cache;
    if let Some(path) = app.session.path.as_ref()
        && cache.paths.get(path).is_some_and(Option::is_none)
    {
        cache.paths.remove(path);
    }
    cache.next_check = None;
}

pub(super) fn sync_open_roots(app: &mut SolveApp) -> Option<PathBuf> {
    let paths: BTreeSet<_> = crate::documents::open_sessions(app).into_iter()
        .filter_map(|session| session.path.as_deref()).collect();
    let cache = &app.tickets.work_items_record.checkout_cache;
    if !cache.paths.keys().map(String::as_str).eq(paths.iter().copied()) {
        let discovered: Vec<_> = paths.iter().filter(|path| !cache.paths.contains_key(**path))
            .map(|path| {
                let checkout = intcad_project::project::Project::locate(std::path::Path::new(path))
                    .map(|path| RootKey::new(&path));
                ((*path).to_owned(), checkout)
            }).collect();
        let paths: BTreeSet<String> = paths.into_iter().map(str::to_owned).collect();
        for checkout in discovered.iter().filter_map(|(_, checkout)| checkout.as_ref()) {
            if checkout.project_id.is_some() {
                register_checkout(app, checkout);
            }
        }
        let state = &mut app.tickets.work_items_record;
        state.checkout_cache.paths.retain(|path, _| paths.contains(path.as_str()));
        state.checkout_cache.paths.extend(discovered);
        let roots: BTreeSet<_> = state.checkout_cache.paths.values().filter_map(Option::as_ref).cloned().collect();
        for previous in state.open_roots.difference(&roots).cloned().collect::<Vec<_>>() {
            project_closed(state, &previous, &roots);
        }
        for checkout in roots.difference(&state.open_roots).cloned().collect::<Vec<_>>() {
            project_opened(state, &checkout, &roots);
        }
        state.checkout_cache.revision = state.checkout_cache.revision.wrapping_add(1);
        state.checkout_cache.next_check = None;
    }
    let state = &mut app.tickets.work_items_record;
    state.shown_root = app.session.path.as_ref().and_then(|path| state.checkout_cache.paths.get(path)).cloned().flatten();
    state.shown_root.as_ref().map(|key| key.as_path().to_owned())
}

fn register_checkout(app: &mut SolveApp, checkout: &RootKey) {
    let cache = &mut app.tickets.work_items_record.checkout_cache;
    if cache.known.get(checkout.identity()) == Some(checkout) {
        return;
    }
    let previous = cache.known.insert(checkout.identity().to_owned(), checkout.clone());
    if let Some(previous) = previous && &previous != checkout {
        retire_checkout(app, &previous, checkout);
    }
}

fn rebind_open_checkout(state: &mut State, old: &RootKey, new: &RootKey) -> bool {
    for key in state.checkout_cache.paths.values_mut() {
        if key.as_ref() == Some(old) {
            *key = Some(new.clone());
        }
    }
    if state.shown_root.as_ref() == Some(old) {
        state.shown_root = Some(new.clone());
    }
    state.checkout_cache.unavailable.remove(old);
    state.open_roots.remove(old) && state.open_roots.insert(new.clone())
}

fn retire_checkout(app: &mut SolveApp, old: &RootKey, new: &RootKey) {
    let state = &mut app.tickets.work_items_record;
    let shown = state.shown_root.as_ref() == Some(old);
    // The same tab is still open. A replaced directory does not earn a project-open scan.
    rebind_open_checkout(state, old, new);
    state.project_open.remove(old);
    state.pending_recovery.remove(old);
    state.paused_recovery.remove(old);
    state.restore_confirm.remove(old);
    state.discard_confirm.remove(old);
    state.notices.remove(old);
    state.owner_errors.remove(old);
    state.deferred_writes.retain(|(report, _)| &report.root != old);
    state.deferred_recoveries.retain(|settlement| &settlement.root != old);
    if state.deferred_root.as_ref() == Some(old) {
        state.deferred_root = None;
        state.deferred_since = None;
        state.wait = None;
    }
    if state.inspecting.as_ref().is_some_and(|run| &run.root == old) {
        state.inspecting = None;
    }
    app.tickets.work_items.clear_recovery_holds(old);
    app.tickets.work_items_goal.clear_checkout_holds(old);
    app.tickets.pending_reloads.retain(|path, _| !old.matches_path_spelling(path));
    if shown {
        app.tickets.work_items_setup_error = None;
        super::reset_project_view(app);
    }
    crate::save_job::retire_record_checkout(app, old);
}

fn apply_identity(app: &mut SolveApp, checkout: &RootKey, identity: &Identity) {
    match identity {
        Identity::Current => {
            register_checkout(app, checkout);
            let state = &mut app.tickets.work_items_record;
            if state.checkout_cache.unavailable.remove(checkout) && state.shown_root.as_ref() == Some(checkout) {
                state.scanned = None;
            }
        }
        Identity::Unknown => {
            app.tickets.work_items_record.checkout_cache.unavailable.insert(checkout.clone());
        }
        Identity::Different(id) => {
            let new = RootKey { project_id: Some(id.clone()), ..checkout.clone() };
            register_checkout(app, &new);
            if checkout.project_id.is_none() {
                // Identifying an initially unreadable project is not evidence of a replacement.
                let state = &mut app.tickets.work_items_record;
                let shown = state.shown_root.as_ref() == Some(checkout);
                if rebind_open_checkout(state, checkout, &new) {
                    state.project_open.insert(new);
                }
                if shown {
                    super::reset_project_view(app);
                }
            }
            app.tickets.work_items_record.checkout_cache.unavailable.remove(checkout);
        }
    }
}

pub(super) fn verify_checkout(app: &mut SolveApp, checkout: &RootKey) -> Identity {
    let identity = checkout.verify();
    let cache = &mut app.tickets.work_items_record.checkout_cache;
    cache.revision = cache.revision.wrapping_add(1);
    apply_identity(app, checkout, &identity);
    identity
}

fn settle_deferred(app: &mut SolveApp) {
    if !app.tickets.work_items_record.deferred_writes.is_empty() {
        for (report, stamp) in std::mem::take(&mut app.tickets.work_items_record.deferred_writes) {
            match recheck_deferred(app, &report.root) {
                Identity::Unknown => app.tickets.work_items_record.deferred_writes.push((report, stamp)),
                Identity::Current => apply_write_report(app, report, stamp),
                Identity::Different(_) => {}
            }
        }
    }
    if !app.tickets.work_items_record.deferred_recoveries.is_empty() {
        for settlement in std::mem::take(&mut app.tickets.work_items_record.deferred_recoveries) {
            match recheck_deferred(app, &settlement.root) {
                Identity::Unknown => app.tickets.work_items_record.deferred_recoveries.push(settlement),
                Identity::Current => settle_recovery(app, settlement),
                Identity::Different(_) => {}
            }
        }
    }
}

pub(super) fn recheck_deferred(app: &mut SolveApp, checkout: &RootKey) -> Identity {
    if unverified(app, checkout) { Identity::Unknown } else { verify_checkout(app, checkout) }
}

pub(super) fn verify_shown_checkout(app: &mut SolveApp) -> bool {
    super::root(app);
    let Some(checkout) = app.tickets.work_items_record.shown_root.clone() else { return true };
    matches!(verify_checkout(app, &checkout), Identity::Current)
}

/// External changes do not change the open-path set. Verify captured keys on one bounded,
/// asynchronous probe; ordinary frames only receive results and compare in-memory paths.
pub(super) fn poll_identities(app: &mut SolveApp, ctx: Option<&egui::Context>) {
    let cache = &mut app.tickets.work_items_record.checkout_cache;
    if let Some((revision, result)) = cache.probe.as_ref() {
        match result.try_recv() {
            Ok(checks) => {
                let accepted = *revision == cache.revision;
                cache.probe = None;
                if accepted {
                    for (checkout, identity) in checks {
                        apply_identity(app, &checkout, &identity);
                    }
                }
            }
            Err(mpsc::TryRecvError::Empty) => {
                if let Some(ctx) = ctx {
                    ctx.request_repaint_after(IDENTITY_INTERVAL);
                }
                return;
            }
            Err(mpsc::TryRecvError::Disconnected) => cache.probe = None,
        }
    }
    settle_deferred(app);
    let state = &mut app.tickets.work_items_record;
    let now = Instant::now();
    if let Some(next) = state.checkout_cache.next_check
        && now < next
    {
        if let Some(ctx) = ctx {
            ctx.request_repaint_after(next - now);
        }
        return;
    }
    let checks: BTreeSet<_> = state.open_roots.iter()
        .chain(state.deferred_writes.iter().map(|(report, _)| &report.root))
        .chain(state.deferred_recoveries.iter().map(|settlement| &settlement.root))
        .chain(app.tickets.work_items_goal.deferred_checkouts())
        .chain(state.checkout_cache.known.values().filter(|checkout| {
            app.tickets.pending_reloads.keys().any(|path| checkout.matches_path_spelling(path))
        }))
        .cloned().collect();
    if checks.is_empty() {
        return;
    }
    if let Some(ctx) = ctx {
        ctx.request_repaint_after(IDENTITY_INTERVAL);
    }
    let cache = &mut state.checkout_cache;
    cache.next_check = Some(now + IDENTITY_INTERVAL);
    let (send, result) = mpsc::channel();
    let repaint = ctx.cloned();
    if std::thread::Builder::new().name("work-item-checkout".into()).spawn(move || {
        let result = checks.into_iter().map(|checkout| {
            let identity = checkout.verify();
            (checkout, identity)
        }).collect();
        let _ = send.send(result);
        if let Some(ctx) = repaint {
            ctx.request_repaint();
        }
    }).is_ok() {
        cache.probe = Some((cache.revision, result));
    }
}

/// Scan once for the open checkout; called from the Tickets frame and from `page_state`.
pub fn tick(app: &mut SolveApp) {
    super::root(app);
    poll_identities(app, None);
    poll_background(app);
    if app.tickets.work_items_record.shown_root.is_some() && readable_checkout(app).is_none() {
        return;
    }
    if app.tickets.work_items.snapshot().is_none() {
        clear(&mut app.tickets.work_items_record);
        return;
    }
    let Some(root) = shown_checkout(app) else {
        clear(&mut app.tickets.work_items_record);
        return;
    };
    let writer = crate::save_job::signed_in_writer(app);
    let key = format!(
        "{}|{}",
        root.display(),
        app.session.path.as_deref().unwrap_or_default()
    );
    {
        let state = &mut app.tickets.work_items_record;
        if state.deferred_root.as_ref() != Some(&root) {
            state.deferred_since = None;
            state.deferred_root = Some(root.clone());
        }
        // A normal save on the already-scanned checkout must not show a wait at all.
        // Only the writer transition overrides a completed scan. In particular, an explicit
        // recovery failure pins its error to the scanned checkout, even if it earned admission.
        let can_resume = writer && state.scanned_without_writer
            && (state.project_open.contains(&root) || state.pending_recovery.contains(&root));
        if state.scanned.as_deref() == Some(key.as_str()) && !can_resume {
            state.wait = None;
            return;
        }
        // A banner scan must not run beside an Inspect or recovery worker that is replacing or
        // reading the same files. Its completion clears `scanned` and the next frame reads again.
        let same_root = |worker_root: &RootKey| worker_root == &root;
        if state.recovering.as_ref().is_some_and(|run| same_root(&run.root))
            || state.inspecting.as_ref().is_some_and(|run| same_root(&run.root))
            || state.locking.as_ref().is_some_and(|run| same_root(&run.root))
        {
            return;
        }
    }
    // A save, record job or file load in this checkout may still write the files recovery would
    // replace. Defer the due scan; the next frame retries once the writer settles.
    let blocked = crate::save_job::save_in_progress_within(app, &root)
        // RecordState is one job per window and runs for the active project; its busy flag is
        // deliberately conservative for the current root.
        || app.save_record.busy()
        || app.file_load.busy_paths().any(|path| {
            intcad_project::path::relative_within(std::path::Path::new(path), &root).is_some()
        });
    if blocked {
        let state = &mut app.tickets.work_items_record;
        let since = *state.deferred_since.get_or_insert_with(std::time::Instant::now);
        state.wait = Some(RecoveryWait {
            waiting: true,
            can_force: since.elapsed() >= std::time::Duration::from_secs(30),
        });
        return;
    }
    app.tickets.work_items_record.deferred_since = None;
    app.tickets.work_items_record.wait = None;
    let state = &app.tickets.work_items_record;
    if (state.project_open.contains(&root) || state.pending_recovery.contains(&root))
        && !matches!(verify_checkout(app, &root), Identity::Current)
    {
        return;
    }
    // This is a real scan attempt: the automatic project-open admission is consumed even if the
    // store cannot be opened. A write admission survives until a successful scan of its root.
    let project_open = writer && app.tickets.work_items_record.project_open.remove(&root);
    let pending_recovery = app.tickets.work_items_record.pending_recovery.contains(&root);
    app.tickets.work_items_record.scanned = Some(key);
    app.tickets.work_items_record.scanned_without_writer = !writer;
    // A read rescan keeps pending restore/discard decisions. They are cleared only when the
    // scan is invalidated by a write or a project change, and are revalidated below otherwise.
    app.tickets.work_items_record.inspect = None;
    app.tickets.work_items_record.manual.clear();
    app.tickets.work_items_record.error = None;
    app.tickets.work_items_record.lock = None;
    let state = &mut app.tickets.work_items_record;
    state.journal_recovery_blocked = false;
    if writer {
        state.paused_recovery.remove(&root);
    }
    let store = match WorkItems::open(&root) {
        Ok(store) => store,
        Err(error) => {
            state.paths.clear();
            state.error = Some(PageError::of_store_read(&error));
            return;
        }
    };
    if writer {
        state.pending_recovery.remove(&root);
    }
    let admitted = writer && (project_open || pending_recovery);
    let git = store.git();
    let (journals, journal_error) = match journal_exists(git) {
        Ok(found) => (found, None),
        Err(error) => (false, Some(PageError::new(
            Situation::Unknown,
            format!("the saved-changes journal could not be read: {error}"),
        ))),
    };
    if let Some(error) = journal_error.as_ref() {
        state.error = Some(error.clone());
    }
    // Only an automatic project open, an admitted write of this root, or an explicit recovery
    // may resolve an interrupted journal. Read scans do not.
    // A marker without a journal is a writer that exited after taking the lock and before it
    // wrote anything: automatic recovery is safe only when no process holds the guard. That is
    // certain for `Stale`. A journal with a still-live writer stays busy until it can be read again.
    let presence = Lock::presence(git);
    let journal_recovery_blocked = journals && !matches!(presence, Ok(Presence::None | Presence::Stale { .. }));
    state.journal_recovery_blocked = journal_recovery_blocked;
    let interrupted = journal_error.is_none() && (journals || matches!(&presence, Ok(Presence::Stale { .. })));
    if !writer && (interrupted || journal_error.is_some()) && (state.project_open.contains(&root) || pending_recovery) {
        state.paused_recovery.insert(root.clone(), interrupted);
    } else if !writer {
        state.paused_recovery.remove(&root);
    }
    let mut lock = match presence {
        Ok(Presence::None) => None,
        Ok(Presence::Live { .. }) if journal_recovery_blocked => {
            state.error = Some(PageError::new(Situation::Busy, "another writer still holds the journal's lock"));
            None
        }
        Ok(Presence::Live { pid }) => Some(LockNotice { pid, error: None }),
        Ok(Presence::Stale { pid }) => {
            if journals {
                Some(LockNotice { pid, error: None })
            } else if let Some(error) = journal_error.clone() {
                // An unread journal directory is a read failure, not proof that there is no
                // journal. Recovery must not run over a state the page could not read.
                Some(LockNotice { pid, error: Some(error) })
            } else if admitted {
                match store.recover() {
                    Ok(_) => None,
                    Err(error) => {
                        let error = PageError::of_store(&error);
                        state.error = Some(error.clone());
                        Some(LockNotice { pid, error: Some(error) })
                    }
                }
            } else {
                // A stale marker found by a later scan is shown for explicit recovery.
                Some(LockNotice { pid, error: None })
            }
        }
        Err(error) if journal_recovery_blocked => {
            state.error = Some(PageError::new(Situation::CheckoutRead, error.to_string()));
            None
        }
        Err(error) => {
            let error = PageError::new(Situation::Busy, error.to_string());
            state.error = Some(error.clone());
            Some(LockNotice { pid: None, error: Some(error) })
        }
    };
    if lock.is_none() && journals && !admitted && !journal_recovery_blocked {
        // A journal without a marker still needs the person's explicit Recover after a read.
        lock = Some(LockNotice { pid: None, error: None });
    }
    #[cfg(feature = "test-support")]
    let injected = writer.then(|| state.test_recovery.take()).flatten();
    #[cfg(not(feature = "test-support"))]
    let injected: Option<Vec<Recovery>> = None;
    let journals = journals || injected.is_some();
    // Resolve an interrupted adoption before listing: a journal from a crash between save and
    // record must not hide the saved bytes, and a journal that already committed must not leave
    // a second record for the person to make. With no journal this only reads a directory.
    let recovered = if let Some(outcomes) = injected {
        outcomes
    } else if journals && admitted && !journal_recovery_blocked {
        match store.recover() {
            Ok(outcomes) => {
                lock = None;
                outcomes
            }
            Err(error) => {
                let error = PageError::of_store(&error);
                state.error = Some(error.clone());
                if let Some(notice) = lock.as_mut() {
                    notice.error = Some(error);
                }
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };
    if !recovered.is_empty() {
        settle_verified_recovery(app, &root, git, &recovered);
    }
    let state = &mut app.tickets.work_items_record;
    state.lock = lock;
    let (notice, reload_paths) = apply_recovery(state, recovered);
    state.recovered = notice;
    if let Ok(directories) = recovery_directories(git) {
        state.manual.extend(directories);
    }
    state.manual.sort();
    state.manual.dedup();
    match recovery_archives(git) {
        Ok(archives) => {
            state.archives = archives;
            // A decision belongs to its root: a scan of another root cannot prove it stale.
            if state.restore_confirm.get(&root).is_some_and(|files| {
                files.iter().any(|file| !state.archives.iter().any(|archive| archive.action == file.action))
            })
            {
                state.restore_confirm.remove(&root);
            }
            if state.discard_confirm.get(&root).is_some_and(|confirm| {
                !state.archives.iter().any(|archive| archive.action == confirm.action)
            })
            {
                state.discard_confirm.remove(&root);
            }
        }
        Err(error) => {
            // An unread archive area is a read failure; it proves neither an empty list nor that
            // a pending decision is stale, so keep both prompts and the last verified archives.
            state.error.get_or_insert_with(|| PageError::of_action_read(&error));
        }
    }
    (state.paths, state.can_record) = match record_banner(git) {
        Ok(scan) => scan,
        Err(error) => {
            // A failed status or HEAD read is a typed read failure, never an empty banner.
            state.error.get_or_insert_with(|| PageError::of_git_read(&error));
            (Vec::new(), false)
        }
    };
    if !reload_paths.is_empty() {
        crate::tickets::queue_reload_paths(app, &root, reload_paths);
    }
}

/// Whether an unfinished action journal waits for recovery. Reading it must not create the
/// private state directories (a plain project open stays read-only). A directory this cannot
/// read is an error, never proof that no journal exists.
fn journal_exists(git: &Git) -> Result<bool, std::io::Error> {
    let directory = git.git_dir().join("intcad-work-items").join("journal");
    match std::fs::read_dir(directory) {
        Ok(entries) => Ok(entries.filter_map(Result::ok).any(|entry| {
            entry.path().extension().is_some_and(|extension| extension == "json")
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Take up the typed recovery outcomes: list preserved directories, name a finished or restored
/// checked-out publication, and return the files its owner must reload.
pub(crate) fn apply_recovery(state: &mut State, outcomes: Vec<Recovery>) -> (Option<RecoveryNotice>, Vec<String>) {
    let mut notice = RecoveryNotice::default();
    let mut reload_paths = Vec::new();
    for outcome in outcomes {
        match outcome {
            // `Manual` is a typed outcome, never a directory name or message test.
            Recovery::Manual { directory, .. } => state.manual.push(directory.display().to_string()),
            Recovery::PublicationCompleted { paths, .. } => {
                notice.completed = true;
                reload_paths.extend(paths);
            }
            Recovery::PublicationRestored { paths, .. } => {
                notice.undone = true;
                reload_paths.extend(paths);
            }
            Recovery::OriginalIntact { publication: true, .. } => notice.not_applied = true,
            _ => {}
        }
    }
    ((notice.completed || notice.undone || notice.not_applied).then_some(notice), reload_paths)
}

/// The installed design paths in recovery outcomes, so a late recovery for another checkout can
/// still queue its reload without touching the current banner.
pub(crate) fn recovery_reload_paths(outcomes: &[Recovery]) -> Vec<String> {
    let mut paths = Vec::new();
    for outcome in outcomes {
        match outcome {
            Recovery::PublicationCompleted { paths: installed, .. }
            | Recovery::PublicationRestored { paths: installed, .. } => paths.extend(installed.clone()),
            _ => {}
        }
    }
    paths
}

fn clear(state: &mut State) {
    state.scanned = None;
    state.recovered = None;
    state.deferred_since = None;
    state.wait = None;
    state.paths.clear();
    state.manual.clear();
    state.archives.clear();
    // Pending restore/discard decisions belong to their root and survive a transient
    // no-snapshot/no-root frame. They end on the person's answer, an admitted write in that
    // root, a verified missing archive, or a real root close (sync_open_roots).
    state.inspect = None;
    state.error = None;
    state.lock = None;
    state.journal_recovery_blocked = false;
}

/// Directories under the private recovery area. `recover` moves only ambiguous journals there,
/// so each is shown read-only with neither Record now nor Retry.
fn recovery_directories(git: &Git) -> std::io::Result<Vec<String>> {
    let directory = git.git_dir().join("intcad-work-items").join("recovery");
    let entries = match std::fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry?;
        if entry.file_name() != "resolved" && entry.file_type()?.is_dir() {
            found.push(entry.path().display().to_string());
        }
    }
    found.sort();
    Ok(found)
}

/// The banner and the last record status, as `TicketsState` in host.ts reads them.
pub fn page(app: &SolveApp) -> Value {
    let state = &app.tickets.work_items_record;
    let active_error = state.error.as_ref().or_else(|| {
        state.shown_root.as_ref().and_then(|root| state.owner_errors.get(root))
    });
    let shown = readable_checkout(app);
    let restore = shown.and_then(|root| state.restore_confirm.get(root));
    let discard = shown.and_then(|root| state.discard_confirm.get(root));
    json!({
        "paths": state.paths,
        "canRecord": state.can_record,
        "manual": state.manual,
        "inspect": state.inspect,
        "error": active_error,
        "lock": state.lock,
        "recovered": state.recovered,
        "recoveryWait": state.wait,
        "waitingForWriter": app.account.record_writer_account().is_none()
            && shown.is_some_and(|root| state.paused_recovery.get(root) == Some(&true)),
        "recoveryRunning": recovery_busy(app) || state.inspecting.is_some(),
        "recoveryArchives": state.archives,
        "keptArchive": state.kept_archive.as_ref().filter(|(root, _)| shown == Some(root)).map(|(_, path)| path),
        "restoreConfirm": restore,
        "discardConfirm": discard,
    })
}

/// New narrow page routes. They are not Engine commands and never reachable through
/// `engine.execute`, the Assistant, the control channel or MCP. Inspect is read-only; the
/// other routes require a signed-in native host. The page supplies no identity.
pub fn receive(app: &mut SolveApp, ctx: &egui::Context, kind: &str, action: &Value) -> Result<(), String> {
    let context = action.get("context").and_then(Value::as_str).unwrap_or_default();
    if app.tickets.work_items.snapshot().is_none() || app.tickets.work_items.context() != context {
        return Err("the Work Items selection is no longer current".into());
    }
    app.tickets.work_items_record.error = None;
    if kind != "ticket_work_items_record_inspect" && !crate::save_job::panel_write_allowed(app) {
        let error = if kind == "ticket_work_items_lock_recover" {
            "sign in to recover Work Items writes"
        } else {
            "sign in to record saved Work Items changes"
        };
        let error = PageError::refused(RefusalReason::SignIn, error);
        app.tickets.work_items_record.error = Some(error.clone());
        return Err(error.details().to_string());
    }
    if owner_gated(kind) && let Some(error) = owner_wait(app) {
        app.tickets.work_items_record.error = Some(error.clone());
        return Err(error.details().to_string());
    }
    let save_gated = matches!(
        kind,
        "ticket_work_items_record_inspect" | "ticket_work_items_recovery_run" | "ticket_work_items_lock_recover"
    );
    if save_gated
        && let Some(root) = crate::tickets::root(app)
        && let Some(error) = save_or_edit_busy(app, &root)
    {
        app.tickets.work_items_record.error = Some(error.clone());
        return Err(error.details().to_string());
    }
    let result = match kind {
        "ticket_work_items_recovery_force" => force_recovery(app, ctx),
        "ticket_work_items_recovery_restore"
        | "ticket_work_items_recovery_keep"
        | "ticket_work_items_recovery_discard" => recovery_archive(app, kind, &action),
        "ticket_work_items_record_retry" => crate::save_job::retry_record(app),
        "ticket_work_items_record_now" => crate::save_job::record_now(app).map_err(|message| PageError::refused(RefusalReason::TryAgain, message)),
        "ticket_work_items_record_inspect" => inspect(app, ctx),
        "ticket_work_items_recovery_run" => recovery_now(app, ctx),
        "ticket_work_items_lock_recover" => recover_lock(app, ctx),
        _ => Err(PageError::refused(RefusalReason::Unspecified, format!("unknown Work Items record action {kind}"))),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            // The page has no request/response channel for these routes; the banner's error line
            // is the one place a native refusal can be read.
            app.tickets.work_items_record.error = Some(error.clone());
            Err(error.details().to_string())
        }
    }
}

/// Restore a saved adoption archive, keep the work-tree bytes, or discard an unfinished delivery.
/// A design open with unsaved edits refuses every write through the same window guard as delivery.
fn recovery_archive(app: &mut SolveApp, kind: &str, action: &Value) -> Result<(), PageError> {
    let shown = shown_checkout(app).ok_or_else(|| PageError::refused(
        RefusalReason::ProjectUnavailable, "the open design is not in a project",
    ))?;
    let sent = action.get("root").and_then(Value::as_str).map(std::path::Path::new).map(RootKey::new);
    if sent.as_ref() != Some(&shown) {
        return Err(PageError::refused(
            RefusalReason::CheckoutChanged,
            "that recovery archive belongs to another project checkout; open it before acting",
        ));
    }
    let id = action.get("action").and_then(Value::as_str)
        .ok_or_else(|| PageError::refused(RefusalReason::NothingToRecover, "no recovery archive"))?;
    let state = &app.tickets.work_items_record;
    let mut owners = state.restore_confirm.iter()
        .filter(|(_, files)| files.iter().any(|file| file.action == id)).map(|(key, _)| key)
        .chain(state.discard_confirm.iter().filter(|(_, decision)| decision.action == id).map(|(key, _)| key))
        .peekable();
    let root = if owners.peek().is_some() {
        owners.find(|key| *key == &shown).cloned().ok_or_else(|| PageError::refused(
            RefusalReason::CheckoutChanged,
            "that recovery decision belongs to another project checkout; open it before acting",
        ))?
    } else {
        shown
    };
    let git = Git::open(&root).map_err(|error| PageError::of_git(&error))?;
    let live_guard = || -> Result<(), (RefusalReason, String)> {
        if crate::save_job::save_in_progress_within(app, &root)
            || app.save_record.busy()
            || app.file_load.busy_paths().any(|path| {
                intcad_project::path::relative_within(std::path::Path::new(path), &root).is_some()
            })
        {
            return Err((RefusalReason::WaitForSave, crate::i18n::format_reading("ui.work_items_session_busy", &[])));
        }
        let archives = recovery_archives(&git)
            .map_err(|error| (RefusalReason::TryAgain, error.to_string()))?;
        let Some(archive) = archives.iter().find(|archive| archive.action == id) else {
            return Err((RefusalReason::ItemNoLongerListed, "the recovery archive is no longer current".into()));
        };
        for file in &archive.files {
            let path = root.join(&file.path);
            if crate::documents::open_sessions(app).iter().any(|session| {
                session.path.as_deref().is_some_and(|open| crate::documents::same_path(open, &path.to_string_lossy()))
                    && session.is_dirty()
            }) {
                let relative = intcad_project::path::relative_within(&path, &root).unwrap_or(path);
                return Err((RefusalReason::SaveOrDiscardChanges, crate::i18n::format_reading(
                    "ui.work_items_session_dirty",
                    &[("path", &format!("\u{2068}{}\u{2069}", relative.display()))],
                )));
            }
        }
        Ok(())
    };
    if kind == "ticket_work_items_recovery_restore" {
        let confirm = action.get("confirm").and_then(Value::as_bool) == Some(true);
        let expected = action.get("currentSha256").and_then(Value::as_object).map(|pins| {
            pins.iter().filter_map(|(path, value)| {
                Some((path.clone(), value.as_str().map(str::to_string)))
            }).collect::<std::collections::BTreeMap<_, _>>()
        });
        let outcome = run_archive_write(account_epoch(app), &root, |begin| {
            restore_recovery_archive_tracked(&git, id, confirm, expected.as_ref(), || live_guard(), begin)
        });
        let outcome = finish_archive_write(app, outcome)?;
        match outcome {
            RestoreOutcome::ConfirmationRequired { files } => {
                app.tickets.work_items_record.restore_confirm.insert(root.clone(), files);
                let error = PageError::refused(
                    RefusalReason::ConfirmReplacement,
                    "The current file differs from the archive's base. Confirm replacing it with the saved version.",
                );
                app.tickets.work_items_record.error = Some(error.clone());
                return Ok(());
            }
            RestoreOutcome::Restored { paths } => {
                for path in &paths {
                    if let Ok(Some(snapshot)) = snapshot_saved(&root.join(path)) {
                        crate::save_job::after_save(app, Some(Ok(snapshot)));
                    }
                }
                super::queue_archive_reload_paths(app, &root, paths);
            }
        }
    } else if kind == "ticket_work_items_recovery_discard" {
        let confirm = action.get("confirm").and_then(Value::as_bool) == Some(true);
        let outcome = run_archive_write(account_epoch(app), &root, |begin| {
            discard_publication_archive_tracked(&git, id, confirm, || live_guard(), begin)
        });
        let outcome = finish_archive_write(app, outcome)?;
        match outcome {
            DiscardOutcome::ConfirmationRequired { action, paths } => {
                app.tickets.work_items_record.discard_confirm.insert(root.clone(), DiscardConfirmation { action, paths });
                return Ok(());
            }
            DiscardOutcome::Discarded { .. } => {}
        }
    } else {
        let (mut report, result) = run_archive_write(account_epoch(app), &root, |begin| {
            keep_recovery_archive_tracked(&git, id, begin)
        });
        if let Ok(target) = &result {
            let settled_target = target.clone().filter(|target| recovery_archives(&git).is_ok_and(|archives| {
                !archives.iter().any(|archive| archive.publication_target.as_ref() == Some(target))
            }));
            report.effect = WriteEffect::KeptArchive {
                directory: git.git_dir().join("intcad-work-items/recovery/resolved").join(id),
                settled_target,
            };
        }
        finish_archive_write(app, (report, result))?;
    }
    tick(app);
    Ok(())
}

fn run_archive_write<T>(
    account: AccountEpoch, root: &RootKey,
    run: impl FnOnce(&mut dyn FnMut()) -> Result<T, intcad_project::work_items::ActionError>,
) -> (WriteReport, Result<T, PageError>) {
    let mut may_have_written = false;
    let result = run(&mut || may_have_written = true).map_err(|error| PageError::of_action(&error));
    (WriteReport::journal(root.clone(), may_have_written, account, None, OwnerOperation::Recovery), result)
}

fn finish_archive_write<T>(app: &mut SolveApp, (report, result): (WriteReport, Result<T, PageError>)) -> Result<T, PageError> {
    write_finished(app, report);
    result
}

/// The page's Recover action after an incomplete publication: run recovery now and clear the
/// earlier hold once the journal is gone or archived. Recovery runs on a worker; its result is
/// reconciled on a later frame even if the page is closed.
fn recovery_now(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), intcad_project::work_items::PageError> {
    start_recovery(app, ctx, RecoveryKind::Explicit)
}

#[derive(Clone, Copy)]
enum RecoveryKind {
    Explicit,
    Forced,
    Lock,
}

impl RecoveryKind {
    fn run_slot(self, state: &mut State) -> &mut Option<RecoveryRun> {
        match self {
            Self::Explicit | Self::Forced => &mut state.recovering,
            Self::Lock => &mut state.locking,
        }
    }
}

fn start_recovery(app: &mut SolveApp, ctx: &egui::Context, kind: RecoveryKind) -> Result<(), PageError> {
    let writer = app.account.record_writer().ok_or_else(recovery_writer_gone)?;
    let root = shown_checkout(app)
        .ok_or_else(|| PageError::refused(RefusalReason::ProjectUnavailable, "the open design is not in a project"))?;
    if kind.run_slot(&mut app.tickets.work_items_record).is_some() {
        return Err(PageError::refused(RefusalReason::WaitForOperation, OwnerOperation::Recovery.reason(false)));
    }
    let account = account_epoch(app);
    let (send, result) = std::sync::mpsc::channel();
    #[cfg(feature = "test-support")]
    let gate = (!matches!(kind, RecoveryKind::Lock)).then(take_test_gate).flatten();
    #[cfg(feature = "test-support")]
    let fail = !matches!(kind, RecoveryKind::Lock) && TEST_FAIL_RECOVERY.replace(false);
    #[cfg(feature = "test-support")]
    let forced_outcomes = matches!(kind, RecoveryKind::Forced)
        .then(|| app.tickets.work_items_record.test_recovery.clone()).flatten();
    let repaint = ctx.clone();
    let spawned = std::thread::Builder::new().name("work-item-recovery".into()).spawn({
        let root = root.clone();
        move || {
            #[cfg(feature = "test-support")]
            if let Some(gate) = gate { let _ = gate.recv(); }
            #[cfg(feature = "test-support")]
            if fail {
                repaint.request_repaint();
                return;
            }
            #[cfg(feature = "test-support")]
            let injected = match kind {
                RecoveryKind::Explicit => take_test_recovery_outcomes(&root),
                RecoveryKind::Forced => forced_outcomes,
                RecoveryKind::Lock => take_test_lock_outcomes(&root),
            };
            #[cfg(not(feature = "test-support"))]
            let injected: Option<Vec<Recovery>> = None;
            let mut may_have_written = false;
            let result = if let Some(outcomes) = injected {
                if writer.may_start() {
                    may_have_written = true;
                    Ok(outcomes)
                } else {
                    Err(recovery_writer_gone())
                }
            } else {
                WorkItems::open_bounded(&root, std::time::Instant::now() + std::time::Duration::from_secs(60), 2048)
                    .map_err(|error| PageError::of_store_read(&error))
                    .and_then(|store| {
                        if !root.verifies_opened(store.git().root()) {
                            return Err(changed_checkout());
                        }
                        if !writer.may_start() {
                            return Err(recovery_writer_gone());
                        }
                        intcad_project::work_items::recover_tracked(store.git(), || may_have_written = true)
                            .map_err(|error| PageError::of_action(&error))
                    })
            };
            let _ = send.send(RecoveryReply { result, may_have_written });
            repaint.request_repaint();
        }
    });
    match spawned {
        Ok(_) => {
            let state = &mut app.tickets.work_items_record;
            *kind.run_slot(state) = Some(RecoveryRun { root, result, account });
            state.error = None;
            if matches!(kind, RecoveryKind::Forced) {
                state.wait = None;
                state.deferred_since = None;
                #[cfg(feature = "test-support")]
                { state.test_recovery = None; }
            }
            Ok(())
        }
        Err(error) => Err(PageError::refused(RefusalReason::TryAgain,
            format!("the recovery worker could not start; nothing was changed: {error}"))),
    }
}

fn recovery_writer_gone() -> PageError {
    PageError::refused(RefusalReason::SignIn, "sign in to recover Work Items writes")
}

/// Take a finished recovery result on the owner. Holds are cleared for the recovered checkout
/// even when the page has moved on; banner state is applied only to the current checkout.
pub(crate) fn poll_recovery(app: &mut SolveApp) {
    poll_recovery_kind(app, RecoveryKind::Explicit);
}

fn poll_recovery_kind(app: &mut SolveApp, kind: RecoveryKind) {
    use std::sync::mpsc::TryRecvError;
    let slot = kind.run_slot(&mut app.tickets.work_items_record);
    let Some(run) = slot.as_ref() else { return };
    let reply = match run.result.try_recv() {
        Ok(reply) => reply,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => RecoveryReply {
            result: Err(PageError::incomplete("the recovery worker stopped")),
            may_have_written: true,
        },
    };
    let RecoveryRun { root, account, .. } = slot.take().expect("polled a running recovery");
    let stamp = capture_completion(app);
    let identity = verify_checkout(app, &root);
    let settlement = RecoverySettlement { root, account, reply, stamp };
    match identity {
        Identity::Current => settle_recovery(app, settlement),
        Identity::Unknown => app.tickets.work_items_record.deferred_recoveries.push(settlement),
        Identity::Different(_) => {}
    }
}

fn settle_recovery(app: &mut SolveApp, settlement: RecoverySettlement) {
    let RecoverySettlement { root, account, reply, stamp } = settlement;
    apply_write_report(app, WriteReport::recovery(root.clone(), reply.may_have_written, account), stamp);
    let current = shown_checkout(app);
    let current_account = account == account_epoch(app);
    match reply.result {
        Ok(outcomes) => {
            if current_account
                && let Ok(git) = Git::open(&root)
                && root.verifies_opened(git.root())
            {
                settle_verified_recovery(app, &root, &git, &outcomes);
            }
            // Installed paths belong to the checkout that admitted the recovery, even when the
            // page has moved to another project.
            let reload_paths = recovery_reload_paths(&outcomes);
            if !reload_paths.is_empty() {
                crate::tickets::queue_reload_paths(app, &root, reload_paths);
            }
            if !current_account || current.as_ref() != Some(&root) {
                // Do not reread or rewrite the current project's banner for another checkout.
                return;
            }
            let state = &mut app.tickets.work_items_record;
            state.error = None;
            let (notice, _) = apply_recovery(state, outcomes);
            state.recovered = notice;
        }
        Err(error) => {
            // A failed or stopped recovery proves nothing: keep every hold. A late error belongs
            // to its checkout, never to the project now on screen. Keep the failure visible
            // instead of letting the next scan erase it.
            if !current_account {
                return;
            }
            if current.as_ref() == Some(&root) {
                let key = scanned_key(app, &root);
                let state = &mut app.tickets.work_items_record;
                state.error = Some(error);
                state.scanned = Some(key);
                state.scanned_without_writer = false;
            } else {
                app.tickets.work_items_record.owner_errors.insert(root, error);
            }
        }
    }
}

/// Host test: start the page's recovery worker directly, without the page's dispatch invalidation.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub(crate) fn test_start_recovery(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), String> {
    recovery_now(app, ctx).map_err(|error| error.details().to_string())
}

/// Host test: start the page's lock-recovery worker directly.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub(crate) fn test_start_lock(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), String> {
    recover_lock(app, ctx).map_err(|error| error.details().to_string())
}

/// Host test: age the running Inspect job past its deadline.
#[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
pub(crate) fn test_age_inspect(app: &mut SolveApp) {
    if let Some(run) = app.tickets.work_items_record.inspecting.as_mut() {
        run.started = std::time::Instant::now() - std::time::Duration::from_secs(61);
    }
}

#[cfg(feature = "test-support")]
pub(super) fn test_age_recovery_wait(app: &mut SolveApp) {
    app.tickets.work_items_record.deferred_since = Some(std::time::Instant::now() - std::time::Duration::from_secs(31));
}

pub(super) fn recovery_busy(app: &SolveApp) -> bool {
    unsettled_writes(app).any(|(_, kind)| kind == WriteOwner::Recovery)
}

/// The page's **Recover anyway** action: run recovery despite a writer that has not settled.
fn force_recovery(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), PageError> {
    let checkout = shown_checkout(app);
    let waited = app.tickets.work_items_record.deferred_since
        .is_some_and(|since| since.elapsed() >= std::time::Duration::from_secs(30))
        && app.tickets.work_items_record.deferred_root.as_ref() == checkout.as_ref();
    if !waited {
        return Err(PageError::refused(RefusalReason::WaitForSave, "Recovery has not waited 30 seconds for the save or file load"));
    }
    start_recovery(app, ctx, RecoveryKind::Forced)
}

/// The page's **Recover** action for the writer-lock banner. `recover` takes the guard and proves
/// the marker stale under it; a live writer's lock is refused, never retired. It runs on a worker.
fn recover_lock(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), PageError> {
    start_recovery(app, ctx, RecoveryKind::Lock)
}

/// Take a finished lock-recovery result on the owner.
fn poll_lock(app: &mut SolveApp) {
    poll_recovery_kind(app, RecoveryKind::Lock);
}

/// Reread the saved changes and show each path's committed and current blob without writing
/// objects or recovering journals. All of it runs on a worker.
fn inspect(app: &mut SolveApp, ctx: &egui::Context) -> Result<(), PageError> {
    let root = shown_checkout(app)
        .ok_or_else(|| PageError::refused(RefusalReason::ProjectUnavailable, "the open design is not in a project"))?;
    if app.tickets.work_items_record.inspecting.is_some() {
        return Err(PageError::refused(RefusalReason::WaitForOperation, OwnerOperation::Inspect.reason(false)));
    }
    let paths = app.tickets.work_items_record.paths.clone();
    if paths.is_empty() {
        return Ok(());
    }
    let (send, result) = std::sync::mpsc::channel();
    let repaint = ctx.clone();
    #[cfg(feature = "test-support")]
    let gate = take_inspect_gate();
    let spawned = std::thread::Builder::new().name("work-item-inspect".into()).spawn({
        let root = root.clone();
        move || {
            #[cfg(feature = "test-support")]
            if let Some(gate) = gate { let _ = gate.recv(); }
            let reply = inspect_paths(&root, paths);
            let _ = send.send(reply);
            repaint.request_repaint();
        }
    });
    match spawned {
        Ok(_) => {
            app.tickets.work_items_record.inspecting = Some(InspectRun {
                root, started: std::time::Instant::now(), ctx: ctx.clone(), result,
            });
            app.tickets.work_items_record.error = None;
            Ok(())
        }
        Err(error) => Err(PageError::unknown(format!("the inspect worker could not start: {error}"))),
    }
}

/// How long a read-only Inspect may hold the owner before its slot is released with a typed error.
const INSPECT_DEADLINE: std::time::Duration = std::time::Duration::from_secs(60);
/// The bounded handle for the worker's read-only store opening and Git reads.
const BACKGROUND_READ_COMMANDS: usize = 2048;
const BACKGROUND_READ_SECONDS: u64 = 60;

/// One worker's read-only Inspect: list what is still unrecorded and show each path's base and
/// current blob. An unfinished journal is refused, never resolved by this read-only action.
fn inspect_paths(root: &std::path::Path, _paths: Vec<String>) -> InspectReply {
    let work = || -> Result<InspectReply, PageError> {
        let store = WorkItems::open_bounded(
            root,
            std::time::Instant::now() + std::time::Duration::from_secs(BACKGROUND_READ_SECONDS),
            BACKGROUND_READ_COMMANDS,
        )
        .map_err(|error| PageError::of_store_read(&error))?;
        let git = store.git();
        match journal_exists(git) {
            Ok(true) => return Err(PageError::refused(
                RefusalReason::TryAgain,
                "recover the unfinished saved change before inspecting the saved changes",
            )),
            Ok(false) => {}
            Err(error) => return Err(PageError::new(
                intcad_project::work_items::Situation::Unknown,
                format!("the saved-changes journal could not be read: {error}"),
            )),
        }
        let (paths, can_record) = record_banner(git).map_err(|error| PageError::of_git_read(&error))?;
        if paths.is_empty() {
            return Ok(InspectReply { paths, can_record, result: Ok(Vec::new()) });
        }
        let branch = git.branch().map_err(|error| PageError::of_git_read(&error))?;
        let base = git
            .resolve(&format!("refs/heads/{branch}"))
            .map_err(|error| PageError::of_git_read(&error))?;
        let mut entries = Vec::with_capacity(paths.len());
        for path in &paths {
            let base = match git.blob(&base, path).map_err(|error| PageError::of_git_read(&error))? {
                Some(bytes) => Some(hash_bytes(git, &bytes)?),
                None => None,
            };
            let current = match std::fs::read(root.join(path)) {
                Ok(bytes) => Some(hash_bytes(git, &bytes)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(PageError::new(
                    intcad_project::work_items::Situation::Slow,
                    format!("the saved file {path} could not be read: {error}"),
                )),
            };
            entries.push(InspectEntry { path: path.clone(), base, current });
        }
        Ok(InspectReply { paths, can_record, result: Ok(entries) })
    };
    match work() {
        Ok(reply) => reply,
        Err(error) => InspectReply { paths: Vec::new(), can_record: false, result: Err(error) },
    }
}

/// Take a finished Inspect result on the owner, keyed by the checkout that asked.
fn poll_inspect(app: &mut SolveApp) {
    use std::sync::mpsc::TryRecvError;
    let Some(run) = app.tickets.work_items_record.inspecting.as_ref() else { return };
    let root = run.root.clone();
    if run.started.elapsed() >= INSPECT_DEADLINE {
        app.tickets.work_items_record.inspecting = None;
        let error = PageError::new(
            intcad_project::work_items::Situation::Slow,
            "reading the saved changes took too long; try again",
        );
        if shown_checkout(app).as_ref() == Some(&root) {
            app.tickets.work_items_record.error = Some(error);
        } else {
            app.tickets.work_items_record.owner_errors.insert(root, error);
        }
        return;
    }
    let reply = match run.result.try_recv() {
        Ok(reply) => reply,
        Err(TryRecvError::Empty) => {
            run.ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Err(TryRecvError::Disconnected) => InspectReply {
            paths: Vec::new(),
            can_record: false,
            result: Err(PageError::incomplete("the inspect worker stopped")),
        },
    };
    app.tickets.work_items_record.inspecting = None;
    let current = shown_checkout(app);
    let same_checkout = current.as_ref() == Some(&root);
    match reply.result {
        Ok(entries) if same_checkout => {
            let shown = (!entries.is_empty()).then_some(entries);
            let key = scanned_key(app, &root);
            let state = &mut app.tickets.work_items_record;
            state.error = None;
            state.paths = reply.paths;
            state.can_record = reply.can_record;
            state.inspect = shown;
            // The worker already reread this checkout; do not rescan it on the next frame.
            state.scanned = Some(key);
            state.scanned_without_writer = false;
        }
        Ok(_) => {}
        Err(error) => {
            if same_checkout {
                app.tickets.work_items_record.error = Some(error);
            } else {
                app.tickets.work_items_record.owner_errors.insert(root, error);
            }
        }
    }
}

/// The key `tick` uses to decide whether the banner for a checkout was already read.
fn scanned_key(app: &SolveApp, root: &std::path::Path) -> String {
    format!("{}|{}", root.display(), app.session.path.as_deref().unwrap_or_default())
}

/// Poll every record/recovery worker from the always-run frame path, not only the Tickets frame.
pub(crate) fn poll_background(app: &mut SolveApp) {
    poll_recovery(app);
    poll_inspect(app);
    poll_lock(app);
}

/// The page and dispatch use the same app-wide slot decision.
pub(super) fn owner_wait(app: &SolveApp) -> Option<PageError> {
    owner_reason(app).map(|reason| PageError::refused(RefusalReason::WaitForOperation, reason))
}

pub(super) fn owner_gated(kind: &str) -> bool {
    matches!(kind, "ticket_work_items_record_retry" | "ticket_work_items_record_now"
        | "ticket_work_items_record_inspect" | "ticket_work_items_recovery_run"
        | "ticket_work_items_lock_recover" | "ticket_work_items_recovery_force"
        | "ticket_work_items_recovery_restore" | "ticket_work_items_recovery_keep"
        | "ticket_work_items_recovery_discard"
        | "ticket_work_items_delivery_confirm" | "ticket_work_items_compare_publish"
        | "ticket_work_items_compare_prepare" | "ticket_work_items_compare_choose"
        | "ticket_work_items_third_open" | "ticket_work_items_third_import"
        | "ticket_work_items_goal_confirm" | "ticket_work_items_delivery_change_confirm"
        | "ticket_work_items_goal_accept_review" | "ticket_work_items_accept_deliver"
        | "ticket_work_items_accept_later" | "ticket_work_items_accept_decline"
        | "ticket_work_items_contribution_start" | "ticket_work_items_create" | "ticket_work_items_edit"
        | "ticket_work_items_comment" | "ticket_work_items_requirement_add"
        | "ticket_work_items_setup" | "ticket_work_items_identity")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OwnerOperation { Record, Delivery, Recovery, Inspect, Reload }

impl OwnerOperation {
    fn reason(self, other: bool) -> String {
        let key = match self {
            Self::Record => "ui.work_items_owner_recording",
            Self::Delivery => "ui.work_items_owner_delivery",
            Self::Recovery => "ui.work_items_owner_recovery",
            Self::Inspect => "ui.work_items_owner_inspect",
            Self::Reload => "ui.work_items_owner_reload",
        };
        let operation = crate::i18n::tr_reading(key);
        crate::i18n::format_reading(if other {
            "ui.work_items_owner_elsewhere"
        } else {
            "ui.work_items_owner_here"
        }, &[("operation", operation)])
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WriteOwner { Publication(OwnerOperation), Recovery, Report(OwnerOperation) }

impl WriteOwner {
    fn operation(self) -> OwnerOperation {
        match self {
            Self::Publication(operation) | Self::Report(operation) => operation,
            Self::Recovery => OwnerOperation::Recovery,
        }
    }
}

/// Every checkout whose started write has yet to hand ownership to the reload guard.
/// A result leaving its worker slot is not a release. Only owner-thread settlement
/// (with any reload queued in that call) or a proven replacement ends ownership.
pub(super) fn unsettled_writes(app: &SolveApp) -> impl Iterator<Item = (&RootKey, WriteOwner)> {
    let state = &app.tickets.work_items_record;
    let recovery = state.recovering.iter().chain(&state.locking).map(|run| &run.root)
        .chain(state.deferred_recoveries.iter().map(|result| &result.root));
    let reports = state.deferred_writes.iter()
        .filter(|(report, _)| !matches!(report.effect, WriteEffect::NoticeOnly))
        .map(|(report, _)| (&report.root, WriteOwner::Report(report.operation)));
    app.tickets.work_items_goal.unsettled_checkouts().map(|(checkout, operation)| (checkout, WriteOwner::Publication(operation)))
        .chain(app.tickets.work_items_inbox.writing_checkout().map(|checkout| (checkout, WriteOwner::Publication(OwnerOperation::Record))))
        .chain(app.tickets.work_items_delegation.checkout().map(|checkout| (checkout, WriteOwner::Publication(OwnerOperation::Record))))
        .chain(crate::work_items_session::dispatch::writing_checkout(app).map(|checkout| (checkout, WriteOwner::Publication(OwnerOperation::Record))))
        .chain(recovery.map(|checkout| (checkout, WriteOwner::Recovery)))
        .chain(reports)
        .filter(|(checkout, _)| {
            state.checkout_cache.known.get(checkout.identity()).is_none_or(|known| known == *checkout)
        })
}

fn slot_owner(app: &SolveApp) -> Option<(Option<&RootKey>, OwnerOperation)> {
    let state = &app.tickets.work_items_record;
    unsettled_writes(app).next().map(|(checkout, kind)| (Some(checkout), kind.operation()))
        .or_else(|| state.inspecting.as_ref().map(|run| (Some(&run.root), OwnerOperation::Inspect)))
        .or_else(|| crate::save_job::recording_checkout(app).map(|checkout| (Some(checkout), OwnerOperation::Record)))
        .or_else(|| super::pending_reload_owns(app, None).then_some((state.shown_root.as_ref(), OwnerOperation::Reload)))
}

pub(super) fn owner_reason(app: &SolveApp) -> Option<String> {
    let (owner, operation) = slot_owner(app)?;
    if owner.is_some_and(|checkout| unverified(app, checkout)) {
        return Some(crate::i18n::tr_reading("ui.work_items_owner_operation_unreadable").into());
    }
    let other = app.tickets.work_items_record.shown_root.as_ref().is_some_and(|shown| Some(shown) != owner);
    Some(operation.reason(other))
}

pub(super) fn checkout_owner_reason(app: &SolveApp, target: &RootKey) -> Option<String> {
    unsettled_writes(app).find(|(checkout, _)| *checkout == target).map(|(_, kind)| kind.operation().reason(false))
}

pub(super) fn paused_recovery_save_holds(app: &SolveApp) -> impl Iterator<Item = (&RootKey, &'static str)> {
    app.tickets.work_items_record.paused_recovery.iter().map(|(root, interrupted)| {
        let reason = if *interrupted && app.account.record_writer_account().is_none() {
            "ui.work_items_recovery_sign_in_wait"
        } else if *interrupted {
            "ui.work_items_owner_operation_save"
        } else {
            "ui.work_items_owner_operation_unreadable"
        };
        (root, reason)
    })
}

#[cfg(feature = "test-support")]
pub(super) fn test_recovery_worker_running(app: &SolveApp) -> bool {
    app.tickets.work_items_record.recovering.is_some()
}

/// Whether the page's Inspect action is running on a worker.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn inspect_busy(app: &SolveApp) -> bool {
    app.tickets.work_items_record.inspecting.is_some()
}

/// Whether the page's lock Recover action is running on a worker.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn lock_busy(app: &SolveApp) -> bool {
    app.tickets.work_items_record.locking.is_some()
}

/// Whether a save or load is writing, or a record job or a design edit is in flight, in this checkout.
pub(crate) fn save_or_edit_busy(app: &SolveApp, root: &std::path::Path) -> Option<PageError> {
    if crate::save_job::save_in_progress_within(app, root)
        || app.save_record.busy()
        || app.file_load.busy_paths().any(|path| {
            intcad_project::path::relative_within(std::path::Path::new(path), root).is_some()
        })
    {
        return Some(PageError::refused(RefusalReason::WaitForSave, crate::i18n::format_reading("ui.work_items_session_busy", &[])));
    }
    #[cfg(not(target_arch = "wasm32"))]
    if super::edit_in_flight(app) {
        return Some(PageError::refused(RefusalReason::FinishEditing, crate::i18n::format_reading("ui.work_items_session_edit_busy", &[])));
    }
    None
}

/// A Git blob id for bytes already read, computed without writing an object.
fn hash_bytes(git: &Git, bytes: &[u8]) -> Result<String, PageError> {
    let output = git.output_stdin(&["hash-object", "--stdin"], bytes)
        .map_err(|error| PageError::of_git_read(&error))?;
    let invalid = || PageError::new(
        intcad_project::work_items::Situation::Slow,
        "the saved blob could not be read; try again",
    );
    if !output.status.success() {
        return Err(invalid());
    }
    let object = String::from_utf8(output.stdout).map_err(|_| invalid())?.trim().to_string();
    (!object.is_empty()).then_some(object).ok_or_else(invalid)
}

/// The directory shape a recovery keeps, for host tests and diagnostics.
pub fn manual_directories(app: &SolveApp) -> &[String] {
    &app.tickets.work_items_record.manual
}

/// The paths the last scan listed, for host tests and diagnostics.
pub fn unrecorded(app: &SolveApp) -> &[String] {
    &app.tickets.work_items_record.paths
}

