use url::Url;

/// How a video on a page is delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaKind {
    /// One file.
    File,
    /// HTTP Live Streaming: an `.m3u8` manifest.
    Hls,
    /// MPEG-DASH: an `.mpd` manifest.
    Dash,
}

/// Whether a response is a video worth offering. `content_type` is the
/// server's header, maybe empty; `player` says that a `<video>` element
/// asked for it. Anything else that carries video bytes is a fragment of a
/// stream, which is useless without its manifest.
pub fn classify(url: &str, content_type: &str, player: bool) -> Option<MediaKind> {
    let url = Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match mime.as_str() {
        "application/vnd.apple.mpegurl"
        | "application/x-mpegurl"
        | "audio/mpegurl"
        | "audio/x-mpegurl" => return Some(MediaKind::Hls),
        "application/dash+xml" => return Some(MediaKind::Dash),
        _ => {}
    }
    let extension = url
        .path()
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase());
    match extension.as_deref() {
        // Servers often send manifests as plain text or bytes, but a page
        // or an image under such a name is an error page.
        Some("m3u8") if !is_other_content(&mime) => return Some(MediaKind::Hls),
        Some("mpd") if !is_other_content(&mime) => return Some(MediaKind::Dash),
        _ => {}
    }
    let audio = mime.starts_with("audio/")
        || (!mime.starts_with("video/")
            && matches!(
                extension.as_deref(),
                Some("mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "flac")
            ));
    (player && !audio && !is_other_content(&mime)).then_some(MediaKind::File)
}

fn is_other_content(mime: &str) -> bool {
    mime.starts_with("image/") || matches!(mime, "text/html" | "application/json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests_are_known_by_type_or_by_name() {
        let hls = Some(MediaKind::Hls);
        let dash = Some(MediaKind::Dash);
        let c = |url, mime| classify(url, mime, false);
        assert_eq!(
            c("https://a.test/x", "Application/X-MPEGURL; charset=utf-8"),
            hls
        );
        assert_eq!(c("https://a.test/x.M3U8?t=1", "text/plain"), hls);
        assert_eq!(c("https://a.test/x.m3u8", ""), hls);
        assert_eq!(c("https://a.test/x", "application/dash+xml"), dash);
        assert_eq!(c("https://a.test/x.mpd", "application/octet-stream"), dash);
        assert_eq!(c("https://a.test/x.m3u8", "text/html"), None);
    }

    #[test]
    fn only_what_a_player_asked_for_is_a_file() {
        let url = "https://a.test/seg-1.mp4";
        assert_eq!(classify(url, "video/mp4", true), Some(MediaKind::File));
        assert_eq!(classify(url, "video/mp4", false), None);
        assert_eq!(classify(url, "", true), Some(MediaKind::File));
    }

    #[test]
    fn sound_and_error_pages_are_not_videos() {
        assert_eq!(classify("https://a.test/a", "audio/mpeg", true), None);
        assert_eq!(classify("https://a.test/a.mp3", "", true), None);
        assert_eq!(classify("https://a.test/a.mp4", "text/html", true), None);
    }

    #[test]
    fn only_web_addresses_count() {
        for url in ["blob:https://a.test/1", "data:video/mp4,x", "file:///a.mp4"] {
            assert_eq!(classify(url, "video/mp4", true), None);
        }
    }
}
