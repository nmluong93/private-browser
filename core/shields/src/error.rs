use thiserror::Error;

/// Errors from the shields pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The engine offers no way to apply content blocking.
    #[error("engine supports no content-blocking strategy")]
    NoSupportedStrategy,
}
