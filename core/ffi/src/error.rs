#![forbid(unsafe_code)]
//! Errors that cross the FFI boundary. Like the core's errors they carry
//! codes, ids and limits, never URLs or page data.

use pb_api as api;

/// Why a core call failed. Shells map each variant to a plain-language
/// message from their own string resources.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum BrowserError {
    /// The tab does not exist.
    #[error("unknown tab {id}")]
    UnknownTab {
        /// Tab id.
        id: u64,
    },
    /// The tab cannot go back.
    #[error("cannot go back")]
    CannotGoBack,
    /// The tab cannot go forward.
    #[error("cannot go forward")]
    CannotGoForward,
    /// No closed tab to reopen.
    #[error("nothing to reopen")]
    NothingToReopen,
    /// The visible tab cannot be discarded.
    #[error("cannot discard the active tab")]
    CannotDiscardActiveTab,
    /// The tab limit is reached.
    #[error("tab limit of {limit} reached")]
    TooManyTabs {
        /// The limit.
        limit: u64,
    },
    /// The text is not a valid web address.
    #[error("invalid URL")]
    InvalidUrl,
    /// The address uses a scheme the browser never loads.
    #[error("URL scheme not allowed")]
    DisallowedScheme,
    /// The address bar was empty.
    #[error("empty input")]
    EmptyInput,
    /// The address bar input is too long.
    #[error("input too long")]
    InputTooLong,
    /// Not available in private tabs.
    #[error("not available in private tabs")]
    PrivateTab,
    /// The tab shows no web page.
    #[error("not a web page")]
    NotAWebPage,
    /// The page did not fail for lack of HTTPS; nothing to load over HTTP.
    #[error("no HTTP fallback for this page")]
    NoHttpFallback,
    /// The tab shows no warning about a dangerous site.
    #[error("no warning to pass on this page")]
    NoSiteWarning,
    /// Saved data is malformed, too new or too large.
    #[error("saved data could not be read: {reason}")]
    InvalidData {
        /// Short code-like reason.
        reason: String,
    },
    /// Content blocking failed; `reason` holds counts and codes only.
    #[error("shields: {reason}")]
    Shields {
        /// Short reason.
        reason: String,
    },
    /// The engine or shields adapter failed.
    #[error("engine: {reason}")]
    Engine {
        /// Short reason.
        reason: String,
    },
    /// The history and bookmarks store failed; `reason` is a code.
    #[error("storage: {reason}")]
    Storage {
        /// Short code-like reason.
        reason: String,
    },
    /// The bookmark limit is reached.
    #[error("bookmark limit reached")]
    TooManyBookmarks,
    /// A URL or title is too long to store.
    #[error("too long to store")]
    TooLongToStore,
    /// The folder limit is reached.
    #[error("folder limit reached")]
    TooManyFolders,
    /// The folder no longer exists (another window removed it).
    #[error("no such folder")]
    FolderNotFound,
    /// A folder cannot move inside itself.
    #[error("a folder cannot go inside itself")]
    FolderCycle,
    /// Folders would nest deeper than allowed.
    #[error("folders nested too deep")]
    FoldersTooDeep,
    /// Another bookmark already has this URL.
    #[error("already bookmarked")]
    AlreadyBookmarked,
    /// The file is too large to import.
    #[error("file too large")]
    FileTooLarge,
    /// Burn closed every tab but could not finish deleting website data;
    /// ask the user to burn again.
    #[error("burn did not finish")]
    BurnIncomplete,
    /// Compiled rules were already installed; compile again for an update.
    #[error("compiled rules were already installed")]
    RulesAlreadyUsed,
    /// Call `start_fingerprinting` at launch before loading pages.
    #[error("fingerprinting protection not started")]
    FingerprintingNotStarted,
    /// A value passed in is malformed.
    #[error("invalid input")]
    InvalidInput,
    /// Too many sites have remembered permissions.
    #[error("site limit of {limit} reached")]
    TooManySites {
        /// The limit.
        limit: u64,
    },
    /// The tab left the site the permission prompt named: refuse the
    /// request; nothing was remembered.
    #[error("the tab is on another site")]
    PermissionSiteChanged,
}

impl From<api::Error> for BrowserError {
    fn from(e: api::Error) -> Self {
        use api::{PrivacyError as P, StateError as S};
        match e {
            api::Error::State(s) => match s {
                S::UnknownTab(id) => Self::UnknownTab { id },
                S::CannotGoBack(_) => Self::CannotGoBack,
                S::CannotGoForward(_) => Self::CannotGoForward,
                S::NothingToReopen => Self::NothingToReopen,
                S::CannotDiscardActiveTab(_) => Self::CannotDiscardActiveTab,
                S::TooManyTabs { limit } => Self::TooManyTabs {
                    limit: u64::try_from(limit).unwrap_or(u64::MAX),
                },
            },
            api::Error::Privacy(p) => match p {
                P::InvalidUrl => Self::InvalidUrl,
                P::DisallowedScheme => Self::DisallowedScheme,
                P::EmptyInput => Self::EmptyInput,
                P::InputTooLong => Self::InputTooLong,
                P::InvalidZoom => Self::InvalidInput,
                P::TooManySites => Self::TooManySites {
                    limit: u64::try_from(api::MAX_PERMISSION_SITES).unwrap_or(u64::MAX),
                },
            },
            api::Error::Shields(s) => Self::Shields {
                reason: s.to_string(),
            },
            api::Error::Port(p) => Self::Engine {
                reason: p.to_string(),
            },
            api::Error::Data(d) => Self::InvalidData {
                reason: d.to_string(),
            },
            api::Error::Store(d) => match d {
                api::StoreError::TooManyBookmarks => Self::TooManyBookmarks,
                api::StoreError::TooLong => Self::TooLongToStore,
                api::StoreError::TooManyFolders => Self::TooManyFolders,
                api::StoreError::UnknownFolder => Self::FolderNotFound,
                api::StoreError::FolderCycle => Self::FolderCycle,
                api::StoreError::TooDeep => Self::FoldersTooDeep,
                api::StoreError::AlreadyBookmarked => Self::AlreadyBookmarked,
                api::StoreError::TooLarge => Self::FileTooLarge,
                api::StoreError::NotWebUrl => Self::NotAWebPage,
                api::StoreError::InvalidSite => Self::InvalidInput,
                other => Self::Storage {
                    reason: other.to_string(),
                },
            },
            api::Error::BurnIncomplete => Self::BurnIncomplete,
            api::Error::NotAWebPage => Self::NotAWebPage,
            api::Error::NoHttpFallback => Self::NoHttpFallback,
            api::Error::NoSiteWarning => Self::NoSiteWarning,
            api::Error::PrivateTab => Self::PrivateTab,
            api::Error::FingerprintingNotStarted => Self::FingerprintingNotStarted,
            api::Error::InvalidInput => Self::InvalidInput,
            api::Error::PermissionSiteChanged => Self::PermissionSiteChanged,
        }
    }
}

/// Error an adapter implemented in Swift or Kotlin returns.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum AdapterError {
    /// The engine has no such tab.
    #[error("unknown tab {id}")]
    UnknownTab {
        /// Tab id.
        id: u64,
    },
    /// The adapter does not support the operation.
    #[error("unsupported")]
    Unsupported,
    /// The platform failed; `reason` must not contain URLs or user data.
    #[error("platform failure: {reason}")]
    Platform {
        /// Short, non-identifying reason.
        reason: String,
    },
}

impl From<uniffi::UnexpectedUniFFICallbackError> for AdapterError {
    fn from(_: uniffi::UnexpectedUniFFICallbackError) -> Self {
        // The foreign error text may hold anything; keep only the fact.
        Self::Platform {
            reason: "unexpected adapter error".into(),
        }
    }
}

/// Longest adapter failure reason kept, in characters. Reasons come from
/// foreign code and may hold anything; a short code is all the core needs.
pub(crate) const MAX_REASON_CHARS: usize = 64;

impl From<AdapterError> for api::PortError {
    fn from(e: AdapterError) -> Self {
        match e {
            AdapterError::UnknownTab { id } => Self::UnknownTab(id),
            AdapterError::Unsupported => Self::Unsupported,
            AdapterError::Platform { reason } => {
                Self::Platform(reason.chars().take(MAX_REASON_CHARS).collect())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapter_reasons_are_cut_short() {
        let long = AdapterError::Platform {
            reason: "x".repeat(10_000),
        };
        let api::PortError::Platform(reason) = api::PortError::from(long) else {
            panic!("expected a platform error");
        };
        assert_eq!(reason.chars().count(), MAX_REASON_CHARS);
    }
}
