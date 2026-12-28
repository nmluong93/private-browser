//! History capture from engine events, and Burn, end to end against fakes.

#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_api::{
    Command, Core, DataStore, EngineEvent, Error, HistoryUpdate, MAX_PENDING_HISTORY,
    PrivacyPolicy, TabId,
};
use pb_ports::RuleFormat;
use pb_ports::fakes::{
    EngineCall, FakeEngine, FakePlatform, InMemorySecureStore, RecordingShieldsTarget,
};
use support::{Browser, EngineKind, caps};

fn open(core: &mut Core, url: &str, private: bool) -> TabId {
    core.dispatch(Command::OpenTab {
        url: Some(url.into()),
        private,
    })
    .unwrap()
    .active()
    .unwrap()
}

fn browser() -> Browser {
    Browser::new(
        EngineKind::PerRequest,
        FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
    )
}

fn finish(core: &mut Core, tab: TabId, title: Option<&str>) {
    if let Some(title) = title {
        core.handle_engine_event(EngineEvent::TitleChanged {
            tab,
            title: title.into(),
        });
    }
    core.handle_engine_event(EngineEvent::LoadFinished(tab));
}

fn core_on(engine: FakeEngine) -> (Core, Arc<FakeEngine>) {
    let engine = Arc::new(engine);
    let target = Arc::new(RecordingShieldsTarget::new(vec![
        RuleFormat::PerRequestMatcher,
    ]));
    let core = Core::new(engine.clone(), target, PrivacyPolicy::default()).unwrap();
    (core, engine)
}

#[test]
fn a_finished_load_queues_one_visit_with_its_title() {
    let mut b = browser();
    let tab = open(&mut b.core, "https://news.test/?utm_source=x", false);
    finish(&mut b.core, tab, Some("News"));
    // A repeated finish report changes nothing and adds nothing.
    b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    let updates = b.core.take_history_updates();
    assert_eq!(updates.len(), 1);
    assert_eq!(
        updates[0].url, "https://news.test/",
        "the cleaned URL is stored"
    );
    assert_eq!(updates[0].title.as_deref(), Some("News"));
    assert!(updates[0].new_visit);
    assert!(
        b.core.take_history_updates().is_empty(),
        "taking drains the queue"
    );
}

#[test]
fn a_title_after_the_load_updates_without_a_new_visit() {
    let mut b = browser();
    let tab = open(&mut b.core, "https://app.test/", false);
    finish(&mut b.core, tab, None);
    b.core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: "Inbox (3)".into(),
    });
    let updates = b.core.take_history_updates();
    assert_eq!(updates.len(), 2);
    assert!(!updates[1].new_visit);
    assert_eq!(updates[1].title.as_deref(), Some("Inbox (3)"));
}

#[test]
fn private_tabs_never_produce_history() {
    let mut b = browser();
    let tab = open(&mut b.core, "https://secret.test/", true);
    finish(&mut b.core, tab, Some("Secret"));
    b.core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: "Still secret".into(),
    });
    assert!(b.core.take_history_updates().is_empty());
}

#[test]
fn blank_and_hostile_pages_produce_no_history() {
    let mut b = browser();
    let tab = b
        .core
        .dispatch(Command::OpenTab {
            url: None,
            private: false,
        })
        .unwrap()
        .active()
        .unwrap();
    b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
    b.core.handle_engine_event(EngineEvent::UrlChanged {
        tab,
        url: "javascript:alert(1)".into(),
    });
    finish(&mut b.core, tab, Some("x"));
    assert!(b.core.take_history_updates().is_empty());
}

#[test]
fn pending_history_is_bounded_when_the_shell_falls_behind() {
    let mut b = browser();
    let tab = open(&mut b.core, "https://a.test/", false);
    for n in 0..MAX_PENDING_HISTORY + 10 {
        b.core.handle_engine_event(EngineEvent::LoadStarted(tab));
        b.core.handle_engine_event(EngineEvent::UrlChanged {
            tab,
            url: format!("https://a.test/{n}"),
        });
        b.core.handle_engine_event(EngineEvent::LoadFinished(tab));
    }
    let updates = b.core.take_history_updates();
    assert_eq!(updates.len(), MAX_PENDING_HISTORY);
    assert_eq!(
        updates[0].url, "https://a.test/10",
        "the oldest are dropped"
    );
}

#[test]
fn burn_clears_website_data_closes_all_tabs_and_drops_pending_history() {
    let mut b = browser();
    let a = open(&mut b.core, "https://a.test/", false);
    finish(&mut b.core, a, None);
    let p = open(&mut b.core, "https://p.test/", true);
    b.core.dispatch(Command::CloseTab(a)).unwrap();
    let before = b.engine.calls().len();

    let snap = b.core.burn().unwrap();
    assert!(snap.tabs().is_empty());
    assert!(!snap.can_reopen_closed_tab());
    assert_eq!(
        b.engine.calls()[before..],
        [
            EngineCall::ClearWebsiteData,
            EngineCall::Close(p),
            EngineCall::ClearWebsiteData
        ]
    );
    assert!(b.core.take_history_updates().is_empty());
}

#[test]
fn a_failed_burn_changes_nothing_and_says_so() {
    let (mut core, _) = core_on(FakeEngine::with_failing_clears(caps(
        EngineKind::PerRequest,
    )));
    let a = open(&mut core, "https://a.test/", false);
    finish(&mut core, a, None);
    let err = core.burn().unwrap_err();
    assert!(matches!(err, Error::Port(_)));
    assert_eq!(core.snapshot().tabs().len(), 1, "no tab is closed");
    assert_eq!(core.take_history_updates().len(), 1);
}

#[test]
fn burn_still_empties_the_browser_when_closing_a_tab_fails() {
    let (mut core, _) = core_on(FakeEngine::with_failing_closes(caps(
        EngineKind::PerRequest,
    )));
    open(&mut core, "https://a.test/", false);
    open(&mut core, "https://b.test/", true);
    assert!(core.burn().unwrap().tabs().is_empty());
}

#[test]
fn visits_flow_from_the_core_into_the_encrypted_store() {
    let mut b = browser();
    let platform = Arc::new(FakePlatform::new(1_700_000_000_000));
    let mut data = DataStore::open_in_memory(&InMemorySecureStore::default(), platform).unwrap();
    data.warm_up().unwrap();

    let tab = open(&mut b.core, "https://recipes.test/soup", false);
    finish(&mut b.core, tab, Some("Tomato soup"));
    let private = open(&mut b.core, "https://hidden.test/", true);
    finish(&mut b.core, private, Some("Hidden"));

    // What a shell does on its background thread.
    let updates: Vec<HistoryUpdate> = b.core.take_history_updates();
    data.record(&updates).unwrap();

    assert_eq!(data.history_len().unwrap(), 1);
    let got = data.suggest("tomato", 5).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].url, "https://recipes.test/soup");
    assert!(data.suggest("hidden", 5).unwrap().is_empty());

    // Burn: the core empties itself, the shell clears stored history.
    let food = data.create_folder("Food", None).unwrap();
    data.add_bookmark_in("https://recipes.test/soup", Some("Soup"), Some(food))
        .unwrap();
    b.core.burn().unwrap();
    data.clear_history().unwrap();
    assert_eq!(data.history_len().unwrap(), 0);
    let kept = data.bookmarks_in(Some(food), 10, 0).unwrap();
    assert_eq!(kept.len(), 1, "bookmarks and their folders survive a burn");
    assert_eq!(kept[0].folder, Some(food));
}

/// An engine whose second website-data clear fails.
struct ClearFailsLate {
    inner: FakeEngine,
    clears: std::sync::atomic::AtomicUsize,
}

impl pb_api::EnginePort for ClearFailsLate {
    fn capabilities(&self) -> pb_api::EngineCapabilities {
        self.inner.capabilities()
    }
    fn open_tab(&self, id: TabId, private: bool) -> Result<(), pb_api::PortError> {
        self.inner.open_tab(id, private)
    }
    fn close_tab(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.inner.close_tab(id)
    }
    fn load_url(&self, id: TabId, url: &str) -> Result<(), pb_api::PortError> {
        self.inner.load_url(id, url)
    }
    fn go_back(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.inner.go_back(id)
    }
    fn go_forward(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.inner.go_forward(id)
    }
    fn reload(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.inner.reload(id)
    }
    fn stop(&self, id: TabId) -> Result<(), pb_api::PortError> {
        self.inner.stop(id)
    }
    fn apply_privacy(&self, s: pb_api::EnginePrivacy) -> Result<(), pb_api::PortError> {
        self.inner.apply_privacy(s)
    }
    fn clear_site_data(&self, site: &str) -> Result<(), pb_api::PortError> {
        self.inner.clear_site_data(site)
    }
    fn find(&self, id: TabId, request: &pb_api::FindRequest) -> Result<(), pb_api::PortError> {
        self.inner.find(id, request)
    }
    fn set_zoom(&self, id: TabId, percent: u16) -> Result<(), pb_api::PortError> {
        self.inner.set_zoom(id, percent)
    }
    fn set_muted(&self, id: TabId, muted: bool) -> Result<(), pb_api::PortError> {
        self.inner.set_muted(id, muted)
    }
    fn set_desktop_mode(&self, id: TabId, desktop: bool) -> Result<(), pb_api::PortError> {
        self.inner.set_desktop_mode(id, desktop)
    }
    fn clear_website_data(&self) -> Result<(), pb_api::PortError> {
        let n = self
            .clears
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 1 {
            return Err(pb_api::PortError::Unsupported);
        }
        Ok(())
    }
}

#[test]
fn regression_burn_clears_again_after_pages_close_and_reports_if_that_fails() {
    let engine = Arc::new(ClearFailsLate {
        inner: FakeEngine::with_capabilities(caps(EngineKind::PerRequest)),
        clears: std::sync::atomic::AtomicUsize::new(0),
    });
    let target = Arc::new(RecordingShieldsTarget::new(vec![
        RuleFormat::PerRequestMatcher,
    ]));
    let mut core = Core::new(engine.clone(), target, PrivacyPolicy::default()).unwrap();
    open(&mut core, "https://a.test/", false);
    // First clear passes, the one after closing fails: tabs are gone, and
    // the user is told to burn again.
    assert_eq!(core.burn().err(), Some(Error::BurnIncomplete));
    assert!(core.snapshot().tabs().is_empty());
    assert_eq!(engine.clears.load(std::sync::atomic::Ordering::SeqCst), 2);
    // Burning again finishes it.
    assert!(core.burn().is_ok());
}
