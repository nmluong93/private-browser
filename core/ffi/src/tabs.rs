#![forbid(unsafe_code)]
//! Tab memory budget, recent-first order and tab search (ADR 0021).

use pb_api::{TabId, TabRetention};

use crate::BrowserCore;

/// When to close normal tabs nobody has used for a while (ADR 0024).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TabRetentionKind {
    /// Keep tabs until the user closes them (default).
    Never,
    /// After a day unused.
    OneDay,
    /// After a week unused.
    OneWeek,
    /// After 30 days unused.
    OneMonth,
}

impl From<TabRetentionKind> for TabRetention {
    fn from(r: TabRetentionKind) -> Self {
        match r {
            TabRetentionKind::Never => Self::Never,
            TabRetentionKind::OneDay => Self::OneDay,
            TabRetentionKind::OneWeek => Self::OneWeek,
            TabRetentionKind::OneMonth => Self::OneMonth,
        }
    }
}

impl From<TabRetention> for TabRetentionKind {
    fn from(r: TabRetention) -> Self {
        match r {
            TabRetention::Never => Self::Never,
            TabRetention::OneDay => Self::OneDay,
            TabRetention::OneWeek => Self::OneWeek,
            TabRetention::OneMonth => Self::OneMonth,
        }
    }
}

fn to_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn ids(tabs: Vec<TabId>) -> Vec<u64> {
    tabs.into_iter().map(|t| t.0).collect()
}

#[uniffi::export]
impl BrowserCore {
    /// Keep at most `limit` normal tabs with a live page, the active one
    /// included; `0` turns the budget off. Older background tabs sleep
    /// (`discarded`) and reload when used. Private tabs are not counted.
    /// Lower it on devices with little memory. Returns how many tabs went
    /// to sleep now.
    pub fn set_live_tab_limit(&self, limit: u32) -> u32 {
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        to_u32(self.lock().set_live_tab_limit(limit))
    }

    /// The live-tab budget; `0` means none.
    pub fn live_tab_limit(&self) -> u32 {
        to_u32(self.lock().live_tab_limit())
    }

    /// Open tabs, most recently used first, at most `limit`: for "switch
    /// to the previous tab" and a recent-first tab switcher. Pass
    /// `private` as the window's mode so the modes never mix.
    pub fn recent_tabs(&self, private: Option<bool>, limit: u32) -> Vec<u64> {
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        ids(self.lock().recent_tabs(private, limit))
    }

    /// Close normal tabs left unused longer than the policy's
    /// `close_inactive_tabs` allows, as one undoable batch; never pinned,
    /// private or active tabs. Call after `on_launch` and after
    /// `set_stats_day` when returning to the foreground. Returns how many
    /// closed; redraw from `snapshot` when it is not zero.
    pub fn close_inactive_tabs(&self) -> Result<u32, crate::BrowserError> {
        let (_, n) = self.lock().close_inactive_tabs()?;
        Ok(to_u32(n))
    }

    /// Open tabs whose title or address contains `query`, ignoring case,
    /// in display order, at most `limit`. For the tab switcher's search
    /// and "switch to tab" rows in the address bar. Pass `private` as the
    /// current window's mode so private and normal tabs never mix; `None`
    /// searches both. Safe per keystroke.
    pub fn find_tabs(&self, query: String, private: Option<bool>, limit: u32) -> Vec<u64> {
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        ids(self.lock().snapshot().find_tabs(&query, private, limit))
    }

    /// Of the private (`private`, the current window's mode) or normal
    /// tabs, those that show the same page as another, for "Close
    /// duplicate tabs": confirm with the count, then send
    /// `BrowserCommand::CloseTabs` with them. The active and pinned tabs
    /// always stay.
    pub fn duplicate_tabs(&self, private: bool) -> Vec<u64> {
        ids(self.lock().snapshot().duplicate_tabs(private))
    }

    /// The "recently closed" list, most recent first, at most `limit`
    /// (never more than 25). Private tabs are never in it. Reopen one with
    /// `BrowserCommand::ReopenClosedTabAt`.
    pub fn recently_closed(&self, limit: u32) -> Vec<ClosedTabInfo> {
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        self.lock()
            .snapshot()
            .recently_closed(limit)
            .into_iter()
            .map(|c| ClosedTabInfo {
                url: c.url,
                title: c.title,
            })
            .collect()
    }
}

/// A closed tab in the "recently closed" list.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClosedTabInfo {
    /// Its page.
    pub url: String,
    /// Its title, if it had one.
    pub title: Option<String>,
}

// URLs and titles are user data: never print them.
impl std::fmt::Debug for ClosedTabInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClosedTabInfo")
    }
}
