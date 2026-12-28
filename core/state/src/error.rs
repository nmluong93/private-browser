use thiserror::Error;

/// Errors from applying a command. Variants carry ids and limits only.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The command referenced a tab that does not exist.
    #[error("unknown tab {0}")]
    UnknownTab(u64),
    /// The tab has no page to go back to.
    #[error("tab {0} cannot go back")]
    CannotGoBack(u64),
    /// The tab has no page to go forward to.
    #[error("tab {0} cannot go forward")]
    CannotGoForward(u64),
    /// No closed tab is remembered.
    #[error("no closed tab to reopen")]
    NothingToReopen,
    /// The visible tab cannot be discarded.
    #[error("tab {0} is active and cannot be discarded")]
    CannotDiscardActiveTab(u64),
    /// Opening more tabs would pass the limit.
    #[error("tab limit of {limit} reached")]
    TooManyTabs {
        /// The limit.
        limit: usize,
    },
}
