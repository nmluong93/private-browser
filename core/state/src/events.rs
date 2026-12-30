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
                if current.loading
                    && current.progress == 0
                    && current.blocked_count == 0
                    && current.load_error.is_none()
                    && current.find.is_none()
                {
                    return false;
                }
                let tab = self.tab_mut(i);
                if tab.load_error.is_some() {
                    // Not a retry, which clears the error itself: the page
                    // behind the error page loads something.
                    tab.show_page_address();
                }
                tab.start_loading();
            }
            EngineEvent::Progress { percent, .. } => {
                let percent = percent.min(100);
                if current.progress == percent {
                    return false;
                }
                self.tab_mut(i).progress = percent;
            }
            EngineEvent::LoadFinished(_) => {
                // Some engines also finish a failed load: keep the error
                // page and do not claim the page loaded.
                if current.load_error.is_some() {
                    if !current.loading {
                        return false;
                    }
                    self.tab_mut(i).loading = false;
                    return true;
                }
                let not_shown = current.load_not_shown();
                if !current.loading && current.progress == 100 && !not_shown {
                    return false;
                }
                let tab = self.tab_mut(i);
                if not_shown {
                    // Stopped, or it became a download: the old page stays.
                    tab.note_page_load(None);
                }
                tab.loading = false;
                tab.progress = 100;
            }
            EngineEvent::LoadFailed { error, .. } => {
                let same_url = current.loading_url() == current.url.as_deref();
                if !current.loading && current.load_error == Some(error) && same_url {
                    return false;
                }
                let tab = self.tab_mut(i);
                tab.show_failed_address();
                tab.loading = false;
                tab.load_error = Some(error);
            }
            EngineEvent::UrlChanged { url, .. } => {
                let url = check_url(&url);
                if !current.shows_page(url.as_deref()) {
                    self.tab_mut(i).page_shown(url.clone());
                }
                if self.tabs()[i].url == url {
                    return false;
                }
                let tab = self.tab_mut(i);
                // An error belongs to the page that failed: a different
                // page (cache, redirect) is not that error.
                if url.is_some() {
                    tab.load_error = None;
                }
                tab.url = url;
            }
            EngineEvent::LoadingUrl { url, .. } => {
                let tab = self.tab_mut(i);
                tab.note_page_load(check_url(&url));
                // Its address, if any, is gone: so is the error page.
                tab.load_error = None;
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
            EngineEvent::FindResult {
                current: at, total, ..
            } => {
                // Only for a search in progress; the engine's numbers are
                // untrusted, so the current match never passes the total.
                let Some(find) = &current.find else {
                    return false;
                };
                let at = at.min(total);
                if find.current == at && find.total == total {
                    return false;
                }
                if let Some(f) = &mut self.tab_mut(i).find {
                    f.current = at;
                    f.total = total;
                }
            }
            EngineEvent::AudioChanged { playing, .. } => {
                if current.playing_audio == playing {
                    return false;
                }
                self.tab_mut(i).playing_audio = playing;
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
    use pb_ports::{LoadError, TabId};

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

    #[test]
    fn a_failed_load_stops_loading_and_keeps_the_error() {
        let (mut s, t) = with_tab();
        let failed = EngineEvent::LoadFailed {
            tab: t,
            error: LoadError::HostNotFound,
        };
        assert!(s.apply_event(failed.clone(), accept));
        let tab = s.tab(t).unwrap();
        assert!(!tab.loading);
        assert_eq!(tab.load_error, Some(LoadError::HostNotFound));
        // The same report again changes nothing.
        assert!(!s.apply_event(failed, accept));
    }

    #[test]
    fn finishing_a_failed_load_keeps_the_error_page() {
        let (mut s, t) = with_tab();
        s.apply_event(EngineEvent::LoadStarted(t), accept);
        s.apply_event(
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::TimedOut,
            },
            accept,
        );
        assert!(!s.apply_event(EngineEvent::LoadFinished(t), accept));
        let tab = s.tab(t).unwrap();
        assert_eq!(tab.load_error, Some(LoadError::TimedOut));
        assert_ne!(tab.progress, 100, "a failed page never shows as loaded");
    }

    #[test]
    fn the_next_load_clears_the_error() {
        let (mut s, t) = with_tab();
        let fail = |s: &mut BrowserState| {
            s.apply_event(
                EngineEvent::LoadFailed {
                    tab: t,
                    error: LoadError::Offline,
                },
                accept,
            )
        };
        fail(&mut s);
        assert!(s.apply_event(EngineEvent::LoadStarted(t), accept));
        assert_eq!(s.tab(t).unwrap().load_error, None);

        fail(&mut s);
        s.apply(Command::Reload(t)).unwrap();
        assert_eq!(s.tab(t).unwrap().load_error, None);

        fail(&mut s);
        s.apply(Command::Navigate {
            tab: t,
            url: "https://b.test/".into(),
        })
        .unwrap();
        assert_eq!(s.tab(t).unwrap().load_error, None);
    }

    #[test]
    fn discarding_a_tab_forgets_its_error() {
        let (mut s, t) = with_tab();
        s.apply(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap();
        s.apply_event(
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::Other,
            },
            accept,
        );
        s.apply(Command::DiscardTab(t)).unwrap();
        assert_eq!(s.tab(t).unwrap().load_error, None);
    }

    #[test]
    fn a_failure_after_a_finished_load_shows_the_error() {
        let (mut s, t) = with_tab();
        s.apply_event(EngineEvent::LoadFinished(t), accept);
        assert!(s.apply_event(
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::ConnectionFailed,
            },
            accept,
        ));
        assert_eq!(
            s.tab(t).unwrap().load_error,
            Some(LoadError::ConnectionFailed)
        );
    }

    #[test]
    fn showing_another_page_clears_the_error() {
        let (mut s, t) = with_tab();
        s.apply_event(
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::TimedOut,
            },
            accept,
        );
        // A rejected URL is not another page: the error stays.
        s.apply_event(
            EngineEvent::UrlChanged {
                tab: t,
                url: "about:neterror".into(),
            },
            reject,
        );
        assert_eq!(s.tab(t).unwrap().load_error, Some(LoadError::TimedOut));
        s.apply_event(
            EngineEvent::UrlChanged {
                tab: t,
                url: "https://b.test/".into(),
            },
            accept,
        );
        assert_eq!(s.tab(t).unwrap().load_error, None);
    }

    #[test]
    fn going_back_from_an_error_page_clears_it() {
        let (mut s, t) = with_tab();
        s.apply_event(
            EngineEvent::HistoryChanged {
                tab: t,
                can_go_back: true,
                can_go_forward: false,
            },
            accept,
        );
        s.apply_event(
            EngineEvent::LoadFailed {
                tab: t,
                error: LoadError::Offline,
            },
            accept,
        );
        s.apply(Command::GoBack(t)).unwrap();
        assert_eq!(s.tab(t).unwrap().load_error, None);
    }
}
