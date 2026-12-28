//! Closed tabs that [`crate::Command::ReopenClosedTab`] can bring back. Tabs
//! closed by one command form a batch and come back together.

use std::sync::Arc;

use super::{BrowserState, MAX_CLOSED_TABS, MAX_TABS};
use crate::{Effect, Error, Tab};

/// A closed non-private tab that can be reopened.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ClosedTab {
    url: String,
    title: Option<String>,
    /// Where to reinsert it: reinserting a batch in increasing order of
    /// this index rebuilds the old order around the tabs that stayed.
    index: usize,
    pinned: bool,
    /// It was the focused tab when it closed.
    was_active: bool,
    /// Tabs closed by one command share a batch and reopen together.
    batch: u64,
}

// URLs and titles are user data: never print them.
impl std::fmt::Debug for ClosedTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ClosedTab({})", self.index)
    }
}

/// A closed tab for the "recently closed" list.
#[derive(Clone, PartialEq, Eq)]
pub struct RecentlyClosed {
    /// Its page.
    pub url: String,
    /// Its title, if it had one.
    pub title: Option<String>,
}

// URLs and titles are user data: never print them.
impl std::fmt::Debug for RecentlyClosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecentlyClosed")
    }
}

impl BrowserState {
    /// Closed tabs that can be reopened, most recent first, at most
    /// `limit` (and never more than [`MAX_CLOSED_TABS`]). Private tabs are
    /// never in it.
    pub fn recently_closed(&self, limit: usize) -> Vec<RecentlyClosed> {
        let limit = limit.min(self.closed.len());
        let mut out = Vec::with_capacity(limit);
        out.extend(
            self.closed
                .iter()
                .rev()
                .take(limit)
                .map(|c| RecentlyClosed {
                    url: c.url.clone(),
                    title: c.title.clone(),
                }),
        );
        out
    }

    /// Reopen the tab at `position` in [`Self::recently_closed`], focused
    /// and loaded, where it was. Positions of a batch assume its earlier
    /// tabs are back, so the tab goes that many places further left; the
    /// rest of the batch then still reopens in order. Tabs closed later
    /// than it may since have moved, so an older tab reopened out of order
    /// can land next to, not exactly at, its old place.
    pub(super) fn reopen_closed_at(&mut self, position: usize) -> Result<Vec<Effect>, Error> {
        let Some(i) = position
            .checked_add(1)
            .and_then(|n| self.closed.len().checked_sub(n))
        else {
            return Err(Error::NothingToReopen);
        };
        if self.tabs.len() >= MAX_TABS {
            return Err(Error::TooManyTabs { limit: MAX_TABS });
        }
        let batch = self.closed[i].batch;
        let missing = self.closed[..i].iter().filter(|c| c.batch == batch).count();
        let c = Arc::make_mut(&mut self.closed).remove(i);
        let at = c.index.saturating_sub(missing);
        self.insert_tab(at, Some(c.url), c.title, false, c.pinned)
    }

    /// Remember tabs one command closed, as one batch. `removed` holds each
    /// tab's position before the command, in increasing order, and whether
    /// it was focused; `self.tabs` already holds the tabs that stayed.
    /// Private tabs and tabs without a page are not remembered; of a batch
    /// larger than the memory, the last tabs are kept.
    pub(crate) fn remember_closed(&mut self, removed: Vec<(usize, Arc<Tab>, bool)>) {
        let mut kept: Vec<(usize, usize, Arc<Tab>, bool)> = removed
            .into_iter()
            .enumerate()
            // Tabs before position `p` that stayed: `p` minus the closed
            // ones before it, which are the first `n` of `removed`.
            .map(|(n, (p, tab, active))| (p - n, n, tab, active))
            .filter(|(.., tab, _)| !tab.private && tab.url.is_some())
            .collect();
        if kept.is_empty() {
            return;
        }
        if kept.len() > MAX_CLOSED_TABS {
            kept.drain(..kept.len() - MAX_CLOSED_TABS);
        }
        self.next_batch += 1;
        let batch = self.next_batch;
        let stack = Arc::make_mut(&mut self.closed);
        let overflow = (stack.len() + kept.len()).saturating_sub(MAX_CLOSED_TABS);
        stack.drain(..overflow);
        for (retained_before, (stayed_before, _, tab, was_active)) in kept.into_iter().enumerate() {
            let Some(url) = tab.url.clone() else { continue };
            stack.push(ClosedTab {
                url,
                title: tab.title.clone(),
                index: stayed_before + retained_before,
                pinned: tab.pinned,
                was_active,
                batch,
            });
        }
    }

    /// Drop remembered closed tabs whose URL `forget` picks ("Forget this
    /// site"), so undo cannot bring them back. Returns how many went.
    pub fn forget_closed_tabs(&mut self, forget: impl Fn(&str) -> bool) -> usize {
        if !self.closed.iter().any(|c| forget(&c.url)) {
            return 0;
        }
        let stack = Arc::make_mut(&mut self.closed);
        let before = stack.len();
        stack.retain(|c| !forget(&c.url));
        before - stack.len()
    }

    /// Reopen the last batch. One tab comes back focused and loaded, as
    /// before; a larger batch comes back as placeholders that load when
    /// shown, so an undo never starts many loads at once. The tab that
    /// was focused gets focus back.
    pub(super) fn reopen_closed(&mut self) -> Result<Vec<Effect>, Error> {
        let Some(batch) = self.closed.last().map(|c| c.batch) else {
            return Err(Error::NothingToReopen);
        };
        let start = self
            .closed
            .iter()
            .rposition(|c| c.batch != batch)
            .map_or(0, |i| i + 1);
        // Checked first, so a failure leaves the state unchanged.
        let count = self.closed.len() - start;
        if self.tabs.len() + count > MAX_TABS {
            return Err(Error::TooManyTabs { limit: MAX_TABS });
        }
        let mut reopen = Arc::make_mut(&mut self.closed).split_off(start);
        if count == 1 {
            let c = reopen.remove(0);
            return self.insert_tab(c.index, Some(c.url), c.title, false, c.pinned);
        }
        reopen.sort_by_key(|c| c.index);
        let tabs_before = self.tabs.len();
        let mut focus = None;
        for c in reopen {
            let id = self.allocate_id();
            let mut tab = Tab::new(id, Some(c.url), false);
            tab.title = c.title;
            tab.pinned = c.pinned;
            tab.discarded = true;
            let at = self.clamp_to_group(c.index, c.pinned, self.tabs.len());
            Arc::make_mut(&mut self.tabs).insert(at, Arc::new(tab));
            if c.was_active {
                focus = Some(id);
            }
        }
        if focus.is_some() || tabs_before == 0 {
            self.active = focus.or_else(|| self.tabs.first().map(|t| t.id));
        }
        self.wake_active()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pb_ports::TabId;

    fn tab(id: u64, private: bool) -> Arc<Tab> {
        Arc::new(Tab::new(
            TabId(id),
            Some(format!("https://{id}.test/")),
            private,
        ))
    }

    #[test]
    fn indexes_count_only_tabs_that_stayed_or_are_remembered() {
        // Before: [P(private), A, K]; K stays.
        let mut s = BrowserState {
            tabs: Arc::new(vec![tab(3, false)]),
            ..BrowserState::default()
        };
        s.remember_closed(vec![(0, tab(1, true), false), (1, tab(2, false), false)]);
        assert_eq!(s.closed.len(), 1);
        assert_eq!(s.closed[0].index, 0, "A goes back before K");
    }
}
