//! Content blocking and the per-site shields switch.

use pb_ports::{RuleFormat, TabId};
use pb_privacy::site_host;
use pb_shields::{
    BlockingStrategy, Compiled, Decision, Matcher, PageScripts, ParamRules, RequestInfo,
    SharedMatcher, SiteExceptions, TrustedKeys, compile, verify_bundle, with_site_exceptions,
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

/// What [`compile_bundle`] needs to know about the core, taken with
/// [`Core::bundle_request`] so compiling can run on another thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleRequest {
    /// How rules reach this engine.
    pub strategy: BlockingStrategy,
    /// Lowest bundle version the core accepts now.
    pub min_version: u64,
    /// Include cookie-banner lists (the user's setting).
    pub cookie_banners: bool,
}

/// Rules from a signed filter-list bundle, verified and compiled for one
/// blocking strategy by [`compile_bundle`].
pub struct CompiledBundle {
    version: u64,
    cookie_banners: bool,
    compiled: Compiled,
    page_scripts: PageScripts,
    param_rules: ParamRules,
    /// Hiding rules the core answers for, on engines that block requests
    /// themselves but cannot hide elements from compiled rules (Gecko).
    cosmetics: Option<Matcher>,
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

/// Verify a downloaded filter-list bundle and compile the lists the user's
/// settings call for.
///
/// Rejects the bundle unless a key in `keys` signed it and its version is
/// at least `request.min_version`. Slow (hashing and compiling megabytes):
/// run it on a background thread, then hand the result to
/// [`Core::install_bundle`]. Nothing changes on failure, so the rules in
/// force stay.
pub fn compile_bundle(
    request: &BundleRequest,
    bytes: &[u8],
    keys: &TrustedKeys,
) -> Result<CompiledBundle, Error> {
    let bundle = verify_bundle(bytes, keys, request.min_version.checked_sub(1))?;
    let version = bundle.version;
    let resources = bundle.resources()?;
    let redirects = match request.strategy {
        BlockingStrategy::PerRequest => Some(bundle.redirects()?),
        BlockingStrategy::Declarative(_) => None,
    };
    let lists = bundle.select(request.cookie_banners);
    // Scriptlets work the same for every strategy: declarative engines
    // cannot express them as rules, so the core answers for them too.
    let page_scripts = PageScripts::new(&lists, resources);
    // So are `$removeparam` rules: the core cleans page addresses for
    // every engine (ADR 0017).
    let param_rules = ParamRules::new(&lists);
    // DNR has no element hiding: the core answers Gecko's content script
    // from the lists' cosmetic rules (ADR 0019). WebKit compiles them in;
    // per-request engines get them from the full matcher.
    let cosmetics = match request.strategy {
        BlockingStrategy::Declarative(RuleFormat::GeckoExtension) => {
            Some(Matcher::cosmetics_only(lists.clone())?)
        }
        _ => None,
    };
    let compiled = match compile(request.strategy, lists)? {
        // Only the core answers per-request engines, so only they can
        // serve redirect stand-ins (ADR 0014); declarative rules block.
        Compiled::Matcher(m) => Compiled::Matcher(match redirects {
            Some(r) => m.with_redirects(r),
            None => m,
        }),
        rules => rules,
    };
    Ok(CompiledBundle {
        version,
        cookie_banners: request.cookie_banners,
        compiled,
        page_scripts,
        param_rules,
        cosmetics,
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
        self.rules_cookie_banners = bundle.cookie_banners;
        self.page_scripts = Some(bundle.page_scripts);
        self.param_rules = Some(bundle.param_rules);
        if let Some(cosmetics) = bundle.cosmetics {
            self.matcher.replace(cosmetics);
        }
        Ok(())
    }

    /// Everything [`compile_bundle`] needs, to take to a background thread.
    pub fn bundle_request(&self) -> BundleRequest {
        BundleRequest {
            strategy: self.shields,
            min_version: self.min_bundle_version(),
            cookie_banners: self.policy.hide_cookie_banners,
        }
    }

    /// The installed bundle was compiled for other settings (the user
    /// turned cookie-banner hiding on or off): compile the saved bundle
    /// again with [`bundle_request`](Self::bundle_request) and install it.
    /// The same version is accepted for this rebuild.
    pub fn rules_need_rebuild(&self) -> bool {
        self.rules_version.is_some() && self.rules_cookie_banners != self.policy.hide_cookie_banners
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
    /// accepts now: newer than the installed one (or the same one, for a
    /// [rebuild](Self::rules_need_rebuild)), and not below the restored
    /// version.
    pub fn min_bundle_version(&self) -> u64 {
        let step = u64::from(!self.rules_need_rebuild());
        let after_installed = self.rules_version.map_or(0, |v| v.saturating_add(step));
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
                // A Gecko bundle's hiding rules go with its network rules.
                self.matcher.clear();
            }
        }
        // Scriptlets and `$removeparam` rules belong to the rules they came
        // with: lists installed without a bundle bring none, so the old
        // bundle's stop too.
        // `install_bundle` sets its own after this. Only on success: a
        // failed install keeps the old rules and their scriptlets.
        self.page_scripts = None;
        self.param_rules = None;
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

    /// Hiding CSS for a page, for engines that get it from the core:
    /// per-request engines, and Gecko, whose compiled rules cannot hide
    /// elements. Empty for WebKit, which compiles cosmetic rules in, and
    /// on sites with shields off. Content scripts use
    /// [`cosmetic_matcher`](Self::cosmetic_matcher) for the same answers.
    pub fn page_cosmetics(&self, page_url: &str) -> pb_shields::PageCosmetics {
        if !self.cosmetics_from_core() {
            return pb_shields::PageCosmetics::default();
        }
        self.matcher.page_cosmetics(page_url)
    }

    /// A handle for the content-script thread to get hiding CSS without
    /// going through the core; it follows rule and site-shields updates.
    /// `None` for WebKit. On Gecko its `decide` allows every request (the
    /// engine blocks them itself).
    pub fn cosmetic_matcher(&self) -> Option<SharedMatcher> {
        self.cosmetics_from_core().then(|| self.matcher.clone())
    }

    fn cosmetics_from_core(&self) -> bool {
        self.shields != BlockingStrategy::Declarative(RuleFormat::WebKitContentRules)
    }

    /// The scriptlet script for a document (ADR 0012): the page itself
    /// (`frame_url == top_url`) or a frame in it. Rules match the
    /// document's own URL; shields being off is decided by the tab's
    /// top-level page, as for network blocking. Empty when no bundle is
    /// installed, no rule matches, or shields are off for `top_url`.
    /// Private tabs get the same protection.
    ///
    /// Shells run it in the document's own JavaScript world before its
    /// scripts: Gecko from the built-in extension's `document_start`
    /// content script, WebKit as a `WKUserScript` at document start. Cheap
    /// (microseconds) and does no I/O, but it locks the core: call it from
    /// the navigation callback.
    pub fn page_script(&self, top_url: &str, frame_url: &str) -> String {
        match &self.page_scripts {
            Some(s) if !self.exceptions.covers_url(top_url) => s.script_for(frame_url),
            _ => String::new(),
        }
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
