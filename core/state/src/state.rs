use std::sync::Arc;

use pb_ports::{FindRequest, LoadError, TabId};

use crate::{Command, Effect, Error, RestoredTab, Tab};
use closed::ClosedTab;
pub use closed::RecentlyClosed;
pub use search::MAX_TAB_QUERY_BYTES;

/// Most tabs open at once. Opening or restoring past this fails.
pub const MAX_TABS: usize = 500;
/// Most closed tabs remembered for [`Command::ReopenClosedTab`].
pub const MAX_CLOSED_TABS: usize = 25;

/// All browser state the UI renders.
///
/// Cloning is O(1): tabs are shared behind `Arc`s and copied only when a
/// command changes them, so a snapshot per frame or per event is cheap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserState {
    tabs: Arc<Vec<Arc<Tab>>>,
    active: Option<TabId>,
    next_id: u64,
    closed: Arc<Vec<ClosedTab>>,
    next_batch: u64,
}

impl BrowserState {
    /// Tabs in display order.
    pub fn tabs(&self) -> &[Arc<Tab>] {
        &self.tabs
    }

    /// One tab by id.
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id).map(Arc::as_ref)
    }

    /// The focused tab, if any.
    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    /// The focused tab's data, if any.
    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.tab(id))
    }

    /// Whether [`Command::ReopenClosedTab`] has a tab to reopen.
    pub fn can_reopen_closed_tab(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Apply a command and return the engine effects it requires.
    ///
    /// On error the state is unchanged.
    pub fn apply(&mut self, cmd: Command) -> Result<Vec<Effect>, Error> {
        match cmd {
            Command::OpenTab { url, private } => self.open_tab(url, private),
            Command::CloseTab(id) => self.close_tab(id),
            Command::ActivateTab(id) => self.activate(id),
            Command::Navigate { tab, url } => self.navigate(tab, url),
            Command::NavigateFromPage { tab, url } => self.navigate_from_page(tab, url),
            Command::GoBack(id) => self.history_move(id, true),
            Command::GoForward(id) => self.history_move(id, false),
            Command::Reload(id) => self.reload(id),
            Command::Stop(id) => self.stop(id),
            Command::ReopenClosedTab => self.reopen_closed(),
            Command::ReopenClosedTabAt(i) => self.reopen_closed_at(i),
            Command::SetTabMuted { tab, muted } => self.set_muted(tab, muted),
            Command::SetDesktopMode { tab, desktop } => self.set_desktop_mode(tab, desktop),
            Command::ClearClosedTabs => {
                self.closed = Arc::default();
                Ok(Vec::new())
            }
            Command::MoveTab { tab, to } => self.move_tab(tab, to),
            Command::SetTabPinned { tab, pinned } => self.set_pinned(tab, pinned),
            Command::DuplicateTab(id) => self.duplicate(id),
            Command::CloseOtherTabs(id) => self.close_others(id),
            Command::CloseTabsToRight(id) => self.close_to_right(id),
            Command::CloseTabs(ids) => self.close_tabs(&ids),
            Command::FindInPage { tab, query } => self.find_in_page(tab, &query),
            Command::FindNext(tab) => self.find_step(tab, FindRequest::Next),
            Command::FindPrevious(tab) => self.find_step(tab, FindRequest::Previous),
            Command::StopFinding(tab) => self.find_step(tab, FindRequest::Stop),
            Command::CloseAllPrivateTabs => self.close_all_private(),
            Command::DiscardTab(id) => self.discard(id),
            Command::DiscardBackgroundTabs => Ok(self.discard_background()),
            Command::Burn => Ok(self.burn()),
            Command::RestoreTabs { tabs, active } => self.restore(tabs, active),
        }
    }

    fn open_tab(&mut self, url: Option<String>, private: bool) -> Result<Vec<Effect>, Error> {
        let index = self.tabs.len();
        self.insert_tab(index, url, None, private, false)
    }

    pub(crate) fn insert_tab(
        &mut self,
        index: usize,
        url: Option<String>,
        title: Option<String>,
        private: bool,
        pinned: bool,
    ) -> Result<Vec<Effect>, Error> {
        if self.tabs.len() >= MAX_TABS {
            return Err(Error::TooManyTabs { limit: MAX_TABS });
        }
        let id = self.allocate_id();
        let mut tab = Tab::new(id, url.clone(), private);
        tab.title = title;
        tab.pinned = pinned;
        tab.loading = url.is_some();
        let index = self.clamp_to_group(index, pinned, self.tabs.len());
        Arc::make_mut(&mut self.tabs).insert(index, Arc::new(tab));
        self.active = Some(id);

        let mut effects = vec![Effect::OpenTab { id, private }];
        effects.extend(url.map(|url| Effect::LoadUrl(id, url)));
        Ok(effects)
    }

    pub(crate) fn allocate_id(&mut self) -> TabId {
        self.next_id += 1;
        TabId(self.next_id)
    }

    fn close_tab(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        let was_active = self.active == Some(id);
        let tab = Arc::make_mut(&mut self.tabs).remove(i);
        let discarded = tab.discarded;
        self.remember_closed(vec![(i, tab, was_active)]);
        if self.active == Some(id) {
            // Focus the tab that slid into this position, else the new last tab.
            self.active = self.tabs.get(i).or_else(|| self.tabs.last()).map(|t| t.id);
        }
        let mut effects = Vec::with_capacity(3);
        if !discarded {
            effects.push(Effect::CloseTab(id));
        }
        effects.extend(self.wake_active()?);
        Ok(effects)
    }

    fn activate(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        // One scan for the hot tab switch (wake_active would scan again).
        let i = self.index_of(id)?;
        self.active = Some(id);
        if !self.tabs[i].discarded {
            return Ok(Vec::new());
        }
        Ok(self.reopen_in_engine(i))
    }

    /// Reopen the active tab in the engine if it is discarded, so the
    /// visible tab always has a view.
    pub(crate) fn wake_active(&mut self) -> Result<Vec<Effect>, Error> {
        let Some(id) = self.active else {
            return Ok(Vec::new());
        };
        let i = self.index_of(id)?;
        if !self.tabs[i].discarded {
            return Ok(Vec::new());
        }
        Ok(self.reopen_in_engine(i))
    }

    fn reopen_in_engine(&mut self, i: usize) -> Vec<Effect> {
        let tab = self.tab_mut(i);
        tab.discarded = false;
        let mut effects = vec![Effect::OpenTab {
            id: tab.id,
            private: tab.private,
        }];
        if let Some(url) = tab.url.clone() {
            tab.start_loading();
            effects.push(Effect::LoadUrl(tab.id, url));
        }
        effects
    }

    fn navigate(&mut self, id: TabId, url: String) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        let mut effects = Vec::with_capacity(2);
        if self.tabs[i].discarded {
            let tab = self.tab_mut(i);
            tab.discarded = false;
            effects.push(Effect::OpenTab {
                id,
                private: tab.private,
            });
        }
        let tab = self.tab_mut(i);
        tab.show_requested(url.clone());
        tab.title = None;
        tab.start_loading();
        effects.push(Effect::LoadUrl(id, url));
        Ok(effects)
    }

    /// The page on screen started the load, so its own address stays until
    /// the engine shows the new page.
    fn navigate_from_page(&mut self, id: TabId, url: String) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].discarded || self.tabs[i].page_url().is_none() {
            // No page on screen to keep the address of.
            return self.navigate(id, url);
        }
        let tab = self.tab_mut(i);
        tab.note_page_load(Some(url.clone()));
        tab.start_loading();
        Ok(vec![Effect::LoadUrl(id, url)])
    }

    fn history_move(&mut self, id: TabId, back: bool) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        let tab = &self.tabs[i];
        if back && tab.load_error == Some(LoadError::DangerousSite) && tab.page_url().is_some() {
            // The refused site is not in the tab's history: the page before
            // it is the one behind the warning.
            return self.stop(id);
        }
        let effect = if back {
            if !tab.can_go_back {
                return Err(Error::CannotGoBack(id.0));
            }
            Effect::GoBack(id)
        } else {
            if !tab.can_go_forward {
                return Err(Error::CannotGoForward(id.0));
            }
            Effect::GoForward(id)
        };
        // Leaving an error page: the error was about the page left behind.
        if tab.load_error.is_some() {
            let tab = self.tab_mut(i);
            tab.load_error = None;
            tab.show_page_address();
        }
        Ok(vec![effect])
    }

    fn reload(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].discarded {
            return Ok(self.reopen_in_engine(i));
        }
        let tab = self.tab_mut(i);
        tab.reload_address();
        tab.start_loading();
        Ok(vec![Effect::Reload(id)])
    }

    fn stop(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].discarded {
            return Ok(Vec::new());
        }
        let tab = self.tab_mut(i);
        tab.loading = false;
        if tab.load_error == Some(LoadError::DangerousSite) && tab.page_url().is_some() {
            // The warning goes; the page behind it never left.
            tab.load_error = None;
            tab.show_page_address();
        }
        if tab.load_not_shown() {
            tab.show_page_address();
        }
        Ok(vec![Effect::Stop(id)])
    }

    fn close_all_private(&mut self) -> Result<Vec<Effect>, Error> {
        let mut effects: Vec<Effect> = self
            .tabs
            .iter()
            .filter(|t| t.private && !t.discarded)
            .map(|t| Effect::CloseTab(t.id))
            .collect();
        if !self.tabs.iter().any(|t| t.private) {
            return Ok(effects);
        }
        let active_was_private = self.active_tab().is_some_and(|t| t.private);
        // Normal tabs before the active one: the nearest of them gets focus.
        let normal_before = self
            .tabs
            .iter()
            .take_while(|t| Some(t.id) != self.active)
            .filter(|t| !t.private)
            .count();
        Arc::make_mut(&mut self.tabs).retain(|t| !t.private);
        if active_was_private {
            self.active = self.tabs.get(normal_before.saturating_sub(1)).map(|t| t.id);
            effects.extend(self.wake_active()?);
        }
        Ok(effects)
    }

    fn burn(&mut self) -> Vec<Effect> {
        // Clear first, as the gate: if it fails nothing is closed. Clear
        // again last: until their tabs close, live pages can still write
        // cookies and storage.
        let mut effects = Vec::with_capacity(self.tabs.len() + 2);
        effects.push(Effect::ClearWebsiteData);
        effects.extend(
            self.tabs
                .iter()
                .filter(|t| !t.discarded)
                .map(|t| Effect::CloseTab(t.id)),
        );
        effects.push(Effect::ClearWebsiteData);
        self.tabs = Arc::default();
        self.closed = Arc::default();
        self.active = None;
        effects
    }

    fn discard(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.active == Some(id) {
            return Err(Error::CannotDiscardActiveTab(id.0));
        }
        if self.tabs[i].discarded {
            return Ok(Vec::new());
        }
        self.tab_mut(i).discard();
        Ok(vec![Effect::CloseTab(id)])
    }

    /// Mute or unmute; a tab without a view only remembers the choice,
    /// which its next view gets.
    fn set_muted(&mut self, id: TabId, muted: bool) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].muted == muted {
            return Ok(Vec::new());
        }
        let tab = self.tab_mut(i);
        tab.muted = muted;
        if tab.discarded {
            return Ok(Vec::new());
        }
        Ok(vec![Effect::SetMuted(id, muted)])
    }

    /// Switch desktop pages on or off and reload the page in the new
    /// mode. A tab without a view only remembers the choice, which its
    /// next view gets.
    fn set_desktop_mode(&mut self, id: TabId, desktop: bool) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        if self.tabs[i].desktop_mode == desktop {
            return Ok(Vec::new());
        }
        let tab = self.tab_mut(i);
        tab.desktop_mode = desktop;
        if tab.discarded {
            return Ok(Vec::new());
        }
        let mut effects = vec![Effect::SetDesktopMode(id, desktop)];
        if tab.url.is_some() {
            tab.reload_address();
            tab.start_loading();
            effects.push(Effect::Reload(id));
        }
        Ok(effects)
    }

    /// Up to [`crate::MAX_AUDIBLE_SPARED`] tabs playing sound are spared:
    /// discarding would stop the music.
    fn discard_background(&mut self) -> Vec<Effect> {
        let active = self.active;
        let mut effects = Vec::new();
        let mut spared = 0;
        for i in 0..self.tabs.len() {
            let t = &self.tabs[i];
            if t.discarded || t.private || Some(t.id) == active {
                continue;
            }
            if t.audible() && spared < crate::MAX_AUDIBLE_SPARED {
                spared += 1;
                continue;
            }
            let tab = self.tab_mut(i);
            tab.discard();
            effects.push(Effect::CloseTab(tab.id));
        }
        effects
    }

    fn restore(
        &mut self,
        restored: Vec<RestoredTab>,
        active: Option<usize>,
    ) -> Result<Vec<Effect>, Error> {
        if self.tabs.len() + restored.len() > MAX_TABS {
            return Err(Error::TooManyTabs { limit: MAX_TABS });
        }
        let mut focus = None;
        let tabs = Arc::make_mut(&mut self.tabs);
        tabs.reserve(restored.len());
        let mut any_pinned = false;
        for (n, r) in restored.into_iter().enumerate() {
            self.next_id += 1;
            let id = TabId(self.next_id);
            let mut tab = Tab::new(id, Some(r.url), false);
            tab.title = r.title;
            tab.pinned = r.pinned;
            any_pinned |= r.pinned;
            tab.discarded = true;
            tabs.push(Arc::new(tab));
            if active == Some(n) {
                focus = Some(id);
            }
        }
        if any_pinned {
            // Pinned tabs first; a stable sort keeps each group's order.
            tabs.sort_by_key(|t| !t.pinned);
        }
        // Without a saved focus, a browser with no tab shown shows the last one.
        if let Some(id) = focus.or_else(|| self.active.or(self.tabs.last().map(|t| t.id))) {
            self.active = Some(id);
        }
        self.wake_active()
    }

    pub(crate) fn index_of(&self, id: TabId) -> Result<usize, Error> {
        self.tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or(Error::UnknownTab(id.0))
    }

    pub(crate) fn tab_mut(&mut self, i: usize) -> &mut Tab {
        Arc::make_mut(&mut Arc::make_mut(&mut self.tabs)[i])
    }
}

mod arrange;
mod closed;
mod duplicates;
mod find;
mod search;
#[cfg(test)]
mod tests;
