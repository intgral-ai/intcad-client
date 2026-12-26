//! Headless account and local MCP composition for `intcad-cli`.
//!
//! Programmatic calls never start a sign-in or open a browser. The CLI keeps the same
//! origin-bound secure store and refresh-capable identity lifecycle as the desktop, but it holds
//! no credit, balance, billing, operation or installation state. MCP tools need no account:
//! local permissions, document guards, path protection and cancellation stay in the server.

use std::fs::File;
use std::time::Duration;

use intcad_entitlement::{Refusal, RefusalCode};
use solidcraft_account_native::{
    ACCOUNT_KEYRING_SERVICE, AccountPaths, CredentialSession, DeviceCodeFlow, DeviceCodeMode, DeviceCodePrompt, IdentityDomain, IdentityLifecycle,
    KeyringStore, MemorySession, NoPersistentStore, StatusSessionVerifier, SystemIdentityClock, UreqDeviceCodeTransport, UreqTransport,
    WireConnection, WorkOsPublicClient,
};
use solidcraft_engine::io::vfs::PathScope;
use solidcraft_mcp::{Backend, Server};

/// A session that refuses every durable write: for a headless process with no secure store.
pub fn no_persistent_session() -> CredentialSession {
    CredentialSession::new(Box::new(NoPersistentStore))
}

/// The explicit short session: process memory only, gone when the process exits.
#[allow(dead_code)] // used by the explicit login seam below, which has no shipped command yet
pub fn process_memory_session() -> CredentialSession {
    CredentialSession::new(Box::new(MemorySession::default()))
}

/// Ordinary program paths must use this and surface the refusal; they must not begin a flow.
#[allow(dead_code)] // the shipped CLI has no explicit sign-in command yet
pub fn programmatic_login() -> Result<DeviceCodePrompt, Refusal> {
    Err(Refusal::new(RefusalCode::AuthRequired, "an explicit sign-in command is required"))
}

/// Start an explicitly requested device-code sign-in. The caller polls and completes the returned
/// flow; the prompt contains the verification URL and user code, never the device code.
#[allow(dead_code)] // the shipped CLI has no explicit sign-in command yet; programmatic calls never start one
pub fn begin_explicit_device_login(client_id: &str) -> Result<(DeviceCodeFlow<UreqDeviceCodeTransport>, DeviceCodePrompt), Refusal> {
    let client = WorkOsPublicClient::new(client_id).ok_or_else(|| Refusal::new(RefusalCode::AuthRequired, "no WorkOS client id is configured"))?;
    let mut flow = DeviceCodeFlow::new(client, UreqDeviceCodeTransport::new(), process_memory_session(), DeviceCodeMode::Explicit);
    let prompt = flow.start()?;
    Ok((flow, prompt))
}

/// Open the same origin-bound secure store under the same process lock as the desktop, with a
/// refresh-capable identity lifecycle. No runtime setting or MCP argument controls the store or
/// its destination; without the reviewed build-time configuration this returns `None`.
pub fn configured_identity() -> Option<(IdentityLifecycle, File)> {
    let connection = WireConnection::product_origin(option_env!("INTCAD_PRODUCT_HTTPS_ORIGIN")?, env!("CARGO_PKG_VERSION")).ok()?;
    let client_id = option_env!("INTCAD_WORKOS_PUBLIC_CLIENT_ID")?;
    let paths = AccountPaths::for_current_user()?;
    let root = paths.root();
    let (_journal, lock) = AccountPaths::lock_existing(root)?;
    let domain = IdentityDomain::new("desktop", client_id, connection.base_url())?;
    let service = format!("{ACCOUNT_KEYRING_SERVICE} [{}]", connection.base_url());
    let mut identity = IdentityLifecycle::new(
        domain,
        Box::new(KeyringStore::new(service)),
        connection.clone(),
        Box::new(StatusSessionVerifier::new(UreqTransport::with_limits(Duration::from_secs(5), Duration::from_secs(3)), connection)),
        Box::new(SystemIdentityClock::new()),
        root.to_owned(),
    )
    .ok()?;
    identity.set_refresh_preserves_binding(true);
    Some((identity, lock))
}

/// Compose the MCP server with its local path protection. There is no billing route or account
/// gate: every local tool is governed by the server's own permissions, document guards and path
/// scope.
pub fn compose_mcp_server(backend: Box<dyn Backend>, path_scope: Option<PathScope>) -> Server {
    Server::new(backend).with_path_scope(path_scope)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn programmatic_calls_refuse_without_starting_a_sign_in() {
        assert_eq!(programmatic_login().unwrap_err().code, RefusalCode::AuthRequired);
    }

    #[test]
    fn headless_sessions_have_no_cross_process_persistence() {
        assert!(!no_persistent_session().is_persistent());
        assert!(!process_memory_session().is_persistent());
    }

    #[test]
    fn configured_identity_requires_the_reviewed_build_configuration() {
        if option_env!("INTCAD_PRODUCT_HTTPS_ORIGIN").is_none() || option_env!("INTCAD_WORKOS_PUBLIC_CLIENT_ID").is_none() {
            assert!(configured_identity().is_none());
        }
    }
}
