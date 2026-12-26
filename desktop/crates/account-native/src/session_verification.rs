//! Server-verified product session activation for the documented WorkOS scheme.
//!
//! The account server accepts a WorkOS session access token as the product credential only after
//! it verifies the token's RS256 signature against WorkOS's per-client JWKS, validates the signed
//! claims and reads the WorkOS user record with its server-side API key. The client does not
//! reimplement any of that. It sends the provider token to the configured product service origin
//! as a bearer and activates a product session only when `GET /identity/session` returns an
//! active identity whose consumed fields pass the checks below. It is not a general status
//! decoder: it does not interpret capabilities, policy metadata or snapshot timestamps, and the
//! response carries no balance, hold or entitlement figures.
//!
//! This is not implicit token promotion:
//! - a completed provider login alone never activates or persists a product session;
//! - only an explicit [`ProductSessionExchange`] call activates a product session; the desktop
//!   restart presentation check reuses [`verified_account`] without activating or writing one;
//! - a non-200 response, a disabled/deleted account, an unverified email, unsupported client or
//!   protocol metadata, an invalid account identifier or a malformed response leaves the session
//!   inactive;
//! - transport, size and JSON failures fail closed as unavailable.
//!
//! The exchange deliberately does not parse the token, infer an expiry, choose a service origin or
//! mint any other credential. The product session is the exact provider token because that is the
//! reviewed server scheme; it is written only after the server's identity response confirms it.

use serde_json::Value;
use intcad_entitlement::RefusalCode;

use crate::credentials::{ProductExchangeError, ProductSession, ProductSessionExchange, ProviderSession};
use crate::http::{MAX_RESPONSE_BYTES, PROTOCOL_VERSION, Secret, Transport, WireConnection, WireRequest, error_refusal};

/// A [`ProductSessionExchange`] that asks the configured product service to verify the WorkOS
/// session access token before activation.
///
/// The caller supplies an already validated HTTPS [`WireConnection`]; this type never derives an
/// origin from a token, a response or an environment heuristic. Test callers inject a scripted
/// [`Transport`]; production callers use the existing native transport.
pub struct ServerVerifiedProductSession<T: Transport> {
    transport: T,
    connection: WireConnection,
}

impl<T: Transport> ServerVerifiedProductSession<T> {
    pub fn new(transport: T, connection: WireConnection) -> Self {
        Self { transport, connection }
    }

    #[cfg(test)]
    pub(crate) fn transport(&self) -> &T {
        &self.transport
    }
}

impl<T: Transport> ProductSessionExchange for ServerVerifiedProductSession<T> {
    fn exchange(&self, provider: &ProviderSession) -> Result<ProductSession, ProductExchangeError> {
        let token = provider.access_token();
        if token.is_empty() || token.expose_secret().bytes().any(|byte| byte == b'\r' || byte == b'\n' || byte == 0) {
            return Err(ProductExchangeError::Rejected);
        }

        let request = WireRequest::new(
            "GET",
            self.connection.url("/identity/session"),
            vec![
                ("Accept".to_owned(), "application/json".to_owned()),
                ("X-Client-Version".to_owned(), self.connection.client_version().to_owned()),
                ("X-Protocol-Version".to_owned(), PROTOCOL_VERSION.to_owned()),
                ("Authorization".to_owned(), format!("Bearer {}", token.expose_secret())),
            ],
            None,
        );

        let response = self.transport.send(&request).map_err(|_| ProductExchangeError::Unavailable)?;
        if response.body().len() > MAX_RESPONSE_BYTES {
            return Err(ProductExchangeError::Unavailable);
        }
        let status = response.status();
        if status != 200 {
            let refusal = serde_json::from_slice::<Value>(response.body()).ok().map(|value| error_refusal(status, &value).code);
            return Err(match status {
                403 if refusal == Some(RefusalCode::EmailUnverified) => ProductExchangeError::EmailUnverified,
                408 | 429 | 500..=599 => ProductExchangeError::Unavailable,
                _ if refusal == Some(RefusalCode::VersionUnsupported) => ProductExchangeError::VersionUnsupported,
                _ => ProductExchangeError::Rejected,
            });
        }
        let value: Value = serde_json::from_slice(response.body()).map_err(|_| ProductExchangeError::Unavailable)?;
        verified_account(&value).map(|account| ProductSession::from_trusted_exchange(account, Secret::new(token.expose_secret().to_owned()), None))
    }
}

/// Accept only the consumed identity fields that prove an active, verified account for this
/// client and protocol. The checks are:
///
/// - `/account/id` matches `^acct_[A-Za-z0-9_-]{8,64}$`;
/// - `/account/status` is `active` and `/account/email_verified` is `true`;
/// - `/protocol/version` is the frozen protocol and `/protocol/supported` is `true`;
/// - `/client/supported` is `true`, or `false` with `eligible` false and a `VERSION_UNSUPPORTED`
///   reason, which is reported as a version refusal;
/// - `eligible` is `true` and `reasons` is empty (a local fail-closed precondition, not a
///   capability or entitlement decision).
///
/// Other response members, including any unknown extra fields, are deliberately not decoded
/// here. A missing, inconsistent, unsupported or out-of-grammar consumed value is a refusal.
pub(crate) fn verified_account(value: &Value) -> Result<String, ProductExchangeError> {
    let account =
        value.pointer("/account/id").and_then(Value::as_str).filter(|account| valid_account(account)).ok_or(ProductExchangeError::Unavailable)?;
    if value.pointer("/account/status").and_then(Value::as_str) != Some("active")
        || !value.pointer("/account/email_verified").and_then(Value::as_bool).unwrap_or(false)
    {
        return Err(ProductExchangeError::Rejected);
    }
    if client_version_refused(value) {
        return Err(ProductExchangeError::VersionUnsupported);
    }
    if value.pointer("/protocol/version").and_then(Value::as_str) != Some(PROTOCOL_VERSION)
        || !value.pointer("/protocol/supported").and_then(Value::as_bool).unwrap_or(false)
        || value.pointer("/client/supported").and_then(Value::as_bool) != Some(true)
    {
        return Err(ProductExchangeError::Rejected);
    }
    if !value.get("eligible").and_then(Value::as_bool).unwrap_or(false) || !value.get("reasons").and_then(Value::as_array).is_some_and(Vec::is_empty)
    {
        return Err(ProductExchangeError::Rejected);
    }
    Ok(account.to_owned())
}

/// The server's 200 version refusal: an ineligible client that names `VERSION_UNSUPPORTED`.
/// The same classification applies when the protocol is also unsupported.
fn client_version_refused(value: &Value) -> bool {
    value.pointer("/client/supported").and_then(Value::as_bool) == Some(false)
        && value.get("eligible").and_then(Value::as_bool) == Some(false)
        && value
            .get("reasons")
            .and_then(Value::as_array)
            .is_some_and(|reasons| reasons.iter().any(|reason| reason == "VERSION_UNSUPPORTED"))
}

/// The server account id must match the frozen `^acct_[A-Za-z0-9_-]{8,64}$` grammar. This is
/// shape validation only; it makes no claim about the WorkOS identity mapping, which only the
/// server verified.
pub(crate) fn valid_account(account: &str) -> bool {
    account.strip_prefix("acct_").is_some_and(|suffix| {
        (8..=64).contains(&suffix.len()) && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use crate::http::{TransportFailure, WireResponse};

    struct Recorded {
        status: u16,
        body: String,
        requests: RefCell<Vec<WireRequest>>,
    }

    impl Recorded {
        fn new(status: u16, body: impl Into<String>) -> Self {
            Self { status, body: body.into(), requests: RefCell::new(Vec::new()) }
        }
    }

    impl Transport for Recorded {
        fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
            self.requests.borrow_mut().push(request.clone());
            Ok(WireResponse::new(self.status, self.body.clone()))
        }
    }

    fn body(extra: &str) -> String {
        format!(
            r#"{{"account":{{"id":"acct_0123456789","email_verified":true,"status":"active"}},"client":{{"version":"1.0.0","supported":true,"min_supported_version":"1.0.0"}},"protocol":{{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"}},"eligible":true,"reasons":[]{extra}}}"#
        )
    }

    #[test]
    fn the_identity_session_request_targets_the_identity_endpoint() {
        let connection = WireConnection::product_origin("https://api.example", "1.0.0").unwrap();
        let exchange = ServerVerifiedProductSession::new(Recorded::new(200, body("")), connection);
        let provider = ProviderSession::from_authorized("user_01".to_owned(), Secret::new("synthetic"));
        exchange.exchange(&provider).unwrap();
        let requests = exchange.transport().requests.borrow();
        let request = requests.first().unwrap();
        assert_eq!(request.method(), "GET");
        assert_eq!(request.url(), "https://api.example/identity/session");
        assert_eq!(request.header("X-Client-Version"), Some("1.0.0"));
        assert_eq!(request.header("X-Protocol-Version"), Some("intcad-auth/1.0"));
        assert_eq!(request.header("Authorization"), Some("Bearer synthetic"));
    }

    const SHARED_ACCOUNT: &str = "acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b";
    const ACTIVE: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":true,"reasons":[]}"#;
    const VERSION_UNSUPPORTED: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.2","supported":false,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["VERSION_UNSUPPORTED"]}"#;
    const PROTOCOL_UNSUPPORTED: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":false,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["PROTOCOL_UNSUPPORTED"]}"#;
    const BOTH_UNSUPPORTED: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.2","supported":false,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":false,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["VERSION_UNSUPPORTED","PROTOCOL_UNSUPPORTED"]}"#;
    const INELIGIBLE: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["ACCOUNT_DISABLED"]}"#;

    #[test]
    fn pr12_errors_are_classified_without_falling_back_to_status() {
        let provider = ProviderSession::from_authorized("user_01".to_owned(), Secret::new("synthetic"));
        for (status, body, expected) in [
            (401, r#"{"error":{"code":"AUTH_REQUIRED"}}"#, ProductExchangeError::Rejected),
            (400, r#"{"error":{"code":"INVALID_REQUEST"}}"#, ProductExchangeError::Rejected),
            (403, r#"{"error":{"code":"ACCOUNT_DISABLED"}}"#, ProductExchangeError::Rejected),
            (403, r#"{"error":{"code":"EMAIL_UNVERIFIED"}}"#, ProductExchangeError::EmailUnverified),
            (503, r#"{"error":{"code":"AUTH_UNAVAILABLE"}}"#, ProductExchangeError::Unavailable),
        ] {
            let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
            let exchange = ServerVerifiedProductSession::new(Recorded::new(status, body), connection);
            assert_eq!(exchange.exchange(&provider).unwrap_err(), expected, "{status} {body}");
            let requests = exchange.transport().requests.borrow();
            assert_eq!(requests.len(), 1, "only the identity endpoint is called: {status} {body}");
            assert_eq!(requests[0].url(), "https://api.example/identity/session");
        }
    }

    #[test]
    fn a_200_ineligible_or_unsupported_identity_is_never_a_session() {
        let provider = ProviderSession::from_authorized("user_01".to_owned(), Secret::new("synthetic"));
        for (body, expected) in [
            (VERSION_UNSUPPORTED, ProductExchangeError::VersionUnsupported),
            (BOTH_UNSUPPORTED, ProductExchangeError::VersionUnsupported),
            (PROTOCOL_UNSUPPORTED, ProductExchangeError::Rejected),
            (INELIGIBLE, ProductExchangeError::Rejected),
        ] {
            let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
            let exchange = ServerVerifiedProductSession::new(Recorded::new(200, body), connection);
            assert_eq!(exchange.exchange(&provider).unwrap_err(), expected, "{body}");
            assert_eq!(exchange.transport().requests.borrow().len(), 1);
        }
    }

    #[test]
    fn login_without_credit_fields_reuses_the_shared_account() {
        assert!(!ACTIVE.contains("balance") && !ACTIVE.contains("held") && !ACTIVE.contains("available"));
        let provider = ProviderSession::from_authorized("user_01".to_owned(), Secret::new("synthetic"));
        let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
        let first = ServerVerifiedProductSession::new(Recorded::new(200, ACTIVE), connection.clone());
        let session = first.exchange(&provider).unwrap();
        assert_eq!(session.account_id(), SHARED_ACCOUNT);
        assert_eq!(session.product_session().expose_secret(), "synthetic");
        assert_eq!(session.expires_at_unix_seconds(), None);
        let requests = first.transport().requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].url(), "https://api.example/identity/session");
        let second = ServerVerifiedProductSession::new(Recorded::new(200, ACTIVE), connection);
        let again = second.exchange(&provider).unwrap();
        assert_eq!(again.account_id(), session.account_id(), "the server's shared account id is reused");
    }

    #[test]
    fn identity_only_and_unknown_extra_fields_are_accepted() {
        for extra in ["", r#","future":{"balance":12,"held":3,"available":9}"#] {
            let value: Value = serde_json::from_str(&body(extra)).unwrap();
            assert_eq!(verified_account(&value).unwrap(), "acct_0123456789");
        }
    }

    #[test]
    fn a_version_refusal_stays_a_version_refusal() {
        let value = serde_json::json!({
            "account": {"id": "acct_0123456789", "email_verified": true, "status": "active"},
            "client": {"version": "0.0.1", "supported": false, "min_supported_version": "1.0.0"},
            "protocol": {"version": "intcad-auth/1.0", "supported": true, "min_supported_version": "intcad-auth/1.0"},
            "eligible": false,
            "reasons": ["VERSION_UNSUPPORTED"],
        });
        assert_eq!(verified_account(&value), Err(ProductExchangeError::VersionUnsupported));
    }

    #[test]
    fn an_ineligible_identity_is_rejected() {
        let value = serde_json::json!({
            "account": {"id": "acct_0123456789", "email_verified": true, "status": "active"},
            "client": {"version": "1.0.0", "supported": true, "min_supported_version": "1.0.0"},
            "protocol": {"version": "intcad-auth/1.0", "supported": true, "min_supported_version": "intcad-auth/1.0"},
            "eligible": false,
            "reasons": ["ACCOUNT_DISABLED"],
        });
        assert_eq!(verified_account(&value), Err(ProductExchangeError::Rejected));
    }
}
