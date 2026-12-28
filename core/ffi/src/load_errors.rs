#![forbid(unsafe_code)]
//! Failed page loads and the HTTPS-only fallback (ADR 0013).

use pb_api::{self as api, TabId};

use crate::{BrowserCore, BrowserError, BrowserSnapshot};

/// Why a page load failed. Shells map each code to words from their own
/// string resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum LoadErrorKind {
    /// No network connection.
    Offline,
    /// The host name does not resolve.
    HostNotFound,
    /// The server refused or dropped the connection.
    ConnectionFailed,
    /// The server did not answer in time.
    TimedOut,
    /// The secure connection failed; never offer to ignore it.
    InsecureConnection,
    /// The site has no working HTTPS.
    HttpsUnavailable,
    /// Anything else.
    Other,
}

impl From<api::LoadError> for LoadErrorKind {
    fn from(e: api::LoadError) -> Self {
        use api::LoadError as E;
        match e {
            E::Offline => Self::Offline,
            E::HostNotFound => Self::HostNotFound,
            E::ConnectionFailed => Self::ConnectionFailed,
            E::TimedOut => Self::TimedOut,
            E::InsecureConnection => Self::InsecureConnection,
            E::HttpsUnavailable => Self::HttpsUnavailable,
            E::Other => Self::Other,
        }
    }
}

impl From<LoadErrorKind> for api::LoadError {
    fn from(e: LoadErrorKind) -> Self {
        use LoadErrorKind as K;
        match e {
            K::Offline => Self::Offline,
            K::HostNotFound => Self::HostNotFound,
            K::ConnectionFailed => Self::ConnectionFailed,
            K::TimedOut => Self::TimedOut,
            K::InsecureConnection => Self::InsecureConnection,
            K::HttpsUnavailable => Self::HttpsUnavailable,
            K::Other => Self::Other,
        }
    }
}

/// A button on the error page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ErrorActionKind {
    /// Dispatch `Reload`.
    Retry,
    /// Dispatch `GoBack`.
    GoBack,
    /// Dispatch `CloseTab`.
    CloseTab,
    /// Call `BrowserCore::continue_over_http`. Never highlighted.
    ContinueOverHttp,
}

impl From<api::ErrorAction> for ErrorActionKind {
    fn from(a: api::ErrorAction) -> Self {
        match a {
            api::ErrorAction::Retry => Self::Retry,
            api::ErrorAction::GoBack => Self::GoBack,
            api::ErrorAction::CloseTab => Self::CloseTab,
            api::ErrorAction::ContinueOverHttp => Self::ContinueOverHttp,
        }
    }
}

/// What the error page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ErrorPageInfo {
    /// What went wrong.
    pub error: LoadErrorKind,
    /// The highlighted button.
    pub primary: ErrorActionKind,
    /// A second, plain button.
    pub secondary: Option<ErrorActionKind>,
}

impl From<api::ErrorPage> for ErrorPageInfo {
    fn from(p: api::ErrorPage) -> Self {
        Self {
            error: p.error.into(),
            primary: p.primary.into(),
            secondary: p.secondary.map(Into::into),
        }
    }
}

#[uniffi::export]
impl BrowserCore {
    /// The error page for a tab whose last load failed, or `None`.
    pub fn error_page(&self, tab: u64) -> Option<ErrorPageInfo> {
        self.lock().error_page(TabId(tab)).map(Into::into)
    }

    /// Load the failed page over plain HTTP and allow that site over HTTP
    /// for this session (in private or normal tabs only, like the tab).
    /// Only on the user's tap on `ContinueOverHttp`.
    pub fn continue_over_http(&self, tab: u64) -> Result<BrowserSnapshot, BrowserError> {
        Ok(BrowserSnapshot::from(
            &self.lock().continue_over_http(TabId(tab))?,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_load_error_crosses_the_boundary_unchanged() {
        use api::LoadError as E;
        for e in [
            E::Offline,
            E::HostNotFound,
            E::ConnectionFailed,
            E::TimedOut,
            E::InsecureConnection,
            E::HttpsUnavailable,
            E::Other,
        ] {
            assert_eq!(api::LoadError::from(LoadErrorKind::from(e)), e);
        }
    }
}
