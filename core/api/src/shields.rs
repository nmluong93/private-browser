//! Content blocking and the per-site shields switch.

use pb_ports::TabId;
use pb_privacy::site_host;
use pb_shields::{
    BlockingStrategy, Compiled, Decision, RequestInfo, SharedMatcher, SiteExceptions, TrustedKeys,
    compile, verify_bundle, with_site_exceptions,
};

use crate::{Core, Error};

/// What the shields badge shows for one tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShieldsStatus {
    /// Shields are on for the tab's site.
    pub enabled: bool,
    /// Requests blocked since the page started loading (0 when off).
    pub blocked: u32,
    /// The user can turn shields off here: a web page in a normal tab.
    pub can_toggle: bool,
}

/// Rules from a signed filter-list bundle, verified and compiled for one
/// blocking strategy by [`compile_bundle`].
pub struct CompiledBundle {
    version: u64,
    compiled: Compiled,
}

impl CompiledBundle {
    /// The bundle's version.
    pub fn version(&self) -> u64 {
        self.version
    }
}

impl std::fmt::Debug for CompiledBundle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CompiledBundle(version: {})", self.version)
    }
}

/// Verify a downloaded filter-list bundle and compile its lists.
///
/// Rejects the bundle unless a key in `keys` signed it and its version is
/// at least `min_version` (pass [`Core::min_bundle_version`]). Slow (hashing and compiling
/// megabytes): run it on a background thread, then hand the result to
/// [`Core::install_bundle`]. Nothing changes on failure, so the rules in
/// force stay.
pub fn compile_bundle(
    strategy: BlockingStrategy,
    bytes: &[u8],
    keys: &TrustedKeys,
    min_version: u64,
) -> Result<CompiledBundle, Error> {
    let bundle = verify_bundle(bytes, keys, min_version.checked_sub(1))?;
    Ok(CompiledBundle {
        version: bundle.version,
        compiled: compile(strategy, bundle.lists)?,
    })
}

impl Core {
    /// Make a verified bundle's rules active. Refuses a bundle that is not
    /// newer than the one installed (it may have been verified before a
    /// newer one arrived). On any error the previous rules stay active.
    pub fn install_bundle(&mut self, bundle: CompiledBundle) -> Result<(), Error> {
        let min = self.min_bundle_version();
        if bundle.version < min {
            return Err(pb_shields::Error::StaleBundle {
                offered: bundle.version,
                installed: min.saturating_sub(1),
            }
            .into());
        }
        self.install_rules(bundle.compiled)?;
        self.rules_version = Some(bundle.version);
        Ok(())
    }

    /// Version of the signed bundle in force, if one was installed.
    pub fn rules_version(&self) -> Option<u64> {
        self.rules_version
    }

    /// After a restart, tell the core the version of the last bundle the
    /// shell saved, before installing anything. Older bundles are refused
    /// from then on, so a replayed old bundle cannot win the race with the
    /// saved one. The saved bundle itself (same version) is still accepted.
    /// Only ever raises the floor.
    pub fn restore_rules_version(&mut self, version: u64) {
        self.rules_floor = self.rules_floor.max(version);
    }

    /// The lowest bundle version [`install_bundle`](Self::install_bundle)
    /// accepts now: newer than the installed one, and not below the
    /// restored version.
    pub fn min_bundle_version(&self) -> u64 {
        let after_installed = self.rules_version.map_or(0, |v| v.saturating_add(1));
        after_installed.max(self.rules_floor)
    }

    /// Install filter rules built with [`pb_shields::compile`] for this
    /// core's [`blocking_strategy`](Self::blocking_strategy).
    ///
    /// Compiling takes from milliseconds to seconds for full lists, so shells
    /// run `compile` on a background thread and call this, which is cheap,
    /// with the result. On error the previous rules stay active.
    pub fn install_rules(&mut self, compiled: Compiled) -> Result<(), Error> {
        if !compiled.fits(self.shields) {
            return Err(pb_shields::Error::StrategyMismatch.into());
        }
        match compiled {
            Compiled::Matcher(m) => self.matcher.replace(m),
            Compiled::Rules(payload) => {
                let with_exceptions = with_site_exceptions(&payload, &self.exceptions)?;
                self.shields_target.apply(&with_exceptions)?;
                self.base_rules = Some(payload);
            }
        }
        Ok(())
    }

    /// Decide a network request, for engines using
    /// [`BlockingStrategy::PerRequest`].
    ///
    /// Allows everything until rules are installed, on sites with shields
    /// off, and always for declarative engines, which block inside the
    /// engine instead.
    pub fn check_request(&self, request: &RequestInfo) -> Decision {
        self.matcher.decide(request)
    }

    /// A handle for a network thread to decide requests without going
    /// through the core. It stays valid across updates: later
    /// [`install_rules`](Self::install_rules) and site-shields changes are
    /// seen by every handle. `None` for declarative engines.
    pub fn request_matcher(&self) -> Option<SharedMatcher> {
        (self.shields == BlockingStrategy::PerRequest).then(|| self.matcher.clone())
    }

    /// The blocking strategy chosen for this engine.
    pub fn blocking_strategy(&self) -> BlockingStrategy {
        self.shields
    }

    /// Sites with shields turned off.
    pub fn site_exceptions(&self) -> &SiteExceptions {
        &self.exceptions
    }

    /// Turn shields on or off for the site shown in `tab`, then reload the
    /// tab so the change is visible (best effort: the setting stands even
    /// if the reload fails).
    ///
    /// Exceptions are saved settings, so private tabs cannot add one: that
    /// would leave a trace of a private site ([`Error::PrivateTab`]).
    pub fn set_site_shields(&mut self, tab: TabId, enabled: bool) -> Result<(), Error> {
        let t = self
            .state
            .tab(tab)
            .ok_or(pb_state::Error::UnknownTab(tab.0))?;
        if t.private {
            return Err(Error::PrivateTab);
        }
        let host = t
            .url
            .as_deref()
            .and_then(site_host)
            .ok_or(Error::NotAWebPage)?;
        let mut next = self.exceptions.clone();
        let changed = if enabled {
            next.remove(&host)
        } else {
            next.insert(&host)?
        };
        if !changed {
            return Ok(());
        }
        self.set_site_exceptions(next)?;
        let _ = self.dispatch(pb_state::Command::Reload(tab));
        Ok(())
    }

    /// Replace all site exceptions (e.g. from imported settings) and apply
    /// them to the engine. On error the previous exceptions stay.
    pub fn set_site_exceptions(&mut self, exceptions: SiteExceptions) -> Result<(), Error> {
        if let Some(base) = &self.base_rules {
            // Re-applying makes the engine recompile its rule list, which
            // adapters do off the UI thread (ShieldsTarget contract).
            let payload = with_site_exceptions(base, &exceptions)?;
            self.shields_target.apply(&payload)?;
        }
        self.matcher.set_exceptions(exceptions.clone());
        self.exceptions = exceptions;
        Ok(())
    }

    /// What the shields badge shows for `tab`; `None` for an unknown tab.
    pub fn shields_status(&self, tab: TabId) -> Option<ShieldsStatus> {
        let t = self.state.tab(tab)?;
        let host = t.url.as_deref().and_then(site_host);
        let enabled = host
            .as_deref()
            .is_none_or(|h| !self.exceptions.covers_host(h));
        Some(ShieldsStatus {
            enabled,
            blocked: if enabled { t.blocked_count } else { 0 },
            can_toggle: host.is_some() && !t.private,
        })
    }
}
