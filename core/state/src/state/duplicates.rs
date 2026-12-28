//! Finding duplicate tabs: tabs showing the same page as another tab, for
//! "Close duplicate tabs".

use std::collections::HashMap;

use pb_ports::TabId;

use super::BrowserState;

impl BrowserState {
    /// Tabs that show the same page as another tab of the same kind
    /// (normal or private), in display order. Pages are compared without
    /// their `#fragment`. Of each set of duplicates one tab stays: the
    /// active tab if it is one of them, else the first pinned one, else the
    /// first. Pinned tabs are never listed, nor are blank tabs. Close the
    /// result with [`crate::Command::CloseTabs`] (one undo brings back the
    /// last [`super::MAX_CLOSED_TABS`]).
    pub fn duplicate_tabs(&self) -> Vec<TabId> {
        let key = |i: usize| {
            let t = &self.tabs[i];
            let url = t.url.as_deref()?;
            let page = url.split_once('#').map_or(url, |(page, _)| page);
            Some((page, t.private))
        };
        // The tab that stays, per page.
        let mut keep: HashMap<(&str, bool), usize> = HashMap::with_capacity(self.tabs.len());
        for i in 0..self.tabs.len() {
            let Some(k) = key(i) else { continue };
            let t = &self.tabs[i];
            match keep.get_mut(&k) {
                None => {
                    keep.insert(k, i);
                }
                Some(kept) => {
                    let current = &self.tabs[*kept];
                    let better = Some(t.id) == self.active
                        || (t.pinned && !current.pinned && Some(current.id) != self.active);
                    if better {
                        *kept = i;
                    }
                }
            }
        }
        (0..self.tabs.len())
            .filter(|&i| {
                let t = &self.tabs[i];
                !t.pinned && key(i).is_some_and(|k| keep.get(&k) != Some(&i))
            })
            .map(|i| self.tabs[i].id)
            .collect()
    }
}
