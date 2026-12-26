//! Native HTTPS plumbing for the identity service contract.
//!
//! This module owns the wire primitives only: a validated HTTPS origin, a bounded request and
//! response, the injectable transport, the secret wrapper and the mapping from the frozen
//! `ErrorCode` to a [`Refusal`]. It carries no account, operation or settlement endpoint.
//!
//! Safety rules:
//! - Credentials travel only in the contract's authentication headers. They never enter a URL,
//!   `Debug`, `Display`, an error message, or a response excerpt.
//! - Production is HTTPS-only. Redirects are disabled so a credential cannot follow a redirect.
//! - Responses are bounded in bytes and time. A transport, integrity, or ambiguous failure is a
//!   fail-closed [`RefusalCode::AuthUnavailable`]; it never grants authority.
//! - HTTP status is transport metadata only. Business meaning comes from the frozen `ErrorCode`.
//!
//! P1 TRACE limit: hosts must not enable TRACE during credential requests. The guard cannot
//! prevent a host from re-enabling raw wire logging, and may overwrite a later host level
//! change when it restores the previous level.

use std::fmt;
use std::time::Duration;

use serde_json::Value;
use intcad_entitlement::{ErrorCode, Refusal, RefusalCode};

/// Frozen protocol version from the pinned manifest.
pub const PROTOCOL_VERSION: &str = "intcad-auth/1.0";
/// Hard response-size cap. Responses are far smaller.
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// A credential value whose `Debug` and `Display` never reveal the secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Only the credential store or an authentication header builder may call this.
    pub fn expose_secret(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(<redacted>)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<redacted>")
    }
}

/// One HTTP request. Authentication header values are deliberately omitted from `Debug`.
#[derive(Clone)]
pub struct WireRequest {
    method: &'static str,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<Vec<u8>>,
    timeout: Option<Duration>,
}

impl WireRequest {
    /// Build one request from the host composition. New call sites must take the URL from a
    /// validated [`WireConnection`] and must not put a credential in the URL.
    pub(crate) fn new(method: &'static str, url: String, headers: Vec<(String, String)>, body: Option<Vec<u8>>) -> Self {
        Self { method, url, headers, body, timeout: None }
    }

    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    pub fn method(&self) -> &'static str {
        self.method
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }

    pub fn header_names(&self) -> impl Iterator<Item = &str> {
        self.headers.iter().map(|(key, _)| key.as_str())
    }

    pub fn body(&self) -> Option<&[u8]> {
        self.body.as_deref()
    }
}

impl fmt::Debug for WireRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WireRequest")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("header_names", &self.header_names().collect::<Vec<_>>())
            .field("body_bytes", &self.body.as_ref().map_or(0, Vec::len))
            .finish()
    }
}

/// A bounded HTTP response. The body is omitted from `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct WireResponse {
    status: u16,
    body: Vec<u8>,
    retry_after: Option<Duration>,
}

impl WireResponse {
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self { status, body: body.into(), retry_after: None }
    }

    pub(crate) fn retry_after(&self) -> Option<Duration> {
        self.retry_after
    }

    pub fn status(&self) -> u16 {
        self.status
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

impl fmt::Debug for WireResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("WireResponse").field("status", &self.status).field("body_bytes", &self.body.len()).finish()
    }
}

/// Why a request could not be completed. Details are never surfaced to callers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransportFailure {
    Timeout,
    Network,
    Tls,
    Redirected,
    BodyTooLarge,
}

/// The injectable HTTP boundary. Scripted transports implement the same trait in tests.
pub trait Transport {
    fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure>;
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
        (**self).send(request)
    }
}

impl<T: Transport + ?Sized> Transport for std::sync::Arc<T> {
    fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
        (**self).send(request)
    }
}

impl<T: Transport + ?Sized> Transport for &T {
    fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
        (**self).send(request)
    }
}

/// HTTPS transport built on `ureq`, with OS certificates, no redirects, and hard bounds.
#[derive(Clone, Debug)]
pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new() -> Self {
        Self::with_limits(Duration::from_secs(30), Duration::from_secs(10))
    }

    /// A transport for one bounded check. The caller supplies both the total and connect
    /// limits; TLS verification, HTTPS-only and zero redirects are unchanged.
    pub fn with_limits(total: Duration, connect: Duration) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(true)
            .http_status_as_error(false)
            .max_redirects(0)
            .timeout_global(Some(total))
            .timeout_connect(Some(connect))
            .user_agent("intcad-account")
            .build()
            .into();
        Self { agent }
    }
}

impl Default for UreqTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// `ureq-proto` traces raw wire bytes. Suppress trace process-wide for the
/// lifetime of credential-bearing HTTP exchanges (including body reads).
/// Overlapping requests share the saved level, without serializing their I/O.
/// The host should not change the global log level during these exchanges.
pub(crate) struct SuppressWireTrace;

static WIRE_TRACE: std::sync::Mutex<(usize, log::LevelFilter)> = std::sync::Mutex::new((0, log::LevelFilter::Off));

impl SuppressWireTrace {
    pub(crate) fn new() -> Self {
        let mut state = WIRE_TRACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.0 == 0 {
            state.1 = log::max_level();
            log::set_max_level(state.1.min(log::LevelFilter::Debug));
        }
        state.0 += 1;
        Self
    }
}

impl Drop for SuppressWireTrace {
    fn drop(&mut self) {
        let mut state = WIRE_TRACE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        state.0 -= 1;
        if state.0 == 0 {
            log::set_max_level(state.1);
        }
    }
}

impl Transport for UreqTransport {
    fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
        let _trace = SuppressWireTrace::new();
        let mut response = match request.method {
            "GET" => {
                let mut outgoing = self.agent.get(&request.url);
                if let Some(timeout) = request.timeout {
                    outgoing = outgoing.config().timeout_global(Some(timeout)).timeout_connect(Some(timeout)).build();
                }
                for (name, value) in &request.headers {
                    outgoing = outgoing.header(name, value);
                }
                outgoing.call()
            }
            "POST" => {
                let body = request.body.as_deref().ok_or(TransportFailure::Network)?;
                let mut outgoing = self.agent.post(&request.url);
                for (name, value) in &request.headers {
                    outgoing = outgoing.header(name, value);
                }
                outgoing.send(body)
            }
            _ => return Err(TransportFailure::Network),
        }
        .map_err(map_ureq_error)?;
        let status = response.status().as_u16();
        let retry_after =
            response.headers().get("Retry-After").and_then(|value| value.to_str().ok()).and_then(crate::identity_transport::parse_retry_after);
        let body = response.body_mut().with_config().limit(MAX_RESPONSE_BYTES as u64).read_to_vec().map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => TransportFailure::BodyTooLarge,
            _ => TransportFailure::Network,
        })?;
        Ok(WireResponse { status, body, retry_after })
    }
}

fn map_ureq_error(error: ureq::Error) -> TransportFailure {
    match error {
        ureq::Error::Timeout(_) => TransportFailure::Timeout,
        ureq::Error::Tls(_) => TransportFailure::Tls,
        ureq::Error::RedirectFailed | ureq::Error::TooManyRedirects => TransportFailure::Redirected,
        ureq::Error::BodyExceedsLimit(_) => TransportFailure::BodyTooLarge,
        ureq::Error::StatusCode(_)
        | ureq::Error::Http(_)
        | ureq::Error::BadUri(_)
        | ureq::Error::InvalidProxyUrl
        | ureq::Error::Protocol(_)
        | ureq::Error::Io(_)
        | ureq::Error::HostNotFound
        | ureq::Error::ConnectionFailed => TransportFailure::Network,
        // `ureq::Error` is non-exhaustive; new variants fail closed as a network failure.
        _ => TransportFailure::Network,
    }
}

/// A validated base URL and version headers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireConnection {
    base_url: String,
    client_version: String,
}

impl WireConnection {
    /// Normalize a configured product origin to the keyring namespace shared with desktop.
    pub fn product_origin(origin: &str, client_version: &str) -> Result<Self, HttpConfigError> {
        let validated = Self::new(origin, client_version)?;
        if origin.contains(['\\', '%']) {
            return Err(HttpConfigError::MalformedBaseUrl);
        }
        let uri: ureq::http::Uri = validated.base_url().parse().map_err(|_| HttpConfigError::MalformedBaseUrl)?;
        let authority = uri.authority().ok_or(HttpConfigError::MalformedBaseUrl)?;
        let host = authority.host().to_ascii_lowercase();
        if host.is_empty() {
            return Err(HttpConfigError::MalformedBaseUrl);
        }
        let port = authority.as_str().strip_prefix(authority.host()).ok_or(HttpConfigError::MalformedBaseUrl)?;
        let suffix = if port.is_empty() {
            String::new()
        } else {
            match port.strip_prefix(':').and_then(|value| value.parse::<u16>().ok()) {
                Some(443) => String::new(),
                Some(port) if port != 0 => format!(":{port}"),
                _ => return Err(HttpConfigError::MalformedBaseUrl),
            }
        };
        Self::new(format!("https://{host}{suffix}"), client_version)
    }

    /// Production connections are HTTPS-only. The base URL may contain only a host and an optional
    /// `/` path: no credentials, query, fragment, path prefix, or plain HTTP.
    pub fn new(base_url: impl Into<String>, client_version: impl Into<String>) -> Result<Self, HttpConfigError> {
        let base_url = base_url.into();
        let client_version = client_version.into();
        if client_version.trim().is_empty() {
            return Err(HttpConfigError::EmptyClientVersion);
        }
        let rest = base_url.strip_prefix("https://").ok_or(HttpConfigError::NotHttps)?;
        if rest.is_empty() || rest.starts_with('/') {
            return Err(HttpConfigError::MalformedBaseUrl);
        }
        if rest.contains('@') || rest.contains('?') || rest.contains('#') || rest.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(HttpConfigError::MalformedBaseUrl);
        }
        let authority_end = rest.find('/').unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        let path = &rest[authority_end..];
        if authority.is_empty() || !(path.is_empty() || path == "/") {
            return Err(HttpConfigError::MalformedBaseUrl);
        }
        Ok(Self { base_url: format!("https://{authority}"), client_version })
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn client_version(&self) -> &str {
        &self.client_version
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpConfigError {
    NotHttps,
    MalformedBaseUrl,
    EmptyClientVersion,
}

impl fmt::Display for HttpConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotHttps => "the account service URL must use HTTPS",
            Self::MalformedBaseUrl => "the account service URL is malformed",
            Self::EmptyClientVersion => "the client version must not be empty",
        })
    }
}

impl std::error::Error for HttpConfigError {}

pub(crate) fn refusal(code: RefusalCode) -> Refusal {
    Refusal::new(code, message(code))
}

fn message(code: RefusalCode) -> &'static str {
    match code {
        RefusalCode::AuthRequired => "authentication is required",
        RefusalCode::EmailUnverified => "the account email is not verified",
        RefusalCode::AccountDisabled => "the account is disabled",
        RefusalCode::CapabilityDenied => "the capability is not authorized",
        RefusalCode::VersionUnsupported => "the client version is not supported",
        RefusalCode::ProtocolUnsupported => "the protocol version is not supported",
        RefusalCode::UnsafeToStart => "no verified safe stop bound is available",
        RefusalCode::AuthUnavailable => "the authorization service is unavailable",
    }
}

pub(crate) fn error_refusal(status: u16, value: &Value) -> Refusal {
    let Some(raw) = value.pointer("/error/code").and_then(Value::as_str) else {
        return generic_status_refusal(status);
    };
    let Some(code) = parse_error_code(raw) else {
        return generic_status_refusal(status);
    };
    match Refusal::from_wire(code) {
        Ok(code) => refusal(code),
        Err(_) => generic_status_refusal(status),
    }
}

/// Only the contract's generic 401 may be inferred from the transport status. Every other status
/// needs an explicit frozen `ErrorCode`; otherwise the exchange fails closed.
fn generic_status_refusal(status: u16) -> Refusal {
    if status == 401 { refusal(RefusalCode::AuthRequired) } else { refusal(RefusalCode::AuthUnavailable) }
}

fn parse_error_code(raw: &str) -> Option<ErrorCode> {
    Some(match raw {
        "INVALID_REQUEST" => ErrorCode::InvalidRequest,
        "AUTH_REQUIRED" => ErrorCode::AuthRequired,
        "ACCOUNT_DISABLED" => ErrorCode::AccountDisabled,
        "EMAIL_UNVERIFIED" => ErrorCode::EmailUnverified,
        "CAPABILITY_DENIED" => ErrorCode::CapabilityDenied,
        "VERSION_UNSUPPORTED" => ErrorCode::VersionUnsupported,
        "PROTOCOL_UNSUPPORTED" => ErrorCode::ProtocolUnsupported,
        "UNSAFE_TO_START" => ErrorCode::UnsafeToStart,
        "AUTH_UNAVAILABLE" => ErrorCode::AuthUnavailable,
        "INTERNAL_ERROR" => ErrorCode::InternalError,
        _ => return None,
    })
}
