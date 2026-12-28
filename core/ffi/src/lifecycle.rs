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
    /// burns what a missed exit (clear-on-exit) or an unfinished Burn left.
    /// Pass `BrowserData::burn_pending` as `burn_pending`.
    pub fn on_launch(
        &self,
        saved_session: Option<Vec<u8>>,
        burn_pending: bool,
    ) -> Result<LaunchInfo, BrowserError> {
        let (snap, plan) = self
            .lock()
            .on_launch(saved_session.as_deref(), burn_pending)?;
        Ok(LaunchInfo {
            snapshot: BrowserSnapshot::from(&snap),
            clear_history: plan.clear_history,
            save_settings: plan.save_settings,
            website_data_cleared: plan.website_data_cleared,
            expire_history_older_than_ms: plan.expire_history_older_than_ms,
            finish_burn: plan.finish_burn,
        })
    }

    /// "Forget this site" for the site of `page_url`: its website data in
    /// the engine, remembered permissions and closed tabs. Then call
    /// `BrowserData::forget_site` with the returned site, in the
    /// background, and save `export_settings` if asked.
    pub fn forget_site(&self, page_url: String) -> Result<ForgetPlanInfo, BrowserError> {
        let plan = self.lock().forget_site(&page_url)?;
        Ok(ForgetPlanInfo {
            site: plan.site,
            save_settings: plan.save_settings,
        })
    }
}

/// What to do after `forget_site`.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ForgetPlanInfo {
    /// Pass to `BrowserData::forget_site`.
    pub site: String,
    /// Save `export_settings` again.
    pub save_settings: bool,
}

// The site is user data: Debug output leaves it out.
impl std::fmt::Debug for ForgetPlanInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ForgetPlanInfo(save_settings: {})", self.save_settings)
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
    /// After clearing history, deleting the session and saving settings,
    /// call `BrowserData::finish_burn`: a Burn had been cut short.
    pub finish_burn: bool,
}
