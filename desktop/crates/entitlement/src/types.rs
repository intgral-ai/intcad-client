//! Value types shared by local authorization and the identity credential store.

/// A local capability kind used for budgeting and diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    Harness,
    Review,
    Dfm,
    Mcp,
    Control,
}

impl Capability {
    /// Short diagnostic name.
    pub fn wire(self) -> &'static str {
        match self {
            Self::Harness => "harness",
            Self::Review => "review",
            Self::Dfm => "dfm",
            Self::Mcp => "mcp",
            Self::Control => "control",
        }
    }
}

/// Wire error codes shared with the identity service.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ErrorCode {
    InvalidRequest,
    AuthRequired,
    AccountDisabled,
    EmailUnverified,
    CapabilityDenied,
    VersionUnsupported,
    ProtocolUnsupported,
    UnsafeToStart,
    AuthUnavailable,
    InternalError,
}

/// A refusal the host or caller can act on. Transport failures are not business refusals.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalCode {
    AuthRequired,
    EmailUnverified,
    AccountDisabled,
    CapabilityDenied,
    VersionUnsupported,
    ProtocolUnsupported,
    UnsafeToStart,
    AuthUnavailable,
}

impl RefusalCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AuthRequired => "AUTH_REQUIRED",
            Self::EmailUnverified => "EMAIL_UNVERIFIED",
            Self::AccountDisabled => "ACCOUNT_DISABLED",
            Self::CapabilityDenied => "CAPABILITY_DENIED",
            Self::VersionUnsupported => "VERSION_UNSUPPORTED",
            Self::ProtocolUnsupported => "PROTOCOL_UNSUPPORTED",
            Self::UnsafeToStart => "UNSAFE_TO_START",
            Self::AuthUnavailable => "AUTH_UNAVAILABLE",
        }
    }
}

/// `INVALID_REQUEST` and `INTERNAL_ERROR` describe a broken exchange, not a business refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransportError {
    InvalidRequest,
    InternalError,
}

/// A stable refusal code and a human-readable explanation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: RefusalCode,
    pub message: String,
}

impl Refusal {
    pub fn new(code: RefusalCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }

    /// Classify a wire error. Transport failures stay outside the business refusal set.
    pub fn from_wire(code: ErrorCode) -> Result<RefusalCode, TransportError> {
        match code {
            ErrorCode::InvalidRequest => Err(TransportError::InvalidRequest),
            ErrorCode::InternalError => Err(TransportError::InternalError),
            ErrorCode::AuthRequired => Ok(RefusalCode::AuthRequired),
            ErrorCode::AccountDisabled => Ok(RefusalCode::AccountDisabled),
            ErrorCode::EmailUnverified => Ok(RefusalCode::EmailUnverified),
            ErrorCode::CapabilityDenied => Ok(RefusalCode::CapabilityDenied),
            ErrorCode::VersionUnsupported => Ok(RefusalCode::VersionUnsupported),
            ErrorCode::ProtocolUnsupported => Ok(RefusalCode::ProtocolUnsupported),
            ErrorCode::UnsafeToStart => Ok(RefusalCode::UnsafeToStart),
            ErrorCode::AuthUnavailable => Ok(RefusalCode::AuthUnavailable),
        }
    }
}

/// Where a request entered Intcad. Free human entries never reach controlled admission.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EntryCategory {
    HumanGuiFree,
    WebGuiFree,
    Mastra,
    ExternalAcpMcp,
    HeadlessMcp,
    GuiBridgeMcp,
    DirectControl,
    CliDfm,
    ReviewPanel,
    ExternalUiAutomation,
    Unknown,
}

impl EntryCategory {
    pub const CONTROLLED: [Self; 9] = [
        Self::Mastra,
        Self::ExternalAcpMcp,
        Self::HeadlessMcp,
        Self::GuiBridgeMcp,
        Self::DirectControl,
        Self::CliDfm,
        Self::ReviewPanel,
        Self::ExternalUiAutomation,
        Self::Unknown,
    ];

    pub fn is_free(self) -> bool {
        matches!(self, Self::HumanGuiFree | Self::WebGuiFree)
    }
}

/// The measured safe-stop bound for a capability and entry, or a fail-closed default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpperBound {
    Verified(std::time::Duration),
    Unverified,
}

/// Why a credential adapter cannot return, store or delete a secret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CredentialErrorCode {
    NoPersistentCredential,
    Unavailable,
    Internal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CredentialError {
    pub code: CredentialErrorCode,
    pub message: String,
}

/// The OS-protected credential store used by the identity session.
pub trait CredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>, CredentialError>;
    fn set(&mut self, key: &str, secret: &str) -> Result<(), CredentialError>;
    fn delete(&mut self, key: &str) -> Result<(), CredentialError>;
    fn persistent(&self) -> bool;
}
