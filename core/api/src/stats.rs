//! The protection summary (ADR 0023): how many ads and trackers shields
//! blocked today, this week and in total. Counts only, never sites or
//! addresses; private tabs are not counted. Saved inside the session
//! file, so every Burn erases them.

use serde_json::{Value, json};

use crate::Core;

/// Days kept for the weekly count.
pub const STATS_DAYS: usize = 7;

/// What the protection summary shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProtectionStats {
    /// Requests blocked today.
    pub blocked_today: u64,
    /// Requests blocked in the last [`STATS_DAYS`] days, today included.
    pub blocked_this_week: u64,
    /// Requests blocked since the stats were last reset (by Burn).
    pub blocked_total: u64,
}

/// Counters: a total, and one count per day in a ring of [`STATS_DAYS`].
/// Days are whole days since the Unix epoch, from the shell's clock.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Stats {
    today: u32,
    total: u64,
    /// `(day, count)` per slot `day % STATS_DAYS`.
    days: [(u32, u64); STATS_DAYS],
}

impl Stats {
    fn slot(day: u32) -> usize {
        // STATS_DAYS is tiny, so the cast never truncates a meaningful day.
        (day as usize) % STATS_DAYS
    }

    pub(crate) fn record(&mut self, count: u32) {
        let count = u64::from(count);
        self.total = self.total.saturating_add(count);
        let today = self.today;
        let slot = &mut self.days[Self::slot(today)];
        if slot.0 != today {
            *slot = (today, 0);
        }
        slot.1 = slot.1.saturating_add(count);
    }

    /// The day set by [`Core::set_stats_day`]; `0` if never set.
    pub(crate) fn today(&self) -> u32 {
        self.today
    }

    /// Forget every count (Burn), keeping today's date.
    pub(crate) fn reset(&mut self) {
        *self = Self {
            today: self.today,
            ..Self::default()
        };
    }

    pub(crate) fn summary(&self) -> ProtectionStats {
        let today = self.today;
        let first = today.saturating_sub(STATS_DAYS as u32 - 1);
        let in_week = |d: u32| d >= first && d <= today;
        ProtectionStats {
            blocked_today: self
                .days
                .iter()
                .find(|(d, _)| *d == today)
                .map_or(0, |(_, n)| *n),
            blocked_this_week: self
                .days
                .iter()
                .filter(|(d, n)| *n > 0 && in_week(*d))
                .fold(0u64, |a, (_, n)| a.saturating_add(*n)),
            blocked_total: self.total,
        }
    }
}

impl Core {
    /// Tell the core what day it is: whole days since the Unix epoch, in
    /// the user's time zone. Call at launch and when the app returns to
    /// the foreground; blocks are counted for this day until the next
    /// call. The counts are saved in the session file
    /// ([`export_session`](Self::export_session)), so every Burn erases
    /// them with it.
    pub fn set_stats_day(&mut self, day: u32) {
        self.stats.today = day;
        // The shown tab is in use on the new day (ADR 0024).
        self.tab_use.touch(self.state.active(), day);
    }

    /// The protection summary to show: ads and trackers blocked today,
    /// this week and in total, in normal tabs.
    pub fn protection_stats(&self) -> ProtectionStats {
        self.stats.summary()
    }
}

impl Stats {
    /// The counts as saved in the session file (ADR 0023): the session
    /// is sealed, deleted by every Burn, and restored only when the
    /// browser was not burned, so burned counts never come back.
    pub(crate) fn to_json(&self) -> Value {
        let days: Vec<Value> = self
            .days
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(d, n)| json!([d, n]))
            .collect();
        json!({ "total": self.total, "days": days })
    }

    /// Counts saved by [`to_json`](Self::to_json), keeping today's date.
    /// `None` if malformed; the caller then keeps what it has.
    pub(crate) fn restored(&self, v: &Value) -> Option<Self> {
        let v = v.as_object()?;
        let total = v.get("total")?.as_u64()?;
        let entries = v
            .get("days")?
            .as_array()
            .filter(|a| a.len() <= STATS_DAYS)?;
        let mut stats = Self {
            today: self.today,
            total,
            days: [(0, 0); STATS_DAYS],
        };
        let mut sum = 0u64;
        for e in entries {
            let pair = e.as_array().filter(|p| p.len() == 2)?;
            let day = u32::try_from(pair[0].as_u64()?).ok()?;
            let n = pair[1].as_u64()?;
            let slot = &mut stats.days[Self::slot(day)];
            // Keep the later day if two share a slot (only a hand-edited
            // file can hold both).
            if slot.1 == 0 || day > slot.0 {
                *slot = (day, n);
            }
            sum = sum.saturating_add(n);
        }
        // A total below the days' sum is a damaged file.
        (total >= sum).then_some(stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_roll_over_in_a_ring_and_the_week_drops_old_days() {
        let mut s = Stats::default();
        for day in 100..110 {
            s.today = day;
            s.record(1);
        }
        let sum = s.summary();
        assert_eq!(sum.blocked_today, 1);
        assert_eq!(sum.blocked_this_week, 7);
        assert_eq!(sum.blocked_total, 10);
        // A week later nothing is recent.
        s.today = 120;
        assert_eq!(s.summary().blocked_this_week, 0);
        assert_eq!(s.summary().blocked_today, 0);
    }

    #[test]
    fn counts_saturate() {
        let mut s = Stats {
            total: u64::MAX - 1,
            ..Stats::default()
        };
        s.record(u32::MAX);
        assert_eq!(s.summary().blocked_total, u64::MAX);
    }

    #[test]
    fn a_clock_moved_back_counts_on_the_earlier_day() {
        let mut s = Stats {
            today: 50,
            ..Stats::default()
        };
        s.record(2);
        s.today = 49;
        s.record(3);
        assert_eq!(s.summary().blocked_today, 3);
        assert_eq!(s.summary().blocked_this_week, 3, "day 50 is in the future");
    }
}
