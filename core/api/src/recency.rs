//! Which tabs were used most recently, and the live-tab budget built on
//! it (ADR 0021): only the most recently used tabs keep an engine view;
//! older background tabs are discarded and reload when activated.

use std::collections::{HashMap, VecDeque};

use pb_ports::TabId;
use pb_state::{BrowserState, Command, MAX_TABS};

use crate::Core;

/// Live (non-discarded) normal tabs kept by default, the active one
/// included. Each engine view costs tens of megabytes; eight covers quick
/// switching between recent tabs on any supported device.
pub const DEFAULT_LIVE_TABS: usize = 8;

/// Tabs most recently active first. Memory only; ids of closed tabs are
/// dropped when tabs close.
#[derive(Debug, Default)]
pub(crate) struct Recency {
    order: VecDeque<TabId>,
}

impl Recency {
    /// `tab` became (or still is) the active tab. O(1) when it already
    /// was, the hot case.
    pub(crate) fn touch(&mut self, tab: Option<TabId>) {
        let Some(tab) = tab else { return };
        if self.order.front() == Some(&tab) {
            return;
        }
        if let Some(i) = self.order.iter().position(|t| *t == tab) {
            self.order.remove(i);
        }
        self.order.push_front(tab);
        // Closed tabs are pruned on close; this only bounds a missed case.
        self.order.truncate(MAX_TABS);
    }

    /// `tab` was woken in the background (a load in a sleeping tab that
    /// is not active): it counts as used just now, second only to the
    /// active tab.
    pub(crate) fn touch_background(&mut self, tab: TabId) {
        if let Some(i) = self.order.iter().position(|t| *t == tab) {
            self.order.remove(i);
        }
        let at = usize::from(!self.order.is_empty());
        self.order.insert(at, tab);
        self.order.truncate(MAX_TABS);
    }

    pub(crate) fn prune(&mut self, state: &BrowserState) {
        self.order.retain(|t| state.tab(*t).is_some());
    }

    pub(crate) fn clear(&mut self) {
        self.order = VecDeque::new();
    }

    pub(crate) fn recent(
        &self,
        state: &BrowserState,
        private: Option<bool>,
        limit: usize,
    ) -> Vec<TabId> {
        self.order
            .iter()
            .filter(|t| {
                state
                    .tab(**t)
                    .is_some_and(|t| private.is_none_or(|p| t.private == p))
            })
            .copied()
            .take(limit)
            .collect()
    }

    /// Background tabs to discard so at most `limit` normal tabs stay
    /// live: the least recently used first. Private tabs are never
    /// counted or discarded, since a discarded private tab would lose its
    /// page for good. Loading tabs are kept (a load cut short loses its
    /// page and its history visit), and so is `woken`, the tab the
    /// command just loaded. Tabs never active count as oldest.
    /// O(n log n).
    pub(crate) fn over_budget(
        &self,
        state: &BrowserState,
        limit: usize,
        woken: Option<TabId>,
    ) -> Vec<TabId> {
        let active = state.active();
        let live = state
            .tabs()
            .iter()
            .filter(|t| !t.discarded && !t.private)
            .count();
        if live <= limit {
            return Vec::new();
        }
        let rank: HashMap<TabId, usize> = self
            .order
            .iter()
            .enumerate()
            .map(|(i, t)| (*t, i))
            .collect();
        let mut candidates: Vec<(usize, TabId, bool)> = state
            .tabs()
            .iter()
            .filter(|t| {
                !t.discarded
                    && !t.private
                    && !t.loading
                    && Some(t.id) != active
                    && Some(t.id) != woken
            })
            .map(|t| {
                let rank = rank.get(&t.id).copied().unwrap_or(usize::MAX);
                (rank, t.id, t.audible())
            })
            .collect();
        // Oldest (highest rank) first.
        candidates.sort_unstable_by_key(|c| std::cmp::Reverse(c.0));
        // The most recent MAX_AUDIBLE_SPARED tabs playing sound keep their
        // view (ADR 0027).
        let spared: Vec<TabId> = candidates
            .iter()
            .rev()
            .filter(|c| c.2)
            .take(pb_state::MAX_AUDIBLE_SPARED)
            .map(|c| c.1)
            .collect();
        if !spared.is_empty() {
            candidates.retain(|c| !spared.contains(&c.1));
        }
        candidates
            .into_iter()
            .take(live - limit)
            .map(|(_, t, _)| t)
            .collect()
    }
}

impl Core {
    /// Keep at most `limit` normal tabs live, the active tab included;
    /// `0` turns the budget off. Older background tabs are discarded now
    /// and whenever a tab becomes live. Private tabs are not counted.
    /// The shell may lower it on devices with little memory. Returns how
    /// many tabs were discarded now.
    pub fn set_live_tab_limit(&mut self, limit: usize) -> usize {
        self.live_tab_limit = limit;
        self.enforce_live_tab_limit(None)
    }

    /// The live-tab budget; `0` means none.
    pub fn live_tab_limit(&self) -> usize {
        self.live_tab_limit
    }

    /// Open tabs, most recently used first, at most `limit`: for
    /// "switch to the previous tab" and a recent-first tab switcher.
    /// `private` keeps only private (`Some(true)`) or normal
    /// (`Some(false)`) tabs, so a window never jumps to the other mode.
    pub fn recent_tabs(&self, private: Option<bool>, limit: usize) -> Vec<TabId> {
        self.recency.recent(&self.state, private, limit)
    }

    /// Discard background tabs over the budget, best effort like the
    /// memory-pressure discard: a tab the engine fails to close is still
    /// marked discarded, and reloads when activated.
    pub(crate) fn enforce_live_tab_limit(&mut self, woken: Option<TabId>) -> usize {
        if self.live_tab_limit == 0 {
            return 0;
        }
        let victims = self
            .recency
            .over_budget(&self.state, self.live_tab_limit, woken);
        let mut discarded = 0;
        for tab in victims {
            if let Ok(effects) = self.state.apply(Command::DiscardTab(tab)) {
                discarded += 1;
                for effect in effects {
                    let _ = self.run(effect);
                }
            }
        }
        discarded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_moves_a_tab_to_the_front_once() {
        let mut r = Recency::default();
        for t in [1, 2, 3, 2] {
            r.touch(Some(TabId(t)));
        }
        assert_eq!(r.order, [TabId(2), TabId(3), TabId(1)]);
        r.touch(None);
        assert_eq!(r.order.len(), 3);
    }
}
