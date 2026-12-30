//! Manifests come from any server: reading one never panics.
#![allow(clippy::unwrap_used)]

use pb_media::{Manifest, MediaKind, classify, file_stem};
use proptest::prelude::*;

fn hls_line() -> impl Strategy<Value = String> {
    prop_oneof![
        Just("#EXT-X-ENDLIST".to_owned()),
        Just("#EXT-X-DISCONTINUITY".to_owned()),
        "#EXT-X-BYTERANGE:[0-9]{0,20}(@[0-9]{0,20})?",
        "#EXT-X-MEDIA-SEQUENCE:[0-9]{0,20}",
        "#EXT-X-KEY:METHOD=(AES-128|NONE),URI=\"[a-z]{0,3}\"(,IV=0x[0-9a-g]{0,33})?",
        "#EXT-X-MAP:URI=\"[a-z]{0,3}\"(,BYTERANGE=\"[0-9]{1,3}\")?",
        "#EXT-X-STREAM-INF:[A-Z=\",0-9x]{0,30}",
        "#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\"(,URI=\"[a-z]\")?",
        "[a-z:/.é]{0,12}",
    ]
}

fn dash_text() -> impl Strategy<Value = String> {
    (
        "[$A-Za-z%0-9é]{0,20}",
        "-?[0-9]{0,20}",
        "-?[0-9]{0,20}",
        "-?[0-9]{0,3}",
        "P?T?[0-9.HMSé]{0,12}",
        "[0-9-]{0,24}",
    )
        .prop_map(|(media, t, d, r, len, range)| {
            format!(
                r#"<MPD mediaPresentationDuration="{len}"><Period><AdaptationSet mimeType="video/mp4">
                <Representation codecs="{media}"><SegmentTemplate media="{media}" duration="{d}" timescale="{t}"/></Representation>
                <Representation height="{r}"><SegmentTemplate media="$Time$"><SegmentTimeline><S t="{t}" d="{d}" r="{r}"/></SegmentTimeline></SegmentTemplate></Representation>
                <Representation height="2"><SegmentList><SegmentURL mediaRange="{range}"/></SegmentList></Representation>
                </AdaptationSet></Period></MPD>"#
            )
        })
}

fn read(kind: MediaKind, body: &[u8]) {
    let Ok(m) = Manifest::parse(kind, "https://a.test/x/y", body) else {
        return;
    };
    assert!(!m.qualities().is_empty());
    for i in 0..m.qualities().len() {
        let lists: Vec<_> = m
            .playlists(i)
            .into_iter()
            .map(|u| (u, body.to_vec()))
            .collect();
        if let Ok(plan) = m.plan(i, &lists) {
            for piece in plan.tracks.iter().flatten() {
                assert!(piece.url.starts_with("http"));
                assert!(piece.range.is_none_or(|r| r.len > 0));
            }
        }
    }
}

proptest! {
    #[test]
    fn hls_never_panics(lines in prop::collection::vec(hls_line(), 0..40)) {
        read(MediaKind::Hls, format!("#EXTM3U\n{}", lines.join("\n")).as_bytes());
    }

    #[test]
    fn dash_never_panics(text in dash_text()) {
        read(MediaKind::Dash, text.as_bytes());
    }

    #[test]
    fn any_bytes_never_panic(body in prop::collection::vec(any::<u8>(), 0..300), text in ".{0,80}") {
        read(MediaKind::Hls, &body);
        read(MediaKind::Dash, &body);
        classify(&text, &text, true);
        if let Some(name) = file_stem(&text) {
            assert!(!name.contains(['/', '\\', '.', '\0']));
        }
    }
}
