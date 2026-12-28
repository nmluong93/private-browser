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
    /// The engine deleted its website data. `false` only when
    /// clear-on-exit is on and the engine failed; the next launch tries
    /// again.
    pub website_data_cleared: bool,
}

/// What the shell does with its own files at launch, after
/// [`Core::on_launch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchPlan {
    /// Call `DataStore::clear_history` (on its background queue) and delete
    /// the saved session file.
    pub clear_history: bool,
    /// `false` when clear-on-exit is on and the engine failed to delete its
    /// website data: tell the user, in plain words, that some site data may
    /// remain and that Burn retries it.
    pub website_data_cleared: bool,
}

impl Core {
    /// The app is about to exit (or go to the background, on phones, where
    /// the OS may end it without notice). With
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
                website_data_cleared: true,
            };
        }
        let cleared = self.burn_for_exit();
        ExitPlan {
            save_session: false,
            clear_history: true,
            website_data_cleared: cleared,
        }
    }

    /// Burn; if the engine refuses the first clear, still close every tab
    /// and drop pending history. Returns whether website data is gone.
    fn burn_for_exit(&mut self) -> bool {
        match self.burn() {
            Ok(_) => true,
            Err(_) => {
                // The burn gate failed (nothing closed) or only the last
                // clear failed (all closed). Leaving the app, the tabs must
                // go either way; closing an already-empty browser is a no-op.
                let ids: Vec<_> = self.state.tabs().iter().map(|t| t.id).collect();
                for id in ids {
                    let _ = self.dispatch(pb_state::Command::CloseTab(id));
                }
                self.history.clear();
                false
            }
        }
    }

    /// First call after the settings are imported: restore the saved
    /// session, or with `clear_on_exit` burn whatever a missed exit left
    /// behind and restore nothing. Only the focused restored tab loads.
    pub fn on_launch(
        &mut self,
        saved_session: Option<&[u8]>,
    ) -> Result<(BrowserState, LaunchPlan), Error> {
        if self.policy.clear_on_exit {
            let cleared = self.burn_for_exit();
            return Ok((
                self.snapshot(),
                LaunchPlan {
                    clear_history: true,
                    website_data_cleared: cleared,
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
                website_data_cleared: true,
            },
        ))
    }
}
