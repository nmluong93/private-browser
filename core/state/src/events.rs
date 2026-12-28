use pb_ports::EngineEvent;

use crate::{BrowserState, sanitize_title};

impl BrowserState {
    /// Apply something the engine reported. Returns whether the state changed.
    ///
    /// Events are untrusted. `check_url` turns an engine-reported URL into
    /// the URL to display, or `None` when it must not be shown (wrong
    /// scheme, too long, unparsable); the tab then shows no URL rather than
    /// a stale one, so a page cannot keep a misleading address on screen.
    /// Titles are cleaned with [`sanitize_title`].
    ///
    /// Events for unknown or discarded tabs are ignored: they race with
    /// closing and discarding, which is not an error.
    pub fn apply_event(
        &mut self,
        event: EngineEvent,
        check_url: impl FnOnce(&str) -> Option<String>,
    ) -> bool {
        let Ok(i) = self.index_of(event.tab()) else {
            return false;
        };
        if self.tabs()[i].discarded {
            return false;
        }
        let current = &self.tabs()[i];
        // Compute the new values first so unchanged events do not copy the tab.
        match event {
            EngineEvent::LoadStarted(_) => {
                if current.loading && current.progress == 0 && current.blocked_count == 0 {
                    return false;
                }
                let tab = self.tab_mut(i);
                tab.loading = true;
                tab.progress = 0;
                tab.blocked_count = 0;
            }
            EngineEvent::Progress { percent, .. } => {
                let percent = percent.min(100);
                if current.progress == percent {
                    return false;
                }
                self.tab_mut(i).progress = percent;
            }
            EngineEvent::LoadFinished(_) => {
                if !current.loading && current.progress == 100 {
                    return false;
                }
                let tab = self.tab_mut(i);
                tab.loading = false;
                tab.progress = 100;
            }
            EngineEvent::UrlChanged { url, .. } => {
                let url = check_url(&url);
                if current.url == url {
                    return false;
                }
                self.tab_mut(i).url = url;
            }
            EngineEvent::TitleChanged { title, .. } => {
                let title = sanitize_title(&title);
                if current.title == title {
                    return false;
                }
                self.tab_mut(i).title = title;
            }
            EngineEvent::HistoryChanged {
                can_go_back,
                can_go_forward,
                ..
            } => {
                if current.can_go_back == can_go_back && current.can_go_forward == can_go_forward {
                    return false;
                }
                let tab = self.tab_mut(i);
                tab.can_go_back = can_go_back;
                tab.can_go_forward = can_go_forward;
            }
            EngineEvent::RequestsBlocked { count, .. } => {
                if count == 0 {
                    return false;
                }
                let tab = self.tab_mut(i);
                tab.blocked_count = tab.blocked_count.saturating_add(count);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use pb_ports::TabId;

    use super::*;
    use crate::Command;

    fn with_tab() -> (BrowserState, TabId) {
        let mut s = BrowserState::default();
        s.apply(Command::OpenTab {
            url: Some("https://a.test/".into()),
            private: false,
        })
        .unwrap();
        let id = s.active().unwrap();
        (s, id)
    }

    fn accept(u: &str) -> Option<String> {
        Some(u.to_owned())
    }

    fn reject(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn a_load_reports_progress_then_finishes() {
        let (mut s, t) = with_tab();
        // Opening with a URL already shows loading, so this changes nothing.
        assert!(!s.apply_event(EngineEvent::LoadStarted(t), accept));
        assert!(s.tab(t).unwrap().loading);
        assert!(s.apply_event(
            EngineEvent::Progress {
                tab: t,
                percent: 40
            },
            accept
        ));
        assert_eq!(s.tab(t).unwrap().progress, 40);
        assert!(s.apply_event(EngineEvent::LoadFinished(t), accept));
        let tab = s.tab(t).unwrap();
        assert!(!tab.loading);
        assert_eq!(tab.progress, 100);
    }

    #[test]
    fn progress_over_100_is_clamped() {
        let (mut s, t) = with_tab();
        s.apply_event(
            EngineEvent::Progress {
                tab: t,
                percent: 250,
            },
            accept,
        );
        assert_eq!(s.tab(t).unwrap().progress, 100);
    }

    #[test]
    fn a_new_load_resets_the_blocked_count() {
        let (mut s, t) = with_tab();
        s.apply_event(EngineEvent::RequestsBlocked { tab: t, count: 3 }, accept);
        s.apply_event(EngineEvent::RequestsBlocked { tab: t, count: 2 }, accept);
        assert_eq!(s.tab(t).unwrap().blocked_count, 5);
        s.apply_event(EngineEvent::LoadStarted(t), accept);
        assert_eq!(s.tab(t).unwrap().blocked_count, 0);
    }

    #[test]
    fn blocked_count_saturates_instead_of_overflowing() {
        let (mut s, t) = with_tab();
        let many = EngineEvent::RequestsBlocked {
            tab: t,
            count: u32::MAX,
        };
        s.apply_event(many.clone(), accept);
        s.apply_event(many, accept);
        assert_eq!(s.tab(t).unwrap().blocked_count, u32::MAX);
    }

    #[test]
    fn rejected_urls_clear_the_address_instead_of_keeping_a_stale_one() {
        let (mut s, t) = with_tab();
        let event = EngineEvent::UrlChanged {
            tab: t,
            url: "javascript:alert(1)".into(),
        };
        assert!(s.apply_event(event, reject));
        assert_eq!(s.tab(t).unwrap().url, None);
    }

    #[test]
    fn titles_from_pages_are_sanitized() {
        let (mut s, t) = with_tab();
        let event = EngineEvent::TitleChanged {
            tab: t,
            title: " Bank\u{202E} login \n".into(),
        };
        s.apply_event(event, accept);
        assert_eq!(s.tab(t).unwrap().title.as_deref(), Some("Bank login"));
    }

    #[test]
    fn history_changes_enable_back_and_forward() {
        let (mut s, t) = with_tab();
        assert_eq!(
            s.apply(Command::GoBack(t)),
            Err(crate::Error::CannotGoBack(t.0))
        );
        s.apply_event(
            EngineEvent::HistoryChanged {
                tab: t,
                can_go_back: true,
                can_go_forward: false,
            },
            accept,
        );
        assert!(s.apply(Command::GoBack(t)).is_ok());
    }

    #[test]
    fn events_for_unknown_tabs_are_ignored() {
        let (mut s, _) = with_tab();
        let before = s.clone();
        assert!(!s.apply_event(EngineEvent::LoadStarted(TabId(99)), accept));
        assert_eq!(s, before);
    }

    #[test]
    fn repeated_events_report_no_change() {
        let (mut s, t) = with_tab();
        let p = EngineEvent::Progress {
            tab: t,
            percent: 10,
        };
        assert!(s.apply_event(p.clone(), accept));
        assert!(!s.apply_event(p, accept));
        assert!(!s.apply_event(EngineEvent::RequestsBlocked { tab: t, count: 0 }, accept));
    }

    #[test]
    fn events_for_discarded_tabs_are_ignored() {
        let (mut s, t) = with_tab();
        s.apply(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap();
        s.apply(Command::DiscardTab(t)).unwrap();
        assert!(!s.apply_event(EngineEvent::LoadStarted(t), accept));
    }
}
