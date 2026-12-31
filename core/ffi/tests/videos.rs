//! A video download as a shell runs it, through the bindings (ADR 0031).
#![allow(clippy::unwrap_used)]

mod support;

use std::sync::Arc;

use pb_ffi::{
    BrowserCommand, BrowserCore, ContainerKind, EngineEventInfo, MediaKindInfo, PlaylistBody,
    VideoError, default_policy,
};
use pb_ports::fakes::FakeEngine;
use support::{EngineFake, PerRequestFake, caps};

const PAGE: &str = "https://a.example/watch";

fn page() -> (Arc<BrowserCore>, u64) {
    let engine = Arc::new(FakeEngine::with_capabilities(caps(true)));
    let core = BrowserCore::new(
        Arc::new(EngineFake(engine)),
        Arc::new(PerRequestFake),
        default_policy(),
    )
    .unwrap();
    let tab = core
        .dispatch(BrowserCommand::OpenTab {
            url: Some(PAGE.into()),
            private: false,
        })
        .unwrap()
        .active
        .unwrap();
    core.handle_engine_event(EngineEventInfo::UrlChanged {
        tab,
        url: PAGE.into(),
    });
    (core, tab)
}

fn note(core: &BrowserCore, tab: u64, url: &str) -> bool {
    core.note_media(
        tab,
        PAGE.into(),
        PAGE.into(),
        url.into(),
        String::new(),
        false,
        3,
    )
}

#[test]
fn a_shell_can_find_plan_and_load_a_stream() {
    let (core, tab) = page();
    assert!(note(&core, tab, "https://cdn.example/v/master.m3u8"));
    assert!(note(&core, tab, "https://cdn.example/v/720.m3u8"));
    assert!(!note(&core, tab, "https://cdn.example/v/1.ts"));
    let videos = core.videos(tab);
    let (part, video) = (&videos[0], &videos[1]);
    assert_eq!(video.kind(), MediaKindInfo::Stream);
    assert_eq!(video.host(), "cdn.example");
    assert_eq!(video.name(), "a example");

    let request = video.request(video.url()).unwrap();
    assert!(!request.cookies);
    let manifest = video
        .read_manifest(
            request.url,
            b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1280x720\n720.m3u8\n".to_vec(),
        )
        .unwrap();
    assert!(manifest.lists(part.clone()) && !manifest.lists(video.clone()));
    assert_eq!(manifest.qualities()[0].height, Some(720));
    let list = manifest.playlists(0).remove(0);
    let body = b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:1,\n1.ts\n#EXT-X-ENDLIST";
    let lists = vec![PlaylistBody {
        url: list,
        body: body.to_vec(),
    }];
    assert_eq!(manifest.lasts(1_000, lists.clone()), Some(true));
    assert_eq!(manifest.lasts(9_000, lists.clone()), Some(false));
    let of = |frame| core.videos_of(tab, frame, "blob:https://a.example/1".into());
    assert!(of(3).len() == 2 && of(0).is_empty());
    let plan = manifest.plan(0, lists).unwrap();
    assert_eq!(plan.container, ContainerKind::Ts);
    let piece = &plan.tracks[0][0];
    assert_eq!(piece.url, "https://cdn.example/v/1.ts");
    assert_eq!(piece.key_url.as_deref(), Some("https://cdn.example/v/k"));
    assert_eq!(piece.iv.as_deref(), Some(&[0_u8; 16][..]));
    assert!(!format!("{plan:?} {piece:?}").contains("example"));
}

#[test]
fn a_shell_learns_that_a_video_is_protected_or_live() {
    let (core, tab) = page();
    note(&core, tab, "https://cdn.example/v/master.m3u8");
    let video = core.videos(tab).remove(0);
    let read = |text: &str| {
        video
            .read_manifest(video.url(), text.as_bytes().to_vec())
            .err()
    };
    assert_eq!(
        read("#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"k\"\n1.ts\n"),
        Some(VideoError::Protected)
    );
    assert_eq!(read("#EXTM3U\n#EXTINF:1,\n1.ts\n"), Some(VideoError::Live));
    assert_eq!(read("<html>"), Some(VideoError::Unsupported));
}
