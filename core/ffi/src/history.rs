#![forbid(unsafe_code)]
//! History retention and "clear recent history" for shells.

use pb_api as api;

use crate::{BrowserCore, BrowserData, BrowserError};

/// How long history keeps a page. Shorter is more private.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HistoryRetentionKind {
    /// One day.
    OneDay,
    /// One week.
    OneWeek,
    /// 30 days.
    OneMonth,
    /// 90 days (default).
    ThreeMonths,
    /// One year.
    OneYear,
    /// Until the history limit pushes pages out.
    Forever,
}

impl From<HistoryRetentionKind> for api::HistoryRetention {
    fn from(r: HistoryRetentionKind) -> Self {
        match r {
            HistoryRetentionKind::OneDay => Self::OneDay,
            HistoryRetentionKind::OneWeek => Self::OneWeek,
            HistoryRetentionKind::OneMonth => Self::OneMonth,
            HistoryRetentionKind::ThreeMonths => Self::ThreeMonths,
            HistoryRetentionKind::OneYear => Self::OneYear,
            HistoryRetentionKind::Forever => Self::Forever,
        }
    }
}

impl From<api::HistoryRetention> for HistoryRetentionKind {
    fn from(r: api::HistoryRetention) -> Self {
        match r {
            api::HistoryRetention::OneDay => Self::OneDay,
            api::HistoryRetention::OneWeek => Self::OneWeek,
            api::HistoryRetention::OneMonth => Self::OneMonth,
            api::HistoryRetention::ThreeMonths => Self::ThreeMonths,
            api::HistoryRetention::OneYear => Self::OneYear,
            api::HistoryRetention::Forever => Self::Forever,
        }
    }
}

/// How much recent history to clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum HistoryRangeKind {
    /// The past hour.
    LastHour,
    /// The past 24 hours.
    LastDay,
    /// The past 7 days.
    LastWeek,
    /// The past 4 weeks.
    LastFourWeeks,
    /// All history; bookmarks stay.
    Everything,
}

impl From<HistoryRangeKind> for api::HistoryRange {
    fn from(r: HistoryRangeKind) -> Self {
        match r {
            HistoryRangeKind::LastHour => Self::LastHour,
            HistoryRangeKind::LastDay => Self::LastDay,
            HistoryRangeKind::LastWeek => Self::LastWeek,
            HistoryRangeKind::LastFourWeeks => Self::LastFourWeeks,
            HistoryRangeKind::Everything => Self::Everything,
        }
    }
}

#[uniffi::export]
impl BrowserData {
    /// "Clear recent history": forget pages last visited within `range`
    /// (may include up to an hour more). Returns how many were removed.
    pub fn clear_history_range(&self, range: HistoryRangeKind) -> Result<u32, BrowserError> {
        let n = self.call(|s| s.clear_history_range(range.into()))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }

    /// Forget pages last visited more than `max_age_ms` ago. Call with
    /// `LaunchInfo::expire_history_older_than_ms` after launch, and with
    /// `BrowserCore::history_max_age_ms` when the user shortens retention.
    pub fn expire_history(&self, max_age_ms: u64) -> Result<u32, BrowserError> {
        let n = self.call(|s| s.expire_history(max_age_ms))?;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}

#[uniffi::export]
impl BrowserCore {
    /// Longest age a history page may reach under the current settings,
    /// or `None` to keep pages until the history limit.
    pub fn history_max_age_ms(&self) -> Option<u64> {
        self.lock().history_max_age_ms()
    }
}
