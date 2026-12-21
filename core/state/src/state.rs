use pb_ports::TabId;

use crate::{Command, Effect, Error};

/// One tab as seen by the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    /// Stable id.
    pub id: TabId,
    /// Last URL requested, if any.
    pub url: Option<String>,
    /// Whether the tab uses a non-persistent data store.
    pub private: bool,
}

/// All browser state the UI renders. Cloning gives an immutable snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserState {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: u64,
}

impl BrowserState {
    /// Tabs in display order.
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The focused tab, if any.
    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    /// Apply a command and return the engine effects it requires.
    ///
    /// On error the state is unchanged.
    pub fn apply(&mut self, cmd: Command) -> Result<Vec<Effect>, Error> {
        match cmd {
            Command::OpenTab { url, private } => Ok(self.open_tab(url, private)),
            Command::CloseTab(id) => self.close_tab(id),
            Command::ActivateTab(id) => {
                self.index_of(id)?;
                self.active = Some(id);
                Ok(Vec::new())
            }
            Command::Navigate { tab, url } => {
                let i = self.index_of(tab)?;
                self.tabs[i].url = Some(url.clone());
                Ok(vec![Effect::LoadUrl(tab, url)])
            }
        }
    }

    fn open_tab(&mut self, url: Option<String>, private: bool) -> Vec<Effect> {
        self.next_id += 1;
        let id = TabId(self.next_id);
        self.tabs.push(Tab {
            id,
            url: url.clone(),
            private,
        });
        self.active = Some(id);

        let mut effects = vec![Effect::OpenTab { id, private }];
        if let Some(url) = url {
            effects.push(Effect::LoadUrl(id, url));
        }
        effects
    }

    fn close_tab(&mut self, id: TabId) -> Result<Vec<Effect>, Error> {
        let i = self.index_of(id)?;
        self.tabs.remove(i);
        if self.active == Some(id) {
            // Focus the tab that slid into this position, else the new last tab.
            self.active = self.tabs.get(i).or_else(|| self.tabs.last()).map(|t| t.id);
        }
        Ok(vec![Effect::CloseTab(id)])
    }

    fn index_of(&self, id: TabId) -> Result<usize, Error> {
        self.tabs
            .iter()
            .position(|t| t.id == id)
            .ok_or(Error::UnknownTab(id.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(state: &mut BrowserState, url: Option<&str>) -> TabId {
        state
            .apply(Command::OpenTab {
                url: url.map(str::to_owned),
                private: false,
            })
            .unwrap();
        state.active().unwrap()
    }

    #[test]
    fn opening_a_tab_focuses_it_and_asks_engine_to_open_and_load() {
        let mut s = BrowserState::default();
        let effects = s
            .apply(Command::OpenTab {
                url: Some("https://a.test/".into()),
                private: true,
            })
            .unwrap();
        let id = s.active().unwrap();
        assert_eq!(
            effects,
            vec![
                Effect::OpenTab { id, private: true },
                Effect::LoadUrl(id, "https://a.test/".into()),
            ]
        );
        assert!(s.tabs()[0].private);
    }

    #[test]
    fn opening_a_blank_tab_does_not_load_anything() {
        let mut s = BrowserState::default();
        let effects = s
            .apply(Command::OpenTab {
                url: None,
                private: false,
            })
            .unwrap();
        assert_eq!(effects.len(), 1);
    }

    #[test]
    fn tab_ids_are_never_reused() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        s.apply(Command::CloseTab(a)).unwrap();
        let b = open(&mut s, None);
        assert_ne!(a, b);
    }

    #[test]
    fn closing_active_tab_focuses_the_next_one() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        let b = open(&mut s, None);
        let _c = open(&mut s, None);
        s.apply(Command::ActivateTab(a)).unwrap();
        s.apply(Command::CloseTab(a)).unwrap();
        assert_eq!(s.active(), Some(b));
    }

    #[test]
    fn closing_last_positioned_active_tab_focuses_the_previous_one() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        let b = open(&mut s, None);
        s.apply(Command::CloseTab(b)).unwrap();
        assert_eq!(s.active(), Some(a));
    }

    #[test]
    fn closing_an_inactive_tab_keeps_focus() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        let b = open(&mut s, None);
        s.apply(Command::CloseTab(a)).unwrap();
        assert_eq!(s.active(), Some(b));
    }

    #[test]
    fn closing_the_only_tab_leaves_no_active_tab() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        s.apply(Command::CloseTab(a)).unwrap();
        assert!(s.tabs().is_empty());
        assert_eq!(s.active(), None);
    }

    #[test]
    fn navigate_updates_url_and_emits_load() {
        let mut s = BrowserState::default();
        let a = open(&mut s, None);
        let effects = s
            .apply(Command::Navigate {
                tab: a,
                url: "https://b.test/".into(),
            })
            .unwrap();
        assert_eq!(effects, vec![Effect::LoadUrl(a, "https://b.test/".into())]);
        assert_eq!(s.tabs()[0].url.as_deref(), Some("https://b.test/"));
    }

    #[test]
    fn commands_on_unknown_tab_fail_and_leave_state_unchanged() {
        let mut s = BrowserState::default();
        open(&mut s, None);
        let before = s.clone();
        let ghost = TabId(999);
        assert_eq!(
            s.apply(Command::CloseTab(ghost)),
            Err(Error::UnknownTab(999))
        );
        assert_eq!(
            s.apply(Command::ActivateTab(ghost)),
            Err(Error::UnknownTab(999))
        );
        assert_eq!(
            s.apply(Command::Navigate {
                tab: ghost,
                url: "https://x.test/".into()
            }),
            Err(Error::UnknownTab(999))
        );
        assert_eq!(s, before);
    }
}
