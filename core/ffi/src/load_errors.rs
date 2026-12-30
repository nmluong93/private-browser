#![forbid(unsafe_code)]
//! Failed page loads and the HTTPS-only fallback (ADR 0013).

use std::sync::Arc;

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
    /// A known phishing or malware site; the adapter refused to load it.
    DangerousSite,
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
            E::DangerousSite => Self::DangerousSite,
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
            K::DangerousSite => Self::DangerousSite,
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
    /// Dispatch `Stop`: the page behind the warning shows again. Label it
    /// like `GoBack`.
    ReturnToPage,
    /// Call `BrowserCore::open_dangerous_site`. Never highlighted.
    OpenDangerousSite,
}

impl From<api::ErrorAction> for ErrorActionKind {
    fn from(a: api::ErrorAction) -> Self {
        match a {
            api::ErrorAction::Retry => Self::Retry,
            api::ErrorAction::GoBack => Self::GoBack,
            api::ErrorAction::CloseTab => Self::CloseTab,
            api::ErrorAction::ContinueOverHttp => Self::ContinueOverHttp,
            api::ErrorAction::ReturnToPage => Self::ReturnToPage,
            api::ErrorAction::OpenDangerousSite => Self::OpenDangerousSite,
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

/// Knows the dangerous sites (ADR 0032). It never waits for the core, so
/// engine callbacks may ask it at any time, on any thread.
#[derive(uniffi::Object)]
pub struct SiteGuard {
    inner: api::SiteGuard,
}

#[uniffi::export]
impl SiteGuard {
    /// Use this list (`tools/lists/dangerous.py` makes it). Takes a few
    /// milliseconds: call it on a background thread, before the first page
    /// loads. On error the list in use stays.
    pub fn load(&self, list: Vec<u8>) -> Result<(), BrowserError> {
        Ok(self.inner.load(&list)?)
    }

    /// Whether to refuse loading `url` in a tab and report
    /// `LoadErrorKind::DangerousSite`. Ask for the main page and for frames,
    /// redirects included.
    pub fn refuses(&self, url: String, private: bool) -> bool {
        self.inner.refuses(&url, private)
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

    /// Open the page behind a `DangerousSite` warning and stop warning about
    /// that host for this session (in private or normal tabs only, like the
    /// tab). Only on the user's tap on `OpenDangerousSite`.
    pub fn open_dangerous_site(&self, tab: u64) -> Result<BrowserSnapshot, BrowserError> {
        Ok(BrowserSnapshot::from(
            &self.lock().open_dangerous_site(TabId(tab))?,
        ))
    }

    /// The handle to ask before every page load.
    pub fn site_guard(&self) -> Arc<SiteGuard> {
        Arc::new(SiteGuard {
            inner: self.lock().site_guard(),
        })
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
            E::DangerousSite,
            E::Other,
        ] {
            assert_eq!(api::LoadError::from(LoadErrorKind::from(e)), e);
        }
    }
}
