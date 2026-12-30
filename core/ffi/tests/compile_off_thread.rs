//! Compiling rules on a background thread stays off the core.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::Duration;

use pb_ffi::{
    AdapterError, BrowserCommand, BrowserCore, RuleFormatKind, ShieldsAdapter, default_policy,
};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, caps};

/// Compiles rules on another thread while the core is busy calling it.
#[derive(Default)]
struct CompilesInside {
    core: Mutex<Weak<BrowserCore>>,
    compiled: Mutex<Option<bool>>,
}

impl ShieldsAdapter for CompilesInside {
    fn accepted_formats(&self) -> Vec<RuleFormatKind> {
        vec![RuleFormatKind::WebKitContentRules]
    }
    fn apply(&self, _: RuleFormatKind, _: Vec<u8>) -> Result<(), AdapterError> {
        let Some(core) = self.core.lock().unwrap().upgrade() else {
            return Ok(());
        };
        let (done, wait) = mpsc::channel();
        std::thread::spawn(move || {
            let ok = core.compile_rules(vec!["||ads.example^\n".into()]).is_ok();
            done.send(ok).ok();
        });
        *self.compiled.lock().unwrap() = Some(wait.recv_timeout(Duration::from_secs(20)).is_ok());
        Ok(())
    }
}

#[test]
fn regression_compiling_rules_never_waits_for_or_runs_the_core() {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(false)));
    let shields = Arc::new(CompilesInside::default());
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine)),
        shields.clone(),
        default_policy(),
    )
    .unwrap();
    core.dispatch(BrowserCommand::OpenTab {
        url: None,
        private: false,
    })
    .unwrap();
    let rules = core.compile_rules(vec!["||ads.example^\n".into()]).unwrap();
    *shields.core.lock().unwrap() = Arc::downgrade(&core);
    core.install_rules(rules).unwrap();
    assert_eq!(*shields.compiled.lock().unwrap(), Some(true));
}
