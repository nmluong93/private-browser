use pb_ports::RuleFormat;
use thiserror::Error;

/// Errors from the shields pipeline.
///
/// Variants carry sizes and counts only, never list text or URLs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// The engine offers no way to apply content blocking.
    #[error("engine supports no content-blocking strategy")]
    NoSupportedStrategy,
    /// A filter list is larger than [`MAX_LIST_BYTES`](crate::MAX_LIST_BYTES).
    #[error("filter list is {bytes} bytes, limit is {limit}")]
    ListTooLarge {
        /// Size of the rejected list.
        bytes: usize,
        /// The limit.
        limit: usize,
    },
    /// More lists than [`MAX_LISTS`](crate::MAX_LISTS) were given.
    #[error("{count} filter lists given, limit is {limit}")]
    TooManyLists {
        /// Number of lists given.
        count: usize,
        /// The limit.
        limit: usize,
    },
    /// The compiled rule set exceeds what the target format accepts.
    #[error("{count} compiled rules, the target accepts at most {limit}")]
    TooManyRules {
        /// Number of compiled rules.
        count: usize,
        /// The target's limit.
        limit: usize,
    },
    /// Rules could not be compiled into the target format.
    #[error("rules could not be compiled for the target format")]
    CompileFailed,
    /// Compiled rules do not fit the engine's blocking strategy.
    #[error("compiled rules do not match the engine's blocking strategy")]
    StrategyMismatch,
    /// No compiler exists yet for this declarative format.
    #[error("no compiler for rule format {0:?}")]
    FormatNotImplemented(RuleFormat),
    /// A site exception names something that is not a lowercase host.
    #[error("invalid host for a site exception")]
    InvalidHost,
    /// Adding a site exception would pass the limit.
    #[error("site exception limit of {limit} reached")]
    TooManyExceptions {
        /// The limit.
        limit: usize,
    },
}
