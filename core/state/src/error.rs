use thiserror::Error;

/// Errors from applying a command.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The command referenced a tab that does not exist.
    #[error("unknown tab {0}")]
    UnknownTab(u64),
}
