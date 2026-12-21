use std::sync::Arc;

use pb_ports::{EnginePort, ShieldsTarget};
use pb_privacy::{PrivacyPolicy, clean_url};
use pb_shields::BlockingStrategy;
use pb_state::{BrowserState, Command, Effect};

use crate::Error;

/// The browser core: owns state, applies privacy policy and drives the engine.
pub struct Core {
    engine: Arc<dyn EnginePort>,
    policy: PrivacyPolicy,
    shields: BlockingStrategy,
    state: BrowserState,
}

impl Core {
    /// Create a core for an engine and its shields target.
    ///
    /// Fails if the engine cannot apply content blocking: an ad-free browser
    /// must not start without shields.
    pub fn new(
        engine: Arc<dyn EnginePort>,
        shields_target: &dyn ShieldsTarget,
        policy: PrivacyPolicy,
    ) -> Result<Self, Error> {
        let shields =
            BlockingStrategy::select(engine.capabilities(), &shields_target.accepted_formats())?;
        Ok(Self {
            engine,
            policy,
            shields,
            state: BrowserState::default(),
        })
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
    /// URLs are cleaned according to the privacy policy before they reach the
    /// state or the engine. If the command is invalid the state is unchanged.
    pub fn dispatch(&mut self, cmd: Command) -> Result<BrowserState, Error> {
        let cmd = self.sanitize(cmd)?;
        let effects = self.state.apply(cmd)?;
        for effect in effects {
            self.run(effect)?;
        }
        Ok(self.snapshot())
    }

    fn sanitize(&self, cmd: Command) -> Result<Command, Error> {
        if !self.policy.strip_tracking_params {
            return Ok(cmd);
        }
        Ok(match cmd {
            Command::OpenTab { url, private } => Command::OpenTab {
                url: url.map(|u| clean_url(&u).map(|c| c.url)).transpose()?,
                private,
            },
            Command::Navigate { tab, url } => Command::Navigate {
                tab,
                url: clean_url(&url)?.url,
            },
            other => other,
        })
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
