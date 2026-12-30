//! App start and exit: what to restore, save or erase, so "clear data on
//! exit" holds even when an exit is missed (crash, force quit, low battery).

use pb_state::BrowserState;

use crate::{Core, Error};

/// What the shell does with its own files when the app exits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExitPlan {
    /// Write [`Core::export_session`] so tabs come back next launch.
    pub save_session: bool,
    /// Call `DataStore::clear_history` and delete any saved session.
    pub clear_history: bool,
    /// Write [`Core::export_settings`] again: the burn forgot remembered
    /// site permissions, which the settings file still names.
    pub save_settings: bool,
    /// The engine deleted its website data. `false` only when
    /// clear-on-exit is on and the engine failed; the next launch tries
    /// again.
    pub website_data_cleared: bool,
}

/// What the shell does with its own files at launch, after
/// [`Core::on_launch`].
///
/// Separately from this plan, shells call `DataStore::compact` once a day
/// on the store's background queue: at launch if the last run was a day
/// ago or more, and, for an app that stays open, from the platform's
/// daily background-task scheduler, batched with other work (ADR 0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchPlan {
    /// Call `DataStore::clear_history` (on its background queue) and delete
    /// the saved session file.
    pub clear_history: bool,
    /// Write [`Core::export_settings`] again, as for
    /// [`ExitPlan::save_settings`].
    pub save_settings: bool,
    /// `false` when clear-on-exit is on and the engine failed to delete its
    /// website data: tell the user, in plain words, that some site data may
    /// remain and that Burn retries it.
    pub website_data_cleared: bool,
    /// Call `DataStore::expire_history` with this age, on the store's
    /// background queue, after `warm_up`. `None` when history is kept
    /// until the limit or cleared anyway.
    pub expire_history_older_than_ms: Option<u64>,
    /// A Burn was cut short and is now finished in the engine: once
    /// history is cleared, the session deleted and the settings saved,
    /// all successfully, call `DataStore::finish_burn` (ADR 0020).
    /// `false` while website data may remain: the next launch burns again.
    pub finish_burn: bool,
}

impl Core {
    /// Longest age a history page may reach under the current settings
    /// ([`HistoryRetention`](pb_privacy::HistoryRetention)). Shells pass it
    /// to `DataStore::expire_history` after launch and whenever the user
    /// shortens it.
    pub fn history_max_age_ms(&self) -> Option<u64> {
        self.policy.history_retention.max_age_ms()
    }

    /// The app is really exiting: the user quit it (macOS), or the OS is
    /// terminating it (iOS `applicationWillTerminate`, Android
    /// `onDestroy` with `isFinishing`). Not on going to the background:
    /// that would burn every tab and login each time the user switches
    /// apps. When the OS kills the app without notice,
    /// [`on_launch`](Self::on_launch) burns instead. With
    /// [`clear_on_exit`](pb_privacy::PrivacyPolicy::clear_on_exit) this
    /// burns: website data, tabs and pending history are gone.
    ///
    /// The plan never keeps data when clear-on-exit is on, even if the
    /// engine fails: the shell still deletes its files, and the next
    /// [`on_launch`](Self::on_launch) burns again.
    pub fn on_exit(&mut self) -> ExitPlan {
        if !self.policy.clear_on_exit {
            return ExitPlan {
                save_session: true,
                clear_history: false,
                save_settings: false,
                website_data_cleared: true,
            };
        }
        let cleared = self.burn_for_exit();
        ExitPlan {
            save_session: false,
            clear_history: true,
            save_settings: true,
            website_data_cleared: cleared,
        }
    }

    /// Burn; if the engine refuses to clear website data, still empty the
    /// browser the way a burn does (every tab and the closed-tab list gone,
    /// nothing woken or loaded) and drop pending history. Returns whether
    /// website data is gone.
    fn burn_for_exit(&mut self) -> bool {
        match self.burn() {
            Ok(_) => true,
            Err(Error::BurnIncomplete) => false,
            // Any other error is the first clear failing (nothing was
            // closed). The app is leaving, so empty the browser anyway and
            // report that website data may remain.
            Err(_) => {
                let mut next = self.state.clone();
                let effects = next.apply(pb_state::Command::Burn).unwrap_or_default();
                for effect in effects {
                    if let pb_state::Effect::CloseTab(id) = effect {
                        // Best effort: the app is leaving.
                        let _ = self.engine.close_tab(id);
                    }
                }
                self.state = next;
                self.recency.clear();
                self.tab_use.clear();
                self.stats.reset();
                self.history.clear();
                self.https.clear();
                self.guard.forget_opened();
                self.permissions.clear();
                self.zoom.clear();
                self.cleaned_links.clear();
                self.rotate_fingerprint_keys();
                false
            }
        }
    }

    /// First call after the settings are imported: restore the saved
    /// session, or burn whatever a missed exit (with `clear_on_exit`) or
    /// a Burn the app did not finish left behind, and restore nothing.
    /// `burn_pending` is `DataStore::burn_pending` (ADR 0020); pass `true`
    /// if that call fails, since burning again is safe and restoring a
    /// burned session is not. Only the focused restored tab loads.
    pub fn on_launch(
        &mut self,
        saved_session: Option<&[u8]>,
        burn_pending: bool,
    ) -> Result<(BrowserState, LaunchPlan), Error> {
        if self.policy.clear_on_exit || burn_pending {
            let cleared = self.burn_for_exit();
            return Ok((
                self.snapshot(),
                LaunchPlan {
                    clear_history: true,
                    save_settings: true,
                    website_data_cleared: cleared,
                    expire_history_older_than_ms: None,
                    // Keep the marker while website data may remain, so
                    // the next launch burns again.
                    finish_burn: burn_pending && cleared,
                },
            ));
        }
        let snap = match saved_session {
            Some(bytes) => self.restore_session(bytes)?,
            None => self.snapshot(),
        };
        Ok((
            snap,
            LaunchPlan {
                clear_history: false,
                save_settings: false,
                website_data_cleared: true,
                expire_history_older_than_ms: self.history_max_age_ms(),
                finish_burn: false,
            },
        ))
    }
}
