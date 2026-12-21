use std::sync::Arc;

use pb_ports::{EnginePort, ShieldsTarget};
use pb_privacy::{PrivacyPolicy, prepare_navigation};
use pb_shields::{BlockingStrategy, Compiled, Decision, RequestInfo, SharedMatcher};
use pb_state::{BrowserState, Command, Effect};

use crate::Error;

/// The browser core: owns state, applies privacy policy and drives the engine.
pub struct Core {
    engine: Arc<dyn EnginePort>,
    shields_target: Arc<dyn ShieldsTarget>,
    policy: PrivacyPolicy,
    shields: BlockingStrategy,
    /// Current per-request rules. Shared so a network thread can match
    /// without locking the core, and still see rule updates.
    matcher: SharedMatcher,
    state: BrowserState,
}

impl Core {
    /// Create a core for an engine and its shields target.
    ///
    /// Fails if the engine cannot apply content blocking: an ad-free browser
    /// must not start without shields.
    pub fn new(
        engine: Arc<dyn EnginePort>,
        shields_target: Arc<dyn ShieldsTarget>,
        policy: PrivacyPolicy,
    ) -> Result<Self, Error> {
        let shields =
            BlockingStrategy::select(engine.capabilities(), &shields_target.accepted_formats())?;
        Ok(Self {
            engine,
            shields_target,
            policy,
            shields,
            matcher: SharedMatcher::default(),
            state: BrowserState::default(),
        })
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
            Compiled::Rules(payload) => self.shields_target.apply(&payload)?,
        }
        Ok(())
    }

    /// Decide a network request, for engines using
    /// [`BlockingStrategy::PerRequest`].
    ///
    /// Allows everything until rules are installed, and always allows for
    /// declarative engines, which block inside the engine instead.
    pub fn check_request(&self, request: &RequestInfo) -> Decision {
        self.matcher.decide(request)
    }

    /// A handle for a network thread to decide requests without going
    /// through the core. It stays valid across rule updates: later
    /// [`install_rules`](Self::install_rules) calls are seen by every handle.
    /// `None` for declarative engines, which block inside the engine.
    pub fn request_matcher(&self) -> Option<SharedMatcher> {
        (self.shields == BlockingStrategy::PerRequest).then(|| self.matcher.clone())
    }

    /// The blocking strategy chosen for this engine.
    pub fn blocking_strategy(&self) -> BlockingStrategy {
        self.shields
    }

    /// Current state snapshot for the UI to render.
    pub fn snapshot(&self) -> BrowserState {
        self.state.clone()
    }

    /// Apply a user command and return the new snapshot.
    ///
    /// URLs are validated and rewritten by the privacy policy before they
    /// reach the state or the engine.
    ///
    /// The command is atomic: on any error (invalid command, rejected URL or
    /// engine failure) the state is unchanged, and a tab the engine opened
    /// for this command is closed again.
    pub fn dispatch(&mut self, cmd: Command) -> Result<BrowserState, Error> {
        let cmd = self.sanitize(cmd)?;
        let mut next = self.state.clone();
        let effects = next.apply(cmd)?;
        self.run_all(effects)?;
        self.state = next;
        Ok(self.snapshot())
    }

    fn sanitize(&self, cmd: Command) -> Result<Command, Error> {
        let prepare = |u: &str| prepare_navigation(u, &self.policy);
        Ok(match cmd {
            Command::OpenTab { url, private } => Command::OpenTab {
                url: url.as_deref().map(prepare).transpose()?,
                private,
            },
            Command::Navigate { tab, url } => Command::Navigate {
                tab,
                url: prepare(&url)?,
            },
            other => other,
        })
    }

    /// Run effects in order. If one fails, close any tab opened by an earlier
    /// effect of the same command so the engine matches the unchanged state.
    fn run_all(&self, effects: Vec<Effect>) -> Result<(), Error> {
        let mut opened = Vec::new();
        for effect in effects {
            let opens = match effect {
                Effect::OpenTab { id, .. } => Some(id),
                _ => None,
            };
            if let Err(err) = self.run(effect) {
                for id in opened {
                    // Best effort: the original error is the one to report.
                    let _ = self.engine.close_tab(id);
                }
                return Err(err);
            }
            opened.extend(opens);
        }
        Ok(())
    }

    fn run(&self, effect: Effect) -> Result<(), Error> {
        match effect {
            Effect::OpenTab { id, private } => self.engine.open_tab(id, private)?,
            Effect::CloseTab(id) => self.engine.close_tab(id)?,
            Effect::LoadUrl(id, url) => self.engine.load_url(id, &url)?,
        }
        Ok(())
    }
}
