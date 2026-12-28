#![forbid(unsafe_code)]
//! Find in page across the boundary (ADR 0025).

use pb_api::FindRequest;

/// One find-in-page step for the engine adapter.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FindRequestInfo {
    /// Search for `query` and highlight the first match.
    Start {
        /// What the user typed. Do not log it.
        query: String,
    },
    /// Highlight the next match.
    Next,
    /// Highlight the previous match.
    Previous,
    /// Remove the highlights.
    Stop,
}

// The query is what the user typed: never print it.
impl std::fmt::Debug for FindRequestInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Start { .. } => "Start",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Stop => "Stop",
        })
    }
}

impl From<&FindRequest> for FindRequestInfo {
    fn from(r: &FindRequest) -> Self {
        match r {
            FindRequest::Start(query) => Self::Start {
                query: query.clone(),
            },
            FindRequest::Next => Self::Next,
            FindRequest::Previous => Self::Previous,
            FindRequest::Stop => Self::Stop,
        }
    }
}

impl From<FindRequestInfo> for FindRequest {
    fn from(r: FindRequestInfo) -> Self {
        match r {
            FindRequestInfo::Start { query } => Self::Start(query),
            FindRequestInfo::Next => Self::Next,
            FindRequestInfo::Previous => Self::Previous,
            FindRequestInfo::Stop => Self::Stop,
        }
    }
}

/// Longest find-in-page query the core keeps, in characters.
#[uniffi::export]
pub fn max_find_query_chars() -> u32 {
    u32::try_from(pb_api::MAX_FIND_QUERY_CHARS).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_and_debug_hides_the_query() {
        for r in [
            FindRequest::Start("secret words".into()),
            FindRequest::Next,
            FindRequest::Previous,
            FindRequest::Stop,
        ] {
            let info = FindRequestInfo::from(&r);
            assert!(!format!("{info:?}").contains("secret"));
            assert_eq!(FindRequest::from(info), r);
        }
    }
}
