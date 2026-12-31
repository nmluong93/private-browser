//! Whole manifests, as servers send them.
#![allow(clippy::unwrap_used)]

use pb_media::{ByteRange, Container, Error, Manifest, MediaKind, Plan};

const HLS: &str = "https://cdn.test/v/master.m3u8?t=1";
const LIST: &str = "https://cdn.test/v/720/list.m3u8";
const MPD: &str = "https://cdn.test/v/a.mpd";

fn hls(text: &str) -> Result<Manifest, Error> {
    Manifest::parse(MediaKind::Hls, HLS, text.as_bytes())
}

fn list(text: &str) -> Result<Plan, Error> {
    Manifest::parse(MediaKind::Hls, LIST, text.as_bytes())?.plan(0, &[])
}

fn dash(text: &str) -> Result<Manifest, Error> {
    Manifest::parse(MediaKind::Dash, MPD, text.as_bytes())
}

fn urls(plan: &Plan, track: usize) -> Vec<&str> {
    plan.tracks[track].iter().map(|p| p.url.as_str()).collect()
}

const MASTER: &str = r#"#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="French, dubbed",URI="fr.m3u8"
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="a",NAME="English",DEFAULT=YES,URI="en.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=64000,CODECS="mp4a.40.2"
sound.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,CODECS="avc1.4d401e,mp4a.40.2",AUDIO="a"
360/list.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=9000000,RESOLUTION=1920x1080,CODECS="av01.0.08M.08,mp4a.40.2",AUDIO="a"
1080-av1.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080,CODECS="avc1.640028,mp4a.40.2",AUDIO="a"
https://other.test/1080.m3u8
"#;

#[test]
fn a_master_playlist_offers_one_choice_per_height_best_first() {
    let m = hls(MASTER).unwrap();
    let heights: Vec<_> = m.qualities().iter().map(|q| q.height).collect();
    assert_eq!(heights, [Some(1080), Some(360)]);
    // H.264 before a codec that fewer phones play, and the default sound.
    assert_eq!(
        m.playlists(0),
        ["https://other.test/1080.m3u8", "https://cdn.test/v/en.m3u8"]
    );
    assert!(m.playlists(9).is_empty());
}

#[test]
fn the_playlists_of_a_stream_are_not_videos_of_their_own() {
    let m = hls(MASTER).unwrap();
    assert!(m.lists("https://cdn.test/v/360/list.m3u8"));
    assert!(m.lists("https://cdn.test/v/1080-av1.m3u8"));
    assert!(!m.lists(HLS));
}

#[test]
fn separate_sound_becomes_a_second_track() {
    let m = hls(MASTER).unwrap();
    let body = |name: &str| format!("#EXTM3U\n#EXTINF:4,\n{name}.ts\n#EXT-X-ENDLIST").into_bytes();
    let lists = [
        ("https://moved.test/p/1080.m3u8".to_owned(), body("v")),
        ("https://cdn.test/v/en.m3u8".to_owned(), body("s")),
    ];
    let plan = m.plan(0, &lists).unwrap();
    assert_eq!(urls(&plan, 0), ["https://moved.test/p/v.ts"]);
    assert_eq!(urls(&plan, 1), ["https://cdn.test/v/s.ts"]);
    assert_eq!(m.plan(0, &lists[..1]), Err(Error::Malformed));
}

#[test]
fn a_playlist_becomes_its_pieces_with_ranges_and_keys() {
    let plan = list(
        "#EXTM3U\r\n#EXT-X-MEDIA-SEQUENCE:258\r\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"../key\"\r\n#EXTINF:4,\r\n#EXT-X-BYTERANGE:10@5\r\nall.ts\r\n\
         #EXTINF:4,\r\n#EXT-X-BYTERANGE:20\r\nall.ts\r\n\
         #EXT-X-KEY:METHOD=AES-128,URI=\"k2\",IV=0xFF\r\n#EXTINF:4,\r\nb.ts\r\n\
         #EXT-X-KEY:METHOD=NONE\r\n#EXTINF:4,\r\nc.ts\r\n#EXT-X-ENDLIST\r\n",
    )
    .unwrap();
    assert_eq!(plan.container, Container::Ts);
    assert!(plan.one_timeline);
    let p = &plan.tracks[0];
    assert_eq!(p[0].range, Some(ByteRange { start: 5, len: 10 }));
    assert_eq!(p[1].range, Some(ByteRange { start: 15, len: 20 }));
    let key = p[1].key.clone().unwrap();
    assert_eq!(key.url, "https://cdn.test/v/key");
    // Without a vector of its own: the piece's number.
    assert_eq!(key.iv, 259_u128.to_be_bytes());
    assert_eq!(p[2].key.clone().unwrap().iv, 255_u128.to_be_bytes());
    assert_eq!(p[3].key, None);
}

#[test]
fn an_init_section_makes_it_an_mp4() {
    let plan = list(
        "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"100@0\"\n#EXTINF:4,\n1.m4s\n#EXT-X-ENDLIST",
    )
    .unwrap();
    assert_eq!(plan.container, Container::Mp4);
    assert_eq!(plan.tracks[0].len(), 2);
    assert_eq!(
        plan.tracks[0][0].range,
        Some(ByteRange { start: 0, len: 100 })
    );
}

#[test]
fn protected_streams_are_refused() {
    for key in [
        "METHOD=SAMPLE-AES,URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\"",
        "METHOD=SAMPLE-AES-CTR,URI=\"data:,x\",KEYFORMAT=\"urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed\"",
        "METHOD=AES-128,URI=\"k\",KEYFORMAT=\"com.example.drm\"",
        "METHOD=SAMPLE-AES,URI=\"k\"",
    ] {
        let text = format!("#EXTM3U\n#EXT-X-KEY:{key}\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST");
        assert_eq!(list(&text), Err(Error::Protected), "{key}");
        let master =
            format!("#EXTM3U\n#EXT-X-SESSION-KEY:{key}\n#EXT-X-STREAM-INF:BANDWIDTH=1\na.m3u8\n");
        assert_eq!(hls(&master).unwrap_err(), Error::Protected, "{key}");
    }
    let mpd = MPD_NUMBERED.replace(
        "<SegmentTemplate",
        "<ContentProtection schemeIdUri=\"urn:mpeg:dash:mp4protection:2011\"/><SegmentTemplate",
    );
    assert_eq!(dash(&mpd).unwrap_err(), Error::Protected);
}

#[test]
fn live_streams_are_refused() {
    assert_eq!(list("#EXTM3U\n#EXTINF:4,\na.ts\n"), Err(Error::Live));
    assert_eq!(
        dash("<MPD type=\"dynamic\"><Period/></MPD>").unwrap_err(),
        Error::Live
    );
}

#[test]
fn cut_in_parts_stay_a_transport_stream_or_are_refused() {
    let cut = "#EXTINF:4,\na.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:4,\nb.ts\n#EXT-X-ENDLIST";
    assert!(!list(&format!("#EXTM3U\n{cut}")).unwrap().one_timeline);
    assert_eq!(
        list(&format!("#EXTM3U\n#EXT-X-MAP:URI=\"i\"\n{cut}")),
        Err(Error::Unsupported)
    );
    // At the very start it separates nothing.
    let start = "#EXTM3U\n#EXT-X-DISCONTINUITY\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST";
    assert!(list(start).unwrap().one_timeline);
}

#[test]
fn pieces_come_from_the_web_only() {
    for url in ["file:///data/x", "data:,x", "javascript:x"] {
        let text = format!("#EXTM3U\n#EXTINF:4,\n{url}\n#EXT-X-ENDLIST");
        assert_eq!(list(&text), Err(Error::Unsupported));
    }
}

const MPD_NUMBERED: &str = r#"<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT9.5S">
 <BaseURL>media/</BaseURL>
 <Period>
  <AdaptationSet mimeType="video/mp4">
   <SegmentTemplate timescale="1000" duration="4000" startNumber="0"
     initialization="$RepresentationID$/init.mp4" media="$RepresentationID$/$Number%03d$.m4s"/>
   <Representation id="lo" height="360" bandwidth="500000" codecs="avc1.4d401e"/>
   <Representation id="hi" height="720" bandwidth="2000000" codecs="avc1.64001f"/>
  </AdaptationSet>
  <AdaptationSet mimeType="video/webm">
   <Representation id="vp9" height="720" bandwidth="1500000" codecs="vp09.00.31.08"><BaseURL>v.webm</BaseURL></Representation>
   <Representation id="vp9-big" height="2160" bandwidth="9000000" codecs="vp09.00.51.08"><BaseURL>v4k.webm</BaseURL></Representation>
  </AdaptationSet>
  <AdaptationSet mimeType="audio/mp4" lang="en">
   <Representation id="a1" bandwidth="64000" codecs="mp4a.40.2"><BaseURL>a1.m4a</BaseURL></Representation>
   <Representation id="a2" bandwidth="128000" codecs="mp4a.40.2"><BaseURL>a2.m4a</BaseURL></Representation>
   <Representation id="a3" bandwidth="640000" codecs="ec-3"><BaseURL>a3.m4a</BaseURL></Representation>
  </AdaptationSet>
  <AdaptationSet mimeType="audio/mp4" lang="vi">
   <Representation id="b" bandwidth="256000" codecs="mp4a.40.2"><BaseURL>b.m4a</BaseURL></Representation>
  </AdaptationSet>
 </Period>
</MPD>"#;

#[test]
fn a_dash_manifest_becomes_picture_and_sound() {
    let m = dash(MPD_NUMBERED).unwrap();
    let heights: Vec<_> = m.qualities().iter().map(|q| q.height).collect();
    // WebM has no sound here that fits its file.
    assert_eq!(heights, [Some(720), Some(360)]);
    let plan = m.plan(0, &[]).unwrap();
    assert_eq!(
        urls(&plan, 0),
        [
            "https://cdn.test/v/media/hi/init.mp4",
            "https://cdn.test/v/media/hi/000.m4s",
            "https://cdn.test/v/media/hi/001.m4s",
            "https://cdn.test/v/media/hi/002.m4s",
        ]
    );
    assert_eq!(urls(&plan, 1), ["https://cdn.test/v/media/a2.m4a"]);
    assert_eq!(plan.container, Container::Mp4);
}

#[test]
fn dash_timelines_and_lists_are_followed() {
    let with = |inner: &str| {
        dash(&format!(
            r#"<MPD mediaPresentationDuration="PT10S"><Period><AdaptationSet mimeType="video/mp4">
            <Representation id="v" height="720">{inner}</Representation></AdaptationSet></Period></MPD>"#
        ))
        .and_then(|m| m.plan(0, &[]))
    };
    let plan = with(
        r#"<SegmentTemplate media="$Time$.m4s"><SegmentTimeline>
        <S t="100" d="2" r="1"/><S d="3" r="-1"/><S t="110" d="1"/></SegmentTimeline></SegmentTemplate>"#,
    )
    .unwrap();
    let names: Vec<_> = urls(&plan, 0)
        .iter()
        .map(|u| u.rsplit('/').next().unwrap().to_owned())
        .collect();
    assert_eq!(
        names,
        ["100.m4s", "102.m4s", "104.m4s", "107.m4s", "110.m4s"]
    );
    let plan = with(
        r#"<BaseURL>v.mp4</BaseURL><SegmentList><Initialization range="0-99"/>
        <SegmentURL mediaRange="100-299"/><SegmentURL media="w.mp4"/></SegmentList>"#,
    )
    .unwrap();
    assert_eq!(
        plan.tracks[0][1].range,
        Some(ByteRange {
            start: 100,
            len: 200
        })
    );
    assert_eq!(plan.tracks[0][1].url, "https://cdn.test/v/v.mp4");
    assert_eq!(plan.tracks[0][2].url, "https://cdn.test/v/w.mp4");
}

#[test]
fn streams_are_told_apart_by_how_long_they_play() {
    let list = |seconds: &str| {
        let text = format!(
            "#EXTM3U\n#EXTINF:10.0,Part, one\n1.ts\n#EXTINF:{seconds}\n2.ts\n#EXT-X-ENDLIST"
        );
        (LIST.to_owned(), text.into_bytes())
    };
    let single = Manifest::parse(MediaKind::Hls, LIST, &list("2.5,").1).unwrap();
    assert_eq!(single.lasts(12_480, &[]), Some(true));
    assert_eq!(single.lasts(20_000, &[]), Some(false));

    let m = hls("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=9\n720/list.m3u8\n").unwrap();
    assert_eq!(m.lasts(12_480, &[list("2.5")]), Some(true));
    assert_eq!(m.lasts(9_000, &[list("2.5")]), Some(false));
    // Its playlist did not load.
    assert_eq!(m.lasts(12_480, &[]), None);
    let mpd = dash(
        r#"<MPD type="static" mediaPresentationDuration="PT60S"><Period><AdaptationSet
        mimeType="video/mp4"><Representation id="0" codecs="avc1.4d400a"><SegmentTemplate
        media="other-$Number$.m4s" duration="10"/></Representation></AdaptationSet>
        </Period></MPD>"#,
    )
    .unwrap();
    assert_eq!(mpd.lasts(60_400, &[]), Some(true));
    assert_eq!(mpd.lasts(3_000, &[]), Some(false));
    // Nonsense is no length.
    for odd in ["NaN", "inf", "-1e300", "1e300"] {
        assert_eq!(m.lasts(5, &[list(odd)]), None, "{odd}");
    }
}

#[test]
fn hostile_manifests_are_bounded() {
    let endless = r#"<MPD mediaPresentationDuration="PT9999999999H"><Period><AdaptationSet mimeType="video/mp4">
        <Representation id="v"><SegmentTemplate media="$Number$" duration="1"/></Representation>
        </AdaptationSet></Period></MPD>"#;
    assert_eq!(dash(endless).unwrap_err(), Error::TooLarge);
    let repeats = r#"<MPD><Period><AdaptationSet mimeType="video/mp4"><Representation id="v">
        <SegmentTemplate media="$Number$"><SegmentTimeline><S d="1" r="9223372036854775807"/></SegmentTimeline></SegmentTemplate>
        </Representation></AdaptationSet></Period></MPD>"#;
    assert_eq!(dash(repeats).unwrap_err(), Error::TooLarge);
    let entity = "<!DOCTYPE a [<!ENTITY x \"xx\">]><MPD>&x;</MPD>";
    assert_eq!(dash(entity).unwrap_err(), Error::Malformed);
    let big = vec![b'#'; pb_media::MAX_MANIFEST_BYTES + 1];
    assert_eq!(
        Manifest::parse(MediaKind::Hls, HLS, &big).unwrap_err(),
        Error::TooLarge
    );
    let mut long = String::from("#EXTM3U\n");
    for i in 0..=pb_media::MAX_PIECES {
        long.push_str(&format!("#EXTINF:1,\n{i}.ts\n"));
    }
    assert_eq!(list(&(long + "#EXT-X-ENDLIST")), Err(Error::TooLarge));
}

#[test]
fn regression_long_names_in_a_small_manifest_do_not_fill_the_memory() {
    let manifest = |id: &str, base: &str, media: &str, versions: usize| {
        let reps: String = (1..=versions)
            .map(|h| format!("<Representation id=\"{id}\" height=\"{h}\"/>"))
            .collect();
        dash(&format!(
            "<MPD mediaPresentationDuration=\"PT400S\"><BaseURL>{base}</BaseURL><Period>\
             <AdaptationSet mimeType=\"video/mp4\"><SegmentTemplate media=\"{media}\" duration=\"1\"/>\
             {reps}</AdaptationSet></Period></MPD>"
        ))
    };
    let repeated = "$RepresentationID$".repeat(100_000);
    let long = "a".repeat(1_000_000);
    assert_eq!(
        manifest(&long, "", &repeated, 1).unwrap_err(),
        Error::TooLarge
    );
    let base = "b".repeat(8_000) + "/";
    assert_eq!(
        manifest("a", &base, "$Number$", 200).unwrap_err(),
        Error::TooLarge
    );
    assert!(manifest("a", "", "$Number$", 1).is_ok());
}

#[test]
fn a_video_is_never_saved_without_the_sound_it_has() {
    let mpd = MPD_NUMBERED.replace("audio/mp4", "audio/webm");
    let heights: Vec<_> = dash(&mpd)
        .unwrap()
        .qualities()
        .iter()
        .map(|q| q.height)
        .collect();
    assert_eq!(heights, [Some(2160), Some(720)]);
    let none = mpd.replace("video/webm", "text/plain");
    assert_eq!(dash(&none).unwrap_err(), Error::Unsupported);
}

#[test]
fn debug_output_hides_addresses() {
    let m = hls(MASTER).unwrap();
    let plan = list("#EXTM3U\n#EXTINF:1,\nsecret.ts\n#EXT-X-ENDLIST").unwrap();
    let shown = format!("{m:?} {plan:?}");
    assert!(!shown.contains("test") && !shown.contains("secret"));
}
