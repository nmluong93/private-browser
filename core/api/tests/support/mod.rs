//! Shared fixtures for simulation tests: a small simulated web, the filter
//! list that goes with it, and engine set-ups that mirror the real shells.

#![allow(clippy::unwrap_used, dead_code)] // test support; not every test uses every item

use std::sync::Arc;

use pb_api::{
    Compiled, Core, Decision, EngineCapabilities, FilterList, PrivacyPolicy, RequestInfo,
    ResourceType, compile,
};
use pb_ports::RuleFormat;
use pb_ports::fakes::{FakeEngine, RecordingShieldsTarget, SimulatedWebKitTarget};

/// Filter list matching the simulated web.
pub const FILTERS: &str = include_str!("../fixtures/sim-filters.txt");

/// What a subresource is, and so whether shields must block it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Part of the page: blocking it breaks the site.
    Content,
    /// An ad or tracker: must be blocked.
    Unwanted,
}

/// One subresource request a page makes.
pub struct Sub {
    pub url: &'static str,
    pub ty: ResourceType,
    pub kind: Kind,
}

/// One page of the simulated web.
pub struct Page {
    pub url: &'static str,
    pub subs: &'static [Sub],
}

const fn sub(url: &'static str, ty: ResourceType, kind: Kind) -> Sub {
    Sub { url, ty, kind }
}

use Kind::{Content, Unwanted};
use ResourceType as T;

/// The simulated web: pages, each with the requests it makes.
pub const WEB: &[Page] = &[
    Page {
        url: "https://news.example/world/story?utm_source=sim&id=7",
        subs: &[
            sub("https://news.example/app.js", T::Script, Content),
            sub("https://news.example/site.css", T::Stylesheet, Content),
            sub("https://img.news.example/hero.jpg", T::Image, Content),
            sub(
                "https://fonts.fontcdn.example/serif.woff2",
                T::Font,
                Content,
            ),
            sub(
                "https://fonts.fontcdn.example/loader.js",
                T::Script,
                Unwanted,
            ),
            sub("https://ads.adnet.example/banner.js", T::Script, Unwanted),
            sub("https://adnet.example/consent.js", T::Script, Content),
            sub(
                "https://track.metrics.example/pixel.gif",
                T::Image,
                Unwanted,
            ),
            sub("https://news.example/adserver/slot.js", T::Script, Unwanted),
            sub(
                "https://widgets.social.example/like.js",
                T::Script,
                Unwanted,
            ),
            sub("https://comments.example/widget.js", T::Script, Content),
        ],
    },
    Page {
        url: "https://www.social.example/feed",
        subs: &[
            sub("https://widgets.social.example/like.js", T::Script, Content),
            sub("https://www.social.example/feed.json", T::Xhr, Content),
            sub("https://track.metrics.example/collect", T::Xhr, Unwanted),
        ],
    },
    Page {
        url: "https://shop.example/cart?fbclid=abc",
        subs: &[
            sub("https://shop.example/cart.json", T::Xhr, Content),
            sub("https://video.example/clip.mp4", T::Media, Content),
            sub("https://ads.adnet.example/preroll.mp4", T::Media, Unwanted),
            sub("https://metrics.example/collect", T::Ping, Unwanted),
            sub(
                "https://shop.example/img/adserver/promo.png",
                T::Image,
                Unwanted,
            ),
        ],
    },
    Page {
        url: "https://blog.example/post/1",
        subs: &[
            sub("https://blog.example/theme.css", T::Stylesheet, Content),
            sub("https://comments.example/widget.js", T::Script, Unwanted),
            sub("https://blog.example/frame.html", T::Subdocument, Content),
            sub(
                "https://ads.adnet.example/frame.html",
                T::Subdocument,
                Unwanted,
            ),
        ],
    },
];

/// Engine set-ups that mirror the real shells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    /// Asks the core about every request (GeckoView extension, WebView2).
    PerRequest,
    /// Loads precompiled WebKit content rules (iOS, macOS).
    WebKit,
}

/// A core wired to fake ports for one engine kind.
pub struct Browser {
    pub kind: EngineKind,
    pub engine: Arc<FakeEngine>,
    pub webkit: Arc<SimulatedWebKitTarget>,
    pub core: Core,
}

impl Browser {
    pub fn new(kind: EngineKind, engine: FakeEngine) -> Self {
        let engine = Arc::new(engine);
        let webkit = Arc::new(SimulatedWebKitTarget::default());
        let target: Arc<dyn pb_api::ShieldsTarget> = match kind {
            EngineKind::PerRequest => Arc::new(RecordingShieldsTarget::new(vec![
                RuleFormat::PerRequestMatcher,
            ])),
            EngineKind::WebKit => webkit.clone(),
        };
        let core = Core::new(engine.clone(), target, PrivacyPolicy::default()).unwrap();
        Self {
            kind,
            engine,
            webkit,
            core,
        }
    }

    /// A browser with the simulation's filter list installed, compiled the
    /// way a shell would (off the UI thread).
    pub fn with_filters(kind: EngineKind) -> Self {
        let mut b = Self::new(kind, FakeEngine::with_capabilities(caps(kind)));
        let strategy = b.core.blocking_strategy();
        let compiled: Compiled = std::thread::spawn(move || {
            compile(strategy, vec![FilterList::new(FILTERS).unwrap()]).unwrap()
        })
        .join()
        .unwrap();
        b.core.install_rules(compiled).unwrap();
        b
    }

    /// What the engine would do with `sub`, requested by the page at `page_url`.
    pub fn decide(&self, page_url: &str, sub: &Sub) -> Decision {
        match self.kind {
            EngineKind::PerRequest => self
                .core
                .check_request(&RequestInfo::new(sub.url, page_url, sub.ty)),
            EngineKind::WebKit => {
                if self
                    .webkit
                    .would_block(sub.url, page_url, webkit_type(sub.ty))
                {
                    Decision::Block
                } else {
                    Decision::Allow
                }
            }
        }
    }
}

/// Capabilities each engine kind reports.
pub fn caps(kind: EngineKind) -> EngineCapabilities {
    EngineCapabilities {
        per_request_blocking: kind == EngineKind::PerRequest,
        declarative_rules: kind == EngineKind::WebKit,
        private_sessions: true,
        ..EngineCapabilities::default()
    }
}

/// WebKit's name for a resource type.
pub fn webkit_type(ty: ResourceType) -> &'static str {
    match ty {
        T::Document | T::Subdocument => "document",
        T::Script => "script",
        T::Stylesheet => "style-sheet",
        T::Image => "image",
        T::Font => "font",
        T::Media => "media",
        T::Xhr | T::WebSocket | T::Ping | T::Other => "raw",
    }
}
