use intcad_entitlement::RefusalCode;
use serde_json::Value;

use crate::credentials::ProductExchangeError;
use crate::http::{MAX_RESPONSE_BYTES, PROTOCOL_VERSION, Secret, Transport, TransportFailure, WireConnection, WireRequest, error_refusal};
use crate::identity::{REQUEST_TIMEOUT, SessionVerifier, VerifiedSession, VerifyError};
use crate::session_verification::verified_account;

/// Verifies the product account for an access token using the configured identity endpoint.
///
/// The identity response cannot prove that two tokens belong to the same login.
/// It supplies the product account only, even when the lifecycle's refresh policy
/// retains a previously established local binding.
pub struct StatusSessionVerifier<T: Transport> {
    transport: T,
    connection: WireConnection,
}

impl<T: Transport> StatusSessionVerifier<T> {
    pub fn new(transport: T, connection: WireConnection) -> Self {
        Self { transport, connection }
    }
}

impl<T: Transport + Send + Sync> SessionVerifier for StatusSessionVerifier<T> {
    fn verify(&self, access: &Secret) -> Result<VerifiedSession, VerifyError> {
        let request = WireRequest::new(
            "GET",
            self.connection.url("/identity/session"),
            vec![
                ("Accept".to_owned(), "application/json".to_owned()),
                ("X-Client-Version".to_owned(), self.connection.client_version().to_owned()),
                ("X-Protocol-Version".to_owned(), PROTOCOL_VERSION.to_owned()),
                ("Authorization".to_owned(), format!("Bearer {}", access.expose_secret())),
            ],
            None,
        )
        .with_timeout(REQUEST_TIMEOUT);
        let response = self.transport.send(&request).map_err(|error| match error {
            TransportFailure::BodyTooLarge => VerifyError::Protocol,
            _ => VerifyError::Transient,
        })?;
        if response.body().len() > MAX_RESPONSE_BYTES {
            return Err(VerifyError::Protocol);
        }
        match response.status() {
            408 | 429 | 500..=599 => Err(response.retry_after().map_or(VerifyError::Transient, VerifyError::RetryAfter)),
            200 => {
                let value = serde_json::from_slice(response.body()).map_err(|_| VerifyError::Protocol)?;
                if !has_identity_shape(&value) {
                    return Err(VerifyError::Protocol);
                }
                let account_id = verified_account(&value).map_err(|error| match error {
                    ProductExchangeError::Rejected => VerifyError::Rejected,
                    ProductExchangeError::EmailUnverified => VerifyError::EmailUnverified,
                    ProductExchangeError::VersionUnsupported => VerifyError::VersionUnsupported,
                    ProductExchangeError::Unavailable | ProductExchangeError::NotConfigured => VerifyError::Protocol,
                })?;
                Ok(VerifiedSession { account_id, same_login_binding: None })
            }
            201..=299 => Err(VerifyError::Rejected),
            401 if response.body().trim_ascii().is_empty() => Err(VerifyError::TokenRejected),
            status => {
                let value: Value = serde_json::from_slice(response.body()).map_err(|_| VerifyError::Rejected)?;
                let raw = value.pointer("/error/code").and_then(Value::as_str);
                Err(match error_refusal(status, &value).code {
                    // The generic 401 fallback also covers unknown codes. Only an explicit
                    // auth refusal or a bare 401 justifies rotating a saved token.
                    RefusalCode::AuthRequired if raw == Some("AUTH_REQUIRED") => VerifyError::TokenRejected,
                    // Email verification is a 403 account refusal, never a token rejection.
                    RefusalCode::EmailUnverified if status == 403 && raw == Some("EMAIL_UNVERIFIED") => VerifyError::EmailUnverified,
                    RefusalCode::VersionUnsupported => VerifyError::VersionUnsupported,
                    _ => VerifyError::Rejected,
                })
            }
        }
    }
}

// The frozen business decoder also rejects some missing or mistyped fields.
// Check their shape first so P1 can distinguish malformed identities from denials.
fn has_identity_shape(value: &Value) -> bool {
    ["/account/id", "/account/status", "/protocol/version"].into_iter().all(|path| value.pointer(path).is_some_and(Value::is_string))
        && ["/account/email_verified", "/protocol/supported", "/client/supported", "/eligible"]
            .into_iter()
            .all(|path| value.pointer(path).is_some_and(Value::is_boolean))
        && value.get("reasons").is_some_and(Value::is_array)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use crate::http::WireResponse;

    struct Reply {
        status: u16,
        body: &'static str,
        requests: Mutex<Vec<WireRequest>>,
    }

    impl Reply {
        fn new(status: u16, body: &'static str) -> Self {
            Self { status, body, requests: Mutex::new(Vec::new()) }
        }
    }

    impl Transport for Reply {
        fn send(&self, request: &WireRequest) -> Result<WireResponse, TransportFailure> {
            self.requests.lock().unwrap().push(request.clone());
            Ok(WireResponse::new(self.status, self.body))
        }
    }

    const ACTIVE: &str = r#"{"account":{"id":"acct_0123456789","email_verified":true,"status":"active"},"client":{"version":"1.0.0","supported":true,"min_supported_version":"1.0.0"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":true,"reasons":[]}"#;

    #[test]
    fn identity_distinguishes_pr12_errors_and_rejected_tokens() {
        for (status, body, expected) in [
            (401, "", VerifyError::TokenRejected),
            (401, r#"{"error":{"code":"AUTH_REQUIRED"}}"#, VerifyError::TokenRejected),
            (403, r#"{"error":{"code":"ACCOUNT_DISABLED"}}"#, VerifyError::Rejected),
            (403, r#"{"error":{"code":"EMAIL_UNVERIFIED"}}"#, VerifyError::EmailUnverified),
            (401, r#"{"error":{"code":"EMAIL_UNVERIFIED"}}"#, VerifyError::Rejected),
            (401, r#"{"error":{"code":"UNKNOWN"}}"#, VerifyError::Rejected),
            (400, r#"{"error":{"code":"INVALID_REQUEST"}}"#, VerifyError::Rejected),
            (503, r#"{"error":{"code":"AUTH_UNAVAILABLE"}}"#, VerifyError::Transient),
            (500, r#"{"error":{"code":"INTERNAL_ERROR"}}"#, VerifyError::Transient),
        ] {
            let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
            let verifier = StatusSessionVerifier::new(Reply::new(status, body), connection);
            let error = verifier.verify(&Secret::new("synthetic")).err().unwrap();
            assert_eq!(error, expected, "{status} {body}");
            let requests = verifier.transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 1, "only the identity endpoint is called: {status} {body}");
            assert_eq!(requests[0].url(), "https://api.example/identity/session");
        }
    }

    #[test]
    fn a_200_version_refusal_is_not_a_session_and_never_uses_status() {
        for (body, expected) in [
            (
                r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.2","supported":false,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["VERSION_UNSUPPORTED"]}"#,
                VerifyError::VersionUnsupported,
            ),
            (
                r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":false,"reasons":["ACCOUNT_DISABLED"]}"#,
                VerifyError::Rejected,
            ),
        ] {
            let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
            let verifier = StatusSessionVerifier::new(Reply::new(200, body), connection);
            assert_eq!(verifier.verify(&Secret::new("synthetic")).err(), Some(expected), "{body}");
            let requests = verifier.transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 1);
            assert_eq!(requests[0].url(), "https://api.example/identity/session");
        }
    }

    #[test]
    fn login_without_credit_fields_reuses_the_shared_account() {
        const BODY: &str = r#"{"account":{"id":"acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b","email_verified":true,"status":"active"},"client":{"version":"0.1.4","supported":true,"min_supported_version":"0.1.3"},"protocol":{"version":"intcad-auth/1.0","supported":true,"min_supported_version":"intcad-auth/1.0"},"eligible":true,"reasons":[]}"#;
        assert!(!BODY.contains("balance") && !BODY.contains("held") && !BODY.contains("available"));
        let connection = WireConnection::product_origin("https://api.example", "0.1.4").unwrap();
        let verifier = StatusSessionVerifier::new(Reply::new(200, BODY), connection);
        let first = verifier.verify(&Secret::new("synthetic")).unwrap();
        let second = verifier.verify(&Secret::new("synthetic")).unwrap();
        assert_eq!(first.account_id, "acct_3f2c1e4a-5b6d-4e7f-8a9b-0c1d2e3f4a5b");
        assert_eq!(second.account_id, first.account_id, "the server's shared account id is reused");
        assert!(verifier.transport.requests.lock().unwrap().iter().all(|request| request.url() == "https://api.example/identity/session"));
    }

    #[test]
    fn an_identity_only_session_verifies_the_account() {
        let connection = WireConnection::product_origin("https://api.example", "1.0.0").unwrap();
        let verifier = StatusSessionVerifier::new(Reply::new(200, ACTIVE), connection);
        let verified = verifier.verify(&Secret::new("synthetic")).unwrap();
        assert_eq!(verified.account_id, "acct_0123456789");
        assert!(verified.same_login_binding.is_none());
        let requests = verifier.transport.requests.lock().unwrap();
        assert_eq!(requests.first().unwrap().url(), "https://api.example/identity/session");
    }

    #[test]
    fn a_response_without_the_identity_fields_is_a_protocol_error() {
        for body in [
            r#"{"account":{"id":"acct_0123456789","email_verified":true,"status":"active"}}"#,
            r#"{"account":{"id":"acct_0123456789","status":"active"},"client":{"supported":true},"protocol":{"version":"intcad-auth/1.0","supported":true},"eligible":true,"reasons":[]}"#,
        ] {
            let connection = WireConnection::product_origin("https://api.example", "1.0.0").unwrap();
            let verifier = StatusSessionVerifier::new(Reply::new(200, body), connection);
            assert_eq!(verifier.verify(&Secret::new("synthetic")).err(), Some(VerifyError::Protocol), "{body}");
        }
    }
}
