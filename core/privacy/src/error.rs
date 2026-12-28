use thiserror::Error;

/// Errors from privacy operations. Messages never include the URL itself.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The input is not an absolute URL.
    #[error("invalid URL")]
    InvalidUrl,
    /// The URL scheme is not one the browser navigates to (only http and https).
    #[error("URL scheme not allowed")]
    DisallowedScheme,
    /// The address-bar input is empty.
    #[error("empty input")]
    EmptyInput,
    /// The address-bar input is longer than the limit.
    #[error("input too long")]
    InputTooLong,
    /// The per-site permission list is full.
    #[error("too many sites")]
    TooManySites,
    /// The zoom is not one of the zoom steps.
    #[error("invalid zoom")]
    InvalidZoom,
}
