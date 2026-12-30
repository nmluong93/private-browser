//! Finding videos on pages, and the privacy rules for loading them
//! (ADR 0031).
#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{
    Command, Core, EngineCapabilities, EngineEvent, MAX_VIDEOS_PER_TAB, MediaKind, MediaReport,
    Player, PrivacyPolicy, TabId,
};
use pb_ports::fakes::{FakeEngine, RecordingShieldsTarget};
use std::sync::Arc;

const PAGE: &str = "https://www.news.example/story";

fn new_core() -> Core {
    let engine = FakeEngine::with_capabilities(EngineCapabilities {
        per_request_blocking: true,
        private_sessions: true,
        ..EngineCapabilities::default()
    });
    let shields = RecordingShieldsTarget::new(vec![pb_api::RuleFormat::PerRequestMatcher]);
    Core::new(
        Arc::new(engine),
        Arc::new(shields),
        PrivacyPolicy::default(),
    )
    .unwrap()
}

fn show(core: &mut Core, tab: TabId, url: &str) {
    core.handle_engine_event(EngineEvent::LoadStarted(tab));
    core.handle_engine_event(EngineEvent::UrlChanged {
        tab,
        url: url.into(),
    });
    core.handle_engine_event(EngineEvent::LoadFinished(tab));
}

fn open(core: &mut Core, url: &str, private: bool) -> TabId {
    let tab = core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap()
        .active()
        .unwrap();
    show(core, tab, url);
    tab
}

fn note(core: &mut Core, tab: TabId, url: &str) -> bool {
    core.note_media(
        tab,
        MediaReport {
            page: PAGE,
            document: PAGE,
            url,
            content_type: "video/mp4",
            player: true,
            frame: 0,
        },
    )
}

#[test]
fn videos_are_listed_once_newest_first_under_the_page_title() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, false);
    core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: "A/B: the *story*".into(),
    });
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    assert!(!note(&mut core, tab, "https://cdn.example/a.mp4"));
    assert!(note(&mut core, tab, "https://cdn.example/b.m3u8"));
    let videos = core.videos(tab);
    assert_eq!(videos.len(), 2);
    assert_eq!(videos[0].kind, MediaKind::Hls);
    assert_eq!(videos[1].url, "https://cdn.example/a.mp4");
    assert_eq!(videos[0].name, "A B the story");
    assert!(!format!("{videos:?}").contains("example"));
}

#[test]
fn regression_a_private_tabs_video_is_not_named_after_its_page() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, true);
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    // Neither before the title is known, which would show the host, nor after.
    assert_eq!(core.videos(tab)[0].name, "");
    core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: "Secret".into(),
    });
    assert_eq!(core.videos(tab)[0].name, "");
}

#[test]
fn a_new_page_a_closed_tab_and_burn_forget_the_videos() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, true);
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    show(&mut core, tab, "https://other.example/");
    assert!(core.videos(tab).is_empty());
    // A late report from the page that is gone.
    assert!(!note(&mut core, tab, "https://cdn.example/a.mp4"));
    assert!(core.videos(tab).is_empty());

    show(&mut core, tab, PAGE);
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    core.dispatch(Command::CloseTab(tab)).unwrap();
    assert!(core.videos(tab).is_empty());

    let tab = open(&mut core, PAGE, false);
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    core.burn().unwrap();
    assert!(core.videos(tab).is_empty());
}

#[test]
fn a_player_is_matched_to_the_file_it_names_or_the_streams_of_its_frame() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, false);
    let stream = |frame, url| MediaReport {
        page: PAGE,
        document: "https://player.example/",
        url,
        content_type: "",
        player: false,
        frame,
    };
    note(&mut core, tab, "https://cdn.example/a.mp4");
    note(&mut core, tab, "https://cdn.example/b.mp4");
    core.note_media(tab, stream(5, "https://cdn.example/5.m3u8"));
    core.note_media(tab, stream(6, "https://cdn.example/6.mpd"));
    let urls = |core: &Core, frame, url| -> Vec<String> {
        core.videos_of(tab, Player { frame, url })
            .into_iter()
            .map(|v| v.url)
            .collect()
    };
    assert_eq!(
        urls(&core, 0, "https://cdn.example/a.mp4#t=0.1"),
        ["https://cdn.example/a.mp4"]
    );
    assert_eq!(
        urls(&core, 6, "blob:https://player.example/1"),
        ["https://cdn.example/6.mpd"]
    );
    // Two frames may play the same stream.
    assert!(!core.note_media(tab, stream(7, "https://cdn.example/6.mpd")));
    for frame in [6, 7] {
        assert_eq!(
            urls(&core, frame, "blob:https://player.example/1"),
            ["https://cdn.example/6.mpd"]
        );
    }
    // Fed by a script that loaded no stream we know: nothing to offer, and
    // never another player's video.
    assert!(urls(&core, 0, "blob:https://www.news.example/1").is_empty());
    assert!(urls(&core, 0, "https://cdn.example/other.mp4").is_empty());
    assert!(urls(&core, 0, "").is_empty() && urls(&core, 0, "javascript:1").is_empty());
}

#[test]
fn regression_a_start_time_in_the_address_makes_no_second_video() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, false);
    assert!(note(&mut core, tab, "https://cdn.example/a.mp4"));
    assert!(!note(&mut core, tab, "https://cdn.example/a.mp4#t=0.1"));
    assert_eq!(core.videos(tab)[0].url, "https://cdn.example/a.mp4");
}

#[test]
fn the_list_is_bounded() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, false);
    for i in 0..MAX_VIDEOS_PER_TAB + 5 {
        assert!(note(
            &mut core,
            tab,
            &format!("https://cdn.example/{i}.mp4")
        ));
    }
    let videos = core.videos(tab);
    assert_eq!(videos.len(), MAX_VIDEOS_PER_TAB);
    assert!(videos[0].url.ends_with("/34.mp4"));
}

#[test]
fn cookies_go_to_the_pages_own_site_only() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, false);
    note(&mut core, tab, "https://cdn.example/a.mp4");
    let access = core.videos(tab).remove(0).access;
    assert!(!access.private);
    for (url, cookies) in [
        ("https://video.news.example/a.mp4", true),
        ("https://news.example/a.mp4", true),
        ("https://cdn.example/a.mp4", false),
        ("https://news.example.evil.example/a.mp4", false),
        ("https://fakenews.example/a.mp4", false),
    ] {
        assert_eq!(access.request(url).unwrap().cookies, cookies, "{url}");
    }
}

#[test]
fn regression_a_frame_of_another_site_cannot_have_the_page_sites_cookies_sent() {
    for document in ["https://ads.example/frame", "about:blank", ""] {
        let mut core = new_core();
        let tab = open(&mut core, PAGE, false);
        let url = "https://www.news.example/account";
        assert!(core.note_media(
            tab,
            MediaReport {
                page: PAGE,
                document,
                url,
                content_type: "",
                player: true,
                frame: 7,
            },
        ));
        let access = core.videos(tab).remove(0).access;
        assert!(!access.request(url).unwrap().cookies, "{document}");
    }
}

#[test]
fn a_secure_page_never_loads_a_piece_without_https() {
    let mut core = new_core();
    let tab = open(&mut core, PAGE, true);
    note(&mut core, tab, "https://cdn.example/a.mp4");
    let access = core.videos(tab).remove(0).access;
    assert!(access.private);
    let r = access
        .request("http://cdn.example/a.ts?utm_source=signed")
        .unwrap();
    // Upgraded, but otherwise untouched: signed addresses must stay whole.
    assert_eq!(r.url, "https://cdn.example/a.ts?utm_source=signed");
    // Only where the page is, not which page.
    assert_eq!(r.referrer.as_deref(), Some("https://www.news.example/"));
    assert!(access.request("file:///data/data/x").is_err());
    assert!(access.request("javascript:alert(1)").is_err());
}
