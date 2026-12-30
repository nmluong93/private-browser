//! Fingerprinting protection: the plan the shell's document-start script
//! applies on each page (ADR 0009).

use pb_ports::{PlatformPort, TabId};
use pb_privacy::{FINGERPRINT_KEY_BYTES, FingerprintKeys, FingerprintPlan, site_host};

use crate::{Core, Error};

impl Core {
    /// Start a fingerprinting session with fresh keys from the platform's
    /// secure random source. Call once at launch, before `on_launch` or any
    /// command that loads a page: the core does not stop loads made before
    /// this call, it only refuses to hand out plans. Keys live in memory only; Burn replaces them.
    pub fn start_fingerprinting(&mut self, platform: &dyn PlatformPort) -> Result<(), Error> {
        let mut random = zeroize::Zeroizing::new([0u8; FINGERPRINT_KEY_BYTES]);
        platform.fill_random(random.as_mut_slice())?;
        self.fingerprint = Some(FingerprintKeys::from_random(*random));
        Ok(())
    }

    /// The noise plan for the top-level page `top_level_url` about to load
    /// in `tab`, for the shell's document-start script. The shell applies
    /// this one plan to every frame of the page, third-party and
    /// `about:blank`/`blob:` frames included: frames never get a plan of
    /// their own, so a tracker iframe sees different values on every site
    /// that embeds it. `None` when the protection is
    /// off, the page is not a web page, or the user turned shields off for
    /// the site (shields off means every protection off, so a broken site
    /// can always be fixed from one switch).
    ///
    /// Fails with [`Error::FingerprintingNotStarted`] if the protection is
    /// on but [`start_fingerprinting`](Self::start_fingerprinting) was
    /// never called: the shell must not silently load pages unprotected.
    pub fn fingerprint_plan(
        &self,
        tab: TabId,
        top_level_url: &str,
    ) -> Result<Option<FingerprintPlan>, Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if !self.policy.block_fingerprinting {
            return Ok(None);
        }
        let Some(site) = site_host(top_level_url) else {
            return Ok(None);
        };
        if self.exceptions.covers_host(&site) {
            return Ok(None);
        }
        let keys = self
            .fingerprint
            .as_ref()
            .ok_or(Error::FingerprintingNotStarted)?;
        Ok(Some(keys.plan(&site, t.private)))
    }

    /// New keys after Burn: sites cannot link visits from before it.
    pub(crate) fn rotate_fingerprint_keys(&mut self) {
        if let Some(keys) = &mut self.fingerprint {
            keys.rotate();
        }
    }

    /// New private-tab key once the last private tab closes, so the next
    /// private session cannot be linked to the last one.
    pub(crate) fn after_private_tabs_closed(&mut self, had_private: bool) {
        if !had_private || self.state.tabs().iter().any(|t| t.private) {
            return;
        }
        // The private session ended: forget what it allowed over HTTP, and
        // the dangerous sites it opened.
        self.https.forget_private();
        self.guard.forget_private();
        self.permissions.forget_private();
        self.zoom.forget_private();
        if let Some(keys) = &mut self.fingerprint {
            keys.rotate_private();
        }
    }
}
