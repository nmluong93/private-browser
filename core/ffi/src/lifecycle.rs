#![forbid(unsafe_code)]
//! App exit and launch: what to save, restore or erase (ADR 0008).

use crate::{BrowserCore, BrowserError, BrowserSnapshot};

#[uniffi::export]
impl BrowserCore {
    /// The app is really exiting (quit, or the OS terminating it), not
    /// going to the background. Follow the plan for the session file and
    /// history (with clear-on-exit, this burns).
    pub fn on_exit(&self) -> ExitPlanInfo {
        let p = self.lock().on_exit();
        ExitPlanInfo {
            save_session: p.save_session,
            clear_history: p.clear_history,
            save_settings: p.save_settings,
            website_data_cleared: p.website_data_cleared,
        }
    }

    /// First call after importing settings: restores `saved_session`, or
    /// with clear-on-exit burns what a missed exit left.
    pub fn on_launch(&self, saved_session: Option<Vec<u8>>) -> Result<LaunchInfo, BrowserError> {
        let (snap, plan) = self.lock().on_launch(saved_session.as_deref())?;
        Ok(LaunchInfo {
            snapshot: BrowserSnapshot::from(&snap),
            clear_history: plan.clear_history,
            save_settings: plan.save_settings,
            website_data_cleared: plan.website_data_cleared,
            expire_history_older_than_ms: plan.expire_history_older_than_ms,
        })
    }
}

/// What to do with the shell's files at exit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ExitPlanInfo {
    /// Save `export_session` for the next launch.
    pub save_session: bool,
    /// Clear history (`BrowserData::clear_history`) and delete the session.
    pub clear_history: bool,
    /// Save `export_settings` again: remembered site permissions were
    /// forgotten and the settings file still names those sites.
    pub save_settings: bool,
    /// `false` if the engine failed to delete website data.
    pub website_data_cleared: bool,
}

/// The state after launch and what to do with the shell's files.
#[derive(uniffi::Record)]
pub struct LaunchInfo {
    /// The state to render first.
    pub snapshot: BrowserSnapshot,
    /// Clear history and delete the session file.
    pub clear_history: bool,
    /// Save `export_settings` again (see `ExitPlanInfo::save_settings`).
    pub save_settings: bool,
    /// `false` if the engine failed to delete website data; say so.
    pub website_data_cleared: bool,
    /// Pass to `BrowserData::expire_history` in the background, after
    /// `warm_up`; `None` means nothing to expire.
    pub expire_history_older_than_ms: Option<u64>,
}
