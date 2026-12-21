use thiserror::Error;

/// Error returned by any port adapter.
///
/// Messages must never contain URLs, page content or user identifiers.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PortError {
    /// The referenced tab does not exist in the engine.
    #[error("unknown tab {0}")]
    UnknownTab(u64),
    /// The adapter does not support the requested operation.
    #[error("operation not supported by this adapter")]
    Unsupported,
    /// The platform reported a failure; the string is a short, non-identifying reason.
    #[error("platform failure: {0}")]
    Platform(String),
}
