use thiserror::Error;

/// Why saved data (settings or session) could not be read. Carries no data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum DataError {
    /// The bytes are not the expected format.
    #[error("data is malformed")]
    Malformed,
    /// The data was written by a newer version.
    #[error("data version is not supported")]
    UnsupportedVersion,
    /// The data is larger than the limit for its kind.
    #[error("data is too large")]
    TooLarge,
}

/// Errors surfaced to shells.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The command was invalid for the current state.
    #[error(transparent)]
    State(#[from] pb_state::Error),
    /// A URL or address-bar input was rejected.
    #[error(transparent)]
    Privacy(#[from] pb_privacy::Error),
    /// Content blocking failed or a site exception was invalid.
    #[error(transparent)]
    Shields(#[from] pb_shields::Error),
    /// The engine adapter failed.
    #[error(transparent)]
    Port(#[from] pb_ports::PortError),
    /// Saved settings or session data could not be read.
    #[error(transparent)]
    Data(#[from] DataError),
    /// The encrypted history and bookmarks store failed.
    #[error(transparent)]
    Store(#[from] pb_data::Error),
    /// Burn closed every tab, but the final deletion of website data
    /// failed; burning again finishes it.
    #[error("burn did not finish; try again")]
    BurnIncomplete,
    /// The tab shows no web page, so it has no site to configure.
    #[error("tab is not showing a web page")]
    NotAWebPage,
    /// The operation would save data about a private tab.
    #[error("not available in private tabs")]
    PrivateTab,
    /// Fingerprinting protection is on but has no session keys yet: call
    /// `Core::start_fingerprinting` at launch.
    #[error("fingerprinting protection not started")]
    FingerprintingNotStarted,
    /// The tab's last load did not fail for lack of HTTPS, so there is no
    /// plain-HTTP fallback to offer.
    #[error("no HTTP fallback for this page")]
    NoHttpFallback,
    /// The tab does not show the warning about a dangerous site, so there
    /// is nothing to open anyway.
    #[error("no warning to pass on this page")]
    NoSiteWarning,
    /// A value the shell supplied is malformed (e.g. an app version).
    #[error("invalid input")]
    InvalidInput,
    /// The tab left the site a permission prompt named; nothing was
    /// remembered and the request should be refused.
    #[error("the tab is on another site")]
    PermissionSiteChanged,
}
