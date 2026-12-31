//! MPEG-DASH manifests (ISO/IEC 23009-1), recorded videos only.

use roxmltree::{Document, Node, ParsingOptions};
use url::Url;

use crate::pieces::{MAX_TEXT_BYTES, MAX_URL_BYTES, Pieces, millis, resolve};
use crate::{ByteRange, Container, Error, MAX_PIECES, Piece, Plan, Quality};

/// Most XML nodes read; exact timelines have one per piece.
const MAX_NODES: u32 = 200_000;
/// Most versions of the video or its sound considered.
const MAX_REPRESENTATIONS: usize = 200;

struct Stream<'a> {
    height: Option<u32>,
    bitrate: Option<u64>,
    container: Container,
    codecs: &'a str,
    language: Option<&'a str>,
    /// Period, adaptation set, representation: settings are inherited.
    nodes: [Node<'a, 'a>; 3],
}

pub(crate) fn parse(base: &Url, text: &str) -> Result<Vec<(Quality, Plan)>, Error> {
    let options = ParsingOptions {
        // No entities, so none that expand without end.
        allow_dtd: false,
        nodes_limit: MAX_NODES,
        ..ParsingOptions::default()
    };
    let doc = Document::parse_with_options(text, options).map_err(|e| match e {
        roxmltree::Error::NodesLimitReached => Error::TooLarge,
        _ => Error::Malformed,
    })?;
    let mpd = doc.root_element();
    if mpd.tag_name().name() != "MPD" {
        return Err(Error::Malformed);
    }
    if mpd.attribute("type") == Some("dynamic") {
        return Err(Error::Live);
    }
    if doc
        .descendants()
        .any(|n| n.tag_name().name() == "ContentProtection")
    {
        return Err(Error::Protected);
    }
    let mut periods = children(mpd, "Period");
    let period = periods.next().ok_or(Error::Malformed)?;
    if periods.next().is_some() {
        // Several videos in a row, each with a clock of its own.
        return Err(Error::Unsupported);
    }
    let seconds = period
        .attribute("duration")
        .or_else(|| mpd.attribute("mediaPresentationDuration"))
        .and_then(duration);

    let (mut pictures, sounds) = streams(period)?;
    if pictures.is_empty() {
        return Err(Error::Unsupported);
    }
    pictures.sort_by_key(|s| std::cmp::Reverse((s.height, rank(s.codecs), s.bitrate)));
    // Never a silent video when there is sound that does not fit its file.
    pictures.retain(|s| sounds.is_empty() || sound_for(s, &sounds).is_some());
    if pictures.is_empty() {
        return Err(Error::Unsupported);
    }
    pictures.dedup_by(|b, a| match b.height {
        Some(h) => a.height == Some(h),
        None => (a.height, a.bitrate) == (b.height, b.bitrate),
    });

    let base = base_url(base, mpd)?;
    let mut out = Vec::with_capacity(pictures.len());
    let (mut total, mut text) = (0, 0);
    for picture in &pictures {
        let mut tracks = Vec::with_capacity(2);
        for stream in std::iter::once(picture).chain(sound_for(picture, &sounds)) {
            let found = pieces(&base, stream, seconds)?;
            text += found.text();
            let list = found.finish()?;
            total += list.len();
            // Every quality is kept in memory: bound them together.
            if total > MAX_PIECES * 4 || text > MAX_TEXT_BYTES * 2 {
                return Err(Error::TooLarge);
            }
            tracks.push(list);
        }
        out.push((
            Quality {
                height: picture.height,
                bitrate: picture.bitrate,
            },
            Plan {
                tracks,
                container: picture.container,
                one_timeline: true,
                duration_ms: seconds.and_then(millis),
            },
        ));
    }
    Ok(out)
}

/// The versions of the picture and of the sound.
fn streams<'a>(period: Node<'a, 'a>) -> Result<(Vec<Stream<'a>>, Vec<Stream<'a>>), Error> {
    let (mut pictures, mut sounds) = (Vec::new(), Vec::new());
    for set in children(period, "AdaptationSet") {
        // Scrubbing thumbnails and the like.
        if children(set, "EssentialProperty").next().is_some() {
            continue;
        }
        for rep in children(set, "Representation") {
            let attr = |name| rep.attribute(name).or_else(|| set.attribute(name));
            let mime = attr("mimeType").unwrap_or_default();
            let container = match mime.split_once('/').map(|(_, sub)| sub) {
                Some("mp4") => Container::Mp4,
                Some("webm") => Container::WebM,
                _ => continue,
            };
            let list = match mime.split_once('/').map(|(kind, _)| kind) {
                Some("video") => &mut pictures,
                Some("audio") => &mut sounds,
                _ => continue,
            };
            if list.len() == MAX_REPRESENTATIONS {
                return Err(Error::TooLarge);
            }
            list.push(Stream {
                height: attr("height").and_then(|h| h.parse().ok()),
                bitrate: attr("bandwidth").and_then(|b| b.parse().ok()),
                container,
                codecs: attr("codecs").unwrap_or_default(),
                language: set.attribute("lang"),
                nodes: [period, set, rep],
            });
        }
    }
    Ok((pictures, sounds))
}

/// Codecs that more phones play, and can be repacked, come first.
fn rank(codecs: &str) -> u8 {
    match codecs.get(..4) {
        Some("avc1" | "avc3" | "mp4a") => 3,
        Some("hvc1" | "hev1") => 2,
        Some("vp09" | "vp8" | "vp9" | "opus") => 1,
        _ => u8::from(codecs.starts_with("vp") || codecs.starts_with("vorbis")),
    }
}

/// The best sound that fits in the picture's file, in the language that
/// the manifest names first.
fn sound_for<'s, 'a>(picture: &Stream<'a>, sounds: &'s [Stream<'a>]) -> Option<&'s Stream<'a>> {
    let fits = || sounds.iter().filter(|s| s.container == picture.container);
    let language = fits().next()?.language;
    fits()
        .filter(|s| s.language == language)
        .max_by_key(|s| (rank(s.codecs), s.bitrate))
}

fn children<'a>(node: Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = Node<'a, 'a>> {
    node.children().filter(move |n| n.tag_name().name() == name)
}

/// The first `BaseURL` of `node`, on top of the outer one.
fn base_url(outer: &Url, node: Node) -> Result<Url, Error> {
    match children(node, "BaseURL").next().and_then(|n| n.text()) {
        Some(text) => resolve(outer, text),
        None => Ok(outer.clone()),
    }
}

fn pieces(base: &Url, stream: &Stream, seconds: Option<f64>) -> Result<Pieces, Error> {
    let mut base = base.clone();
    for node in stream.nodes {
        base = base_url(&base, node)?;
    }
    let find = |name| {
        let mut found: Vec<Node> = stream
            .nodes
            .iter()
            .filter_map(|n| children(*n, name).next())
            .collect();
        found.reverse(); // the innermost first
        found
    };
    let templates = find("SegmentTemplate");
    if !templates.is_empty() {
        return from_template(&base, stream.nodes[2], &templates, seconds);
    }
    let lists = find("SegmentList");
    if let Some(list) = lists.first() {
        return from_list(&base, *list, &lists);
    }
    // One file, whatever index `SegmentBase` describes.
    let mut out = Pieces::default();
    out.push(Piece {
        url: base.into(),
        range: None,
        key: None,
    })?;
    Ok(out)
}

fn from_list(base: &Url, list: Node, all: &[Node]) -> Result<Pieces, Error> {
    let piece = |node: Node, url: &str, range: &str| -> Result<Piece, Error> {
        Ok(Piece {
            url: match node.attribute(url) {
                Some(u) => resolve(base, u)?.into(),
                None => base.as_str().to_owned(),
            },
            range: node.attribute(range).map(byte_range).transpose()?,
            key: None,
        })
    };
    let mut out = Pieces::default();
    if let Some(init) = all
        .iter()
        .find_map(|n| children(*n, "Initialization").next())
    {
        out.push(piece(init, "sourceURL", "range")?)?;
    }
    for segment in children(list, "SegmentURL") {
        out.push(piece(segment, "media", "mediaRange")?)?;
    }
    Ok(out)
}

/// `first-last`, both included.
fn byte_range(text: &str) -> Result<ByteRange, Error> {
    let (first, last) = text.split_once('-').ok_or(Error::Malformed)?;
    let start: u64 = first.trim().parse().map_err(|_| Error::Malformed)?;
    let last: u64 = last.trim().parse().map_err(|_| Error::Malformed)?;
    let len = last
        .checked_sub(start)
        .and_then(|l| l.checked_add(1))
        .ok_or(Error::Malformed)?;
    Ok(ByteRange { start, len })
}

fn from_template(
    base: &Url,
    rep: Node,
    templates: &[Node],
    seconds: Option<f64>,
) -> Result<Pieces, Error> {
    let attr = |name| templates.iter().find_map(|t| t.attribute(name));
    let number = |name| -> Result<Option<u64>, Error> {
        attr(name)
            .map(|v| v.parse().map_err(|_| Error::Malformed))
            .transpose()
    };
    let media = attr("media").ok_or(Error::Malformed)?;
    let scale = number("timescale")?.unwrap_or(1).max(1);
    let first = number("startNumber")?.unwrap_or(1);
    let id = rep.attribute("id").unwrap_or_default();
    let bitrate = rep.attribute("bandwidth").unwrap_or_default();

    let mut out = Pieces::default();
    let mut push = |template: &str, number: u64, time: u64| -> Result<(), Error> {
        let name = fill(template, id, bitrate, number, time)?;
        out.push(Piece {
            url: resolve(base, &name)?.into(),
            range: None,
            key: None,
        })
    };
    if let Some(init) = attr("initialization") {
        push(init, 0, 0)?;
    }
    // As a count of the template's time units; fits, or is cut to fit.
    let end = seconds.map(|s| (s * scale as f64).ceil() as u64);
    let timeline = templates
        .iter()
        .find_map(|t| children(*t, "SegmentTimeline").next());
    if let Some(timeline) = timeline {
        let steps: Vec<Node> = children(timeline, "S").collect();
        let value = |n: Node, name: &str| -> Result<Option<i64>, Error> {
            n.attribute(name)
                .map(|v| v.parse().map_err(|_| Error::Malformed))
                .transpose()
        };
        let unsigned = |v: i64| u64::try_from(v).map_err(|_| Error::Malformed);
        let mut time = 0_u64;
        let mut index = first;
        for (i, step) in steps.iter().enumerate() {
            if let Some(t) = value(*step, "t")? {
                time = unsigned(t)?;
            }
            let length = unsigned(value(*step, "d")?.ok_or(Error::Malformed)?)?;
            if length == 0 {
                return Err(Error::Malformed);
            }
            let repeat = match value(*step, "r")?.unwrap_or(0) {
                // Until the next step, or the end.
                r if r < 0 => {
                    let next = match steps.get(i + 1) {
                        Some(n) => value(*n, "t")?.map(unsigned).transpose()?,
                        None => {
                            // The video's length counts from its own start.
                            let start = number("presentationTimeOffset")?.unwrap_or(0);
                            end.map(|e| e.saturating_add(start))
                        }
                    };
                    let next = next.ok_or(Error::Malformed)?;
                    next.saturating_sub(time).div_ceil(length)
                }
                r => unsigned(r)?.saturating_add(1),
            };
            for _ in 0..repeat {
                push(media, index, time)?; // stops at the limit
                index = index.saturating_add(1);
                time = time.saturating_add(length);
            }
        }
    } else {
        let length = number("duration")?
            .filter(|d| *d > 0)
            .ok_or(Error::Malformed)?;
        let count = end.ok_or(Error::Malformed)?.div_ceil(length);
        for i in 0..count {
            push(media, first.saturating_add(i), i.saturating_mul(length))?;
        }
    }
    Ok(out)
}

/// Fill in `$Number%05d$` and the like.
fn fill(template: &str, id: &str, bitrate: &str, number: u64, time: u64) -> Result<String, Error> {
    let mut out = String::with_capacity(template.len() + 16);
    let mut parts = template.split('$');
    out.push_str(parts.next().unwrap_or_default());
    // Between two signs is a name; after the second, plain text again.
    while let Some(name) = parts.next() {
        let (name, width) = match name.split_once("%0") {
            Some((name, format)) => {
                let width = format.strip_suffix('d').and_then(|w| w.parse().ok());
                let width: usize = width.filter(|w| *w <= 20).ok_or(Error::Malformed)?;
                (name, width)
            }
            None => (name, 1),
        };
        match name {
            "" => out.push('$'),
            "RepresentationID" => out.push_str(id),
            "Bandwidth" => out.push_str(bitrate),
            "Number" => out.push_str(&format!("{number:0width$}")),
            "Time" => out.push_str(&format!("{time:0width$}")),
            _ => return Err(Error::Unsupported),
        }
        out.push_str(parts.next().ok_or(Error::Malformed)?);
        // Checked as it grows: names may be long and repeated.
        if out.len() > MAX_URL_BYTES {
            return Err(Error::TooLarge);
        }
    }
    Ok(out)
}

/// `PT1H2M3.5S` in seconds. Days are read; months and years, which have no
/// fixed length, only as zero.
fn duration(text: &str) -> Option<f64> {
    let (date, time) = text
        .strip_prefix('P')?
        .split_once('T')
        .unwrap_or((text.strip_prefix('P')?, ""));
    let sum = |text: &str, units: &[(char, f64)]| -> Option<f64> {
        let mut total = 0.0;
        let mut rest = text;
        while !rest.is_empty() {
            let at = rest.find(|c: char| c.is_ascii_alphabetic())?;
            let value: f64 = rest.get(..at)?.parse().ok()?;
            let unit = rest.get(at..)?.chars().next()?;
            let (_, factor) = units.iter().find(|(u, _)| *u == unit)?;
            if *factor == 0.0 && value != 0.0 {
                return None;
            }
            total += value * factor;
            rest = rest.get(at + 1..)?;
        }
        Some(total)
    };
    let total = sum(date, &[('Y', 0.0), ('M', 0.0), ('D', 86_400.0)])?
        + sum(time, &[('H', 3_600.0), ('M', 60.0), ('S', 1.0)])?;
    (total.is_finite() && total > 0.0).then_some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_read() {
        assert_eq!(duration("PT1H2M3.5S"), Some(3_723.5));
        assert_eq!(duration("P0Y0M1DT0H0M1S"), Some(86_401.0));
        assert_eq!(duration("PT0S"), None);
        for bad in ["", "P1M", "1H", "PT1X", "PT-1S", "PTS"] {
            assert_eq!(duration(bad), None, "{bad}");
        }
    }

    #[test]
    fn templates_are_filled_in() {
        let f = |t| fill(t, "v1", "900", 7, 3000);
        assert_eq!(
            f("$RepresentationID$/$Number%05d$-$Bandwidth$.m4s").unwrap(),
            "v1/00007-900.m4s"
        );
        assert_eq!(f("t$Time$$$").unwrap(), "t3000$");
        assert_eq!(f("$Nope$"), Err(Error::Unsupported));
        assert_eq!(f("$Number"), Err(Error::Malformed));
        assert_eq!(f("$Number%0999999999d$"), Err(Error::Malformed));
    }
}
