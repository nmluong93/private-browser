use thiserror::Error;

/// Why a video cannot be downloaded. Carries no URL.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Error {
    /// The manifest is not what it says it is.
    #[error("manifest is malformed")]
    Malformed,
    /// The manifest or the video it describes is over the limits.
    #[error("manifest is too large")]
    TooLarge,
    /// The video is under copy protection (DRM), which is never bypassed.
    #[error("video is protected")]
    Protected,
    /// The video is still being broadcast.
    #[error("video is live")]
    Live,
    /// A valid manifest that uses something this crate does not read.
    #[error("stream is not supported")]
    Unsupported,
}
