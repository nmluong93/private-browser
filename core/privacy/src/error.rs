use thiserror::Error;

/// Errors from privacy operations. Messages never include the URL itself.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The input is not an absolute URL.
    #[error("invalid URL")]
    InvalidUrl,
}
