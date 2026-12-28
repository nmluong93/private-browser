//! Closing tabs nobody has used for a while (ADR 0024): the day each
//! normal tab was last active, and the opt-in clean-up built on it.

use std::collections::HashMap;

use pb_ports::TabId;
use pb_state::{BrowserState, Command, MAX_CLOSED_TABS};

use crate::{Core, Error};

/// The day (as set by [`Core::set_stats_day`]) each tab was last active.
/// Memory only; saved per tab in the session file.
#[derive(Debug, Default)]
pub(crate) struct TabUse {
    last_used: HashMap<TabId, u32>,
}

impl TabUse {
    /// `tab` is active on `today`. Nothing is recorded before the day is
    /// set (`0`): such tabs count as used on the first known day.
    pub(crate) fn touch(&mut self, tab: Option<TabId>, today: u32) {
        if let Some(tab) = tab.filter(|_| today != 0) {
            self.last_used.insert(tab, today);
        }
    }

    /// The day `tab` was last used, if known.
    pub(crate) fn day(&self, tab: TabId) -> Option<u32> {
        self.last_used.get(&tab).copied()
    }

    /// Record a restored tab's saved day.
    pub(crate) fn set(&mut self, tab: TabId, day: u32) {
        self.last_used.insert(tab, day);
    }

    pub(crate) fn prune(&mut self, state: &BrowserState) {
        self.last_used.retain(|t, _| state.tab(*t).is_some());
    }

    pub(crate) fn clear(&mut self) {
        self.last_used = HashMap::new();
    }
}

impl Core {
    /// Close the normal tabs left unused for longer than the policy's
    /// [`close_inactive_tabs`](pb_privacy::PrivacyPolicy::close_inactive_tabs)
    /// allows, as one batch that [`Command::ReopenClosedTab`] undoes. At
    /// most [`MAX_CLOSED_TABS`] close per call, the longest unused first,
    /// so the whole batch can always be undone; the rest close on later
    /// calls.
    /// Pinned tabs, private tabs and the active tab are never closed. A
    /// tab whose last use is unknown counts as used today. Does nothing
    /// when the setting is off or the day was never set.
    ///
    /// Call after [`on_launch`](Self::on_launch) and after
    /// [`set_stats_day`](Self::set_stats_day) when the app returns to the
    /// foreground. Returns the new state and how many tabs closed.
    pub fn close_inactive_tabs(&mut self) -> Result<(BrowserState, usize), Error> {
        let today = self.stats.today();
        let Some(days) = self.policy.close_inactive_tabs.max_idle_days() else {
            return Ok((self.snapshot(), 0));
        };
        if today == 0 {
            return Ok((self.snapshot(), 0));
        }
        let active = self.state.active();
        let mut stale = Vec::new();
        for t in self.state.tabs() {
            if t.private || t.pinned || Some(t.id) == active {
                continue;
            }
            let last = match self.tab_use.day(t.id) {
                Some(d) => d,
                None => {
                    // Unknown (opened before the day was set): start now.
                    self.tab_use.set(t.id, today);
                    today
                }
            };
            if today.saturating_sub(last) >= days {
                stale.push((last, t.id));
            }
        }
        // Oldest first (then by id, so the same tabs close every time);
        // only as many as one undo can bring back.
        stale.sort_unstable_by_key(|&(day, id)| (day, id.0));
        stale.truncate(MAX_CLOSED_TABS);
        let stale: Vec<TabId> = stale.into_iter().map(|(_, t)| t).collect();
        let n = stale.len();
        if n == 0 {
            return Ok((self.snapshot(), 0));
        }
        let snap = self.dispatch(Command::CloseTabs(stale))?;
        Ok((snap, n))
    }
}
