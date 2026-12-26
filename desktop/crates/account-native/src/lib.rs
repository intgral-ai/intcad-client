//! Native account adapters: WorkOS identity login, refresh, logout and session storage.
//!
//! This crate owns the OS credential store, the explicit device-code login, the durable identity
//! journal and the identity service transport. It holds no credit, billing, ledger, operation or
//! installation state. The crate is native-only and must never enter the wasm closure
//! (`xtask/src/layers.rs`, `Class::Exempt`). The engine keeps the pure interfaces and test doubles.
#![cfg(not(target_arch = "wasm32"))]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]
#![forbid(unsafe_code)]

mod account_paths;
// Offline contract-vector verification is withheld pending the private pin disposition.
mod credentials;
mod device_code;
mod display_email;
mod form;
mod http;
mod identity;
mod identity_journal;
mod identity_status;
mod identity_store;
mod identity_transport;
mod session_verification;
mod token_expiry;

pub use account_paths::AccountPaths;
pub use credentials::{
    ACCOUNT_KEYRING_SERVICE, BlockedProductExchange, CredentialLogoutFence, CredentialSession, KeyringStore, MemorySession, NoPersistentStore,
    ProductExchangeError, ProductLogin, ProductSession, ProductSessionExchange, ProviderLogin, ProviderRefresh, ProviderSession, StagedLogin,
};
pub use device_code::{
    DeviceCodeError, DeviceCodeFlow, DeviceCodeMode, DeviceCodePoll, DeviceCodePrompt, DeviceCodeTransport, UreqDeviceCodeTransport,
    WORKOS_DEVICE_AUTHORIZATION_URL, WORKOS_DEVICE_GRANT_TYPE, WORKOS_TOKEN_URL, WorkOsPublicClient,
};
pub use display_email::display_email;
pub use http::{
    HttpConfigError, Secret, Transport, TransportFailure, UreqTransport, WireConnection, WireRequest, WireResponse,
};
pub use identity::{
    IdentityClock, IdentityDomain, IdentityError, IdentityLease, IdentityLifecycle, IdentityLogoutFence, IdentityStatus, IdentityTrigger,
    SessionVerifier, SignOutOutcome, SystemIdentityClock, VerifiedSession, VerifyError,
};
pub use identity_status::StatusSessionVerifier;
pub use identity_transport::{IdentityTransport, RefreshResponse, RefreshTransportError};
pub use session_verification::ServerVerifiedProductSession;
