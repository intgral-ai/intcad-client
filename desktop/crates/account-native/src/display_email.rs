//! The provider email shown for the signed-in account.

use serde_json::Value;

/// Longest address accepted for display, the SMTP path limit (RFC 5321 §4.5.3.1.3).
const MAX_EMAIL_BYTES: usize = 254;

/// The provider's `/user/email` value when it is safe to display, or `None`.
///
/// The value is returned exactly as the provider sent it: no trimming and no case change.
pub fn display_email(value: &Value) -> Option<String> {
    value
        .pointer("/user/email")
        .and_then(Value::as_str)
        .filter(|email| valid_display_email(email))
        .map(str::to_owned)
}

/// Whether `email` may be shown for the account.
///
/// This is a presentation check, not an authentication or deliverability decision: the host
/// shows the value the provider sent. It refuses an empty value, a value without `@`, control
/// characters (they would corrupt terminal and UI output) and anything longer than the SMTP
/// path limit.
pub(crate) fn valid_display_email(email: &str) -> bool {
    !email.is_empty() && email.len() <= MAX_EMAIL_BYTES && email.contains('@') && !email.chars().any(char::is_control)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::{display_email, valid_display_email};
    use serde_json::json;

    #[test]
    fn reads_user_email() {
        assert_eq!(display_email(&json!({"user": {"email": "name@example.com"}})), Some("name@example.com".to_owned()));
        // The provider's value is shown as sent: no trimming and no case change.
        assert_eq!(display_email(&json!({"user": {"email": " Name@Example.COM "}})), Some(" Name@Example.COM ".to_owned()));
    }

    #[test]
    fn rejects_missing_or_non_string() {
        for value in [
            json!({}),
            json!({"user": {}}),
            json!({"user": {"email": 7}}),
            json!({"user": {"email": null}}),
            json!({"user": "name@example.com"}),
            json!("name@example.com"),
        ] {
            assert_eq!(display_email(&value), None, "{value}");
        }
    }

    #[test]
    fn rejects_without_at() {
        for email in ["", "name.example.com", "name"] {
            assert_eq!(display_email(&json!({"user": {"email": email}})), None, "{email}");
            assert!(!valid_display_email(email), "{email}");
        }
    }

    #[test]
    fn rejects_control_characters() {
        for email in ["a\u{7}@b", "a@b\n", "\u{7f}a@b"] {
            assert_eq!(display_email(&json!({"user": {"email": email}})), None, "{email:?}");
            assert!(!valid_display_email(email), "{email:?}");
        }
    }

    #[test]
    fn rejects_over_254_bytes() {
        let at_limit = format!("{}@example.com", "a".repeat(242));
        assert_eq!(at_limit.len(), 254);
        assert_eq!(display_email(&json!({"user": {"email": at_limit.clone()}})), Some(at_limit));
        let over_limit = format!("{}@example.com", "a".repeat(243));
        assert_eq!(over_limit.len(), 255);
        assert_eq!(display_email(&json!({"user": {"email": over_limit.clone()}})), None);
        assert!(!valid_display_email(&over_limit));
    }
}
