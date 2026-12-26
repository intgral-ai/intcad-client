//! Platform credential storage and the explicit WorkOS device-code login.
//!
//! The desktop keeps one identity session in the operating-system credential store (macOS
//! Keychain, Windows Credential Manager, Linux Secret Service). A headless process without a
//! secure store either keeps a short, explicit in-memory session or refuses to persist at all;
//! it never writes a credential to a file.
//!
//! Secrets are written and read only by [`CredentialSession`]. Credentials are redacted from
//! `Debug`, `Display`, and every error message this module produces. The explicit device-code
//! login lives in [`crate::device_code`].
//!
//! Provider and product credentials are deliberately separate. A completed WorkOS provider login
//! is stored under `provider/…` and is never returned as the `Authorization: Bearer` product
//! session. Only a typed [`ProductSession`] returned by a trusted [`ProductSessionExchange`] can
//! activate `auth/product_session`. The default [`BlockedProductExchange`] keeps the live path
//! absent; the reviewed server-verified scheme is [`crate::ServerVerifiedProductSession`], which
//! activates only after the configured product service confirms the WorkOS token through the
//! identity session contract.
//!
//! The session holds identity state only: the WorkOS provider pair, the product bearer, the
//! opaque local session binding, the durable login commit and the sign-out barrier. It stores no
//! credit, billing, operation, lease or installation credential.

use sha2::{Digest, Sha256};
use intcad_entitlement::{CredentialError, CredentialErrorCode, CredentialStore, Refusal, RefusalCode};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::http::Secret;

/// The desktop credential-store service. Deliberately distinct from the agent chat's
/// `"SolidCraft agent chat"` service so account credentials never share an entry namespace.
pub const ACCOUNT_KEYRING_SERVICE: &str = "Intcad account";

// One OS credential value on Windows is capped at 2560 bytes, and the values written here are
// stored there as UTF-16LE passwords, so a secret must fit 1280 UTF-16 units. Other platforms
// have no such cap and keep the 2400 bytes the identity lifecycle and identity store accept for
// one token, so a renewed token is refused only where the platform's store cannot hold it.
const WINDOWS_CREDENTIAL_VALUE_BYTES: usize = 2560;
const MAX_STORED_SECRET_BYTES: usize = 2400;
pub(crate) const MAX_ACCOUNT_BYTES: usize = 128;
const MAX_SESSION_BINDING_BYTES: usize = 128;

const ACCOUNT_KEY: &str = "account/id";
const PRODUCT_SESSION_KEY: &str = "auth/product_session";
const SESSION_BINDING_KEY: &str = "auth/session_binding";
// Provider-side identity and token. These are never returned as an Intcad product bearer; they
// are input only to the explicit product-session exchange.
const PROVIDER_ACCOUNT_KEY: &str = "provider/account";
const PROVIDER_ACCESS_TOKEN_KEY: &str = "provider/access_token";
// Legacy key from the first Task 4 delivery. It is deleted during cleanup but never written again:
// the documented WorkOS flow has no reviewed refresh use here.
const REFRESH_TOKEN_KEY: &str = "auth/refresh_token";
/// A durable sign-out intent. It is written before any credential is deleted and removed only
/// after the old authority is fully gone. A present or unreadable marker means startup must not
/// restore a session.
const LOGOUT_KEY: &str = "auth/logout_pending";
/// The single durable activation commit. No `account/…`, `auth/product_session` or provider value
/// is read unless this marker holds a complete, matching identity. Staged keys are never read
/// directly. Writing this marker last is the documented linearization point; a crash before it
/// leaves only non-restorable staged values.
const LOGIN_COMMIT_KEY: &str = "login/commit";
const LOGIN_STAGE_ACCOUNT_KEY: &str = "login/stage/account";
const LOGIN_STAGE_BINDING_KEY: &str = "login/stage/binding";
const LOGIN_STAGE_PRODUCT_KEY: &str = "login/stage/product_session";
const LOGIN_STAGE_PROVIDER_ACCOUNT_KEY: &str = "login/stage/provider_account";
const LOGIN_STAGE_PROVIDER_TOKEN_KEY: &str = "login/stage/provider_token";
const LOGIN_COMMIT_DONE: &str = "intcad-login/1";
const LOGIN_COMMIT_REVOKED: &str = "intcad-login/revoked";
const KEYRING_PROBE_KEY: &str = "intcad/keyring-probe";
/// Index markers written by builds that kept per-operation credentials. Sign-out removes the
/// markers; the per-operation secret names behind them cannot be enumerated without the retired
/// index decoder, and nothing reads them any more.
const LEGACY_INDEX_KEYS: [&str; 2] = ["credentials/index", "credentials/index/head"];
const LOGIN_STAGE_KEYS: [&str; 5] =
    [LOGIN_STAGE_ACCOUNT_KEY, LOGIN_STAGE_BINDING_KEY, LOGIN_STAGE_PRODUCT_KEY, LOGIN_STAGE_PROVIDER_ACCOUNT_KEY, LOGIN_STAGE_PROVIDER_TOKEN_KEY];

// CredentialStore does not expose a namespace identifier, so serialize login replacement
// and bearer publication across all independently opened stores in this process.
static PRODUCT_AUTHORITY_WRITE: Mutex<()> = Mutex::new(());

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
/// [`CredentialSession`].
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
    /// The server refused because the account email is not verified.
    EmailUnverified,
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

/// The single owner of this process's identity credentials.
///
/// `account/…`, `auth/…`, `provider/…` and `login/…` keys are deliberately separate. Clones share
/// one store and one lock, so the window thread and a sign-in worker gate on the same state.
#[derive(Clone)]
pub struct CredentialSession {
    inner: Arc<Mutex<SessionState>>,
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
    /// The Intcad product account. `None` until a trusted product exchange has activated a session.
    account: Option<String>,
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
                account: None,
                provider_account: None,
                locked: false,
            })),
            revoked: Arc::new(AtomicBool::new(false)),
            epoch: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Fail all credential reads and writes synchronously. This never takes the session
    /// lock, so a caller can revoke on the window thread while a worker holds the lock for
    /// keyring IO. The barrier closes before the epoch advances, so no reader can load the new
    /// epoch while the boolean is still open; the new epoch then invalidates readers and writers
    /// that captured an older one before waiting on the session lock.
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

    pub fn with_keyring() -> Self {
        Self::new(Box::new(KeyringStore::account()))
    }

    pub fn with_memory() -> Self {
        Self::new(Box::new(MemorySession::default()))
    }

    pub fn without_persistence() -> Self {
        Self::new(Box::new(NoPersistentStore))
    }

    /// The durable product account, when a committed, readable identity exists.
    pub fn bound_account(&self) -> Option<String> {
        self.bound_identity().map(|(account, _)| account)
    }

    /// The opaque local session binding minted at explicit login, when the identity is committed.
    ///
    /// The binding is not a bearer or a server-verified claim. Rotating the bearer does not
    /// change it.
    pub fn bound_session_binding(&self) -> Option<String> {
        self.bound_identity().map(|(_, binding)| binding)
    }

    /// The committed account and its session binding together, or `None`.
    pub fn bound_identity(&self) -> Option<(String, String)> {
        let (state, epoch) = self.lock_if_authorized()?;
        let account = committed_account(&state)?;
        let binding = read_session_binding(&state)?;
        self.epoch_unchanged(epoch).then_some((account, binding))
    }

    pub fn is_persistent(&self) -> bool {
        self.inner.lock().map(|state| state.store.persistent()).unwrap_or(false)
    }

    /// Publish an already verified replacement bearer without changing the login's identity.
    ///
    /// For a shared keyring, all desktop/CLI writers in other processes must also honor the
    /// per-user `account-keyring.lock`; the credential-store interface has no cross-process CAS.
    pub fn update_product_session(&self, account: &str, binding: &str, token: &Secret) -> Result<(), CredentialError> {
        if !valid_stored_secret(token.expose_secret()) {
            return Err(unavailable());
        }
        let _write = lock_product_authority_write()?;
        let (mut state, epoch) = self.lock_if_authorized().ok_or_else(unavailable)?;
        if committed_account(&state).as_deref() != Some(account) || read_session_binding(&state).as_deref() != Some(binding) {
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

    /// Read the bearer only while the committed identity and authority generation are still
    /// current. This may read the secure store and belongs on a worker.
    pub fn bound_product_session(&self, account: &str, binding: &str, generation: u64) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        if epoch != generation {
            return None;
        }
        if committed_account(&state).as_deref() != Some(account) || read_session_binding(&state).as_deref() != Some(binding) {
            return None;
        }
        let bearer = read_secret(&state, PRODUCT_SESSION_KEY)?;
        self.epoch_unchanged(epoch).then_some(bearer)
    }

    /// The active product bearer, when the committed identity and a readable bearer agree.
    pub fn product_session(&self) -> Option<Secret> {
        let (state, epoch) = self.lock_if_authorized()?;
        committed_account(&state)?;
        let secret = read_secret(&state, PRODUCT_SESSION_KEY);
        self.epoch_unchanged(epoch).then_some(secret).flatten()
    }

    /// Complete a committed identity with the account and binding labels it already proved.
    ///
    /// Explicit login writes both labels with the commit marker. This adoption path exists for
    /// stores written before the binding was part of the commit and refuses any account the
    /// commit does not prove.
    pub fn bind_scope(&self, account: &str, binding: &str) -> Result<(), CredentialError> {
        if !safe_token(account, MAX_ACCOUNT_BYTES) || !safe_token(binding, MAX_SESSION_BINDING_BYTES) {
            return Err(unavailable());
        }
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if state.locked {
            return Err(unavailable());
        }
        if committed_account_unbound(&state).as_deref() != Some(account) || read_secret(&state, PRODUCT_SESSION_KEY).is_none() {
            return Err(unavailable());
        }
        let persisted_binding = state.store.get(SESSION_BINDING_KEY).map_err(|_| unavailable())?;
        if persisted_binding.as_deref().is_some_and(|persisted| persisted != binding) {
            return Err(unavailable());
        }
        if persisted_binding.is_none() {
            write_binding(&mut state, SESSION_BINDING_KEY, binding)?;
        }
        state.account = Some(account.to_owned());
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
        expected_binding: Option<&(String, String)>,
        identity_fence: impl FnOnce() -> T,
    ) -> Result<(T, Result<CredentialLogoutFence, CredentialError>), CredentialError> {
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if let Some(expected) = expected_binding {
            let current = committed_account(&state).zip(read_session_binding(&state));
            if current.as_ref() != Some(expected) {
                return Err(attempt_superseded());
            }
        }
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
        self.bound_identity().is_some()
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
        let staged = self.stage_verified_login(provider, product, generation, current)?;
        let result = self.commit_staged_login(&staged, current);
        if result.is_err() {
            let _ = self.abort_staged_login(staged);
        }
        result
    }

    pub fn stage_verified_login(
        &self,
        provider: &ProviderSession,
        product: &ProductSession,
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

        let generation = u128::from(generation);
        // Attempt counters are local to a session. Independent hosts can stage
        // the same account with the same counter, so mint a fresh owner token.
        let mut nonce = [0u8; 16];
        rustls::crypto::ring::default_provider().secure_random.fill(&mut nonce).map_err(|_| unavailable())?;
        let binding = session_binding_digest(&account, provider.access_token.expose_secret(), u128::from_le_bytes(nonce));
        let _write = lock_product_authority_write()?;
        let mut state = self.lock()?;
        if !current() {
            return Err(attempt_superseded());
        }
        let epoch = self.epoch.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        state.locked = true;
        let result = (|| {
            clear_product_authority_inner(&mut state)?;
            stage_provider(&mut state, &provider.account_id, provider.access_token.expose_secret())?;
            stage_product(&mut state, &account, product.product_session().expose_secret())?;
            write_binding(&mut state, LOGIN_STAGE_BINDING_KEY, &binding)?;
            write_provider_login(&mut state, &provider.account_id, provider.access_token.expose_secret())?;
            write_product_login(&mut state, &account, product.product_session().expose_secret())?;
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
        // The legacy seam has no caller generation. Mint a fresh attempt even if the exact same
        // provider and product credentials are reused after restart.
        let binding = session_binding_digest(&account, provider.access_token.expose_secret(), attempt);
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
        let (account, provider_account, locked) = match self.inner.lock() {
            Ok(state) => (state.account.clone(), state.provider_account.clone(), state.locked),
            Err(_) => (None, None, true),
        };
        formatter
            .debug_struct("CredentialSession")
            .field("account", &account)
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
        ProductExchangeError::EmailUnverified => "the account email is not verified",
        ProductExchangeError::VersionUnsupported => "the client version is not supported",
        ProductExchangeError::Unavailable => "the product-session exchange is unavailable",
    };
    CredentialError { code: CredentialErrorCode::Unavailable, message: message.into() }
}

/// Delete every identity value, in authority order. A failed clear locks the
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

/// The account an activation commit proves, without requiring the session binding. Used only by
/// [`CredentialSession::bind_scope`], which may complete a missing binding.
fn committed_account_unbound(state: &SessionState) -> Option<String> {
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
    (persisted == account).then(|| account.to_owned())
}

/// The account an activation commit proves, when the marker, account label, product secret and
/// session binding are all present and consistent. No staged key is ever read here.
fn committed_account(state: &SessionState) -> Option<String> {
    let account = committed_account_unbound(state)?;
    read_secret(state, PRODUCT_SESSION_KEY)?;
    read_session_binding(state)?;
    Some(account)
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
    let mut failed = false;
    for key in [PRODUCT_SESSION_KEY, SESSION_BINDING_KEY, REFRESH_TOKEN_KEY] {
        delete_for_cleanup(state, key, &mut failed);
    }
    for key in LOGIN_STAGE_KEYS {
        delete_for_cleanup(state, key, &mut failed);
    }
    // Pre-identity-only builds tracked per-operation keys behind these markers. The markers go;
    // no reader remains for the secrets behind them.
    for key in LEGACY_INDEX_KEYS {
        delete_for_cleanup(state, key, &mut failed);
    }
    delete_for_cleanup(state, ACCOUNT_KEY, &mut failed);
    if failed {
        return Err(unavailable());
    }
    state.account = None;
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

fn read_secret(state: &SessionState, key: &str) -> Option<Secret> {
    match state.store.get(key) {
        Ok(Some(value)) if !value.is_empty() && !has_control(&value) => Some(Secret::new(value)),
        _ => None,
    }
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

fn session_binding_digest(account: &str, login_secret: &str, generation: u128) -> String {
    let mut hasher = Sha256::new();
    hasher.update(account.as_bytes());
    hasher.update([0]);
    hasher.update(login_secret.as_bytes());
    hasher.update([0]);
    hasher.update(generation.to_string().as_bytes());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    const WINDOWS_CREDENTIAL_BYTES: usize = 2560;

    /// Models Windows Credential Manager and a plain keyring: every new value must fit one
    /// 2560-byte UTF-16LE credential and must not contain a line break.
    #[derive(Clone, Default)]
    struct BoundedStore {
        entries: Arc<Mutex<BTreeMap<String, String>>>,
        /// A store with no per-value cap, as on Linux and macOS.
        unbounded: bool,
    }

    impl BoundedStore {
        fn unbounded() -> Self {
            Self { unbounded: true, ..Self::default() }
        }

        fn keys(&self) -> Vec<String> {
            self.entries.lock().unwrap().keys().cloned().collect()
        }

        fn value(&self, key: &str) -> Option<String> {
            self.entries.lock().unwrap().get(key).cloned()
        }
    }

    fn bounded_value(value: &str) -> bool {
        !value.contains('\n') && !value.contains('\r') && value.encode_utf16().count() * 2 <= WINDOWS_CREDENTIAL_BYTES
    }

    impl CredentialStore for BoundedStore {
        fn get(&self, key: &str) -> Result<Option<String>, CredentialError> {
            Ok(self.entries.lock().map_err(|_| unavailable())?.get(key).cloned())
        }

        fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError> {
            if !self.unbounded && !bounded_value(secret) {
                return Err(CredentialError { code: CredentialErrorCode::Unavailable, message: "credential exceeds the platform limit".into() });
            }
            self.entries.lock().map_err(|_| unavailable())?.insert(key.to_owned(), secret.to_owned());
            Ok(())
        }

        fn delete(&mut self, key: &str) -> Result<(), CredentialError> {
            self.entries.lock().map_err(|_| unavailable())?.remove(key);
            Ok(())
        }

        fn persistent(&self) -> bool {
            true
        }
    }

    fn provider() -> ProviderSession {
        ProviderSession::from_authorized("provider_account_one".to_owned(), Secret::new("provider_access_token_one"))
    }

    fn product(account: &str) -> ProductSession {
        ProductSession::from_trusted_exchange(account, Secret::new("product_session_one"), None)
    }

    fn signed_in_session_named(store: BoundedStore, account: &str) -> CredentialSession {
        let session = CredentialSession::new(Box::new(store));
        session.persist_verified_login(&provider(), &product(account), 1, &|| true).unwrap();
        session
    }

    fn signed_in_session(store: BoundedStore) -> CredentialSession {
        signed_in_session_named(store, "account_one")
    }

    fn assert_identity_cleared(store: &BoundedStore) {
        assert!(store.value(ACCOUNT_KEY).is_none(), "the account label remains");
        assert!(store.value(PRODUCT_SESSION_KEY).is_none(), "the product session remains");
        assert!(store.value(SESSION_BINDING_KEY).is_none(), "the session binding remains");
        assert!(store.value(PROVIDER_ACCOUNT_KEY).is_none(), "the provider account remains");
        assert!(store.value(PROVIDER_ACCESS_TOKEN_KEY).is_none(), "the provider token remains");
        for key in LOGIN_STAGE_KEYS {
            assert!(store.value(key).is_none(), "a staged value remains");
        }
        for key in LEGACY_INDEX_KEYS {
            assert!(store.value(key).is_none(), "a legacy index marker remains");
        }
        for key in store.keys() {
            assert!(!key.starts_with("auth/"), "an auth key remains");
            assert!(!key.starts_with("provider/"), "a provider key remains");
            assert!(!key.starts_with("account/"), "an account key remains");
        }
    }

    #[test]
    fn a_verified_login_writes_only_bounded_single_line_identity_values() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        for key in store.keys() {
            let value = store.value(&key).unwrap();
            assert!(bounded_value(&value), "{key} must fit one platform credential value");
        }
        assert!(store.value(ACCOUNT_KEY).as_deref() == Some("account_one"));
        assert!(store.value(PRODUCT_SESSION_KEY).is_some());
        assert!(store.value(SESSION_BINDING_KEY).is_some());
        assert!(store.value(PROVIDER_ACCOUNT_KEY).is_some());
        assert!(store.value(PROVIDER_ACCESS_TOKEN_KEY).is_some());
        assert!(store.value(LOGIN_COMMIT_KEY).is_some_and(|marker| marker.starts_with(LOGIN_COMMIT_DONE)));
        for key in LOGIN_STAGE_KEYS {
            assert!(store.value(key).is_none(), "a committed login keeps no staged value");
        }
        assert_eq!(session.bound_account().as_deref(), Some("account_one"));
        assert!(session.bound_session_binding().is_some());
        assert!(session.product_session_active());
        assert_eq!(session.provider_account().as_deref(), Some("provider_account_one"));
        assert!(!session.storage_failed());
        assert!(!session.interrupted_login().unwrap());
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
    /// it as the product session must not refuse a size the platform's store can hold.
    #[test]
    fn a_renewed_token_that_fits_the_platform_is_published_as_the_product_session() {
        // 1201 and 1280 ASCII bytes fit one Windows credential value, so they fit everywhere.
        for bytes in [1201, 1280] {
            let session = signed_in_session(BoundedStore::default());
            let (account, binding) = session.bound_identity().unwrap();
            let generation = session.authority_generation();
            let renewed = "t".repeat(bytes);
            session.update_product_session(&account, &binding, &Secret::new(renewed.clone())).unwrap();
            assert_eq!(session.product_session().map(|token| token.expose_secret().to_owned()), Some(renewed.clone()));
            assert_eq!(
                session.bound_product_session(&account, &binding, generation).map(|token| token.expose_secret().to_owned()),
                Some(renewed)
            );
        }
        // Without the Windows cap, the whole renewal range is published.
        if !cfg!(windows) {
            let session = signed_in_session(BoundedStore::unbounded());
            let (account, binding) = session.bound_identity().unwrap();
            let renewed = "t".repeat(2400);
            session.update_product_session(&account, &binding, &Secret::new(renewed.clone())).unwrap();
            assert_eq!(session.product_session().map(|token| token.expose_secret().to_owned()), Some(renewed));
            assert!(session.update_product_session(&account, &binding, &Secret::new("t".repeat(2401))).is_err());
        }
    }

    #[test]
    fn a_staged_login_is_invisible_until_it_is_committed() {
        let store = BoundedStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        let staged = session.stage_verified_login(&provider(), &product("account_one"), 1, &|| true).unwrap();
        assert!(session.staged_login_is_current(&staged));
        assert!(!session.product_session_active(), "a staged login is not usable");
        assert!(session.bound_account().is_none());
        assert!(session.bound_identity().is_none());
        assert!(session.interrupted_login().unwrap());

        // A concurrent reader in this or another process sees nothing.
        let peer = CredentialSession::new(Box::new(store.clone()));
        assert!(!peer.product_session_active());
        assert!(peer.bound_account().is_none());

        session.commit_staged_login(&staged, &|| true).unwrap();
        assert!(session.product_session_active());
        assert_eq!(session.bound_account().as_deref(), Some("account_one"));
        assert!(session.bound_session_binding().is_some());
        assert!(!session.interrupted_login().unwrap());
        assert!(!session.storage_failed());
        let restarted = CredentialSession::new(Box::new(store));
        assert!(restarted.product_session_active(), "a committed login is restorable");
    }

    #[test]
    fn an_aborted_or_superseded_stage_leaves_no_identity() {
        let store = BoundedStore::default();
        let session = CredentialSession::new(Box::new(store.clone()));
        let staged = session.stage_verified_login(&provider(), &product("account_one"), 1, &|| true).unwrap();
        // A cancel between staging and commit must not publish the pair.
        assert!(session.commit_staged_login(&staged, &|| false).is_err());
        session.abort_staged_login(staged).unwrap();
        assert!(!session.product_session_active());
        assert!(session.bound_account().is_none());
        assert!(!session.storage_failed(), "a clean abort is not a storage failure");
        assert!(!session.logout_pending().unwrap());
        let restarted = CredentialSession::new(Box::new(store.clone()));
        assert!(!restarted.product_session_active());
        assert!(!restarted.interrupted_login().unwrap(), "the abort removed every staged value");
        assert_identity_cleared(&store);
    }

    #[test]
    fn an_interrupted_stage_is_detected_and_cleared_by_sign_out() {
        let store = BoundedStore::default();
        {
            let session = CredentialSession::new(Box::new(store.clone()));
            session.stage_verified_login(&provider(), &product("account_one"), 1, &|| true).unwrap();
            // No commit: the process died here.
        }
        let restarted = CredentialSession::new(Box::new(store.clone()));
        assert!(!restarted.product_session_active());
        assert!(restarted.interrupted_login().unwrap());
        restarted.sign_out().unwrap();
        assert_identity_cleared(&store);
        let after = CredentialSession::new(Box::new(store));
        assert!(!after.interrupted_login().unwrap());
        assert!(!after.product_session_active());
    }

    #[test]
    fn sign_out_removes_every_identity_value() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        session.sign_out().unwrap();
        assert_identity_cleared(&store);
        assert!(!session.product_session_active());
        assert!(session.bound_identity().is_none());
        assert!(!session.logout_pending().unwrap());
        let restarted = CredentialSession::new(Box::new(store));
        assert!(!restarted.product_session_active());
    }

    #[test]
    fn a_pending_logout_blocks_reads_until_cleanup_finishes() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        session.mark_logout_pending().unwrap();
        assert!(session.logout_pending().unwrap());
        assert!(!session.product_session_active());
        assert!(session.product_session().is_none());
        assert!(session.bound_identity().is_none());
        session.sign_out().unwrap();
        assert!(!session.logout_pending().unwrap());
        assert_identity_cleared(&store);
    }

    #[test]
    fn a_logout_fence_only_clears_the_login_it_fenced() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        let (identity, product) = session.fence_logout_with(None, || 7u8).unwrap();
        assert_eq!(identity, 7);
        session.sign_out_fenced_with(product.unwrap(), || Ok(())).unwrap();
        assert!(!session.logout_pending().unwrap());
        assert_identity_cleared(&store);
    }

    #[test]
    fn a_logout_fence_refuses_a_newer_login_before_it_marks_or_deletes() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        let old = session.bound_identity().unwrap();
        let peer = CredentialSession::new(Box::new(store.clone()));
        peer.persist_verified_login(&provider(), &product("account_two"), 2, &|| true).unwrap();
        let newer = peer.bound_identity().unwrap();
        assert_ne!(old, newer);
        assert!(session.fence_logout_with(Some(&old), || 7u8).is_err(), "the old fence must not capture the newer login");
        assert!(store.value(LOGOUT_KEY).is_none(), "a refused fence writes no logout marker");
        assert_eq!(peer.bound_identity(), Some(newer));
    }

    #[test]
    fn switch_account_clears_the_old_authority() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        assert_eq!(session.bound_account().as_deref(), Some("account_one"));
        session.switch_account("account_two").unwrap();
        assert!(!session.product_session_active());
        assert!(session.bound_account().is_none());
        assert!(store.value(PRODUCT_SESSION_KEY).is_none());
        assert!(store.value(SESSION_BINDING_KEY).is_none());
        assert_eq!(store.value(ACCOUNT_KEY).as_deref(), Some("account_two"));
    }

    #[test]
    fn a_bearer_cannot_be_published_for_another_identity() {
        let store = BoundedStore::default();
        let session = signed_in_session(store.clone());
        let account = session.bound_account().unwrap();
        let binding = session.bound_session_binding().unwrap();
        assert!(session.update_product_session(&account, "other_binding", &Secret::new("renewed")).is_err());
        assert!(session.update_product_session("account_two", &binding, &Secret::new("renewed")).is_err());
        assert_eq!(session.product_session().map(|token| token.expose_secret().to_owned()), Some("product_session_one".to_owned()));
    }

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

    /// The real-window failure: the keyring daemon crashed while a token was being written and
    /// was back within a second. One failed request closed the account credentials for the run.
    #[test]
    fn a_store_request_that_fails_while_the_store_restarts_is_tried_again() {
        let store = Restarting::new(BoundedStore::default());
        let session = CredentialSession::new(Box::new(store.clone()));
        session.persist_verified_login(&provider(), &product("account_one"), 1, &|| true).unwrap();
        assert!(store.pauses().is_empty(), "a request that succeeds is not delayed");

        let (account, binding) = session.bound_identity().unwrap();
        store.fail_next(2);
        session.update_product_session(&account, &binding, &Secret::new("renewed_token")).expect("the store was back before the tries ran out");
        assert_eq!(store.pauses(), [Duration::from_millis(250), Duration::from_millis(500)]);
        assert!(!session.storage_failed(), "a store that came back closed the credentials");
        assert_eq!(session.product_session().map(|token| token.expose_secret().to_owned()), Some("renewed_token".to_owned()));
    }

    /// A store that stays down still fails closed, and does not make every later request wait.
    #[test]
    fn a_store_that_stays_down_fails_closed_and_is_not_retried_again_for_a_while() {
        let store = Restarting::new(BoundedStore::default());
        store.fail_next(usize::MAX);
        assert!(store.get(ACCOUNT_KEY).is_err());
        assert_eq!(store.pauses(), STORE_RETRY_PAUSES, "every try was used, in under two seconds");
        assert!(STORE_RETRY_PAUSES.iter().sum::<Duration>() < Duration::from_secs(2));
        for _ in 0..5 {
            assert!(store.get(ACCOUNT_KEY).is_err());
        }
        assert!(store.pauses().is_empty(), "a store known to be down is asked once a request");
        *store.clock.lock().unwrap() += STORE_RETRY_REST;
        assert!(store.get(ACCOUNT_KEY).is_err());
        assert_eq!(store.pauses(), STORE_RETRY_PAUSES, "after the rest it is tried again");
        // Back again: the first success ends the rest, so the next failure is retried at once.
        store.fail_next(0);
        assert_eq!(store.get(ACCOUNT_KEY).unwrap(), None);
        store.fail_next(1);
        assert_eq!(store.get(ACCOUNT_KEY).unwrap(), None);
        assert_eq!(store.pauses(), [Duration::from_millis(250)]);
    }
}
