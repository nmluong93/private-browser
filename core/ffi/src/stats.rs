#![forbid(unsafe_code)]
//! The protection summary: blocked counts for today, the week and in
//! total (ADR 0023).

use pb_api::ProtectionStats;

use crate::BrowserCore;

/// What the protection summary shows. Counts only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ProtectionStatsInfo {
    /// Ads and trackers blocked today.
    pub blocked_today: u64,
    /// Blocked in the last seven days, today included.
    pub blocked_this_week: u64,
    /// Blocked since the last Burn.
    pub blocked_total: u64,
}

impl From<ProtectionStats> for ProtectionStatsInfo {
    fn from(s: ProtectionStats) -> Self {
        Self {
            blocked_today: s.blocked_today,
            blocked_this_week: s.blocked_this_week,
            blocked_total: s.blocked_total,
        }
    }
}

#[uniffi::export]
impl BrowserCore {
    /// Today as whole days since the Unix epoch, in the user's time zone.
    /// Call at launch and whenever the app returns to the foreground. The
    /// counts are saved in the session file (`export_session`), so every
    /// Burn erases them with it.
    pub fn set_stats_day(&self, day: u32) {
        self.lock().set_stats_day(day);
    }

    /// The protection summary. Private tabs are never counted.
    pub fn protection_stats(&self) -> ProtectionStatsInfo {
        self.lock().protection_stats().into()
    }
}
