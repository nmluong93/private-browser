//! Arranging tabs: moving, pinning, duplicating, and closing several at
//! once. Pinned tabs always form a prefix of the tab strip.

use std::sync::Arc;

use pb_ports::TabId;

use super::BrowserState;
use crate::{Effect, Error};

impl BrowserState {
    /// Number of pinned tabs (they come first).
    pub fn pinned_count(&self) -> usize {
        self.tabs.partition_point(|t| t.pinned)
    }

    /// `index` clamped to the group a tab with this pin state belongs to,
    /// in a strip of `len` positions.
    pub(crate) fn clamp_to_group(&self, index: usize, pinned: bool, len: usize) -> usize {
        let pinned_count = self.pinned_count();
        if pinned {
            index.min(pinned_count)
        } else {
            index.clamp(pinned_count, len)
        }
    }

    pub(super) fn move_tab(&mut self, id: TabId, to: usize) -> Result<Vec<Effect>, Error> {
        let from = self.index_of(id)?;
        let pinned = self.tabs[from].pinned;
        // Within the tab's own group.
        let last = self.tabs.len() - 1;
        let to = if pinned {
            to.min(self.pinned_count() - 1)
        } else {
            to.clamp(self.pinned_count(), last)
        };
        if to != from {
            let tabs = Arc::make_mut(&mut self.tabs);
            let tab = tabs.remove(from);
            tabs.insert(to, tab);
        }
        Ok(Vec::new())
    }

    pub(super) fn set_pinned(&mut self, id: TabId, pinned: bool) -> Result<Vec<Effect>, Error> {
        let from = self.index_of(id)?;
        if self.tabs[from].pinned == pinned {
            return Ok(Vec::new());
        }
        let tabs = Arc::make_mut(&mut self.tabs);
        let mut tab = tabs.remove(from);
        Arc::make_mut(&mut tab).pinned = pinned;
        // The end of the pinned group, or the start of the others: the
        // same position either way, once the tab is taken out.
        let at = self.pinned_count();
        Arc::make_mut(&mut self.tabs).insert(at, tab);
        Ok(Vec::new())
    }

    pub(super) fn duplicate(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        let source = &self.tabs[i];
        let (url, title, private) = (source.url.clone(), source.title.clone(), source.private);
        let desktop = source.desktop_mode;
        let effects = self.insert_tab(i + 1, url, title, private, false)?;
        // The copy shows the page the same way.
        let copy = effects.iter().find_map(|e| match e {
            Effect::OpenTab { id, .. } => Some(*id),
            _ => None,
        });
        if desktop && let Some(copy) = copy {
            let at = self.index_of(copy)?;
            self.tab_mut(at).desktop_mode = true;
        }
        Ok(effects)
    }

    pub(super) fn close_others(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        self.index_of(id)?;
        let mut effects = self.close_where(|_, t| !t.pinned && t.id != id);
        self.active = Some(id);
        effects.extend(self.wake_active()?);
        Ok(effects)
    }

    pub(super) fn close_to_right(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        let mut effects = self.close_where(|pos, t| pos > i && !t.pinned);
        if self.active.is_none_or(|a| self.index_of(a).is_err()) {
            self.active = Some(id);
            effects.extend(self.wake_active()?);
        }
        Ok(effects)
    }

    pub(super) fn close_tabs(&mut self, ids: &[TabId]) -> Result<Vec<Effect>, Error> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let ids: std::collections::HashSet<TabId> = ids.iter().copied().collect();
        let active_pos = self.active.and_then(|a| self.index_of(a).ok());
        let mut effects = self.close_where(|_, t| ids.contains(&t.id));
        if self.active.is_none_or(|a| self.index_of(a).is_err()) {
            self.active = active_pos
                .and_then(|p| self.tabs.get(p).or_else(|| self.tabs.last()))
                .map(|t| t.id);
            effects.extend(self.wake_active()?);
        }
        Ok(effects)
    }

    /// Close the tabs `close` picks as one batch for
    /// [`crate::Command::ReopenClosedTab`]: engine closes for the tabs
    /// that have a view, in strip order.
    fn close_where(&mut self, close: impl Fn(usize, &crate::Tab) -> bool) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut kept = Vec::with_capacity(self.tabs.len());
        let mut removed = Vec::new();
        let old = std::mem::take(Arc::make_mut(&mut self.tabs));
        for (i, tab) in old.into_iter().enumerate() {
            if close(i, &tab) {
                if !tab.discarded {
                    effects.push(Effect::CloseTab(tab.id));
                }
                removed.push((i, tab.clone(), self.active == Some(tab.id)));
            } else {
                kept.push(tab);
            }
        }
        self.tabs = Arc::new(kept);
        self.remember_closed(removed);
        effects
    }
}
