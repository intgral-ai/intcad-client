//! Platform credential storage and the explicit WorkOS device-code login.
//!
//! The desktop keeps one account session in the operating-system credential store (macOS
//! Keychain, Windows Credential Manager, Linux Secret Service). A headless process without a
//! secure store either keeps a short, explicit in-memory session or refuses to persist at all;
//! it never writes a credential to a file or the operation ledger.
//!
//! Secrets are handed to [`CredentialSession`] by the HTTP adapter and read back by the same
//! session; there is no second, no-op handoff. Credentials are redacted from `Debug`, `Display`,
//! and every error message this module produces. The explicit device-code login lives in
//! [`crate::device_code`].
//!
//! Provider and product credentials are deliberately separate. A completed WorkOS provider login
//! is stored under `provider/…` and is never returned as the `Authorization: Bearer` product
//! session. Only a typed [`ProductSession`] returned by a trusted [`ProductSessionExchange`] can
//! activate `auth/product_session`. The default [`BlockedProductExchange`] keeps the live path
//! absent; the reviewed server-verified scheme is
//! [`crate::ServerVerifiedProductSession`], which activates only after the configured product
//! service confirms the WorkOS token through the frozen status contract.

use sha2::{Digest, Sha256};
use intcad_entitlement::{
    AccountId, AuthenticatedHostScope, Capability, CredentialError, CredentialErrorCode, CredentialStore, GrantId, HostSessionBinding,
    InstallationId, OperationId, Refusal, RefusalCode,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::http::{CredentialHandoff, Secret, WireCredentials};

/// The desktop credential-store service. Deliberately distinct from the agent chat's
/// `"SolidCraft agent chat"` service so account credentials never share an entry namespace.
pub const ACCOUNT_KEYRING_SERVICE: &str = "Intcad account";

const MAX_TRACKED_KEYS: usize = 4096;
const MAX_KEY_BYTES: usize = 200;
// Each chunk is far below the Windows Credential Manager 2560-byte cap even after UTF-16LE
// expansion. The index is split over `credentials/index/chunk/<n>` entries with a small
// `credentials/index/head` commit marker written last.
const MAX_INDEX_CHUNK_BYTES: usize = 900;
const MAX_INDEX_BYTES: usize = MAX_TRACKED_KEYS * (MAX_KEY_BYTES + 1);
// A non-final chunk is filled greedily: adding one more key (at most MAX_KEY_BYTES plus one
// separator) would exceed MAX_INDEX_CHUNK_BYTES, so it holds at least
// MAX_INDEX_CHUNK_BYTES - MAX_KEY_BYTES = 700 bytes. With a non-empty final chunk and one
// separator between chunks, the joined content is at least 701*(chunks-1)+1 bytes, which bounds
// the chunk count at 1175 for the index size cap.
const MIN_FULL_INDEX_CHUNK_BYTES: usize = MAX_INDEX_CHUNK_BYTES - MAX_KEY_BYTES;
const MAX_INDEX_CHUNKS: usize = (MAX_INDEX_BYTES - 1) / (MIN_FULL_INDEX_CHUNK_BYTES + 1) + 1;
// Cleanup scans committed slots and then probes this many consecutive absent slots beyond the
// last known slot (or beyond slot 0 when the head is unreadable); stale tail chunks are deleted
// from the highest slot down so they stay contiguous above the committed count.
const CLEANUP_ABSENT_SLOT_RUN: usize = 16;
const MAX_LEGACY_INDEX_BYTES: usize = 64 * 1024;
const INDEX_SEPARATOR: &str = ",";
const INDEX_HEAD_PREFIX: &str = "intcad-credential-index/1/";
// One OS credential value on Windows is capped at 2560 bytes, and the values written here are
// stored there as UTF-16LE passwords, so a secret must fit 1280 UTF-16 units. Other platforms
// have no such cap and keep the 2400 bytes the identity lifecycle and identity store accept for
// one token, so a renewed token is refused only where the platform's store cannot hold it.
const WINDOWS_CREDENTIAL_VALUE_BYTES: usize = 2560;
const MAX_STORED_SECRET_BYTES: usize = 2400;
pub(crate) const MAX_ACCOUNT_BYTES: usize = 128;
const MAX_IDENTIFIER_BYTES: usize = 80;
const MAX_SESSION_BINDING_BYTES: usize = 128;

const INDEX_KEY: &str = "credentials/index";
const INDEX_HEAD_KEY: &str = "credentials/index/head";
const INDEX_CHUNK_PREFIX: &str = "credentials/index/chunk/";
const ACCOUNT_KEY: &str = "account/id";
pub(crate) const PRODUCT_SESSION_KEY: &str = "auth/product_session";
const SESSION_BINDING_KEY: &str = "auth/session_binding";
const INSTALLATION_ID_KEY: &str = "install/id";
const INSTALLATION_CREDENTIAL_KEY: &str = "install/credential";
// Provider-side identity and token. These are never returned as an Intcad product bearer; they
// are input only to the explicit product-session exchange.
const PROVIDER_ACCOUNT_KEY: &str = "provider/account";
const PROVIDER_ACCESS_TOKEN_KEY: &str = "provider/access_token";
// Legacy key from the first Task 4 delivery. It is deleted during cleanup but never written again:
// the documented WorkOS flow has no reviewed refresh use yet.
const REFRESH_TOKEN_KEY: &str = "auth/refresh_token";
/// A durable sign-out intent. It is written before any credential is deleted and removed only
/// after the old authority is fully gone. A present or unreadable marker means startup must not
/// restore a session or admit controlled work.
const LOGOUT_KEY: &str = "auth/logout_pending";
/// The single durable activation commit. No `account/…`, `auth/product_session`, installation or
/// operation credential is read unless this marker holds a complete, matching identity. Staged
/// keys are never read directly. Writing this marker last is the documented linearization point;
/// a crash before it leaves only non-restorable staged/partial values.
const LOGIN_COMMIT_KEY: &str = "login/commit";
const LOGIN_STAGE_ACCOUNT_KEY: &str = "login/stage/account";
const LOGIN_STAGE_BINDING_KEY: &str = "login/stage/binding";
const LOGIN_STAGE_PRODUCT_KEY: &str = "login/stage/product_session";
const LOGIN_STAGE_PROVIDER_ACCOUNT_KEY: &str = "login/stage/provider_account";
const LOGIN_STAGE_PROVIDER_TOKEN_KEY: &str = "login/stage/provider_token";
const LOGIN_COMMIT_DONE: &str = "intcad-login/1";
const LOGIN_COMMIT_REVOKED: &str = "intcad-login/revoked";
const KEYRING_PROBE_KEY: &str = "intcad/keyring-probe";

// CredentialStore does not expose a namespace identifier, so serialize login replacement
// and bearer publication across all independently opened stores in this process.
static PRODUCT_AUTHORITY_WRITE: Mutex<()> = Mutex::new(());

/// What one bounded pass over the per-operation credentials removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PruneReport {
    /// Tracked keys this pass dropped from the index.
    pub removed: usize,
    /// Eligible keys are left: more than the pass's limit were ready, or the store refused a
    /// delete. Run another pass later. A caller must not loop on this without waiting, because
    /// a key the store never deletes keeps it set.
    pub more: bool,
}

/// Keys one sweep pass removes at most.
pub const PRUNE_BATCH: usize = 64;
/// Lease proofs one settled operation takes with it. Each operation adds one, so the count
/// falls whenever more than one is left.
const FORGET_LEASES: usize = 16;

/// A tracked key that belongs to one operation or one authorization, not to the sign-in.
enum Prunable<'a> {
    /// `scope/<digest>/operation/<id>/{proof,settlement}`, with the operation id.
    Operation(&'a str),
    /// `scope/<digest>/lease/<grant>/proof`.
    Lease,
}

impl<'a> Prunable<'a> {
    fn parse(key: &'a str) -> Option<Self> {
        let mut parts = key.split('/');
        let shape = (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next());
        match shape {
            ("scope", _, "operation", operation, "proof" | "settlement", None) => Some(Self::Operation(operation)),
            ("scope", _, "lease", _, "proof", None) => Some(Self::Lease),
            _ => None,
        }
    }
}

enum Verdict {
    Delete,
    Keep,
    /// Drop the tracked key only when the store holds no secret under it.
    DropIfAbsent,
}

fn lock_product_authority_write() -> Result<MutexGuard<'static, ()>, CredentialError> {
    PRODUCT_AUTHORITY_WRITE.lock().map_err(|_| unavailable())
}

pub(crate) fn unavailable() -> CredentialError {
    CredentialError { code: CredentialErrorCode::Unavailable, message: "the credential store is unavailable".into() }
}

fn no_persistent_credential() -> CredentialError {
    CredentialError {
        code: CredentialErrorCode::NoPersistentCredential,
        message: "no secure credential store is available; the session is not persisted".into(),
    }
}

pub(crate) fn auth_unavailable(message: &'static str) -> Refusal {
    Refusal::new(RefusalCode::AuthUnavailable, message)
}

fn handoff_refusal() -> Refusal {
    auth_unavailable("the credential store could not persist the credential")
}

/// A failed durable write locks the session unless the store is simply not persistent. A headless
/// caller keeps the stable `NoPersistentCredential` cause instead of a generic failure.
fn store_failure(state: &mut SessionState, error: CredentialError) -> CredentialError {
    if error.code != CredentialErrorCode::NoPersistentCredential {
        if !state.locked {
            // The category only: no key, no value.
            solidcraft_engine::note!("account: the credential store refused a request ({:?}); account credentials are closed for this run", error.code);
        }
        state.locked = true;
        state.refused.store(true, Ordering::SeqCst);
    }
    error
}

pub(crate) fn has_control(value: &str) -> bool {
    value.bytes().any(|byte| byte.is_ascii_control())
}

pub(crate) fn safe_token(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Whether one credential value of the platform's store can hold `value`.
fn fits_stored_secret(value: &str, windows: bool) -> bool {
    value.len() <= MAX_STORED_SECRET_BYTES && (!windows || value.encode_utf16().count() * 2 <= WINDOWS_CREDENTIAL_VALUE_BYTES)
}

fn valid_stored_secret(value: &str) -> bool {
    !value.is_empty() && !has_control(value) && fits_stored_secret(value, cfg!(windows))
}

/// A headless store with no secure storage: every write is refused, so no plaintext is kept.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoPersistentStore;

impl CredentialStore for NoPersistentStore {
    fn get(&self, _key: &str) -> Result<Option<String>, CredentialError> {
        Ok(None)
    }

    fn set(&mut self, _key: &str, _secret: &str) -> Result<(), CredentialError> {
        Err(no_persistent_credential())
    }

    fn delete(&mut self, _key: &str) -> Result<(), CredentialError> {
        Ok(())
    }

    fn persistent(&self) -> bool {
        false
    }
}

/// A process-local session. It is the explicit headless fallback: tokens vanish when the
/// process exits (or [`MemorySession::clear`] runs) and are never written to disk.
#[derive(Clone, Default)]
pub struct MemorySession {
    entries: Arc<Mutex<BTreeMap<String, String>>>,
}

impl MemorySession {
    pub fn clear(&self) -> Result<(), CredentialError> {
        let mut entries = self.entries.lock().map_err(|_| unavailable())?;
        for value in entries.values_mut() {
            value.clear();
        }
        entries.clear();
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.entries.lock().map(|entries| entries.is_empty()).unwrap_or(false)
    }
}

impl fmt::Debug for MemorySession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("MemorySession").field("entries", &"<redacted>").finish()
    }
}

impl CredentialStore for MemorySession {
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
        Ok(self.entries.lock().map_err(|_| unavailable())?.get(key).cloned())
    }

    fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
        self.entries.lock().map_err(|_| unavailable())?.insert(key.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
        self.entries.lock().map_err(|_| unavailable())?.remove(key);
        Ok(())
    }

    fn persistent(&self) -> bool {
        false
    }
}

/// Pauses before each further try of a store request that failed.
const STORE_RETRY_PAUSES: [Duration; 3] = [Duration::from_millis(250), Duration::from_millis(500), Duration::from_millis(1000)];
/// After a request failed every try, later failures are not retried for this long.
const STORE_RETRY_REST: Duration = Duration::from_secs(30);

/// Tries a platform store request again when it fails.
///
/// The store is another process (the Secret Service daemon, the keychain service, the
/// credential manager). One request can fail while that process restarts or is briefly busy and
/// succeed a moment later, and the session above treats any failed write as a store it can no
/// longer trust and closes the account credentials for the run. So a failure is tried again a
/// few times over less than two seconds, each time through a new connection. This changes
/// nothing about a store that really refuses: it still fails, and the session still closes.
///
/// A store that failed every try is then asked once per request, without pauses, until the
/// rest is over or a request succeeds, so a store that stays down delays one request and not
/// every one after it. A request that succeeds is never delayed.
#[derive(Clone, Default)]
struct StoreRetry {
    resting_until: Arc<Mutex<Option<Instant>>>,
}

impl StoreRetry {
    fn run<T>(&self, now: impl Fn() -> Instant, pause: impl Fn(Duration), mut request: impl FnMut() -> Result<T, CredentialError>) -> Result<T, CredentialError> {
        let resting = |until: Option<Instant>| {
            if let Ok(mut resting) = self.resting_until.lock() {
                *resting = until;
            }
        };
        let mut result = request();
        if result.is_err() && !self.resting_until.lock().is_ok_and(|resting| resting.is_some_and(|until| now() < until)) {
            for wait in STORE_RETRY_PAUSES {
                pause(wait);
                result = request();
                if result.is_ok() {
                    break;
                }
            }
            if result.is_err() {
                resting(Some(now() + STORE_RETRY_REST));
            }
        }
        if result.is_ok() {
            resting(None);
        }
        result
    }
}

/// The operating-system credential store. One entry per key in [`ACCOUNT_KEYRING_SERVICE`].
#[derive(Clone)]
pub struct KeyringStore {
    service: String,
    retry: StoreRetry,
}

impl KeyringStore {
    pub fn new(service: impl Into<String>) -> Self {
        Self { service: service.into(), retry: StoreRetry::default() }
    }

    fn retried<T>(&self, request: impl FnMut() -> Result<T, CredentialError>) -> Result<T, CredentialError> {
        self.retry.run(Instant::now, std::thread::sleep, request)
    }

    pub fn account() -> Self {
        Self::new(ACCOUNT_KEYRING_SERVICE)
    }

    fn entry(&self, key: &str) -> Result<keyring::Entry, CredentialError> {
        keyring::Entry::new(&self.service, key).map_err(|_| unavailable())
    }
}

impl fmt::Debug for KeyringStore {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("KeyringStore").field("service", &self.service).field("credentials", &"<redacted>").finish()
    }
}

impl CredentialStore for KeyringStore {
    // A missing entry is an answer, not a failure, in all three: only a platform failure is
    // tried again, each time through a new connection to the store.
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
        self.retried(|| get_keyring_value(&self.entry(key)?, key))
    }

    fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
        self.retried(|| set_keyring_value(&self.entry(key)?, key, secret))
    }

    fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
        self.retried(|| match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(unavailable()),
        })
    }

    /// A non-destructive probe: a missing entry means the backend is reachable, while a storage
    /// or platform failure means this process has no persistent secure store.
    fn persistent(&self) -> bool {
        match keyring::Entry::new(&self.service, KEYRING_PROBE_KEY) {
            Ok(entry) => matches!(
                entry.get_password(),
                Ok(_) | Err(keyring::Error::NoEntry) | Err(keyring::Error::BadEncoding(_)) | Err(keyring::Error::Ambiguous(_))
            ),
            Err(_) => false,
        }
    }
}

pub(super) fn get_keyring_value(entry: &keyring::Entry, key: &str) -> Result<Option<String>, CredentialError> {
    let value = if key.starts_with("identity/") {
        entry.get_secret().and_then(|bytes| String::from_utf8(bytes).map_err(|error| keyring::Error::BadEncoding(error.into_bytes())))
    } else {
        entry.get_password()
    };
    match value {
        Ok(secret) => Ok(Some(secret)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err(unavailable()),
    }
}

pub(super) fn set_keyring_value(entry: &keyring::Entry, key: &str, secret: &str) -> Result<(), CredentialError> {
    // Windows password storage encodes UTF-16LE, doubling ASCII token sizes.
    if key.starts_with("identity/") { entry.set_secret(secret.as_bytes()) } else { entry.set_password(secret) }.map_err(|_| unavailable())
}

/// A completed provider login. It proves only the WorkOS provider session; it is not an Intcad
/// product login and cannot be used as a product bearer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderLogin {
    pub provider_account_id: String,
}

/// The refresh material captured from a completed device login. It is kept in memory on the
/// provider session for the renewal lifecycle; the current login paths do not persist it.
#[derive(Clone)]
pub struct ProviderRefresh {
    refresh_token: Secret,
    expires_at_unix_seconds: u64,
}

impl ProviderRefresh {
    pub fn refresh_token(&self) -> &Secret {
        &self.refresh_token
    }

    /// The access token's expiry as Unix seconds. It is a scheduling hint for renewal, not an
    /// authentication decision.
    pub fn expires_at_unix_seconds(&self) -> u64 {
        self.expires_at_unix_seconds
    }
}

impl fmt::Debug for ProviderRefresh {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderRefresh")
            .field("refresh_token", &"<redacted>")
            .field("expires_at_unix_seconds", &self.expires_at_unix_seconds)
            .finish()
    }
}

/// The typed provider credentials offered to the explicit product-session exchange. The access
/// token is available to the trusted exchange implementation only; it is never returned by
/// [`WireCredentials`].
#[derive(Clone)]
pub struct ProviderSession {
    account_id: String,
    access_token: Secret,
    refresh: Option<ProviderRefresh>,
    email: Option<String>,
}

impl ProviderSession {
    /// The legacy typed provider handoff. Stored provider logins from before refresh capture
    /// have no refresh token, so this constructor keeps them usable with `refresh() == None`.
    /// It carries no product authority and must be verified by a trusted exchange before
    /// anything is persisted.
    pub(crate) fn from_authorized(account_id: String, access_token: Secret) -> Self {
        Self { account_id, access_token, refresh: None, email: None }
    }

    /// The refreshable handoff from a device login that issued a refresh token and an access
    /// token expiry. Like [`Self::from_authorized`] it carries no product authority.
    pub(crate) fn from_authorized_refreshable(account_id: String, access_token: Secret, refresh_token: Secret, expires_at_unix_seconds: u64) -> Self {
        Self { account_id, access_token, refresh: Some(ProviderRefresh { refresh_token, expires_at_unix_seconds }), email: None }
    }

    /// Attach the provider's display email, when the sign-in response carried one.
    pub(crate) fn with_email(mut self, email: Option<String>) -> Self {
        self.email = email;
        self
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn access_token(&self) -> &Secret {
        &self.access_token
    }

    /// The captured refresh material, or `None` for a legacy login without a refresh token.
    pub fn refresh(&self) -> Option<&ProviderRefresh> {
        self.refresh.as_ref()
    }

    /// The provider email to display for the signed-in account, when the sign-in carried one.
    pub fn email(&self) -> Option<&str> {
        self.email.as_deref()
    }
}

impl fmt::Debug for ProviderSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProviderSession")
            .field("account_id", &self.account_id)
            .field("access_token", &"<redacted>")
            .field("refresh", &self.refresh.is_some())
            .field("email", &self.email.is_some())
            .finish()
    }
}

/// A typed Intcad product session produced only by a trusted [`ProductSessionExchange`].
#[derive(Clone)]
pub struct ProductSession {
    account_id: String,
    product_session: Secret,
    expires_at_unix_seconds: Option<u64>,
}

impl ProductSession {
    /// The only public construction path. Call this only from a host-owned exchange that follows
    /// a documented, reviewed protocol; the value must never come from a provider token directly.
    pub fn from_trusted_exchange(account_id: impl Into<String>, product_session: Secret, expires_at_unix_seconds: Option<u64>) -> Self {
        Self { account_id: account_id.into(), product_session, expires_at_unix_seconds }
    }

    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    pub fn product_session(&self) -> &Secret {
        &self.product_session
    }

    pub fn expires_at_unix_seconds(&self) -> Option<u64> {
        self.expires_at_unix_seconds
    }
}

impl fmt::Debug for ProductSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ProductSession")
            .field("account_id", &self.account_id)
            .field("product_session", &"<redacted>")
            .field("expires_at_unix_seconds", &self.expires_at_unix_seconds)
            .finish()
    }
}

/// Why a documented product-session exchange did not produce a product session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProductExchangeError {
    /// No reviewed exchange is configured yet; the live endpoint is intentionally absent.
    NotConfigured,
    /// The exchange refused the provider session.
    Rejected,
    /// The server refused controlled features for this client version.
    VersionUnsupported,
    /// The exchange could not complete (transport or malformed result).
    Unavailable,
}

/// The narrow, typed product-session exchange seam. A real implementation must use a documented,
/// reviewed exchange; this crate ships only [`BlockedProductExchange`],
/// [`crate::ServerVerifiedProductSession`] and scripted test doubles.
pub trait ProductSessionExchange {
    fn exchange(&self, provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError>;
}

/// The default blocked path: no provider token ever becomes a product bearer.
#[derive(Clone, Copy, Debug, Default)]
pub struct BlockedProductExchange;

impl ProductSessionExchange for BlockedProductExchange {
    fn exchange(&self, _provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError> {
        Err(ProductExchangeError::NotConfigured)
    }
}

/// An activated Intcad product account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProductLogin {
    pub account_id: String,
}

/// The single credential owner shared by [`WireCredentials`] and [`CredentialHandoff`].
///
/// `account/…`, `auth/…`, `install/…`, and `scope/…` keys are deliberately separate. Per-operation
/// proofs and settlement credentials are scoped by the authenticated account and installation; an
/// initial lease proof is additionally keyed by the server-issued authorization id. Clones share
/// one store and one lock, so the HTTP adapter can hold both trait objects without a no-op handoff.
#[derive(Clone)]
pub struct CredentialSession {
    inner: Arc<Mutex<SessionState>>,
    // Separate from the keyring lock: desktop gates read this without doing credential I/O.
    refused_renewals: Arc<Mutex<BTreeSet<(AuthenticatedHostScope, OperationId)>>>,
    /// An in-process revocation barrier, set synchronously before any keyring cleanup starts.
    /// Reads consult it without taking the session lock, so they fail immediately even while a
    /// worker holds the lock across a slow keyring delete. Only a completed cleanup for the
    /// owning generation may clear it.
    revoked: Arc<AtomicBool>,
    /// Monotonic revocation epoch. A reader that captured it before waiting for the session lock
    /// must not return authority after it changes, even if a newer cleanup cleared the boolean.
    epoch: Arc<AtomicU64>,
    /// See [`SessionState::refused`].
    refused: Arc<AtomicBool>,
}

struct SessionState {
    store: Box<dyn CredentialStore + Send>,
    index: BTreeSet<String>,
    /// Stored insertion order of the index; new keys append to the last chunk or a new chunk.
    index_order: Vec<String>,
    /// Number of index chunks currently stored under the committed head.
    index_stored_chunks: usize,
    /// Exact chunk values read from or written to the store, used to decide which chunks differ.
    index_stored_text: Vec<String>,
    /// The Intcad product account. `None` until a trusted product exchange has activated a session.
    account: Option<String>,
    installation: Option<String>,
    /// The WorkOS provider account. It never authorizes an Intcad call by itself.
    provider_account: Option<String>,
    /// Blocks credential reads and ordinary mutations during promotion or after a storage
    /// failure. Sign-out cleanup may still remove credentials but cannot lift a failure lock.
    /// Only a fresh verified login can replace a failed session: revoke the old commit first,
    /// then unlock only after the new commit succeeds.
    locked: bool,
    /// `locked` after a refusal, readable without this state's lock. Set when a store request
    /// failed or a replacement could not be completed, cleared when a sign-in completes. The
    /// short `locked` hold while a sign-in is being written is not mirrored.
    refused: Arc<AtomicBool>,
}

/// A prepared login. Until the matching commit is written, even a fresh reader
/// in another process cannot use the staged bearer.
pub struct StagedLogin {
    account: String,
    binding: String,
    generation: u128,
    epoch: u64,
    owner: std::sync::Weak<Mutex<SessionState>>,
}

/// The product login and exact marker owned by a logout worker.
pub struct CredentialLogoutFence {
    owner: std::sync::Weak<Mutex<SessionState>>,
    epoch: u64,
    commit: Option<String>,
    binding: Option<String>,
    marker: String,
}

impl StagedLogin {
    pub fn account_id(&self) -> &str {
        &self.account
    }

    pub fn session_binding(&self) -> &str {
        &self.binding
    }
}

impl CredentialSession {
    pub fn new(store: Box<dyn CredentialStore + Send>) -> Self {
        let refused = Arc::new(AtomicBool::new(false));
        Self {
            refused: Arc::clone(&refused),
            inner: Arc::new(Mutex::new(SessionState {
                refused,
                store,
                index: BTreeSet::new(),
                index_order: Vec::new(),
                index_stored_chunks: 0,
                index_stored_text: Vec::new(),
                account: None,
                installation: None,
                provider_account: None,
                locked: false,
            })),
            revoked: Arc::new(AtomicBool::new(false)),
            epoch: Arc::new(AtomicU64::new(0)),
            refused_renewals: Arc::new(Mutex::new(BTreeSet::new())),
        }
    }

    pub fn renewal_refusal(&self, scope: &AuthenticatedHostScope, operation: &OperationId) -> Option<RefusalCode> {
        match self.refused_renewals.lock() {
            Ok(refusals) => refusals.contains(&(scope.clone(), operation.clone())).then_some(RefusalCode::AuthRequired),
            Err(_) => Some(RefusalCode::AuthUnavailable),
        }
    }

    /// Fail all credential, scope and handoff operations synchronously. This never takes the
    /// session lock, so a caller can revoke on the window thread while a worker holds the lock
    /// for keyring IO. The barrier closes before the epoch advances, so no reader can load the
    /// new epoch while the boolean is still open; the new epoch then invalidates readers and
    /// writers that captured an older one before waiting on the session lock.
    pub fn revoke_in_process(&self) {
        self.revoked.store(true, Ordering::SeqCst);
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// Re-enable reads after the owning cleanup generation completed successfully.
    pub fn end_revocation(&self) {
        self.revoked.store(false, Ordering::SeqCst);
    }

    pub fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }

    /// The monotonic revocation generation. It advances before any sign-out or switch cleanup
    /// starts, so a caller comparing it before and after a network read can reject a result that
    /// was admitted by the retired session.
    pub fn authority_generation(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    /// The common read gate: check the lock-free barrier first, then recheck it and the epoch
    /// after the session lock is acquired. The returned epoch must also be checked after any
    /// store IO before returning a credential.
    fn lock_if_authorized(&self) -> Option<(MutexGuard<'_, SessionState>, u64)> {
        if self.revoked.load(Ordering::SeqCst) {
            return None;
        }
        let epoch = self.epoch.load(Ordering::SeqCst);
        let state = self.inner.lock().ok()?;
        if !self.epoch_unchanged(epoch) || !authority_usable(&state) {
            return None;
        }
        Some((state, epoch))
    }

    fn epoch_unchanged(&self, epoch: u64) -> bool {
        !self.revoked.load(Ordering::SeqCst) && self.epoch.load(Ordering::SeqCst) == epoch
    }

    /// Gate a host handoff write. The session lock serializes the write against cleanup, and the
    /// epoch recheck makes a revoke that happened while waiting fail the write. Cleanup needs the
    /// same lock, so a write that raced a revoke is deleted before cleanup reports success.
    fn lock_for_handoff(&self) -> Result<(MutexGuard<'_, SessionState>, u64), Refusal> {
        if self.revoked.load(Ordering::SeqCst) {
            return Err(handoff_refusal());
        }
        let epoch = self.epoch.load(Ordering::SeqCst);
        let state = self.lock().map_err(|_| handoff_refusal())?;
        if !self.epoch_unchanged(epoch) || !authority_usable(&state) {
            return Err(handoff_refusal());
        }
        Ok((state, epoch))
    }

    pub fn with_keyring() -> Self {
        Self::new(Box::new(KeyringStore::account()))
    }

    pub fn with_memory() -> Self {
        Self::new(Box::new(MemorySession::default()))
    }

    pub fn without_persistence() -> Self {
        Self::new(Box::new(NoPersistentStore))
    }

    pub fn bound_account(&self) -> Option<String> {
        let (state, _epoch) = self.lock_if_authorized()?;
        activation_committed(&state).then_some(state.account.clone()).flatten()
    }

    /// The account label of a persisted, active product session for display only. Unlike
    /// [`Self::bound_account`] this does not require an installation binding; it never proves
    /// `AuthenticatedHostScope` or authorizes controlled work. It still requires the durable
    /// activation commit, so a staged or partial write is never shown.
    pub fn display_account(&self) -> Option<String> {
        let (state, epoch) = self.lock_if_authorized()?;
        let account = committed_account(&state)?;
        self.epoch_unchanged(epoch).then_some(account)
    }

    pub fn is_persistent(&self) -> bool {
        self.inner.lock().map(|state| state.store.persistent()).unwrap_or(false)
    }

    /// The host's provable account, installation and session binding, or `None`.
    ///
    /// The binding is an opaque local identifier minted at explicit login, not a bearer or a
    /// server-verified claim. Rotating the bearer does not change it.
    pub fn authenticated_scope(&self) -> Option<AuthenticatedHostScope> {
        let (mut state, epoch) = self.lock_if_authorized()?;
        let scope = current_scope(&mut state)?;
        self.epoch_unchanged(epoch).then_some(scope)
    }

    /// Publish an already verified replacement bearer without changing the login's identity.
    ///
    /// For a shared keyring, all desktop/CLI writers in other processes must also honor the
    /// per-user `account-keyring.lock`; the credential-store interface has no cross-process CAS.
    pub fn update_product_session(&self, expected_scope: &AuthenticatedHostScope, token: &Secret) -> Result<(), CredentialError> {
        if !valid_stored_secret(token.expose_secret()) {
            return Err(unavailable());
        }
        let generation = self.authority_generation();
        let _write = lock_product_authority_write()?;
        let (mut state, epoch) = self.lock_for_handoff().map_err(|_| unavailable())?;
        if generation != epoch {
            return Err(unavailable());
        }
        let commit = read_secret(&state, LOGIN_COMMIT_KEY).ok_or_else(unavailable)?;
        if current_scope(&mut state).as_ref() != Some(expected_scope)
            || read_secret(&state, LOGIN_COMMIT_KEY).as_ref() != Some(&commit)
            || read_session_binding(&state).as_deref() != Some(expected_scope.session_binding().as_str())
            || !authority_usable(&state)
            || !self.epoch_unchanged(epoch)
        {
            return Err(unavailable());
        }
        state.store.set(PRODUCT_SESSION_KEY, token.expose_secret()).map_err(|error| store_failure(&mut state, error))?;
        if !authority_usable(&state) || !self.epoch_unchanged(epoch) {
            return Err(unavailable());
        }
        Ok(())
    }

    /// Whether a refused store request closed this session's credentials. Nothing reopens them
    /// in this process short of a completed sign-in. Reads an atomic: a caller on the window's
    /// thread never waits for a worker that holds the session lock across store IO.
    pub fn storage_failed(&self) -> bool {
        self.refused.load(Ordering::SeqCst)
    }

    /// Delete the stored proof and settlement credential of one operation, and a bounded number
    /// of lease proofs.
    ///
    /// The caller has just made the operation's ledger row terminal, or found it terminal. From
    /// then on nothing reads these two credentials: the proof is sent only while the operation
    /// runs, and every settlement path stops at a terminal row before it reads the settlement
    /// credential. A lease proof is stored when an authorization is granted and has no reader at
    /// all, so it goes whenever a pass has room for it.
    pub fn forget_operation(&self, operation: &OperationId) -> Result<PruneReport, CredentialError> {
        if !valid_operation(operation) {
            return Err(unavailable());
        }
        self.prune(2 + FORGET_LEASES, false, |key| match key {
            Prunable::Operation(tracked) if tracked == operation.as_str() => Verdict::Delete,
            Prunable::Operation(_) => Verdict::Keep,
            Prunable::Lease => Verdict::Delete,
        })
    }

    /// One bounded pass over every tracked per-operation credential, for stores that filled up
    /// before credentials were pruned at settlement.
    ///
    /// `terminal` answers from the durable ledger: `Some(true)` for a terminal row, `Some(false)`
    /// for a row that may still be settled or a ledger that could not be read, `None` for no row.
    /// A missing row cannot be told from an operation admitted a moment ago whose row is not
    /// written yet, so its credentials stay; only a tracked key with no secret behind it is
    /// dropped. At most `limit` keys go in one pass; [`PruneReport::more`] asks for another.
    pub fn prune_operation_credentials(
        &self,
        limit: usize,
        terminal: impl Fn(&OperationId) -> Option<bool>,
    ) -> Result<PruneReport, CredentialError> {
        self.prune_by_ledger(limit, false, terminal)
    }

    /// The same pass, run by the sign-out that has already revoked this process's authority and
    /// has not published its marker yet. On a store that accepts no new entry the marker itself
    /// is a new entry; removing what is already dead makes room for it. Nothing that carries
    /// authority is touched before the marker: only terminal operations' credentials and lease
    /// proofs go.
    pub fn prune_operation_credentials_for_sign_out(
        &self,
        limit: usize,
        terminal: impl Fn(&OperationId) -> Option<bool>,
    ) -> Result<PruneReport, CredentialError> {
        self.prune_by_ledger(limit, true, terminal)
    }

    fn prune_by_ledger(&self, limit: usize, signing_out: bool, terminal: impl Fn(&OperationId) -> Option<bool>) -> Result<PruneReport, CredentialError> {
        self.prune(limit, signing_out, |key| match key {
            Prunable::Lease => Verdict::Delete,
            Prunable::Operation(tracked) => match OperationId::parse(tracked).ok().filter(valid_operation) {
                Some(operation) => match terminal(&operation) {
                    Some(true) => Verdict::Delete,
                    Some(false) => Verdict::Keep,
                    None => Verdict::DropIfAbsent,
                },
                None => Verdict::Keep,
            },
        })
    }

    /// Secrets first, then the index, in one hold of the session lock.
    ///
    /// A stop in between leaves tracked keys with nothing behind them, which every reader
    /// answers as no credential and a sweep or a wipe removes; the reverse order would leave a
    /// secret no index names. A secret that cannot be deleted stays tracked. Nothing here creates
    /// an entry: deletes, then rewrites of index chunks that exist, deletes of surplus chunks from
    /// the highest slot down, and a rewrite of the head. Only an index still in its single-key
    /// form is converted, after the deletes have made room.
    ///
    /// Refused while a sign-out is published or cannot be ruled out, and after one in this
    /// process unless that sign-out itself is the caller: its cleanup owns every key.
    fn prune(&self, limit: usize, signing_out: bool, verdict: impl Fn(Prunable<'_>) -> Verdict) -> Result<PruneReport, CredentialError> {
        if !signing_out && self.revoked.load(Ordering::SeqCst) {
            return Err(unavailable());
        }
        let epoch = self.epoch.load(Ordering::SeqCst);
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if (!signing_out && !self.epoch_unchanged(epoch)) || logout_tombstone(&state) != Some(false) {
            return Err(unavailable());
        }
        load_index(&mut state)?;
        let mut operations = Vec::new();
        let mut leases = Vec::new();
        for key in &state.index_order {
            let Some(parsed) = Prunable::parse(key) else { continue };
            let lease = matches!(parsed, Prunable::Lease);
            let ready = match verdict(parsed) {
                Verdict::Delete => true,
                Verdict::Keep => false,
                Verdict::DropIfAbsent => matches!(state.store.get(key), Ok(None)),
            };
            if ready {
                if lease { &mut leases } else { &mut operations }.push(key.clone());
            }
        }
        // An operation's own credentials go before the lease proofs nobody reads.
        operations.append(&mut leases);
        let mut more = operations.len() > limit;
        operations.truncate(limit);
        let mut removed = 0;
        for key in operations {
            if state.store.delete(&key).is_ok() {
                state.index.remove(&key);
                removed += 1;
            } else {
                // Still eligible and still tracked: the work is not finished, so a sweep
                // stays scheduled and tries again once the store accepts the delete.
                more = true;
            }
        }
        if removed > 0 {
            write_index(&mut state)?;
        }
        Ok(PruneReport { removed, more })
    }

    /// Store a lease proof the way builds before this one did, for tests of what they left.
    #[cfg(test)]
    fn store_legacy_lease_proof(&mut self, authorization: &GrantId, proof: Secret) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        let (_, _, digest) = bound_scope(&state).ok_or_else(handoff_refusal)?;
        if !safe_token(authorization.as_str(), MAX_IDENTIFIER_BYTES) {
            return Err(handoff_refusal());
        }
        let result = set_secret(&mut state, &lease_key(&digest, authorization), proof.expose_secret()).map_err(|_| handoff_refusal());
        if result.is_ok() && !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        result
    }

    /// Read the bearer only while the original scope and authority generation are still current.
    /// This may read the secure store and belongs on a worker.
    pub fn bound_product_session(&self, scope: &AuthenticatedHostScope, generation: u64) -> Option<Secret> {
        let (mut state, epoch) = self.lock_if_authorized()?;
        if epoch != generation || current_scope(&mut state).as_ref() != Some(scope) {
            return None;
        }
        let bearer = read_secret(&state, PRODUCT_SESSION_KEY)?;
        self.epoch_unchanged(epoch).then_some(bearer)
    }

    /// Persist a response's settlement credential only into the session that sent admission.
    pub(crate) fn persist_bound_settlement(
        &self,
        expected: &AuthenticatedHostScope,
        generation: u64,
        operation: &OperationId,
        credential: &Secret,
    ) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        let scope = current_scope(&mut state).ok_or_else(handoff_refusal)?;
        if epoch != generation || &scope != expected || !valid_operation(operation) || !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        let digest = scope_digest(scope.account().as_str(), scope.installation().as_str());
        set_secret(&mut state, &operation_key(&digest, operation, "settlement"), credential.expose_secret()).map_err(|_| handoff_refusal())?;
        if !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        Ok(())
    }

    pub fn bind_scope(&self, scope: &AuthenticatedHostScope) -> Result<(), CredentialError> {
        if !scope.is_provable() {
            return Err(unavailable());
        }
        let account = scope.account().as_str();
        let installation = scope.installation().as_str();
        let binding = scope.session_binding().as_str();
        if !safe_token(account, MAX_ACCOUNT_BYTES)
            || !safe_token(installation, MAX_IDENTIFIER_BYTES)
            || !safe_token(binding, MAX_SESSION_BINDING_BYTES)
        {
            return Err(unavailable());
        }
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if state.locked {
            return Err(unavailable());
        }
        let persisted_binding = state.store.get(SESSION_BINDING_KEY).map_err(|_| unavailable())?;
        if persisted_binding.as_deref().is_some_and(|persisted| persisted != binding) {
            return Err(unavailable());
        }
        if persisted_binding.is_none()
            && state.store.get(LOGIN_COMMIT_KEY).map_err(|_| unavailable())?.is_some_and(|marker| marker.starts_with("intcad-login/1/"))
        {
            // Only explicit login can replace a pre-binding activation.
            return Err(unavailable());
        }
        let persisted_account = state.store.get(ACCOUNT_KEY).map_err(|_| unavailable())?;
        let same_bound = state.account.as_deref() == Some(account);
        let same_persisted = persisted_account.as_deref() == Some(account);
        if persisted_binding.is_some() && !same_persisted {
            return Err(unavailable());
        }
        if !(same_bound && same_persisted) {
            // A missing bound account is a restart when the persisted label still matches; that
            // adopt path must not delete the settlement credentials needed for recovery.
            if !(state.account.is_none() && same_persisted) {
                clear_authority(&mut state)?;
            }
            state.account = Some(account.to_owned());
            if !same_persisted && let Err(error) = state.store.set(ACCOUNT_KEY, account) {
                return Err(store_failure(&mut state, error));
            }
        }
        if state.installation.as_deref() != Some(installation) {
            set_installation(&mut state, installation)?;
        }
        if persisted_binding.is_none() {
            write_binding(&mut state, SESSION_BINDING_KEY, binding)?;
        }
        Ok(())
    }

    /// Drop the old account's authority before writing the new account label. A failed delete
    /// locks the whole session rather than leaving old authority usable.
    pub fn switch_account(&self, account: &str) -> Result<(), CredentialError> {
        if !safe_token(account, MAX_ACCOUNT_BYTES) {
            return Err(unavailable());
        }
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if state.locked {
            return Err(unavailable());
        }
        if state.account.as_deref() == Some(account) {
            return Ok(());
        }
        self.epoch.fetch_add(1, Ordering::SeqCst);
        // A switch replaces all old authority. Persist the same sign-out tombstone first so a
        // failed delete cannot leave the old bearer restorable by a later process.
        mark_logout(&mut state)?;
        clear_authority(&mut state)?;
        state.account = Some(account.to_owned());
        if let Err(error) = state.store.set(ACCOUNT_KEY, account) {
            return Err(store_failure(&mut state, error));
        }
        Ok(())
    }

    /// Write the durable tombstone without deleting credentials. Desktop sign-out instead
    /// writes it as part of background cleanup; accepting the request does not write it.
    pub fn mark_logout_pending(&self) -> Result<(), CredentialError> {
        let mut state = self.lock()?;
        mark_logout(&mut state)
    }

    /// Hold login replacement out while attempting both logout fences.
    pub(crate) fn fence_logout_with<T>(
        &self,
        identity_fence: impl FnOnce() -> T,
    ) -> Result<(T, Result<CredentialLogoutFence, CredentialError>), CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        let identity = identity_fence();
        let product = (|| {
            let mut id = [0; 16];
            rustls::crypto::ring::default_provider().secure_random.fill(&mut id).map_err(|_| unavailable())?;
            let marker = format!("sign_out/{:032x}", u128::from_le_bytes(id));
            state.store.set(LOGOUT_KEY, &marker).map_err(|error| store_failure(&mut state, error))?;
            // Even if metadata cannot be read, peers must see the durable logout.
            // Leave the marker in place and issue no cleanup fence until a retry.
            let commit = state.store.get(LOGIN_COMMIT_KEY)?;
            let binding = state.store.get(SESSION_BINDING_KEY)?;
            Ok(CredentialLogoutFence { owner: Arc::downgrade(&self.inner), epoch: self.authority_generation(), commit, binding, marker })
        })();
        Ok((identity, product))
    }

    pub(crate) fn sign_out_fenced_with(
        &self,
        fence: CredentialLogoutFence,
        after_product_delete: impl FnOnce() -> Result<(), CredentialError>,
    ) -> Result<(), CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if !fence.owner.ptr_eq(&Arc::downgrade(&self.inner))
            || self.authority_generation() != fence.epoch
            || state.store.get(LOGOUT_KEY)?.as_deref() != Some(&fence.marker)
            || state.store.get(LOGIN_COMMIT_KEY)? != fence.commit
            || state.store.get(SESSION_BINDING_KEY)? != fence.binding
        {
            return Err(attempt_superseded());
        }
        delete_login_credentials(&mut state)?;
        after_product_delete()?;
        state.store.delete(LOGOUT_KEY).map_err(|_| unavailable())
    }

    /// Mark a durable sign-out before deleting anything. The marker is intentionally written
    /// first: if a delete fails, the next process sees it and refuses to restore the old bearer.
    /// A non-persistent headless session has no cross-process bearer to suppress, so its marker
    /// write is allowed to fail with `NoPersistentCredential` while it still clears memory.
    pub fn sign_out(&self) -> Result<(), CredentialError> {
        self.revoke_in_process();
        let result = self.clear_with_tombstone();
        if result.is_ok() {
            self.end_revocation();
        }
        result
    }

    /// The host worker variant: keep the in-process barrier set after a successful delete. The
    /// host clears it only after confirming this cleanup belongs to the latest revocation
    /// generation.
    pub fn sign_out_keeping_revocation(&self) -> Result<(), CredentialError> {
        self.revoke_in_process();
        self.clear_with_tombstone()
    }

    fn clear_with_tombstone(&self) -> Result<(), CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        mark_logout(&mut state)?;
        clear_authority(&mut state)
    }

    /// Whether a previous sign-out marker is present. `Err` means safety cannot be confirmed and
    /// callers must fail closed.
    pub fn logout_pending(&self) -> Result<bool, CredentialError> {
        let state = self.lock()?;
        match state.store.get(LOGOUT_KEY) {
            Ok(Some(_)) => Ok(true),
            Ok(None) => Ok(false),
            Err(_) => Err(unavailable()),
        }
    }

    /// The WorkOS provider account, if a provider login completed. This is not an Intcad account.
    pub fn provider_account(&self) -> Option<String> {
        self.inner.lock().ok().filter(|state| !state.locked).and_then(|state| state.provider_account.clone())
    }

    /// Whether a trusted product exchange has activated an Intcad product session.
    pub fn product_session_active(&self) -> bool {
        WireCredentials::product_session(self).is_some()
    }

    /// Persist a completed WorkOS provider login. Old authority (product and provider) is deleted
    /// first; this never activates an Intcad product session and never persists a refresh token.
    pub fn complete_provider_login(&self, provider_account: &str, access_token: &str) -> Result<ProviderLogin, CredentialError> {
        if !safe_token(provider_account, MAX_ACCOUNT_BYTES) || !valid_stored_secret(access_token) {
            return Err(unavailable());
        }
        // A sign-out or account switch advances the epoch and sets the barrier before any store
        // IO. A worker that reaches completion afterwards must not reconstruct provider authority
        // that the cleanup just removed. Check before the lock and again while holding it.
        let epoch = self.epoch.load(Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            return Err(unavailable());
        }
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if !self.epoch_unchanged(epoch) || state.locked {
            return Err(unavailable());
        }
        clear_authority(&mut state)?;
        let result = write_provider_login(&mut state, provider_account, access_token);
        if result.is_err() {
            let _ = clear_authority(&mut state);
        }
        result?;
        Ok(ProviderLogin { provider_account_id: provider_account.to_owned() })
    }

    /// Persist a provider login together with the product session a trusted exchange derived from
    /// it. This is the explicit flow for a live device-code login: verification happens off-thread
    /// before any credential is written, so a canceled or obsolete attempt leaves the store as it
    /// was. The caller must have verified the provider session with the configured product origin;
    /// this method does not exchange, choose an origin or add execution authority.
    /// Stage, then promote a verified provider/product login. `generation` is the caller's
    /// attempt id and `current` reports whether that attempt still owns the sign-in. Every value
    /// is written before the single commit marker; readers ignore all of them until that marker
    /// is present. Once the old commit is revoked, a crash, cancellation before the new marker,
    /// or failure staging the new session cannot leave a restorable half-session. A new verified
    /// attempt may retry after failure; it must start by revoking the old commit again. The caller
    /// must hold its promotion lock so cancel/sign-out cannot change the generation during writes.
    pub fn persist_verified_login(
        &self,
        provider: &ProviderSession,
        product: &ProductSession,
        generation: u64,
        current: &dyn Fn() -> bool,
    ) -> Result<ProductLogin, CredentialError> {
        self.persist_verified_login_with_installation(provider, product, None, generation, current)
    }

    /// Publish the reviewed installation pair before exposing the new login's commit marker.
    pub fn persist_verified_login_with_installation(
        &self,
        provider: &ProviderSession,
        product: &ProductSession,
        installation: Option<crate::http::InstallationBootstrap>,
        generation: u64,
        current: &dyn Fn() -> bool,
    ) -> Result<ProductLogin, CredentialError> {
        let staged = self.stage_verified_login_with_installation(provider, product, installation, generation, current)?;
        let result = self.commit_staged_login(&staged, current);
        if result.is_err() {
            let _ = self.abort_staged_login(staged);
        }
        result
    }

    pub fn stage_verified_login_with_installation(
        &self,
        provider: &ProviderSession,
        product: &ProductSession,
        installation: Option<crate::http::InstallationBootstrap>,
        generation: u64,
        current: &dyn Fn() -> bool,
    ) -> Result<StagedLogin, CredentialError> {
        if !safe_token(&provider.account_id, MAX_ACCOUNT_BYTES) || !valid_stored_secret(provider.access_token.expose_secret()) {
            return Err(unavailable());
        }
        let account = product.account_id().to_owned();
        if !safe_token(&account, MAX_ACCOUNT_BYTES) || !valid_stored_secret(product.product_session().expose_secret()) {
            return Err(unavailable());
        }
        if let Some(expires_at) = product.expires_at_unix_seconds() {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or(0);
            if expires_at <= now {
                return Err(unavailable());
            }
        }

        let installation = match installation {
            Some(installation) => {
                let id = installation.installation_id().to_owned();
                let credential = installation.into_credential();
                if !safe_token(&id, MAX_IDENTIFIER_BYTES) || !valid_stored_secret(credential.expose_secret()) {
                    return Err(unavailable());
                }
                Some((id, credential))
            }
            None => None,
        };
        let generation = u128::from(generation);
        // Attempt counters are local to a session. Independent hosts can stage
        // the same account with the same counter, so mint a fresh owner token.
        let mut nonce = [0u8; 16];
        rustls::crypto::ring::default_provider().secure_random.fill(&mut nonce).map_err(|_| unavailable())?;
        let binding = session_binding_digest(
            &account,
            installation.as_ref().map_or("", |(id, _)| id.as_str()),
            provider.access_token.expose_secret(),
            u128::from_le_bytes(nonce),
        );
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if !current() {
            return Err(attempt_superseded());
        }
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        state.locked = true;
        let result = (|| {
            clear_authority_inner(&mut state)?;
            stage_provider(&mut state, &provider.account_id, provider.access_token.expose_secret())?;
            stage_product(&mut state, &account, product.product_session().expose_secret())?;
            write_binding(&mut state, LOGIN_STAGE_BINDING_KEY, &binding)?;
            write_provider_login(&mut state, &provider.account_id, provider.access_token.expose_secret())?;
            write_product_login(&mut state, &account, product.product_session().expose_secret())?;
            if let Some((id, credential)) = installation {
                // The bootstrap decoder checked this opaque value. Write it under this
                // transaction's lock; the ordinary handoff rejects all writes while locked.
                state.store.set(INSTALLATION_CREDENTIAL_KEY, credential.expose_secret()).map_err(|error| store_failure(&mut state, error))?;
                state.store.set(INSTALLATION_ID_KEY, &id).map_err(|error| store_failure(&mut state, error))?;
                state.installation = Some(id);
            }
            write_binding(&mut state, SESSION_BINDING_KEY, &binding)?;
            if !current() {
                return Err(attempt_superseded());
            }
            Ok(())
        })();
        match result {
            Ok(()) => Ok(StagedLogin { account, binding, generation, epoch, owner: Arc::downgrade(&self.inner) }),
            Err(error) => {
                // This process stays closed even if the initial revocation write itself failed.
                state.locked = true;
                state.refused.store(true, Ordering::SeqCst);
                Err(error)
            }
        }
    }

    fn check_staged(&self, state: &SessionState, staged: &StagedLogin, aborting: bool) -> Result<(), CredentialError> {
        let marker = state.store.get(LOGIN_COMMIT_KEY)?;
        let ambiguous_commit = aborting && marker.as_deref() == Some(&format!("{LOGIN_COMMIT_DONE}/{}/{}", staged.generation, staged.account));
        if !staged.owner.ptr_eq(&Arc::downgrade(&self.inner))
            || staged.epoch != self.authority_generation()
            || !state.locked
            || (marker.as_deref() != Some(LOGIN_COMMIT_REVOKED) && !ambiguous_commit)
            || state.store.get(LOGIN_STAGE_BINDING_KEY)?.as_deref() != Some(&staged.binding)
        {
            return Err(attempt_superseded());
        }
        Ok(())
    }

    pub fn commit_staged_login(&self, staged: &StagedLogin, current: &dyn Fn() -> bool) -> Result<ProductLogin, CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        self.check_staged(&state, staged, false)?;
        if !current() || self.is_revoked() {
            return Err(attempt_superseded());
        }
        commit_marker(&mut state, &staged.account, staged.generation)?;
        // Cleanup here is best-effort: a crash or failed delete after commit does
        // not invalidate a fully committed login.
        discard_stage(&mut state);
        state.locked = false;
        state.refused.store(false, Ordering::SeqCst);
        Ok(ProductLogin { account_id: staged.account.clone() })
    }

    pub fn abort_staged_login(&self, staged: StagedLogin) -> Result<(), CredentialError> {
        self.abort_staged_login_with(staged, || Ok(()))
    }

    pub(crate) fn abort_staged_login_with(
        &self,
        staged: StagedLogin,
        after_abort: impl FnOnce() -> Result<(), CredentialError>,
    ) -> Result<(), CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        self.check_staged(&state, &staged, true)?;
        let result = (|| {
            mark_logout(&mut state)?;
            delete_login_credentials(&mut state)?;
            after_abort()?;
            state.store.delete(LOGOUT_KEY).map_err(|_| unavailable())
        })();
        if result.is_err() {
            self.revoke_in_process();
        }
        result
    }

    /// Confirm that the same staged login still owns the credential store.
    pub fn staged_login_is_current(&self, staged: &StagedLogin) -> bool {
        (|| {
            let _write = lock_product_authority_write()?;
            let state = self.lock()?;
            self.check_staged(&state, staged, false)
        })()
        .is_ok()
    }

    /// Detect a crash between credential staging and final commit. Residual stage
    /// keys after a successful commit need not retire the valid login.
    pub fn interrupted_login(&self) -> Result<bool, CredentialError> {
        let state = self.lock()?;
        Ok(state.store.get(LOGIN_STAGE_BINDING_KEY)?.is_some()
            && !state.store.get(LOGIN_COMMIT_KEY)?.is_some_and(|marker| marker.starts_with(&format!("{LOGIN_COMMIT_DONE}/"))))
    }

    /// Activate an Intcad product session only from a typed, trusted exchange result. The provider
    /// token is input to the exchange, never the product bearer. Without a documented exchange the
    /// default [`BlockedProductExchange`] leaves product login inactive.
    ///
    /// This is the older test/composition seam: it writes the same durable commit marker but has
    /// no desktop attempt generation or promotion gate. The shipped desktop uses
    /// [`Self::persist_verified_login`]; future production callers must use that staged path.
    pub fn activate_product_session(&self, exchange: &dyn ProductSessionExchange) -> Result<ProductLogin, CredentialError> {
        let epoch = self.epoch.load(Ordering::SeqCst);
        if self.revoked.load(Ordering::SeqCst) {
            return Err(unavailable());
        }
        let provider = {
            let state = self.inner.lock().map_err(|_| unavailable())?;
            if !self.epoch_unchanged(epoch) || !authority_usable(&state) {
                return Err(unavailable());
            }
            read_provider_session(&state).ok_or_else(provider_required)?
        };
        let product = exchange.exchange(&provider).map_err(product_exchange_error)?;
        let account = product.account_id().to_owned();
        if !safe_token(&account, MAX_ACCOUNT_BYTES) || !valid_stored_secret(product.product_session().expose_secret()) {
            return Err(unavailable());
        }
        if let Some(expires_at) = product.expires_at_unix_seconds() {
            let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|elapsed| elapsed.as_secs()).unwrap_or(0);
            if expires_at <= now {
                return Err(unavailable());
            }
        }

        let mut nonce = [0; 16];
        rustls::crypto::ring::default_provider().secure_random.fill(&mut nonce).map_err(|_| unavailable())?;
        let attempt = u128::from_be_bytes(nonce);
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        // The exchange can run for a whole network round trip. A sign-out or account switch that
        // happened meanwhile must win: the barrier is checked before the provider recheck so no
        // product credential is written for a session that is being retired.
        if !self.epoch_unchanged(epoch) || !authority_usable(&state) {
            return Err(unavailable());
        }
        let current = read_provider_session(&state).ok_or_else(provider_required)?;
        if current.account_id != provider.account_id || current.access_token != provider.access_token {
            // A provider re-login or logout raced the exchange; fail closed and write nothing.
            return Err(unavailable());
        }
        self.epoch.fetch_add(1, Ordering::SeqCst);
        // The legacy seam has no caller generation or bootstrap pair. Mint a fresh attempt
        // even if the exact same provider and product credentials are reused after restart.
        let binding = session_binding_digest(&account, "", provider.access_token.expose_secret(), attempt);
        state.locked = true;
        let result = (|| {
            clear_product_authority_inner(&mut state)?;
            stage_product(&mut state, &account, product.product_session().expose_secret())?;
            write_binding(&mut state, LOGIN_STAGE_BINDING_KEY, &binding)?;
            write_product_login(&mut state, &account, product.product_session().expose_secret())?;
            write_binding(&mut state, SESSION_BINDING_KEY, &binding)?;
            commit_marker(&mut state, &account, attempt)?;
            discard_stage(&mut state);
            Ok(())
        })();
        match result {
            Ok(()) => {
                state.locked = false;
                state.refused.store(false, Ordering::SeqCst);
                Ok(ProductLogin { account_id: account })
            }
            Err(error) => {
                state.locked = true;
                state.refused.store(true, Ordering::SeqCst);
                Err(error)
            }
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, SessionState>, CredentialError> {
        self.inner.lock().map_err(|_| unavailable())
    }
}

impl fmt::Debug for CredentialSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (account, installation, provider_account, locked) = match self.inner.lock() {
            Ok(state) => (state.account.clone(), state.installation.clone(), state.provider_account.clone(), state.locked),
            Err(_) => (None, None, None, true),
        };
        formatter
            .debug_struct("CredentialSession")
            .field("account", &account)
            .field("installation", &installation)
            .field("provider_account", &provider_account)
            .field("locked", &locked)
            .field("credentials", &"<redacted>")
            .finish()
    }
}

impl fmt::Display for CredentialSession {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("CredentialSession(<redacted>)")
    }
}

fn write_provider_login(state: &mut SessionState, account: &str, access_token: &str) -> Result<(), CredentialError> {
    if let Err(error) = state.store.set(PROVIDER_ACCOUNT_KEY, account) {
        return Err(store_failure(state, error));
    }
    if let Err(error) = state.store.set(PROVIDER_ACCESS_TOKEN_KEY, access_token) {
        return Err(store_failure(state, error));
    }
    state.provider_account = Some(account.to_owned());
    Ok(())
}

fn write_product_login(state: &mut SessionState, account: &str, product_session: &str) -> Result<(), CredentialError> {
    if let Err(error) = state.store.set(ACCOUNT_KEY, account) {
        return Err(store_failure(state, error));
    }
    if let Err(error) = state.store.set(PRODUCT_SESSION_KEY, product_session) {
        return Err(store_failure(state, error));
    }
    state.account = Some(account.to_owned());
    Ok(())
}

fn read_provider_session(state: &SessionState) -> Option<ProviderSession> {
    if state.locked {
        return None;
    }
    let account = state.store.get(PROVIDER_ACCOUNT_KEY).ok().flatten()?;
    let access_token = state.store.get(PROVIDER_ACCESS_TOKEN_KEY).ok().flatten()?;
    if !safe_token(&account, MAX_ACCOUNT_BYTES) || access_token.is_empty() || has_control(&access_token) {
        return None;
    }
    // Stored provider logins have no refresh key; the legacy constructor restores without one.
    Some(ProviderSession::from_authorized(account, Secret::new(access_token)))
}

fn provider_required() -> CredentialError {
    CredentialError { code: CredentialErrorCode::Unavailable, message: "a provider sign-in is required".into() }
}

fn attempt_superseded() -> CredentialError {
    CredentialError { code: CredentialErrorCode::Unavailable, message: "the sign-in attempt is no longer current".into() }
}

fn product_exchange_error(error: ProductExchangeError) -> CredentialError {
    let message = match error {
        ProductExchangeError::NotConfigured => "no documented product-session exchange is configured",
        ProductExchangeError::Rejected => "the product-session exchange was rejected",
        ProductExchangeError::VersionUnsupported => "the client version is not supported",
        ProductExchangeError::Unavailable => "the product-session exchange is unavailable",
    };
    CredentialError { code: CredentialErrorCode::Unavailable, message: message.into() }
}

/// Delete every credential and scope label, in authority order. A failed clear locks the
/// session; successful cleanup preserves any pre-existing failure lock.
fn clear_authority(state: &mut SessionState) -> Result<(), CredentialError> {
    let was_locked = state.locked;
    state.locked = true;
    let result = clear_authority_inner(state);
    if result.is_ok() {
        state.locked = was_locked;
    } else {
        state.refused.store(true, Ordering::SeqCst);
    }
    result
}

/// Persist the sign-out intent before any delete. An unavailable persistent store locks the
/// session; no cross-process suppression can be claimed in that state.
fn mark_logout(state: &mut SessionState) -> Result<(), CredentialError> {
    match state.store.set(LOGOUT_KEY, "sign_out") {
        Ok(()) => Ok(()),
        Err(error) if error.code == CredentialErrorCode::NoPersistentCredential => Ok(()),
        Err(error) => Err(store_failure(state, error)),
    }
}

fn logout_tombstone(state: &SessionState) -> Option<bool> {
    match state.store.get(LOGOUT_KEY) {
        Ok(Some(_)) => Some(true),
        Ok(None) => Some(false),
        Err(_) => None,
    }
}

/// The account an activation commit proves, when the marker, account label, product secret and
/// logout state are all present and consistent. No staged key is ever read here.
fn committed_account(state: &SessionState) -> Option<String> {
    if state.locked {
        return None;
    }
    let marker = state.store.get(LOGIN_COMMIT_KEY).ok().flatten()?;
    let rest = marker.strip_prefix(LOGIN_COMMIT_DONE)?.strip_prefix('/')?;
    let (generation, account) = rest.split_once('/')?;
    if !generation.bytes().all(|byte| byte.is_ascii_digit()) || !safe_token(account, MAX_ACCOUNT_BYTES) {
        return None;
    }
    let persisted = state.store.get(ACCOUNT_KEY).ok().flatten()?;
    if persisted != account {
        return None;
    }
    read_secret(state, PRODUCT_SESSION_KEY)?;
    read_session_binding(state)?;
    Some(account.to_owned())
}

fn activation_committed(state: &SessionState) -> bool {
    authority_usable(state) && committed_account(state).is_some()
}

/// The durable linearization point: this single-key write makes all staged/authoritative values
/// readable at once. Callers write every value before it and never read them before it.
fn commit_marker(state: &mut SessionState, account: &str, generation: u128) -> Result<(), CredentialError> {
    state.store.set(LOGIN_COMMIT_KEY, &format!("{LOGIN_COMMIT_DONE}/{generation}/{account}")).map_err(|error| store_failure(state, error))
}

fn stage_provider(state: &mut SessionState, account: &str, access_token: &str) -> Result<(), CredentialError> {
    if let Err(error) = state.store.set(LOGIN_STAGE_PROVIDER_ACCOUNT_KEY, account) {
        return Err(store_failure(state, error));
    }
    if let Err(error) = state.store.set(LOGIN_STAGE_PROVIDER_TOKEN_KEY, access_token) {
        return Err(store_failure(state, error));
    }
    Ok(())
}

fn stage_product(state: &mut SessionState, account: &str, product_session: &str) -> Result<(), CredentialError> {
    if let Err(error) = state.store.set(LOGIN_STAGE_ACCOUNT_KEY, account) {
        return Err(store_failure(state, error));
    }
    if let Err(error) = state.store.set(LOGIN_STAGE_PRODUCT_KEY, product_session) {
        return Err(store_failure(state, error));
    }
    Ok(())
}

const LOGIN_STAGE_KEYS: [&str; 5] =
    [LOGIN_STAGE_ACCOUNT_KEY, LOGIN_STAGE_BINDING_KEY, LOGIN_STAGE_PRODUCT_KEY, LOGIN_STAGE_PROVIDER_ACCOUNT_KEY, LOGIN_STAGE_PROVIDER_TOKEN_KEY];

fn discard_stage(state: &mut SessionState) {
    for key in LOGIN_STAGE_KEYS {
        let _ = state.store.delete(key);
    }
}

fn authority_usable(state: &SessionState) -> bool {
    !state.locked && logout_tombstone(state) == Some(false)
}

fn clear_product_authority_inner(state: &mut SessionState) -> Result<(), CredentialError> {
    // Revoke the commit first: a crash during the deletes leaves every product reader refusing
    // the old values, rather than restoring a half-cleared session. The product bearer is the
    // first delete so the highest-authority credential is gone before anything else.
    if let Err(error) = state.store.set(LOGIN_COMMIT_KEY, LOGIN_COMMIT_REVOKED) {
        return Err(store_failure(state, error));
    }
    // Wiping must not be blocked by a torn or unreadable index; store delete failures are
    // collected and retried by a later wipe. One lenient enumeration drives both key collection
    // and index deletion; never trust the collected values for authority.
    let cleanup = enumerate_index_for_cleanup(state);
    let mut failed = false;
    for key in [PRODUCT_SESSION_KEY, SESSION_BINDING_KEY, REFRESH_TOKEN_KEY, INSTALLATION_CREDENTIAL_KEY] {
        delete_for_cleanup(state, key, &mut failed);
    }
    for key in LOGIN_STAGE_KEYS {
        delete_for_cleanup(state, key, &mut failed);
    }
    // Keys that can no longer be named stay unreachable: the commit is revoked and the product
    // session, session binding, account label, installation id and installation credential are
    // deleted here, so no scope read can resolve a scope digest and a fresh sign-in obtains a
    // new installation identity.
    let mut tracked = state.index.clone();
    tracked.extend(cleanup.named_keys.iter().cloned());
    let mut credential_failed = false;
    for key in tracked {
        delete_for_cleanup(state, &key, &mut credential_failed);
    }
    failed |= credential_failed;
    for key in [INSTALLATION_ID_KEY, ACCOUNT_KEY] {
        delete_for_cleanup(state, key, &mut failed);
    }
    // Keep index storage that still names a failed credential, and keep/rewrite a head covering
    // any surviving chunk, so the next wipe can find and retry both after a restart.
    delete_index_storage_cleanup(state, &cleanup, credential_failed, &mut failed);
    if failed {
        return Err(unavailable());
    }
    state.index.clear();
    state.index_order.clear();
    state.index_stored_chunks = 0;
    state.index_stored_text.clear();
    state.account = None;
    state.installation = None;
    Ok(())
}

fn clear_authority_inner(state: &mut SessionState) -> Result<(), CredentialError> {
    delete_login_credentials(state)?;
    // The previous provider and product authority must both be gone before clearing recovery.
    state.store.delete(LOGOUT_KEY).map_err(|_| unavailable())?;
    Ok(())
}

fn delete_login_credentials(state: &mut SessionState) -> Result<(), CredentialError> {
    let mut failed = clear_product_authority_inner(state).is_err();
    for key in [PROVIDER_ACCESS_TOKEN_KEY, PROVIDER_ACCOUNT_KEY] {
        delete_for_cleanup(state, key, &mut failed);
    }
    if failed {
        return Err(unavailable());
    }
    state.provider_account = None;
    Ok(())
}

fn set_installation(state: &mut SessionState, installation: &str) -> Result<(), CredentialError> {
    if state.locked {
        return Err(unavailable());
    }
    let persisted = state.store.get(INSTALLATION_ID_KEY).map_err(|_| unavailable())?;
    let previous = state.installation.clone();
    match previous.as_deref() {
        Some(current) if current == installation => {
            if persisted.as_deref() != Some(installation) {
                state.installation = Some(installation.to_owned());
                if let Err(error) = state.store.set(INSTALLATION_ID_KEY, installation) {
                    return Err(store_failure(state, error));
                }
            }
            return Ok(());
        }
        Some(current) => {
            if let Err(error) = state.store.delete(INSTALLATION_CREDENTIAL_KEY) {
                return Err(store_failure(state, error));
            }
            clear_dynamic_scope(state, current)?;
        }
        None => {
            if persisted.as_deref() != Some(installation) {
                if let Err(error) = state.store.delete(INSTALLATION_CREDENTIAL_KEY) {
                    return Err(store_failure(state, error));
                }
                clear_dynamic_prefix(state, "scope/")?;
            }
        }
    }
    state.installation = Some(installation.to_owned());
    if persisted.as_deref() != Some(installation)
        && let Err(error) = state.store.set(INSTALLATION_ID_KEY, installation)
    {
        return Err(store_failure(state, error));
    }
    Ok(())
}

fn clear_dynamic_scope(state: &mut SessionState, previous_installation: &str) -> Result<(), CredentialError> {
    let Some(account) = state.account.clone() else {
        return clear_dynamic_prefix(state, "scope/");
    };
    let prefix = format!("scope/{}/", scope_digest(&account, previous_installation));
    clear_dynamic_prefix(state, &prefix)
}

fn clear_dynamic_prefix(state: &mut SessionState, prefix: &str) -> Result<(), CredentialError> {
    let tracked = load_index(state)?;
    let mut removed = false;
    for key in tracked {
        if key.starts_with(prefix) {
            if let Err(error) = state.store.delete(&key) {
                return Err(store_failure(state, error));
            }
            state.index.remove(&key);
            removed = true;
        }
    }
    if removed {
        write_index(state)?;
    }
    Ok(())
}

fn record_index_key(order: &mut Vec<String>, seen: &mut BTreeSet<String>, key: &str) {
    if seen.insert(key.to_owned()) {
        order.push(key.to_owned());
    }
}

fn load_index(state: &mut SessionState) -> Result<BTreeSet<String>, CredentialError> {
    let legacy = state.store.get(INDEX_KEY).map_err(|_| unavailable())?;
    let head = state.store.get(INDEX_HEAD_KEY).map_err(|_| unavailable())?;
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    let mut stored_chunks = 0usize;
    let mut stored_text = Vec::new();
    if let Some(raw) = head {
        let (count, digest) = parse_index_head(&raw)?;
        stored_chunks = count;
        let mut chunks = Vec::with_capacity(count);
        for index in 0..count {
            let chunk = state.store.get(&index_chunk_key(index)).map_err(|_| unavailable())?.ok_or_else(unavailable)?;
            if chunk.is_empty() || chunk.len() > MAX_INDEX_CHUNK_BYTES || has_control(&chunk) || !chunk.is_ascii() {
                return Err(unavailable());
            }
            chunks.push(chunk);
        }
        let joined = chunks.join(INDEX_SEPARATOR);
        if joined.len() > MAX_INDEX_BYTES || hex_sha256(&joined) != digest {
            return Err(unavailable());
        }
        for key in joined.split(INDEX_SEPARATOR) {
            if !valid_stored_key(key) || !seen.insert(key.to_owned()) {
                return Err(unavailable());
            }
            order.push(key.to_owned());
        }
        stored_text = chunks;
    }
    if let Some(raw) = legacy {
        // Legacy values stay capped at MAX_LEGACY_INDEX_BYTES (64 KiB) and may contain duplicates;
        // they are deduplicated here and rewritten clean in the new form.
        for key in parse_legacy_index(&raw)? {
            record_index_key(&mut order, &mut seen, &key);
        }
    }
    let mut keys = state.index.clone();
    keys.extend(order.iter().cloned());
    if keys.len() > MAX_TRACKED_KEYS {
        return Err(unavailable());
    }
    // Keep cached keys so the next index write does not silently forget a credential left by an
    // earlier process; the stored order is what append-only writes extend.
    state.index = keys.clone();
    state.index_order = order;
    state.index_stored_chunks = stored_chunks;
    state.index_stored_text = stored_text;
    Ok(keys)
}

fn valid_stored_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_BYTES
        && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_' | b'-'))
        && (key.starts_with("scope/") || key.starts_with("auth/") || key.starts_with("install/") || key.starts_with("account/"))
}

fn index_chunk_key(index: usize) -> String {
    format!("{INDEX_CHUNK_PREFIX}{index}")
}

fn parse_index_head(raw: &str) -> Result<(usize, String), CredentialError> {
    let rest = raw.strip_prefix(INDEX_HEAD_PREFIX).ok_or_else(unavailable)?;
    let (count, digest) = rest.split_once('/').ok_or_else(unavailable)?;
    if count.is_empty()
        || !count.bytes().all(|byte| byte.is_ascii_digit())
        || (count.len() > 1 && count.starts_with('0'))
        || digest.len() != 64
        || !digest.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(unavailable());
    }
    let count: usize = count.parse().map_err(|_| unavailable())?;
    if count == 0 || count > MAX_INDEX_CHUNKS {
        return Err(unavailable());
    }
    Ok((count, digest.to_owned()))
}

fn parse_legacy_index(raw: &str) -> Result<Vec<String>, CredentialError> {
    // Legacy reads stay capped at 64 KiB (MAX_LEGACY_INDEX_BYTES).
    if raw.len() > MAX_LEGACY_INDEX_BYTES {
        return Err(unavailable());
    }
    let mut keys = Vec::new();
    for line in raw.split('\n').filter(|line| !line.is_empty()) {
        if !valid_stored_key(line) {
            return Err(unavailable());
        }
        keys.push(line.to_owned());
    }
    Ok(keys)
}

fn hex_sha256(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn split_index_chunks(keys: &[String]) -> Result<Vec<String>, CredentialError> {
    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for key in keys {
        if !valid_stored_key(key) {
            return Err(unavailable());
        }
        let extra = key.len() + usize::from(!current.is_empty());
        if !current.is_empty() && current.len() + extra > MAX_INDEX_CHUNK_BYTES {
            chunks.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push_str(INDEX_SEPARATOR);
        }
        current.push_str(key);
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    if chunks.len() > MAX_INDEX_CHUNKS {
        return Err(unavailable());
    }
    Ok(chunks)
}

fn remember_key(state: &mut SessionState, key: &str) -> Result<(), CredentialError> {
    if !valid_stored_key(key) || key.len() > MAX_KEY_BYTES {
        return Err(unavailable());
    }
    if !load_index(state)?.contains(key) {
        state.index.insert(key.to_owned());
        if state.index.len() > MAX_TRACKED_KEYS {
            state.index.remove(key);
            return Err(unavailable());
        }
        if let Err(error) = write_index(state) {
            state.index.remove(key);
            return Err(error);
        }
    }
    Ok(())
}

fn write_index(state: &mut SessionState) -> Result<(), CredentialError> {
    let old_order = state.index_order.clone();
    let mut new_order = Vec::new();
    let mut seen = BTreeSet::new();
    for key in &old_order {
        if state.index.contains(key) && seen.insert(key.clone()) {
            new_order.push(key.clone());
        }
    }
    for key in &state.index {
        if seen.insert(key.clone()) {
            new_order.push(key.clone());
        }
    }
    if new_order.is_empty() {
        // A live session whose index empties: no head is a valid empty index, so the head goes
        // first. A chunk that then fails to delete, or a stop between the two, leaves only a stray
        // chunk a later wipe removes; a head kept over missing chunks would instead make every
        // later read of this still signed-in session fail.
        let cleanup = enumerate_index_for_cleanup(state);
        let mut failed = false;
        delete_for_cleanup(state, INDEX_HEAD_KEY, &mut failed);
        if !failed {
            for slot in cleanup.present_slots.iter().rev() {
                delete_for_cleanup(state, &index_chunk_key(*slot), &mut failed);
            }
            delete_for_cleanup(state, INDEX_KEY, &mut failed);
        }
        if failed {
            return Err(store_failure(state, unavailable()));
        }
        state.index_order.clear();
        state.index_stored_chunks = 0;
        state.index_stored_text.clear();
        return Ok(());
    }
    let new_chunks = match split_index_chunks(&new_order) {
        Ok(chunks) => chunks,
        Err(error) => return Err(store_failure(state, error)),
    };
    let joined = new_chunks.join(INDEX_SEPARATOR);
    if joined.len() > MAX_INDEX_BYTES {
        return Err(store_failure(state, unavailable()));
    }
    let digest = hex_sha256(&joined);
    let old_count = state.index_stored_chunks;
    let legacy_present = match state.store.get(INDEX_KEY) {
        Ok(Some(_)) => true,
        Ok(None) => false,
        Err(error) => return Err(store_failure(state, error)),
    };
    let old_chunks = if legacy_present || old_count == 0 || state.index_stored_text.len() != old_count {
        Vec::new()
    } else {
        state.index_stored_text.clone()
    };
    let mut first_diff = 0usize;
    while first_diff < old_chunks.len() && first_diff < new_chunks.len() && old_chunks[first_diff] == new_chunks[first_diff] {
        first_diff += 1;
    }
    for (index, chunk) in new_chunks.iter().enumerate().skip(first_diff) {
        if let Err(error) = state.store.set(&index_chunk_key(index), chunk) {
            return Err(store_failure(state, error));
        }
    }
    // Delete stale tail chunks from the highest slot down so any stale chunks stay contiguous
    // above the committed count for the bounded cleanup probe.
    let mut index = old_count;
    while index > new_chunks.len() {
        index -= 1;
        if let Err(error) = state.store.delete(&index_chunk_key(index)) {
            return Err(store_failure(state, error));
        }
    }
    let head = format!("{INDEX_HEAD_PREFIX}{}/{}", new_chunks.len(), digest);
    if let Err(error) = state.store.set(INDEX_HEAD_KEY, &head) {
        return Err(store_failure(state, error));
    }
    if let Err(error) = state.store.delete(INDEX_KEY) {
        return Err(store_failure(state, error));
    }
    state.index_order = new_order;
    state.index_stored_chunks = new_chunks.len();
    state.index_stored_text = new_chunks;
    Ok(())
}

fn cleanup_keys_from_chunk(raw: &str) -> Vec<String> {
    if raw.is_empty() || raw.len() > MAX_INDEX_CHUNK_BYTES || has_control(raw) || !raw.is_ascii() {
        return Vec::new();
    }
    raw.split(INDEX_SEPARATOR).filter(|key| valid_stored_key(key)).map(str::to_owned).collect()
}

fn cleanup_keys_from_legacy(raw: &str) -> Vec<String> {
    // Legacy reads stay capped at 64 KiB (MAX_LEGACY_INDEX_BYTES); a larger value is unreadable
    // for naming but is still deleted as the legacy entry.
    if raw.len() > MAX_LEGACY_INDEX_BYTES {
        return Vec::new();
    }
    raw.split('\n').filter(|line| !line.is_empty() && valid_stored_key(line)).map(str::to_owned).collect()
}

struct IndexCleanup {
    present_slots: Vec<usize>,
    named_keys: BTreeSet<String>,
    committed: Option<usize>,
}

/// The single lenient enumeration used for cleanup. It scans committed slots from the head and
/// then probes `CLEANUP_ABSENT_SLOT_RUN` consecutive absent slots beyond the last known slot
/// (slot 0 when the head is absent or malformed), always bounded by `MAX_INDEX_CHUNKS`. A head
/// read error scans the whole bounded slot range so a failed chunk deletion cannot leave a
/// surviving chunk beyond the absent-slot run unreachable. Gaps inside the committed range are
/// passed, unreadable slots count as present, and only well-formed chunks and legacy values
/// contribute key names filtered by `valid_stored_key`.
fn enumerate_index_for_cleanup(state: &SessionState) -> IndexCleanup {
    let mut named_keys = BTreeSet::new();
    if let Ok(Some(raw)) = state.store.get(INDEX_KEY) {
        named_keys.extend(cleanup_keys_from_legacy(&raw));
    }
    let (committed, head_read_error) = match state.store.get(INDEX_HEAD_KEY) {
        Ok(Some(raw)) => (parse_index_head(&raw).ok().map(|(count, _)| count), false),
        Ok(None) => (None, false),
        Err(_) => (None, true),
    };
    let last_known = committed.map(|count| count.saturating_sub(1)).unwrap_or(0);
    let mut present_slots = Vec::new();
    let mut absent_run = 0usize;
    for index in 0..MAX_INDEX_CHUNKS {
        let key = index_chunk_key(index);
        match state.store.get(&key) {
            Ok(Some(raw)) => {
                present_slots.push(index);
                named_keys.extend(cleanup_keys_from_chunk(&raw));
                absent_run = 0;
            }
            Err(_) => {
                present_slots.push(index);
                absent_run = 0;
            }
            Ok(None) => {
                if !head_read_error && index > last_known {
                    absent_run += 1;
                    if absent_run >= CLEANUP_ABSENT_SLOT_RUN {
                        break;
                    }
                }
            }
        }
    }
    IndexCleanup { present_slots, named_keys, committed }
}

/// Delete one entry during a wipe without stopping the pass. Returns true only when the entry
/// still exists (or cannot be checked); missing entries are already gone.
fn delete_key_for_cleanup(state: &mut SessionState, key: &str) -> bool {
    if state.store.delete(key).is_ok() {
        return false;
    }
    !matches!(state.store.get(key), Ok(None))
}

fn delete_for_cleanup(state: &mut SessionState, key: &str, failed: &mut bool) {
    if delete_key_for_cleanup(state, key) {
        *failed = true;
    }
}

/// Leave a readable head whose count covers `highest_slot` so a later wipe scans through a
/// surviving sparse chunk even when the previous head was unreadable or absent. The digest is a
/// placeholder: strict reads stay fail-closed until the wipe retry completes.
fn ensure_head_covers_slot(state: &mut SessionState, cleanup: &IndexCleanup, highest_slot: usize, failed: &mut bool) {
    let needed = highest_slot.saturating_add(1);
    if cleanup.committed.is_some_and(|count| count >= needed) {
        return;
    }
    let head = format!("{INDEX_HEAD_PREFIX}{needed}/{}", "0".repeat(64));
    if state.store.set(INDEX_HEAD_KEY, &head).is_err() {
        *failed = true;
    }
}

/// Delete visited chunks from the highest slot down, deleting the head only after every visited
/// chunk was removed. If a chunk survives, keep or rewrite a head covering the highest surviving
/// slot so the next wipe can reach it; if `keep_for_retry` is set, preserve the index storage
/// that names credentials whose deletion failed.
fn delete_index_storage_cleanup(state: &mut SessionState, cleanup: &IndexCleanup, keep_for_retry: bool, failed: &mut bool) {
    if keep_for_retry {
        if let Some(&highest) = cleanup.present_slots.last() {
            ensure_head_covers_slot(state, cleanup, highest, failed);
        }
        return;
    }
    let mut surviving_slots = Vec::new();
    for slot in cleanup.present_slots.iter().rev() {
        if delete_key_for_cleanup(state, &index_chunk_key(*slot)) {
            *failed = true;
            surviving_slots.push(*slot);
        }
    }
    if surviving_slots.is_empty() {
        delete_for_cleanup(state, INDEX_HEAD_KEY, failed);
        delete_for_cleanup(state, INDEX_KEY, failed);
    } else {
        if let Some(&highest) = surviving_slots.iter().max() {
            ensure_head_covers_slot(state, cleanup, highest, failed);
        }
        delete_for_cleanup(state, INDEX_KEY, failed);
    }
}

fn set_secret(state: &mut SessionState, key: &str, secret: &str) -> Result<(), CredentialError> {
    if state.locked || !valid_stored_secret(secret) {
        return Err(unavailable());
    }
    remember_key(state, key)?;
    if let Err(error) = state.store.set(key, secret) {
        return Err(store_failure(state, error));
    }
    Ok(())
}

fn read_secret(state: &SessionState, key: &str) -> Option<Secret> {
    match state.store.get(key) {
        Ok(Some(value)) if !value.is_empty() && !has_control(&value) => Some(Secret::new(value)),
        _ => None,
    }
}

/// Adopt the account label a previous process persisted under the active product session. This
/// does not require an installation identity, so a restart can complete a missing first install.
fn adopt_persisted_account(state: &mut SessionState) -> Option<()> {
    state.account = Some(committed_account(state)?);
    Some(())
}

/// Best-effort removal of a first-install pair that a revocation raced. The caller returns a
/// refusal either way; a failed delete locks the session so no half-binding becomes readable.
fn remove_first_installation(state: &mut SessionState) {
    if state.store.delete(INSTALLATION_ID_KEY).is_err() {
        state.locked = true;
        state.refused.store(true, Ordering::SeqCst);
    }
    if state.store.delete(INSTALLATION_CREDENTIAL_KEY).is_err() {
        state.locked = true;
        state.refused.store(true, Ordering::SeqCst);
    }
    state.installation = None;
}

/// Adopt the account and installation labels a previous process persisted under the active
/// product session. This is a restart path only: nothing is written and a provider-only session
/// has no product secret, so it cannot synthesize a scope.
fn adopt_persisted_labels(state: &mut SessionState) -> Option<()> {
    let account = committed_account(state)?;
    let installation = state.store.get(INSTALLATION_ID_KEY).ok().flatten()?;
    if !safe_token(&installation, MAX_IDENTIFIER_BYTES) {
        return None;
    }
    state.account = Some(account);
    state.installation = Some(installation);
    Some(())
}

fn bound_scope(state: &SessionState) -> Option<(String, String, String)> {
    if !activation_committed(state) {
        return None;
    }
    let account = state.account.clone()?;
    let installation = state.installation.clone()?;
    if !safe_token(&account, MAX_ACCOUNT_BYTES) || !safe_token(&installation, MAX_IDENTIFIER_BYTES) {
        return None;
    }
    if state.store.get(ACCOUNT_KEY).ok().flatten().as_deref() != Some(account.as_str()) {
        return None;
    }
    if state.store.get(INSTALLATION_ID_KEY).ok().flatten().as_deref() != Some(installation.as_str()) {
        return None;
    }
    let digest = scope_digest(&account, &installation);
    Some((account, installation, digest))
}

fn current_scope(state: &mut SessionState) -> Option<AuthenticatedHostScope> {
    if state.account.is_none() || state.installation.is_none() {
        adopt_persisted_labels(state)?;
    }
    let (account, installation, _) = bound_scope(state)?;
    let binding = read_session_binding(state)?;
    Some(AuthenticatedHostScope::new(AccountId::new(account), InstallationId::new(installation), HostSessionBinding::new(binding)))
}

fn read_session_binding(state: &SessionState) -> Option<String> {
    state.store.get(SESSION_BINDING_KEY).ok().flatten().filter(|binding| safe_token(binding, MAX_SESSION_BINDING_BYTES))
}

fn write_binding(state: &mut SessionState, key: &str, binding: &str) -> Result<(), CredentialError> {
    if !safe_token(binding, MAX_SESSION_BINDING_BYTES) {
        return Err(unavailable());
    }
    state.store.set(key, binding).map_err(|error| store_failure(state, error))
}

fn session_binding_digest(account: &str, installation: &str, login_secret: &str, generation: u128) -> String {
    let mut hasher = Sha256::new();
    hasher.update(account.as_bytes());
    hasher.update([0]);
    hasher.update(installation.as_bytes());
    hasher.update([0]);
    hasher.update(login_secret.as_bytes());
    hasher.update([0]);
    hasher.update(generation.to_string().as_bytes());
    format!("{:x}", hasher.finalize())
}

fn scope_digest(account: &str, installation: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(account.as_bytes());
    hasher.update([0]);
    hasher.update(installation.as_bytes());
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn operation_key(digest: &str, operation: &OperationId, suffix: &str) -> String {
    format!("scope/{digest}/operation/{}/{suffix}", operation.as_str())
}

fn lease_key(digest: &str, authorization: &GrantId) -> String {
    format!("scope/{digest}/lease/{}/proof", authorization.as_str())
}

fn valid_operation(operation: &OperationId) -> bool {
    safe_token(operation.as_str(), 72)
}

impl WireCredentials for CredentialSession {
    fn product_session(&self) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        if !activation_committed(&state) {
            return None;
        }
        let account = state.account.as_deref()?;
        if !safe_token(account, MAX_ACCOUNT_BYTES) {
            return None;
        }
        if state.store.get(ACCOUNT_KEY).ok().flatten().as_deref() != Some(account) {
            return None;
        }
        let secret = read_secret(&state, PRODUCT_SESSION_KEY);
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }

    fn installation_bound(&self) -> bool {
        let Some((mut state, epoch)) = self.lock_if_authorized() else {
            return false;
        };
        if state.account.is_none() || state.installation.is_none() {
            let Some(()) = adopt_persisted_labels(&mut state) else {
                return false;
            };
        }
        let Some(installation) = state.installation.as_deref() else {
            return false;
        };
        let persisted = state.store.get(INSTALLATION_ID_KEY).ok().flatten();
        persisted.as_deref() == Some(installation) && self.epoch_unchanged(epoch)
    }

    fn installation_credential(&self) -> Option<Secret> {
        let (mut state, epoch) = self.lock_if_authorized()?;
        if state.account.is_none() || state.installation.is_none() {
            adopt_persisted_labels(&mut state)?;
        }
        if !activation_committed(&state) {
            return None;
        }
        let account = state.account.as_deref()?;
        let installation = state.installation.as_deref()?;
        if !safe_token(account, MAX_ACCOUNT_BYTES) || !safe_token(installation, MAX_IDENTIFIER_BYTES) {
            return None;
        }
        if state.store.get(ACCOUNT_KEY).ok().flatten().as_deref() != Some(account) {
            return None;
        }
        if state.store.get(INSTALLATION_ID_KEY).ok().flatten().as_deref() != Some(installation) {
            return None;
        }
        let secret = read_secret(&state, INSTALLATION_CREDENTIAL_KEY);
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }

    fn settlement_credential(&self, operation: &OperationId) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        let (_, _, digest) = bound_scope(&state)?;
        if !valid_operation(operation) {
            return None;
        }
        let secret = read_secret(&state, &operation_key(&digest, operation, "settlement"));
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }

    fn execution_session_proof(&self, operation: &OperationId) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        let (_, _, digest) = bound_scope(&state)?;
        if !valid_operation(operation) {
            return None;
        }
        let secret = read_secret(&state, &operation_key(&digest, operation, "proof"));
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }

    fn initial_lease_proof(&self, authorization: &GrantId) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        let (_, _, digest) = bound_scope(&state)?;
        if !safe_token(authorization.as_str(), MAX_IDENTIFIER_BYTES) {
            return None;
        }
        let secret = read_secret(&state, &lease_key(&digest, authorization));
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }
}

impl CredentialHandoff for CredentialSession {
    fn renewal_unauthorized(&mut self, scope: &AuthenticatedHostScope, operation: &OperationId) {
        if let Ok(mut refusals) = self.refused_renewals.lock() {
            refusals.insert((scope.clone(), operation.clone()));
        }
    }

    /// Accepted and not stored. Nothing reads a lease proof back: the operation that follows
    /// an authorization sends the authorization id and receives its own proof, and the only
    /// reader of this session's stored value was a test. Storing it cost one new store entry
    /// per operation. The same checks still refuse a handoff this session could not have kept;
    /// proofs stored by earlier builds are removed by the prune passes.
    fn initial_lease_proof(&mut self, authorization: &GrantId, _capability: Capability, proof: Secret) -> Result<(), Refusal> {
        let (state, epoch) = self.lock_for_handoff()?;
        bound_scope(&state).ok_or_else(handoff_refusal)?;
        if !safe_token(authorization.as_str(), MAX_IDENTIFIER_BYTES) || !valid_stored_secret(proof.expose_secret()) || !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        Ok(())
    }

    fn execution_session_proof(&mut self, _capability: Capability, operation: &OperationId, proof: Secret) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        let (_, _, digest) = bound_scope(&state).ok_or_else(handoff_refusal)?;
        if !valid_operation(operation) {
            return Err(handoff_refusal());
        }
        let result = set_secret(&mut state, &operation_key(&digest, operation, "proof"), proof.expose_secret()).map_err(|_| handoff_refusal());
        if result.is_ok() && !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        result
    }

    fn settlement_credential(&mut self, operation: &OperationId, credential: Secret) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        let (_, _, digest) = bound_scope(&state).ok_or_else(handoff_refusal)?;
        if !valid_operation(operation) {
            return Err(handoff_refusal());
        }
        let result =
            set_secret(&mut state, &operation_key(&digest, operation, "settlement"), credential.expose_secret()).map_err(|_| handoff_refusal());
        if result.is_ok() && !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        result
    }

    fn installation_credential(&mut self, installation_id: &str, credential: Secret) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        if state.locked || state.account.is_none() {
            return Err(handoff_refusal());
        }
        if !safe_token(installation_id, MAX_IDENTIFIER_BYTES) || !valid_stored_secret(credential.expose_secret()) {
            return Err(handoff_refusal());
        }
        let persisted = state.store.get(INSTALLATION_ID_KEY).map_err(|_| handoff_refusal())?;
        match state.installation.as_deref() {
            Some(current) if current != installation_id => return Err(handoff_refusal()),
            Some(_) => {}
            None => {
                if persisted.as_deref() != Some(installation_id) {
                    clear_dynamic_prefix(&mut state, "scope/").map_err(|_| handoff_refusal())?;
                }
                state.installation = Some(installation_id.to_owned());
                if persisted.as_deref() != Some(installation_id)
                    && let Err(error) = state.store.set(INSTALLATION_ID_KEY, installation_id)
                {
                    let _ = store_failure(&mut state, error);
                    return Err(handoff_refusal());
                }
            }
        }
        if let Err(error) = state.store.delete(INSTALLATION_CREDENTIAL_KEY) {
            let _ = store_failure(&mut state, error);
            return Err(handoff_refusal());
        }
        let result = set_secret(&mut state, INSTALLATION_CREDENTIAL_KEY, credential.expose_secret()).map_err(|_| handoff_refusal());
        if result.is_ok() && !self.epoch_unchanged(epoch) {
            return Err(handoff_refusal());
        }
        result
    }

    fn first_installation_credential(&mut self, expected_product_session: &Secret, installation_id: &str, credential: Secret) -> Result<(), Refusal> {
        let (mut state, epoch) = self.lock_for_handoff()?;
        adopt_persisted_account(&mut state).ok_or_else(handoff_refusal)?;
        let account = state.account.as_deref().ok_or_else(handoff_refusal)?.to_owned();
        if state.store.get(ACCOUNT_KEY).map_err(|_| handoff_refusal())?.as_deref() != Some(account.as_str()) {
            return Err(handoff_refusal());
        }
        let active_product = read_secret(&state, PRODUCT_SESSION_KEY).ok_or_else(handoff_refusal)?;
        if &active_product != expected_product_session {
            return Err(handoff_refusal());
        }
        if !safe_token(installation_id, MAX_IDENTIFIER_BYTES) || !valid_stored_secret(credential.expose_secret()) {
            return Err(handoff_refusal());
        }
        if state.installation.is_some() || state.store.get(INSTALLATION_ID_KEY).map_err(|_| handoff_refusal())?.is_some() {
            return Err(handoff_refusal());
        }
        // Publish the credential first and the identity last. The id is the marker that makes
        // the pair readable, so a crash between the two writes leaves an unreadable orphan
        // instead of an identity without its credential. Any scope keys left without an
        // identity are unreachable too; drop them before the new binding is published.
        clear_dynamic_prefix(&mut state, "scope/").map_err(|_| handoff_refusal())?;
        if let Err(error) = state.store.delete(INSTALLATION_CREDENTIAL_KEY) {
            let _ = store_failure(&mut state, error);
            return Err(handoff_refusal());
        }
        if set_secret(&mut state, INSTALLATION_CREDENTIAL_KEY, credential.expose_secret()).is_err() {
            return Err(handoff_refusal());
        }
        if !self.epoch_unchanged(epoch) {
            remove_first_installation(&mut state);
            return Err(handoff_refusal());
        }
        if let Err(error) = state.store.set(INSTALLATION_ID_KEY, installation_id) {
            let _ = state.store.delete(INSTALLATION_CREDENTIAL_KEY);
            let _ = store_failure(&mut state, error);
            return Err(handoff_refusal());
        }
        state.installation = Some(installation_id.to_owned());
        if !self.epoch_unchanged(epoch) {
            remove_first_installation(&mut state);
            return Err(handoff_refusal());
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::http::{CredentialHandoff, Secret};

    const WINDOWS_CREDENTIAL_BYTES: usize = 2560;

    /// Models Windows Credential Manager and a plain keyring: every new value must fit one
    /// 2560-byte UTF-16LE credential and must not contain a line break.
    #[derive(Clone, Default)]
    struct BoundedStore {
        entries: Arc<Mutex<BTreeMap<String, String>>>,
        fail_get: Arc<Mutex<BTreeSet<String>>>,
        fail_delete: Arc<Mutex<BTreeSet<String>>>,
        get_calls: Arc<Mutex<usize>>,
        set_calls: Arc<Mutex<usize>>,
        /// A store with no per-value cap, as on Linux and macOS.
        unbounded: bool,
        /// Windows Credential Manager at capacity: an entry that does not exist yet is refused
        /// once the store holds this many, while an existing entry can still be rewritten.
        max_entries: Arc<Mutex<Option<usize>>>,
    }

    impl BoundedStore {
        fn unbounded() -> Self {
            Self { unbounded: true, ..Self::default() }
        }

        fn refuse_new_entries_beyond(&self, entries: usize) {
            *self.max_entries.lock().unwrap() = Some(entries);
        }

        fn insert_raw(&self, key: &str, value: &str) {
            self.entries.lock().unwrap().insert(key.to_owned(), value.to_owned());
        }

        fn reset_counts(&self) {
            *self.get_calls.lock().unwrap() = 0;
            *self.set_calls.lock().unwrap() = 0;
        }

        fn get_call_count(&self) -> usize {
            *self.get_calls.lock().unwrap()
        }

        fn set_call_count(&self) -> usize {
            *self.set_calls.lock().unwrap()
        }

        fn remove_raw(&self, key: &str) {
            self.entries.lock().unwrap().remove(key);
        }

        fn fail_get(&self, key: &str) {
            self.fail_get.lock().unwrap().insert(key.to_owned());
        }

        fn fail_delete(&self, key: &str) {
            self.fail_delete.lock().unwrap().insert(key.to_owned());
        }

        fn allow_delete(&self, key: &str) {
            self.fail_delete.lock().unwrap().remove(key);
        }

        fn keys(&self) -> Vec<String> {
            self.entries.lock().unwrap().keys().cloned().collect()
        }

        fn value(&self, key: &str) -> Option<String> {
            self.entries.lock().unwrap().get(key).cloned()
        }

        fn index_keys(&self) -> Vec<String> {
            self.keys().into_iter().filter(|key| key.starts_with("credentials/index")).collect()
        }

        fn index_snapshot(&self) -> BTreeMap<String, String> {
            self.entries
                .lock()
                .unwrap()
                .iter()
                .filter(|(key, _)| key.starts_with("credentials/index"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        }
    }

    fn bounded_value(value: &str) -> bool {
        !value.contains('\n') && !value.contains('\r') && value.encode_utf16().count() * 2 <= WINDOWS_CREDENTIAL_BYTES
    }

    impl CredentialStore for BoundedStore {
        fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
            *self.get_calls.lock().map_err(|_| unavailable())? += 1;
            if self.fail_get.lock().map_err(|_| unavailable())?.contains(key) {
                return Err(unavailable());
            }
            Ok(self.entries.lock().map_err(|_| unavailable())?.get(key).cloned())
        }

        fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
            *self.set_calls.lock().map_err(|_| unavailable())? += 1;
            if !self.unbounded && !bounded_value(secret) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "credential exceeds the platform limit".into() });
            }
            let mut entries = self.entries.lock().map_err(|_| unavailable())?;
            if !entries.contains_key(key) && self.max_entries.lock().map_err(|_| unavailable())?.is_some_and(|max| entries.len() >= max) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "the store accepts no new entry".into() });
            }
            entries.insert(key.to_owned(), secret.to_owned());
            Ok(())
        }

        fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
            if self.fail_delete.lock().map_err(|_| unavailable())?.contains(key) {
                return Err(unavailable());
            }
            self.entries.lock().map_err(|_| unavailable())?.remove(key);
            Ok(())
        }

        fn persistent(&self) -> bool {
            true
        }
    }

    fn signed_in_session_named(store: BoundedStore, account: &str, installation: &str) -> CredentialSession {
        let mut session = CredentialSession::new(Box::new(store));
        let provider = ProviderSession::from_authorized("provider_account_one".to_owned(), Secret::new("provider_access_token_one"));
        let product = ProductSession::from_trusted_exchange(account, Secret::new("product_session_one"), None);
        session.persist_verified_login(&provider, &product, 1, &|| true).unwrap();
        CredentialHandoff::installation_credential(&mut session, installation, Secret::new("installation_credential_one")).unwrap();
        session
    }

    fn signed_in_session(store: BoundedStore) -> CredentialSession {
        signed_in_session_named(store, "account_one", "installation_one")
    }

    fn grant_id(index: usize) -> GrantId {
        GrantId::new(format!("grant_billed_{index:04}"))
    }

    fn operation_id(index: usize) -> OperationId {
        OperationId::parse(&format!("op_billed_{index:08}")).unwrap()
    }

    fn add_billed_operation(session: &mut CredentialSession, index: usize) -> Result<(), Refusal> {
        CredentialSession::store_legacy_lease_proof(session, &grant_id(index), Secret::new(format!("lease_proof_{index:04}")))?;
        CredentialHandoff::execution_session_proof(
            session,
            Capability::Mcp,
            &operation_id(index),
            Secret::new(format!("execution_proof_{index:04}")),
        )?;
        CredentialHandoff::settlement_credential(session, &operation_id(index), Secret::new(format!("settlement_credential_{index:04}")))?;
        Ok(())
    }

    fn populated_session(store: BoundedStore, operations: usize) -> CredentialSession {
        let mut session = signed_in_session(store);
        for index in 0..operations {
            add_billed_operation(&mut session, index).unwrap();
        }
        session
    }

    fn legacy_keys() -> Vec<String> {
        (0..40usize).map(|index| format!("scope/{:064x}/operation/op_legacy_{index:08}/settlement", index + 1)).collect()
    }

    fn seed_legacy_session(store: &BoundedStore) -> Vec<String> {
        let keys = legacy_keys();
        let raw = keys.join("\n");
        assert!(raw.len() > 0 && raw.encode_utf16().count() * 2 > WINDOWS_CREDENTIAL_BYTES, "legacy fixture must exceed the Windows limit");
        for key in &keys {
            store.insert_raw(key, "legacy_secret_value");
        }
        store.insert_raw(INDEX_KEY, &raw);
        store.insert_raw(LOGIN_COMMIT_KEY, &format!("{LOGIN_COMMIT_DONE}/7/account_one"));
        store.insert_raw(ACCOUNT_KEY, "account_one");
        store.insert_raw(PRODUCT_SESSION_KEY, "product_session_one");
        store.insert_raw(SESSION_BINDING_KEY, "binding_legacy_one");
        store.insert_raw(INSTALLATION_ID_KEY, "installation_one");
        store.insert_raw(INSTALLATION_CREDENTIAL_KEY, "installation_credential_one");
        store.insert_raw(PROVIDER_ACCOUNT_KEY, "provider_account_one");
        store.insert_raw(PROVIDER_ACCESS_TOKEN_KEY, "provider_access_token_one");
        keys
    }

    fn assert_no_index_or_credentials(store: &BoundedStore) {
        for key in store.keys() {
            assert!(!key.starts_with("credentials/index"), "an index entry remains");
            assert!(!key.starts_with("scope/"), "a scope credential remains");
            assert!(!key.starts_with("install/"), "an installation credential remains");
            assert!(!key.starts_with("auth/"), "an auth credential remains");
        }
    }

    fn chunk_keys(store: &BoundedStore) -> Vec<String> {
        let mut keys: Vec<(usize, String)> = store
            .keys()
            .into_iter()
            .filter_map(|key| {
                key.strip_prefix(INDEX_CHUNK_PREFIX).and_then(|index| index.parse::<usize>().ok()).map(|index| (index, key))
            })
            .collect();
        keys.sort_by_key(|(index, _)| *index);
        keys.into_iter().map(|(_, key)| key).collect()
    }

    fn still_nameable_keys_excluding(store: &BoundedStore, excluded: &[String]) -> BTreeSet<String> {
        let mut keys = BTreeSet::new();
        if let Some(raw) = store.value(INDEX_KEY) {
            for line in raw.split('\n').filter(|line| !line.is_empty()) {
                if valid_stored_key(line) {
                    keys.insert(line.to_owned());
                }
            }
        }
        for key in store.keys().into_iter().filter(|key| key.starts_with(INDEX_CHUNK_PREFIX) && !excluded.contains(key)) {
            let Some(raw) = store.value(&key) else { continue };
            if raw.is_empty() || raw.len() > MAX_INDEX_CHUNK_BYTES || has_control(&raw) || !raw.is_ascii() {
                continue;
            }
            for entry in raw.split(INDEX_SEPARATOR) {
                if valid_stored_key(entry) {
                    keys.insert(entry.to_owned());
                }
            }
        }
        keys
    }

    fn still_nameable_keys(store: &BoundedStore) -> BTreeSet<String> {
        still_nameable_keys_excluding(store, &[])
    }

    fn assert_use_fails_closed(store: &BoundedStore) {
        let before = store.index_snapshot();
        let mut session = CredentialSession::new(Box::new(store.clone()));
        let refused =
            CredentialHandoff::settlement_credential(&mut session, &operation_id(100), Secret::new("settlement_after_torn_index"));
        assert!(refused.is_err(), "a torn index must refuse credential writes");
        assert!(store.index_snapshot() == before, "a refused write must not modify the torn index");
    }

    fn assert_fixed_cleared(store: &BoundedStore) {
        assert!(store.value(INDEX_KEY).is_none(), "the legacy index value remains");
        assert!(store.index_keys().is_empty(), "an index entry remains");
        assert!(store.value(ACCOUNT_KEY).is_none(), "the account label remains");
        assert!(store.value(INSTALLATION_ID_KEY).is_none(), "the installation label remains");
        assert!(store.value(INSTALLATION_CREDENTIAL_KEY).is_none(), "the installation credential remains");
        assert!(store.value(PRODUCT_SESSION_KEY).is_none(), "the product session remains");
        assert!(store.value(SESSION_BINDING_KEY).is_none(), "the session binding remains");
        assert!(store.value(PROVIDER_ACCOUNT_KEY).is_none(), "the provider account remains");
        assert!(store.value(PROVIDER_ACCESS_TOKEN_KEY).is_none(), "the provider token remains");
        for key in store.keys() {
            assert!(!key.starts_with("auth/"), "an auth key remains");
            assert!(!key.starts_with("install/"), "an installation key remains");
            assert!(!key.starts_with("provider/"), "a provider key remains");
            assert!(!key.starts_with("account/"), "an account key remains");
        }
    }

    fn assert_fresh_sign_in_and_operations_work(store: &BoundedStore) {
        let mut fresh = signed_in_session_named(store.clone(), "account_fresh", "installation_fresh");
        assert!(fresh.authenticated_scope().is_some());
        for index in 0..200 {
            assert!(add_billed_operation(&mut fresh, index).is_ok(), "fresh operation {index} must persist");
        }
        assert!(fresh.authenticated_scope().is_some());
        for key in store.index_keys() {
            let value = store.value(&key).unwrap();
            assert!(bounded_value(&value), "index value must fit the platform limit");
        }
    }

    fn run_torn_reset_scenario(tear: impl FnOnce(&BoundedStore, &[String])) {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let chunks = chunk_keys(&store);
        assert!(chunks.len() > 2, "the fixture must span several chunks plus the head");
        tear(&store, &chunks);
        let still_nameable = still_nameable_keys(&store);
        assert!(!still_nameable.is_empty());
        assert_use_fails_closed(&store);
        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        restarted.sign_out().unwrap();
        assert_fixed_cleared(&store);
        for key in &still_nameable {
            assert!(store.value(key).is_none(), "a still-nameable credential remains after reset");
        }
        assert_fresh_sign_in_and_operations_work(&store);
    }

    #[test]
    fn two_hundred_billed_operations_fit_bounded_storage_and_keep_the_session_usable() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        assert!(session.authenticated_scope().is_some());
        for index in 0..200 {
            assert!(add_billed_operation(&mut session, index).is_ok(), "operation {index} must persist");
            assert!(session.authenticated_scope().is_some(), "the session stays usable after operation {index}");
        }
        for key in store.index_keys() {
            let value = store.value(&key).unwrap();
            assert!(bounded_value(&value), "index value must fit the platform credential limit");
        }
        assert!(store.index_keys().len() > 1, "a large index must span several bounded values");
        let last = operation_id(199);
        assert!(WireCredentials::settlement_credential(&session, &last).is_some());
        assert!(WireCredentials::execution_session_proof(&session, &last).is_some());
        assert!(WireCredentials::initial_lease_proof(&session, &grant_id(199)).is_some());
    }

    #[test]
    fn a_large_legacy_index_is_migrated_and_every_named_key_is_removed() {
        let store = BoundedStore::default();
        let legacy = seed_legacy_session(&store);
        let mut session = CredentialSession::new(Box::new(store.clone()));
        assert!(session.authenticated_scope().is_some());
        add_billed_operation(&mut session, 0).unwrap();

        assert!(store.value(INDEX_KEY).is_none(), "the legacy single value is rewritten in the new form");
        let index_keys = store.index_keys();
        assert!(!index_keys.is_empty(), "the new index must be stored");
        for key in &index_keys {
            assert_ne!(key.as_str(), INDEX_KEY);
            let value = store.value(key).unwrap();
            assert!(bounded_value(&value), "every new index value must fit the platform limit");
        }
        for key in &legacy {
            assert!(store.value(key).is_some(), "migration must not drop an existing credential");
        }

        session.sign_out().unwrap();
        for key in &legacy {
            assert!(store.value(key).is_none(), "sign-out must remove every legacy-named credential");
        }
        assert!(store.index_keys().is_empty(), "sign-out must remove every index entry");
        assert_no_index_or_credentials(&store);

        // Clear (a new provider login) also removes every key the legacy index named.
        let clear_store = BoundedStore::default();
        let legacy = seed_legacy_session(&clear_store);
        let mut clearing = CredentialSession::new(Box::new(clear_store.clone()));
        clearing.complete_provider_login("provider_account_two", "provider_access_token_two").unwrap();
        for key in &legacy {
            assert!(clear_store.value(key).is_none(), "clear must remove every legacy-named credential");
        }
        assert!(clear_store.value(INDEX_KEY).is_none());
        assert!(clear_store.index_keys().is_empty());
    }

    #[test]
    fn a_torn_chunked_write_is_detected_and_fails_closed() {
        let store = BoundedStore::default();
        let mut session = populated_session(store.clone(), 40);
        assert!(session.authenticated_scope().is_some());
        let chunks = chunk_keys(&store);
        assert!(chunks.len() > 2, "the fixture must span several chunks plus the head");
        let replacement = format!("scope/{:064x}/operation/op_tornwrite_0001/proof", 99u8);
        store.insert_raw(&replacement, "torn_secret_value");
        store.insert_raw(&chunks[0], &replacement);
        let still_nameable = still_nameable_keys(&store);

        let refused =
            CredentialHandoff::settlement_credential(&mut session, &operation_id(100), Secret::new("settlement_after_torn_write"));
        assert!(refused.is_err(), "a torn index must refuse new credential writes");

        let fresh = CredentialSession::new(Box::new(store.clone()));
        fresh.sign_out().unwrap();
        assert!(!fresh.logout_pending().unwrap(), "the completed sign-out removes its tombstone");
        assert!(fresh.authenticated_scope().is_none(), "no authority may be restored from a reset store");
        assert_fixed_cleared(&store);
        for key in &still_nameable {
            assert!(store.value(key).is_none(), "a still-nameable credential remains after sign-out");
        }
    }

    #[test]
    fn sign_out_account_change_and_clear_leave_no_index_entry_or_indexed_credential() {
        let sign_out_store = BoundedStore::default();
        let sign_out_session = populated_session(sign_out_store.clone(), 40);
        sign_out_session.sign_out().unwrap();
        assert_no_index_or_credentials(&sign_out_store);
        assert!(sign_out_store.index_keys().is_empty());

        let switch_store = BoundedStore::default();
        let switch_session = populated_session(switch_store.clone(), 40);
        switch_session.switch_account("account_two").unwrap();
        assert_no_index_or_credentials(&switch_store);
        assert!(switch_store.index_keys().is_empty());
        assert!(switch_store.value(ACCOUNT_KEY).as_deref() == Some("account_two"));

        let clear_store = BoundedStore::default();
        let mut clear_session = populated_session(clear_store.clone(), 40);
        clear_session.complete_provider_login("provider_account_two", "provider_access_token_two").unwrap();
        assert_no_index_or_credentials(&clear_store);
        assert!(clear_store.index_keys().is_empty());
        assert!(clear_store.value(PROVIDER_ACCOUNT_KEY).as_deref() == Some("provider_account_two"));
    }

    #[test]
    fn torn_index_at_each_write_point_resets_and_allows_fresh_sign_in() {
        run_torn_reset_scenario(|store, chunks| {
            let head = store.value(INDEX_HEAD_KEY).unwrap();
            let replacement = format!("scope/{:064x}/operation/op_torn_chunk_0001/proof", 99u8);
            store.insert_raw(&replacement, "torn_secret_value");
            store.insert_raw(&chunks[0], &replacement);
            assert!(store.value(INDEX_HEAD_KEY).as_deref() == Some(head.as_str()), "the head must stay old");
        });
        run_torn_reset_scenario(|store, chunks| {
            store.remove_raw(chunks.last().unwrap());
        });
        run_torn_reset_scenario(|store, chunks| {
            let head = format!("{INDEX_HEAD_PREFIX}{}/{}", chunks.len() + 1, "0".repeat(64));
            store.insert_raw(INDEX_HEAD_KEY, &head);
        });
        run_torn_reset_scenario(|store, _chunks| {
            let head = store.value(INDEX_HEAD_KEY).unwrap();
            let (prefix, digest) = head.rsplit_once('/').unwrap();
            let bad = if digest == "0".repeat(64) { "1".repeat(64) } else { "0".repeat(64) };
            store.insert_raw(INDEX_HEAD_KEY, &format!("{prefix}/{bad}"));
        });
        run_torn_reset_scenario(|store, _chunks| {
            store.insert_raw(INDEX_HEAD_KEY, "not-a-valid-index-head");
        });
    }

    #[test]
    fn a_legacy_value_plus_torn_new_index_resets_and_allows_fresh_sign_in() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let legacy = vec![
            format!("scope/{:064x}/operation/op_legacy_extra_0001/proof", 201u8),
            format!("scope/{:064x}/operation/op_legacy_extra_0002/settlement", 202u8),
        ];
        for key in &legacy {
            store.insert_raw(key, "legacy_secret_value");
        }
        store.insert_raw(INDEX_KEY, &legacy.join("\n"));
        let chunks = chunk_keys(&store);
        store.remove_raw(chunks.last().unwrap());
        let still_nameable = still_nameable_keys(&store);
        for key in &legacy {
            assert!(still_nameable.contains(key));
        }
        assert_use_fails_closed(&store);

        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        restarted.sign_out().unwrap();
        assert_fixed_cleared(&store);
        for key in &still_nameable {
            assert!(store.value(key).is_none(), "a still-nameable credential remains after reset");
        }
        assert_fresh_sign_in_and_operations_work(&store);
    }

    #[test]
    fn clear_account_change_and_fresh_sign_in_reset_a_torn_index() {
        let tear = |store: &BoundedStore| {
            let head = store.value(INDEX_HEAD_KEY).unwrap();
            let (prefix, digest) = head.rsplit_once('/').unwrap();
            let bad = if digest == "0".repeat(64) { "1".repeat(64) } else { "0".repeat(64) };
            store.insert_raw(INDEX_HEAD_KEY, &format!("{prefix}/{bad}"));
        };

        let clear_store = BoundedStore::default();
        let session = populated_session(clear_store.clone(), 40);
        drop(session);
        tear(&clear_store);
        let still_nameable = still_nameable_keys(&clear_store);
        let mut clearing = CredentialSession::new(Box::new(clear_store.clone()));
        clearing.complete_provider_login("provider_account_two", "provider_access_token_two").unwrap();
        assert_old_authority_cleared(&clear_store);
        for key in &still_nameable {
            assert!(clear_store.value(key).is_none(), "a still-nameable credential remains after clear");
        }
        assert!(clear_store.value(PROVIDER_ACCOUNT_KEY).as_deref() == Some("provider_account_two"));

        let switch_store = BoundedStore::default();
        let session = populated_session(switch_store.clone(), 40);
        drop(session);
        tear(&switch_store);
        let still_nameable = still_nameable_keys(&switch_store);
        let mut switching = CredentialSession::new(Box::new(switch_store.clone()));
        switching.switch_account("account_two").unwrap();
        assert_old_authority_cleared(&switch_store);
        for key in &still_nameable {
            assert!(switch_store.value(key).is_none(), "a still-nameable credential remains after account change");
        }
        assert!(switch_store.value(ACCOUNT_KEY).as_deref() == Some("account_two"));

        let sign_in_store = BoundedStore::default();
        let session = populated_session(sign_in_store.clone(), 40);
        drop(session);
        tear(&sign_in_store);
        let still_nameable = still_nameable_keys(&sign_in_store);
        let mut fresh = signed_in_session_named(sign_in_store.clone(), "account_fresh", "installation_fresh");
        assert!(fresh.authenticated_scope().is_some());
        assert_fixed_cleared_allow_new_login(&sign_in_store);
        for key in still_nameable.iter().filter(|key| key.starts_with("scope/")) {
            assert!(sign_in_store.value(key).is_none(), "a still-nameable scope credential remains after fresh sign-in");
        }
        for index in 0..200 {
            assert!(add_billed_operation(&mut fresh, index).is_ok(), "fresh operation {index} must persist");
        }
        assert!(fresh.authenticated_scope().is_some());
    }

    fn assert_old_authority_cleared(store: &BoundedStore) {
        assert!(store.value(INDEX_KEY).is_none(), "the legacy index value remains");
        assert!(store.index_keys().is_empty(), "an index entry remains");
        assert!(store.value(INSTALLATION_ID_KEY).is_none(), "the installation label remains");
        assert!(store.value(INSTALLATION_CREDENTIAL_KEY).is_none(), "the installation credential remains");
        assert!(store.value(PRODUCT_SESSION_KEY).is_none(), "the product session remains");
        assert!(store.value(SESSION_BINDING_KEY).is_none(), "the session binding remains");
        for key in store.keys() {
            assert!(!key.starts_with("auth/"), "an auth key remains");
            assert!(!key.starts_with("install/"), "an installation key remains");
        }
    }

    fn assert_fixed_cleared_allow_new_login(store: &BoundedStore) {
        assert!(store.value(INDEX_KEY).is_none(), "the legacy index value remains");
        assert!(store.value(PROVIDER_ACCOUNT_KEY).as_deref() == Some("provider_account_one"));
        assert!(store.value(ACCOUNT_KEY).as_deref() == Some("account_fresh"));
        assert!(store.value(INSTALLATION_ID_KEY).as_deref() == Some("installation_fresh"));
        assert!(store.index_keys().iter().all(|key| key.starts_with(INDEX_CHUNK_PREFIX) || key == INDEX_HEAD_KEY));
    }

    #[test]
    fn every_non_index_written_value_is_bounded_and_single_line() {
        // The largest ASCII secret one Windows credential value holds; the model store applies the
        // Windows cap on every platform.
        const CHECK_MAX_SECRET: usize = WINDOWS_CREDENTIAL_BYTES / 2;
        assert!(MAX_ACCOUNT_BYTES * 2 < WINDOWS_CREDENTIAL_BYTES);
        assert!(MAX_IDENTIFIER_BYTES * 2 < WINDOWS_CREDENTIAL_BYTES);
        assert!(MAX_SESSION_BINDING_BYTES * 2 < WINDOWS_CREDENTIAL_BYTES);
        assert!(MAX_INDEX_CHUNK_BYTES * 2 < WINDOWS_CREDENTIAL_BYTES);
        assert!(CHECK_MAX_SECRET * 2 <= WINDOWS_CREDENTIAL_BYTES);
        let commit_max = LOGIN_COMMIT_DONE.len() + 1 + 39 + 1 + MAX_ACCOUNT_BYTES;
        assert!(commit_max * 2 < WINDOWS_CREDENTIAL_BYTES);
        let max_for = |key: &str| -> Option<usize> {
            match key {
                ACCOUNT_KEY | PROVIDER_ACCOUNT_KEY | LOGIN_STAGE_ACCOUNT_KEY | LOGIN_STAGE_PROVIDER_ACCOUNT_KEY => Some(MAX_ACCOUNT_BYTES),
                INSTALLATION_ID_KEY => Some(MAX_IDENTIFIER_BYTES),
                SESSION_BINDING_KEY | LOGIN_STAGE_BINDING_KEY => Some(MAX_SESSION_BINDING_BYTES),
                LOGOUT_KEY => Some("sign_out/".len() + 32),
                LOGIN_COMMIT_KEY => Some(commit_max),
                INSTALLATION_CREDENTIAL_KEY | PRODUCT_SESSION_KEY | PROVIDER_ACCESS_TOKEN_KEY | REFRESH_TOKEN_KEY | LOGIN_STAGE_PRODUCT_KEY
                | LOGIN_STAGE_PROVIDER_TOKEN_KEY => Some(CHECK_MAX_SECRET),
                _ if key.starts_with("scope/") => Some(CHECK_MAX_SECRET),
                _ => None,
            }
        };
        let check_values = |store: &BoundedStore| {
            let mut saw_non_index = false;
            for key in store.keys() {
                if key.starts_with("credentials/index") {
                    continue;
                }
                saw_non_index = true;
                let value = store.value(&key).unwrap();
                assert!(bounded_value(&value), "a non-index value must be single-line and fit the platform limit");
                let max = max_for(&key).unwrap_or_else(|| panic!("unknown non-index key bound for {key}"));
                assert!(value.len() <= max, "a non-index value exceeds its known bound");
                assert!(max * 2 <= WINDOWS_CREDENTIAL_BYTES);
            }
            assert!(saw_non_index);
        };

        let provider_account = "p".repeat(MAX_ACCOUNT_BYTES);
        let account = "a".repeat(MAX_ACCOUNT_BYTES);
        let installation = "i".repeat(MAX_IDENTIFIER_BYTES);
        let secret_value = "s".repeat(CHECK_MAX_SECRET);
        let provider = ProviderSession::from_authorized(provider_account, Secret::new(secret_value.clone()));
        let product = ProductSession::from_trusted_exchange(account, Secret::new(secret_value.clone()), None);

        let store = BoundedStore::default();
        let mut session = CredentialSession::new(Box::new(store.clone()));
        session.persist_verified_login(&provider, &product, 1, &|| true).unwrap();
        CredentialHandoff::installation_credential(&mut session, &installation, Secret::new(secret_value.clone())).unwrap();
        let grant = GrantId::new("g".repeat(MAX_IDENTIFIER_BYTES));
        let operation = OperationId::parse(&format!("op_{}", "o".repeat(64))).unwrap();
        CredentialSession::store_legacy_lease_proof(&mut session, &grant, Secret::new(secret_value.clone())).unwrap();
        CredentialHandoff::execution_session_proof(&mut session, Capability::Mcp, &operation, Secret::new(secret_value.clone())).unwrap();
        CredentialHandoff::settlement_credential(&mut session, &operation, Secret::new(secret_value.clone())).unwrap();
        check_values(&store);

        let stage_store = BoundedStore::default();
        let mut staging = CredentialSession::new(Box::new(stage_store.clone()));
        let staged = staging.stage_verified_login_with_installation(&provider, &product, None, 7, &|| true).unwrap();
        check_values(&stage_store);
        staging.abort_staged_login(staged).unwrap();

        // One byte past what this platform's store can hold is refused before any write.
        let platform_max = if cfg!(windows) { CHECK_MAX_SECRET } else { 2400 };
        let too_long = "x".repeat(platform_max + 1);
        let mut oversized = CredentialSession::new(Box::new(BoundedStore::default()));
        assert!(oversized.complete_provider_login("provider_account_one", &too_long).is_err());
        let mut sign_in = CredentialSession::new(Box::new(BoundedStore::default()));
        let long_provider = ProviderSession::from_authorized("provider_account_one".to_owned(), Secret::new(too_long.clone()));
        assert!(sign_in.persist_verified_login(&long_provider, &product, 1, &|| true).is_err());
        let mut sign_in = CredentialSession::new(Box::new(BoundedStore::default()));
        let long_product = ProductSession::from_trusted_exchange("account_one", Secret::new(too_long.clone()), None);
        assert!(sign_in.persist_verified_login(&provider, &long_product, 1, &|| true).is_err());
        let scope = session.authenticated_scope().unwrap();
        assert!(session.update_product_session(&scope, &Secret::new(too_long.clone())).is_err());
        assert!(CredentialSession::store_legacy_lease_proof(&mut session, &GrantId::new("grant_oversized"), Secret::new(too_long.clone())).is_err());
        assert!(CredentialHandoff::execution_session_proof(&mut session, Capability::Mcp, &operation_id(101), Secret::new(too_long.clone())).is_err());
        assert!(CredentialHandoff::settlement_credential(&mut session, &operation_id(101), Secret::new(too_long.clone())).is_err());
        let before = store.index_snapshot();
        assert!(CredentialHandoff::installation_credential(&mut session, "installation_oversized", Secret::new(too_long)).is_err());
        assert!(store.index_snapshot() == before, "an oversized value must be refused before touching the index");
        assert!(session.authenticated_scope().is_some());
    }

    #[test]
    fn a_chunk_that_survives_emptying_a_live_index_does_not_break_the_signed_in_session() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        add_billed_operation(&mut session, 1).unwrap();
        assert!(store.value(INDEX_HEAD_KEY).is_some());
        let chunk = index_chunk_key(0);
        store.fail_delete(&chunk);
        {
            let mut state = session.inner.lock().unwrap();
            let tracked: Vec<String> = load_index(&mut state).unwrap().into_iter().collect();
            for key in tracked {
                state.store.delete(&key).unwrap();
                state.index.remove(&key);
            }
            assert!(write_index(&mut state).is_err(), "the failed chunk delete is reported");
        }
        assert!(store.value(INDEX_HEAD_KEY).is_none(), "no head is left over the emptied index");
        // After a restart on a healthy store the index reads as empty and takes new keys.
        store.allow_delete(&chunk);
        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        {
            let mut state = restarted.inner.lock().unwrap();
            assert!(load_index(&mut state).unwrap().is_empty());
        }
        let _ = &mut restarted;
    }

    #[test]
    fn a_stored_secret_is_bounded_by_what_the_platform_can_hold() {
        // Windows: one credential value holds 2560 bytes and a password is stored as UTF-16LE.
        assert!(fits_stored_secret(&"x".repeat(1280), true));
        assert!(!fits_stored_secret(&"x".repeat(1281), true));
        // The 2400-byte bound of the identity lifecycle holds on every platform.
        assert!(fits_stored_secret(&"é".repeat(1200), true) && !fits_stored_secret(&"é".repeat(1201), true));
        assert!(fits_stored_secret(&"😀".repeat(600), true) && !fits_stored_secret(&"😀".repeat(601), true));
        // Everything the Windows rule admits fits the model of the Windows store.
        assert!(bounded_value(&"x".repeat(1280)) && !bounded_value(&"x".repeat(1281)));
        // Elsewhere: the size the identity lifecycle and identity store accept for one token.
        assert!(fits_stored_secret(&"x".repeat(2400), false));
        assert!(!fits_stored_secret(&"x".repeat(2401), false));
    }

    /// A renewed access token is accepted by the identity lifecycle up to 2400 bytes. Publishing
    /// it as the product session must not refuse a size the platform's store can hold, or every
    /// later billed operation fails after a successful renewal.
    #[test]
    fn a_renewed_token_that_fits_the_platform_is_published_as_the_product_session() {
        // 1201 and 1280 ASCII bytes fit one Windows credential value, so they fit everywhere.
        for bytes in [1201, 1280] {
            let mut session = signed_in_session(BoundedStore::default());
            let scope = session.authenticated_scope().unwrap();
            let renewed = "t".repeat(bytes);
            session.update_product_session(&scope, &Secret::new(renewed.clone())).unwrap();
            assert_eq!(WireCredentials::product_session(&session).map(|token| token.expose_secret().to_owned()), Some(renewed));
            add_billed_operation(&mut session, 1).unwrap();
        }
        // Without the Windows cap, the whole renewal range is published.
        if !cfg!(windows) {
            let mut session = signed_in_session(BoundedStore::unbounded());
            let scope = session.authenticated_scope().unwrap();
            let renewed = "t".repeat(2400);
            session.update_product_session(&scope, &Secret::new(renewed.clone())).unwrap();
            assert_eq!(WireCredentials::product_session(&session).map(|token| token.expose_secret().to_owned()), Some(renewed));
            add_billed_operation(&mut session, 1).unwrap();
            assert!(session.update_product_session(&scope, &Secret::new("t".repeat(2401))).is_err());
        }
    }

    #[test]
    fn middle_unreadable_chunk_still_deletes_later_chunks_and_credentials() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let chunks = chunk_keys(&store);
        assert!(chunks.len() > 3);
        let unreadable = chunks[chunks.len() / 2].clone();
        let readable_named = still_nameable_keys_excluding(&store, std::slice::from_ref(&unreadable));
        store.fail_get(&unreadable);

        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        restarted.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.index_keys().is_empty(), "every index entry must be removed");
        assert!(store.value(&unreadable).is_none(), "the unreadable chunk must be deleted");
        for key in &readable_named {
            assert!(store.value(key).is_none(), "a credential named by a later readable chunk remains");
        }
    }

    #[test]
    fn unreadable_head_with_gap_deletes_all_chunks_and_credentials() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let chunks = chunk_keys(&store);
        assert!(chunks.len() > 3);
        for key in chunks.iter().skip(4) {
            store.remove_raw(key);
        }
        store.remove_raw(&chunks[1]);
        let remaining = chunk_keys(&store);
        assert!(remaining.len() == 3, "chunk 0, 2 and 3 must remain");
        let named = still_nameable_keys(&store);
        assert!(!named.is_empty());
        store.fail_get(INDEX_HEAD_KEY);

        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        restarted.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.index_keys().is_empty(), "all chunks and the head must be removed");
        for key in &remaining {
            assert!(store.value(key).is_none());
        }
        for key in &named {
            assert!(store.value(key).is_none(), "a credential named after a gap remains");
        }
    }

    #[test]
    fn delete_error_continues_wipe_and_retry_finishes_clean() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let named = still_nameable_keys(&store);
        let failed_key = named.iter().find(|key| key.starts_with("scope/")).cloned().unwrap();
        store.fail_delete(&failed_key);

        let mut first = CredentialSession::new(Box::new(store.clone()));
        assert!(first.sign_out().is_err(), "the wipe must report the failed removal");
        assert!(store.value(&failed_key).is_some(), "the failed credential remains");
        for key in &named {
            if key != &failed_key {
                assert!(store.value(key).is_none(), "the rest of the credentials must still be removed");
            }
        }

        store.allow_delete(&failed_key);
        let mut second = CredentialSession::new(Box::new(store.clone()));
        second.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.value(&failed_key).is_none(), "the retry must remove the failed credential");
        assert!(store.index_keys().is_empty(), "the retry must remove every index entry");
        for key in &named {
            assert!(store.value(key).is_none());
        }
    }

    #[test]
    fn lenient_cleanup_rejects_keys_outside_the_credential_index_namespace() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let chunks = chunk_keys(&store);
        let last = chunks.last().unwrap().clone();
        let raw = store.value(&last).unwrap();
        let valid_key = raw.split(INDEX_SEPARATOR).next().unwrap().to_owned();
        let planted = format!("{valid_key},identity/session/1/access,mastra/plugin/key,auth/../escape,scope/{:064x}/operation/op_ok_00000001/proof", 77u8);
        store.insert_raw(&last, &planted);
        store.insert_raw("identity/session/1/access", "identity_value");
        store.insert_raw("mastra/plugin/key", "mastra_value");
        store.insert_raw("auth/../escape", "escape_value");
        let legacy_valid = format!("scope/{:064x}/operation/op_legacy_ns_0001/proof", 88u8);
        store.insert_raw(&legacy_valid, "legacy_ns_value");
        store.insert_raw(INDEX_KEY, &format!("{legacy_valid}\nidentity/session/1/access\nmastra/plugin/key\nauth/../escape"));
        let new_valid = format!("scope/{:064x}/operation/op_ok_00000001/proof", 77u8);
        store.insert_raw(&new_valid, "valid_chunk_value");

        let mut restarted = CredentialSession::new(Box::new(store.clone()));
        restarted.sign_out().unwrap();
        assert!(store.value(&valid_key).is_none(), "a valid key in the chunk must be removed");
        assert!(store.value(&new_valid).is_none(), "a valid key in the chunk must be removed");
        assert!(store.value(&legacy_valid).is_none(), "a valid key in the legacy value must be removed");
        assert!(store.value("identity/session/1/access").is_some(), "an identity key must not be deleted");
        assert!(store.value("mastra/plugin/key").is_some(), "a mastra key must not be deleted");
        assert!(store.value("auth/../escape").is_some(), "a key outside the alphabet must not be deleted");
        assert!(store.index_keys().is_empty());
    }

    #[test]
    fn adding_keys_appends_to_the_last_chunk_with_constant_store_writes() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        for index in 0..99 {
            add_billed_operation(&mut session, index).unwrap();
        }
        CredentialSession::store_legacy_lease_proof(&mut session, &grant_id(99), Secret::new("lease_proof_0099")).unwrap();
        for (label, call) in [
            ("execution proof 99", 0usize),
            ("settlement 99", 1),
            ("lease proof 100", 2),
            ("execution proof 100", 3),
        ] {
            store.reset_counts();
            match call {
                0 => CredentialHandoff::execution_session_proof(
                    &mut session,
                    Capability::Mcp,
                    &operation_id(99),
                    Secret::new("execution_proof_0099"),
                )
                .unwrap(),
                1 => CredentialHandoff::settlement_credential(&mut session, &operation_id(99), Secret::new("settlement_credential_0099")).unwrap(),
                2 => CredentialSession::store_legacy_lease_proof(&mut session, &grant_id(100), Secret::new("lease_proof_0100")).unwrap(),
                _ => CredentialHandoff::execution_session_proof(
                    &mut session,
                    Capability::Mcp,
                    &operation_id(100),
                    Secret::new("execution_proof_0100"),
                )
                .unwrap(),
            }
            assert!(store.set_call_count() <= 3, "{label} must write a constant number of entries");
        }
        let fresh = CredentialSession::new(Box::new(store.clone()));
        let mut state = fresh.inner.lock().unwrap();
        let keys = load_index(&mut state).unwrap();
        assert!(keys.len() == 303, "all appended keys must be readable");
        let digest = scope_digest("account_one", "installation_one");
        assert!(keys.contains(&operation_key(&digest, &operation_id(100), "proof")));
        assert!(keys.contains(&operation_key(&digest, &operation_id(99), "settlement")));
    }

    #[test]
    fn wiping_ten_chunks_probes_only_a_bounded_run_beyond_the_committed_count() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        let mut index = 0;
        while chunk_keys(&store).len() < 10 {
            add_billed_operation(&mut session, index).unwrap();
            index += 1;
        }
        assert!(chunk_keys(&store).len() == 10, "the fixture must have exactly ten chunks");
        let named = still_nameable_keys(&store);
        drop(session);
        store.reset_counts();
        let mut wipe = CredentialSession::new(Box::new(store.clone()));
        wipe.sign_out().unwrap();
        let gets = store.get_call_count();
        assert!(gets <= 40, "a ten-chunk wipe must not probe thousands of slots (made {gets} gets)");
        assert_fixed_cleared(&store);
        assert!(store.index_keys().is_empty());
        for key in &named {
            assert!(store.value(key).is_none(), "a named credential remains after wipe");
        }
    }

    #[test]
    fn sorted_chunk_layout_is_read_and_continues_append_only() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let sorted: Vec<String> = still_nameable_keys(&store).into_iter().collect();
        let chunks = split_index_chunks(&sorted).unwrap();
        assert!(chunks.len() > 2);
        for key in store.index_keys() {
            store.remove_raw(&key);
        }
        let joined = chunks.join(INDEX_SEPARATOR);
        let head = format!("{INDEX_HEAD_PREFIX}{}/{}", chunks.len(), hex_sha256(&joined));
        for (index, chunk) in chunks.iter().enumerate() {
            store.insert_raw(&index_chunk_key(index), chunk);
        }
        store.insert_raw(INDEX_HEAD_KEY, &head);
        let first_chunk = store.value(&index_chunk_key(0)).unwrap();

        let reader = CredentialSession::new(Box::new(store.clone()));
        let mut state = reader.inner.lock().unwrap();
        let loaded = load_index(&mut state).unwrap();
        assert!(loaded.len() == sorted.len(), "the sorted layout must read all keys");
        for key in &sorted {
            assert!(loaded.contains(key));
        }
        drop(state);

        let mut session = CredentialSession::new(Box::new(store.clone()));
        assert!(session.authenticated_scope().is_some());
        store.reset_counts();
        CredentialSession::store_legacy_lease_proof(&mut session, &grant_id(40), Secret::new("lease_proof_0040")).unwrap();
        assert!(store.set_call_count() <= 3, "the first appended key must write a constant number of entries");
        assert!(store.value(&index_chunk_key(0)).as_deref() == Some(first_chunk.as_str()), "the first chunk must not be rewritten");
        store.reset_counts();
        CredentialHandoff::execution_session_proof(&mut session, Capability::Mcp, &operation_id(40), Secret::new("execution_proof_0040"))
            .unwrap();
        assert!(store.set_call_count() <= 3, "the second appended key must write a constant number of entries");
        store.reset_counts();
        CredentialHandoff::settlement_credential(&mut session, &operation_id(40), Secret::new("settlement_credential_0040")).unwrap();
        assert!(store.set_call_count() <= 3, "the third appended key must write a constant number of entries");
        assert!(store.value(&index_chunk_key(0)).as_deref() == Some(first_chunk.as_str()));

        let reader = CredentialSession::new(Box::new(store.clone()));
        let mut state = reader.inner.lock().unwrap();
        let loaded = load_index(&mut state).unwrap();
        let digest = scope_digest("account_one", "installation_one");
        let new_keys = [
            lease_key(&digest, &grant_id(40)),
            operation_key(&digest, &operation_id(40), "proof"),
            operation_key(&digest, &operation_id(40), "settlement"),
        ];
        for key in &new_keys {
            assert!(loaded.contains(key), "the appended key must be readable");
        }
        drop(state);
        let mut stored_order = Vec::new();
        for chunk in chunk_keys(&store) {
            let raw = store.value(&chunk).unwrap();
            for key in raw.split(INDEX_SEPARATOR) {
                stored_order.push(key.to_owned());
            }
        }
        assert!(stored_order.starts_with(&sorted), "old sorted keys must stay in their stored order");
        assert!(stored_order.ends_with(&new_keys), "new keys must be appended after the old layout");
    }

    fn highest_chunk_slot(store: &BoundedStore) -> (usize, String) {
        let chunks = chunk_keys(store);
        let key = chunks.last().unwrap().clone();
        let slot = key.strip_prefix(INDEX_CHUNK_PREFIX).unwrap().parse::<usize>().unwrap();
        (slot, key)
    }

    #[test]
    fn failed_highest_chunk_delete_keeps_a_covering_head_for_retry() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 80);
        drop(session);
        let (slot, highest) = highest_chunk_slot(&store);
        let named = still_nameable_keys(&store);
        store.fail_delete(&highest);

        let mut first = CredentialSession::new(Box::new(store.clone()));
        assert!(first.sign_out().is_err(), "the wipe must report the failed chunk deletion");
        assert!(store.value(&highest).is_some(), "the failed chunk remains");
        let head = store.value(INDEX_HEAD_KEY).expect("the head must remain readable after a failed chunk delete");
        let (count, _) = parse_index_head(&head).unwrap();
        assert!(count > slot, "the retained head must cover the surviving chunk slot");

        store.allow_delete(&highest);
        let mut second = CredentialSession::new(Box::new(store.clone()));
        second.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.value(&highest).is_none(), "the retry must remove the failed chunk");
        assert!(store.index_keys().is_empty());
        for key in &named {
            assert!(store.value(key).is_none());
        }
    }

    #[test]
    fn failed_highest_chunk_delete_with_unreadable_head_still_retries() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 80);
        drop(session);
        let (slot, highest) = highest_chunk_slot(&store);
        assert!(slot > 16, "the fixture must put the highest chunk beyond the absent-slot run");
        let named = still_nameable_keys(&store);
        store.fail_get(INDEX_HEAD_KEY);
        store.fail_delete(&highest);

        let mut first = CredentialSession::new(Box::new(store.clone()));
        assert!(first.sign_out().is_err(), "the wipe must report the failed chunk deletion");
        assert!(store.value(&highest).is_some(), "the failed chunk remains");
        let head = store.value(INDEX_HEAD_KEY).expect("a readable head must be left covering the surviving slot");
        let (count, _) = parse_index_head(&head).unwrap();
        assert!(count > slot, "the replacement head must cover the surviving chunk slot");

        store.allow_delete(&highest);
        let mut second = CredentialSession::new(Box::new(store.clone()));
        second.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.value(&highest).is_none(), "the retry must remove the failed chunk");
        assert!(store.index_keys().is_empty());
        for key in &named {
            assert!(store.value(key).is_none());
        }
    }

    #[test]
    fn a_duplicate_key_in_stored_chunks_fails_strict_read_and_still_wipes() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let chunks = chunk_keys(&store);
        let first_chunk = store.value(&chunks[0]).unwrap();
        let duplicate = first_chunk.split(INDEX_SEPARATOR).next().unwrap().to_owned();
        let mut values: Vec<String> = chunks.iter().map(|key| store.value(key).unwrap()).collect();
        values.push(duplicate);
        let joined = values.join(INDEX_SEPARATOR);
        let head = format!("{INDEX_HEAD_PREFIX}{}/{}", values.len(), hex_sha256(&joined));
        for (index, value) in values.iter().enumerate() {
            store.insert_raw(&index_chunk_key(index), value);
        }
        store.insert_raw(INDEX_HEAD_KEY, &head);
        let named = still_nameable_keys(&store);

        let reader = CredentialSession::new(Box::new(store.clone()));
        let mut state = reader.inner.lock().unwrap();
        assert!(load_index(&mut state).is_err(), "a duplicate stored key must fail the strict read closed");
        drop(state);

        let mut wipe = CredentialSession::new(Box::new(store.clone()));
        wipe.sign_out().unwrap();
        assert_fixed_cleared(&store);
        assert!(store.index_keys().is_empty());
        for key in &named {
            assert!(store.value(key).is_none(), "a credential named by the duplicated chunks remains");
        }
        assert_fresh_sign_in_and_operations_work(&store);
    }

    #[test]
    fn append_commits_a_digest_matching_the_actual_stored_chunks() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 40);
        drop(session);
        let sorted: Vec<String> = still_nameable_keys(&store).into_iter().collect();
        let chunks: Vec<String> = sorted.chunks(2).map(|group| group.join(INDEX_SEPARATOR)).collect();
        let joined = chunks.join(INDEX_SEPARATOR);
        let head = format!("{INDEX_HEAD_PREFIX}{}/{}", chunks.len(), hex_sha256(&joined));
        for key in store.index_keys() {
            store.remove_raw(&key);
        }
        for (index, chunk) in chunks.iter().enumerate() {
            store.insert_raw(&index_chunk_key(index), chunk);
        }
        store.insert_raw(INDEX_HEAD_KEY, &head);

        let mut appending = CredentialSession::new(Box::new(store.clone()));
        assert!(appending.authenticated_scope().is_some());
        CredentialSession::store_legacy_lease_proof(&mut appending, &grant_id(100), Secret::new("lease_proof_0100")).unwrap();

        let head = store.value(INDEX_HEAD_KEY).unwrap();
        let (count, digest) = parse_index_head(&head).unwrap();
        let mut stored = Vec::with_capacity(count);
        for index in 0..count {
            stored.push(store.value(&index_chunk_key(index)).expect("every committed chunk must be stored"));
        }
        let actual = stored.join(INDEX_SEPARATOR);
        assert!(hex_sha256(&actual) == digest, "the head digest must match the bytes actually stored");
    }

    fn operation_keys(store: &BoundedStore) -> Vec<String> {
        store.keys().into_iter().filter(|key| key.starts_with("scope/")).collect()
    }

    fn tracked_keys(store: &BoundedStore) -> BTreeSet<String> {
        // A process that only opens the store, as a restart does.
        let reader = CredentialSession::new(Box::new(store.clone()));
        let state = &mut *reader.inner.lock().unwrap();
        // The sign-in's own tracked keys (the installation credential) are not per-operation.
        load_index(state).unwrap().into_iter().filter(|key| key.starts_with("scope/")).collect()
    }

    /// The Windows defect: every billed operation left three credentials behind, and a store
    /// that accepts no new entry then closed the session at the next admission.
    #[test]
    fn three_hundred_settled_operations_fit_a_store_that_refuses_new_entries_beyond_64() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        store.refuse_new_entries_beyond(64);
        for index in 0..300 {
            add_billed_operation(&mut session, index).unwrap_or_else(|error| panic!("operation {index} was refused: {error:?}"));
            assert!(WireCredentials::settlement_credential(&session, &operation_id(index)).is_some());
            session.forget_operation(&operation_id(index)).unwrap();
            assert!(operation_keys(&store).is_empty(), "operation {index} left {:?}", operation_keys(&store));
        }
        assert!(!session.storage_failed());
        assert!(tracked_keys(&store).is_empty(), "the index names no operation: {:?}", tracked_keys(&store));
        assert_eq!(store.index_keys().len(), 2, "one chunk and its head: {:?}", store.index_keys());
        assert!(store.keys().len() < 20, "the store holds the sign-in only: {:?}", store.keys());
        assert!(session.authenticated_scope().is_some(), "the sign-in is untouched");
    }

    #[test]
    fn forgetting_one_operation_keeps_the_credentials_of_every_other() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 3);
        let report = session.forget_operation(&operation_id(1)).unwrap();
        assert_eq!(report, PruneReport { removed: 5, more: false }, "its two credentials and the three unread lease proofs");
        for (index, kept) in [(0, true), (1, false), (2, true)] {
            assert_eq!(WireCredentials::settlement_credential(&session, &operation_id(index)).is_some(), kept, "settlement {index}");
            assert_eq!(WireCredentials::execution_session_proof(&session, &operation_id(index)).is_some(), kept, "proof {index}");
        }
        assert_eq!(operation_keys(&store).len(), 4);
        assert_eq!(tracked_keys(&store).len(), 4, "another process reads the same four keys");
    }

    #[test]
    fn a_credential_that_cannot_be_deleted_stays_tracked_until_it_can() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 2);
        let digest = scope_digest("account_one", "installation_one");
        let stuck = operation_key(&digest, &operation_id(0), "settlement");
        store.fail_delete(&stuck);
        session.forget_operation(&operation_id(0)).unwrap();
        assert!(tracked_keys(&store).contains(&stuck), "an undeleted secret must not become untracked");
        assert!(store.value(&stuck).is_some());
        assert!(!session.storage_failed(), "a refused delete does not close the session");
        store.allow_delete(&stuck);
        session.forget_operation(&operation_id(0)).unwrap();
        assert!(store.value(&stuck).is_none() && !tracked_keys(&store).contains(&stuck));
        assert!(WireCredentials::settlement_credential(&session, &operation_id(1)).is_some());
    }

    /// A stop after the secrets are deleted and before the index is rewritten leaves tracked
    /// keys that point at nothing. Readers answer nothing, a sweep drops them, a wipe passes.
    #[test]
    fn tracked_keys_that_point_at_nothing_are_tolerated_and_dropped() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 2);
        let digest = scope_digest("account_one", "installation_one");
        for suffix in ["proof", "settlement"] {
            store.remove_raw(&operation_key(&digest, &operation_id(0), suffix));
        }
        let restarted = CredentialSession::new(Box::new(store.clone()));
        assert!(restarted.authenticated_scope().is_some(), "the restart adopts the stored sign-in");
        assert!(WireCredentials::settlement_credential(&restarted, &operation_id(0)).is_none());
        assert!(WireCredentials::settlement_credential(&restarted, &operation_id(1)).is_some());
        // Neither operation has a ledger row: only the keys with no secret behind them go.
        let report = restarted.prune_operation_credentials(PRUNE_BATCH, |_| None).unwrap();
        assert_eq!(report, PruneReport { removed: 4, more: false }, "two dangling keys and two lease proofs");
        assert_eq!(operation_keys(&store).len(), 2);
        assert_eq!(tracked_keys(&store).len(), 2);
        restarted.sign_out().unwrap();
        assert!(operation_keys(&store).is_empty() && store.index_keys().is_empty());
    }

    #[test]
    fn a_sweep_is_bounded_resumable_and_spares_what_is_not_terminal() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 110);
        assert_eq!(operation_keys(&store).len(), 330, "as many as the stuck Windows store held");
        let chunks_before = store.index_keys().len();
        // A full store: the sweep may rewrite and delete entries but can create none.
        store.refuse_new_entries_beyond(store.keys().len());
        let terminal = |operation: &OperationId| match operation.as_str().trim_start_matches("op_billed_").parse::<usize>().unwrap() {
            index if index % 10 == 3 => Some(false),
            index if index % 10 == 7 => None,
            _ => Some(true),
        };
        let mut passes = 0;
        loop {
            let before = operation_keys(&store).len();
            let report = session.prune_operation_credentials(PRUNE_BATCH, terminal).unwrap();
            passes += 1;
            assert!(report.removed <= PRUNE_BATCH && before - operation_keys(&store).len() == report.removed);
            if !report.more {
                break;
            }
        }
        assert_eq!(passes, 5, "286 removable keys at 64 a pass");
        assert!(!session.storage_failed(), "the sweep created an entry on a full store");
        assert!(store.index_keys().len() < chunks_before, "the index shrank across chunk boundaries");
        for index in 0..110 {
            let kept = matches!(index % 10, 3 | 7);
            assert_eq!(WireCredentials::settlement_credential(&session, &operation_id(index)).is_some(), kept, "settlement {index}");
            assert_eq!(WireCredentials::execution_session_proof(&session, &operation_id(index)).is_some(), kept, "proof {index}");
        }
        assert_eq!(operation_keys(&store).len(), 44);
        assert_eq!(tracked_keys(&store).len(), 44, "a restarted process reads the shrunken index");
        assert_eq!(session.prune_operation_credentials(PRUNE_BATCH, terminal).unwrap(), PruneReport::default(), "nothing left to do");
        // Room again: the next operation is admitted.
        let mut session = session;
        add_billed_operation(&mut session, 500).unwrap();
    }

    #[test]
    fn a_published_sign_out_is_not_pruned_under() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 2);
        session.mark_logout_pending().unwrap();
        assert!(session.forget_operation(&operation_id(0)).is_err());
        assert!(session.prune_operation_credentials(PRUNE_BATCH, |_| Some(true)).is_err());
        assert_eq!(operation_keys(&store).len(), 6);
    }

    struct LedgerScratch(std::path::PathBuf);

    impl LedgerScratch {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("intcad-prune-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            Self(root)
        }
    }

    impl Drop for LedgerScratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn held_row(index: usize) -> intcad_entitlement::OperationRecord {
        intcad_entitlement::OperationRecord::held(
            operation_id(index),
            intcad_entitlement::AccountId::new("account_one"),
            Capability::Mcp,
            intcad_entitlement::EntryCategory::GuiBridgeMcp,
            1,
        )
    }

    /// The ledger decides. A row that is not terminal keeps both credentials through a stop
    /// between its settlement intent and its terminal marker, so restart recovery can settle it;
    /// the terminal marker then takes them, and a marker that could not be written does not.
    #[test]
    fn credentials_follow_the_ledger_row_to_its_terminal_marker_and_not_before() {
        use intcad_entitlement::{BillingResult, OperationStatus, OperationStore, OperationStoreError, SettlementIntent};
        let scratch = LedgerScratch::new("terminal");
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 3);
        let mut ledger = crate::PrunedOperationStore::new(crate::FileOperationStore::open(&scratch.0).unwrap(), session.clone());
        for index in 0..2 {
            assert_eq!(ledger.save_new(&held_row(index)).unwrap(), intcad_entitlement::SaveOutcome::Saved);
        }
        ledger.record_settlement_intent(&operation_id(0), SettlementIntent::Commit(BillingResult::Succeeded)).unwrap();

        // The process stops here. The next one sweeps before it recovers.
        let restarted = CredentialSession::new(Box::new(store.clone()));
        let reopened = crate::FileOperationStore::open(&scratch.0).unwrap();
        assert!(restarted.authenticated_scope().is_some(), "the restart adopts the stored sign-in");
        let report = crate::prune_terminal_operations(&restarted, &reopened, PRUNE_BATCH).unwrap();
        assert_eq!(report, PruneReport { removed: 3, more: false }, "only the lease proofs");
        for index in 0..3 {
            assert!(WireCredentials::settlement_credential(&restarted, &operation_id(index)).is_some(), "settlement {index}");
            assert!(WireCredentials::execution_session_proof(&restarted, &operation_id(index)).is_some(), "proof {index}");
        }

        // A marker that cannot be written (no such row) forgets nothing.
        assert_eq!(ledger.mark_terminal(&operation_id(2), OperationStatus::Charged), Err(OperationStoreError::UnknownOperation));
        assert!(WireCredentials::settlement_credential(&session, &operation_id(2)).is_some());

        ledger.mark_terminal(&operation_id(0), OperationStatus::Charged).unwrap();
        assert!(WireCredentials::settlement_credential(&session, &operation_id(0)).is_none());
        assert!(WireCredentials::execution_session_proof(&session, &operation_id(0)).is_none());
        assert!(WireCredentials::settlement_credential(&session, &operation_id(1)).is_some(), "the held operation keeps its own");

        // A prune that a stop interrupted is finished by the same call on the terminal row.
        let mut replay = session.clone();
        CredentialHandoff::settlement_credential(&mut replay, &operation_id(0), Secret::new("settlement_credential_0000")).unwrap();
        assert_eq!(ledger.mark_terminal(&operation_id(0), OperationStatus::Charged), Err(OperationStoreError::TerminalState));
        assert!(WireCredentials::settlement_credential(&session, &operation_id(0)).is_none());
        // And by the sweep, for a row another process made terminal.
        crate::FileOperationStore::open(&scratch.0).unwrap().mark_terminal(&operation_id(1), OperationStatus::Released).unwrap();
        assert_eq!(crate::prune_terminal_operations(&session, &reopened, PRUNE_BATCH).unwrap().removed, 2);
        assert_eq!(operation_keys(&store).len(), 2, "only the operation without a row keeps its credentials");
    }

    /// A refused sign-out marker frees the few entries it needs, not the backlog.
    #[test]
    fn making_room_for_a_sign_out_marker_removes_only_what_it_needs() {
        use intcad_entitlement::{OperationStatus, OperationStore};
        let scratch = LedgerScratch::new("room");
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 30);
        let mut ledger = crate::FileOperationStore::open(&scratch.0).unwrap();
        for index in 0..30 {
            ledger.save_new(&held_row(index)).unwrap();
            ledger.mark_terminal(&operation_id(index), OperationStatus::Charged).unwrap();
        }
        store.refuse_new_entries_beyond(store.keys().len());
        session.revoke_in_process();
        assert!(session.mark_logout_pending().is_err(), "the full store refuses the marker");
        let removed = crate::make_room_for_sign_out_marker(&session, &ledger);
        assert!((1..=4).contains(&removed), "{removed}");
        assert_eq!(operation_keys(&store).len(), 90 - removed);
        assert!(store.value("auth/product_session").is_some(), "no authority goes before the marker");
        session.mark_logout_pending().unwrap();
        assert_eq!(crate::make_room_for_sign_out_marker(&session, &ledger), 0, "nothing is pruned under a published marker");
    }

    /// An operation now costs two store entries, not three: the lease proof is not kept.
    #[test]
    fn a_lease_proof_is_accepted_and_not_stored() {
        let store = BoundedStore::default();
        let mut session = signed_in_session(store.clone());
        let before = store.keys().len();
        CredentialHandoff::initial_lease_proof(&mut session, &grant_id(1), Capability::Mcp, Secret::new("lease_proof_0001")).unwrap();
        assert_eq!(store.keys().len(), before, "{:?}", store.keys());
        assert!(WireCredentials::initial_lease_proof(&session, &grant_id(1)).is_none());
        assert!(CredentialHandoff::initial_lease_proof(&mut session, &GrantId::new("not a token"), Capability::Mcp, Secret::new("p")).is_err());
        // The production handoff still refuses what it could not have stored, then discards.
        for refused in ["x".repeat(MAX_STORED_SECRET_BYTES + 1), "line\nbreak".to_owned(), String::new()] {
            assert!(CredentialHandoff::initial_lease_proof(&mut session, &grant_id(3), Capability::Mcp, Secret::new(refused)).is_err());
        }
        assert!(CredentialHandoff::initial_lease_proof(&mut session, &grant_id(3), Capability::Mcp, Secret::new("x".repeat(MAX_STORED_SECRET_BYTES))).is_ok());
        assert_eq!(store.keys().len(), before);
        session.revoke_in_process();
        assert!(CredentialHandoff::initial_lease_proof(&mut session, &grant_id(2), Capability::Mcp, Secret::new("p")).is_err());
    }

    /// A pass that could not delete an eligible key has not finished the sweep, however few
    /// keys were eligible: the caller keeps it scheduled, and the pass after the store recovers
    /// removes the key and reports nothing more.
    #[test]
    fn a_sweep_pass_with_a_failed_delete_reports_more_until_the_store_recovers() {
        let store = BoundedStore::default();
        let session = populated_session(store.clone(), 2);
        let digest = scope_digest("account_one", "installation_one");
        let stuck = operation_key(&digest, &operation_id(0), "settlement");
        store.fail_delete(&stuck);
        let report = session.prune_operation_credentials(PRUNE_BATCH, |_| Some(true)).unwrap();
        assert_eq!(report, PruneReport { removed: 5, more: true }, "an eligible key was left behind");
        assert!(tracked_keys(&store).contains(&stuck) && store.value(&stuck).is_some());
        // Still failing: the same answer, and nothing else to do.
        assert_eq!(session.prune_operation_credentials(PRUNE_BATCH, |_| Some(true)).unwrap(), PruneReport { removed: 0, more: true });
        store.allow_delete(&stuck);
        assert_eq!(session.prune_operation_credentials(PRUNE_BATCH, |_| Some(true)).unwrap(), PruneReport { removed: 1, more: false });
        assert!(operation_keys(&store).is_empty() && tracked_keys(&store).is_empty());
    }

    /// A store whose next `failures` requests fail, as while its daemon restarts, behind the
    /// same retry the platform store uses, with recorded pauses and a clock the test moves.
    #[derive(Clone)]
    struct Restarting {
        inner: BoundedStore,
        failures: Arc<Mutex<usize>>,
        retry: StoreRetry,
        pauses: Arc<Mutex<Vec<Duration>>>,
        clock: Arc<Mutex<Instant>>,
    }

    impl Restarting {
        fn new(inner: BoundedStore) -> Self {
            Self { inner, failures: Arc::default(), retry: StoreRetry::default(), pauses: Arc::default(), clock: Arc::new(Mutex::new(Instant::now())) }
        }

        fn fail_next(&self, requests: usize) {
            *self.failures.lock().unwrap() = requests;
        }

        fn pauses(&self) -> Vec<Duration> {
            std::mem::take(&mut *self.pauses.lock().unwrap())
        }

        fn request<T>(&self, mut request: impl FnMut() -> Result<T, CredentialError>) -> Result<T, CredentialError> {
            self.retry.run(
                || *self.clock.lock().unwrap(),
                |pause| self.pauses.lock().unwrap().push(pause),
                || {
                    let mut failures = self.failures.lock().unwrap();
                    if *failures > 0 {
                        *failures -= 1;
                        return Err(unavailable());
                    }
                    drop(failures);
                    request()
                },
            )
        }
    }

    impl CredentialStore for Restarting {
        fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
            self.request(|| self.inner.get(key))
        }
        fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
            let mut inner = self.inner.clone();
            self.request(|| inner.set(key, secret))
        }
        fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
            let mut inner = self.inner.clone();
            self.request(|| inner.delete(key))
        }
        fn persistent(&self) -> bool {
            true
        }
    }

    /// The real-window failure: the keyring daemon crashed while an operation's settlement
    /// credential was being written and was back within a second. One failed request closed the
    /// account credentials for the rest of the run.
    #[test]
    fn a_store_request_that_fails_while_the_store_restarts_is_tried_again() {
        let store = Restarting::new(BoundedStore::default());
        let mut session = CredentialSession::new(Box::new(store.clone()));
        let provider = ProviderSession::from_authorized("provider_account_one".to_owned(), Secret::new("provider_access_token_one"));
        let product = ProductSession::from_trusted_exchange("account_one", Secret::new("product_session_one"), None);
        session.persist_verified_login(&provider, &product, 1, &|| true).unwrap();
        CredentialHandoff::installation_credential(&mut session, "installation_one", Secret::new("installation_credential_one")).unwrap();
        assert!(store.pauses().is_empty(), "a request that succeeds is not delayed");

        store.fail_next(2);
        CredentialHandoff::settlement_credential(&mut session, &operation_id(1), Secret::new("settlement_credential_0001"))
            .expect("the store was back before the tries ran out");
        assert_eq!(store.pauses(), [Duration::from_millis(250), Duration::from_millis(500)]);
        assert!(!session.storage_failed(), "a store that came back closed the credentials");
        assert!(WireCredentials::settlement_credential(&session, &operation_id(1)).is_some());
        assert!(session.authenticated_scope().is_some());
    }

    /// A store that stays down still fails closed, and does not make every later request wait.
    #[test]
    fn a_store_that_stays_down_fails_closed_and_is_not_retried_again_for_a_while() {
        let store = Restarting::new(BoundedStore::default());
        store.fail_next(usize::MAX);
        assert!(store.get("account/id").is_err());
        assert_eq!(store.pauses(), STORE_RETRY_PAUSES, "every try was used, in under two seconds");
        assert!(STORE_RETRY_PAUSES.iter().sum::<Duration>() < Duration::from_secs(2));
        for _ in 0..5 {
            assert!(store.get("account/id").is_err());
        }
        assert!(store.pauses().is_empty(), "a store known to be down is asked once a request");
        *store.clock.lock().unwrap() += STORE_RETRY_REST;
        assert!(store.get("account/id").is_err());
        assert_eq!(store.pauses(), STORE_RETRY_PAUSES, "after the rest it is tried again");
        // Back again: the first success ends the rest, so the next failure is retried at once.
        store.fail_next(0);
        assert_eq!(store.get("account/id").unwrap(), None);
        store.fail_next(1);
        assert_eq!(store.get("account/id").unwrap(), None);
        assert_eq!(store.pauses(), [Duration::from_millis(250)]);
    }
}
