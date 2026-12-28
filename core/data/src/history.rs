//! Removing history by time: "clear recent history" and automatic expiry.

use rusqlite::params;

use crate::schema::{VISIT_TIME_PRECISION_MS, coarse};
use crate::store::now_i64;
use crate::{DataStore, Error};

const HOUR_MS: u64 = 60 * 60 * 1000;
const DAY_MS: u64 = 24 * HOUR_MS;

/// How much recent history "Clear recent history" removes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryRange {
    /// Pages last visited in the past hour.
    LastHour,
    /// The past 24 hours.
    LastDay,
    /// The past 7 days.
    LastWeek,
    /// The past 4 weeks.
    LastFourWeeks,
    /// All history (bookmarks stay).
    Everything,
}

impl HistoryRange {
    /// How far back the range reaches, or `None` for everything.
    pub fn span_ms(self) -> Option<u64> {
        match self {
            Self::LastHour => Some(HOUR_MS),
            Self::LastDay => Some(DAY_MS),
            Self::LastWeek => Some(7 * DAY_MS),
            Self::LastFourWeeks => Some(28 * DAY_MS),
            Self::Everything => None,
        }
    }
}

/// Which pages a time-based delete removes.
enum Cutoff {
    /// Last visited in or after this stored hour (clear recent history).
    Since(u64),
    /// Last visited in or before this stored hour (expiry).
    UpTo(u64),
}

impl DataStore {
    /// Forget pages last visited within `range`; bookmarks stay. Visit
    /// times are kept to the hour, so this may also remove pages from up
    /// to an hour earlier, never fewer than asked. A page visited before
    /// the range and again inside it is removed with all its visits.
    /// Returns how many pages were removed.
    pub fn clear_history_range(&mut self, range: HistoryRange) -> Result<usize, Error> {
        let Some(span) = range.span_ms() else {
            let n = self.history_len()?;
            self.clear_history()?;
            return Ok(n);
        };
        let since = coarse(self.platform.now_unix_ms().saturating_sub(span));
        self.delete(Cutoff::Since(since))
    }

    /// Forget pages whose last visit is more than `max_age_ms` ago
    /// (history retention). Rounding keeps a page up to an hour longer,
    /// never shorter. Returns how many pages were removed. Runs in the
    /// background after launch (see `LaunchPlan`).
    pub fn expire_history(&mut self, max_age_ms: u64) -> Result<usize, Error> {
        let cutoff = self.platform.now_unix_ms().saturating_sub(max_age_ms);
        // A stored hour `h` covers visits up to `h + precision`: remove it
        // only when that whole hour is past the cutoff.
        match cutoff.checked_sub(VISIT_TIME_PRECISION_MS) {
            Some(latest) => self.delete(Cutoff::UpTo(latest)),
            None => Ok(0),
        }
    }

    fn delete(&mut self, cutoff: Cutoff) -> Result<usize, Error> {
        let (sql, ms) = match cutoff {
            Cutoff::Since(ms) => (
                "DELETE FROM history WHERE last_visit >= ?1 RETURNING url_key",
                ms,
            ),
            Cutoff::UpTo(ms) => (
                "DELETE FROM history WHERE last_visit <= ?1 RETURNING url_key",
                ms,
            ),
        };
        let removed: Vec<Vec<u8>> = {
            let mut stmt = self.conn.prepare_cached(sql)?;
            let rows = stmt.query_map(params![now_i64(ms)], |r| r.get(0))?;
            rows.collect::<Result<_, _>>()?
        };
        self.unindex_history(&removed);
        // Even when nothing matched: a retry after a failed scrub must still
        // scrub what the first attempt deleted. With an empty log this is
        // a cheap no-op.
        self.scrub_wal()?;
        Ok(removed.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_grow_and_everything_has_no_bound() {
        let spans: Vec<_> = [
            HistoryRange::LastHour,
            HistoryRange::LastDay,
            HistoryRange::LastWeek,
            HistoryRange::LastFourWeeks,
        ]
        .map(|r| r.span_ms().unwrap())
        .to_vec();
        assert!(spans.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(HistoryRange::Everything.span_ms(), None);
    }
}
