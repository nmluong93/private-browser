//! Reading bookmark files in the Netscape bookmark format, the one every
//! browser imports and exports (ADR 0018).
//!
//! The reader is a small, bounded scanner, not an HTML parser: it looks
//! only for `<DL>`, `</DL>`, `<H3>` (folder names) and `<A HREF>`
//! (bookmarks), and treats the file as hostile. It reads each byte a
//! bounded number of times; input size, nesting, entry counts and value
//! lengths are all bounded; only `http(s)` links are kept, so an imported
//! file cannot add a `javascript:` or `file:` bookmark.

use memchr::{memchr, memmem};

use crate::marks::MAX_FOLDERS;
use crate::schema::coarse;
use crate::store::{MAX_BOOKMARKS, MAX_TITLE_BYTES, MAX_URL_BYTES, is_web_url};

/// Largest bookmark file read, in bytes. Exports of real bookmark lists
/// (URLs of a few hundred bytes) stay far below it; a store filled with
/// 4 KB URLs exports to more and has to be imported in parts. Reading
/// holds the file and one lower-case copy, so at most 64 MB.
pub const MAX_IMPORT_BYTES: usize = 32 * 1024 * 1024;

/// `<DL>` levels tracked; deeper ones are read as part of the level above.
const MAX_NESTING: usize = 64;

/// One bookmark read from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedMark {
    pub(crate) url: String,
    pub(crate) title: Option<String>,
    /// Index into [`Parsed::folders`]; `None` is the folder imported into.
    pub(crate) folder: Option<usize>,
    /// `ADD_DATE`, rounded down to the hour and never after the import.
    pub(crate) added_ms: Option<u64>,
}

/// A file's folders and bookmarks, in file order. Folder references are
/// indexes into `folders`; `None` is the folder imported into.
#[derive(Default)]
pub(crate) struct Parsed {
    pub(crate) folders: Vec<(String, Option<usize>)>,
    pub(crate) bookmarks: Vec<ParsedMark>,
    pub(crate) skipped: u32,
}

/// Read a bookmark file. `depth_left` is how many folder levels fit below
/// the folder imported into; deeper folders merge into their parent.
/// Dates after `now_ms` are read as `now_ms`.
pub(crate) fn parse(html: &str, depth_left: usize, now_ms: u64) -> Parsed {
    let lower = html.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut out = Parsed::default();
    // The folder each open `<DL>` lists, with its depth.
    let mut stack: Vec<(Option<usize>, usize)> = Vec::new();
    let mut untracked = 0usize;
    // A folder name waiting for its `<DL>`.
    let mut pending: Option<String> = None;
    let mut at = 0;
    while let Some(lt) = memchr(b'<', &bytes[at..]).map(|i| at + i) {
        if bytes[lt..].starts_with(b"<!--") {
            at = memmem::find(&bytes[lt + 4..], b"-->").map_or(bytes.len(), |i| lt + 4 + i + 3);
            continue;
        }
        let Some(end) = tag_end(bytes, lt) else {
            break;
        };
        let (closing, name) = tag_name(&lower[lt + 1..end]);
        let (current, depth) = stack.last().copied().unwrap_or((None, 0));
        at = end + 1;
        match (closing, name) {
            (false, "dl") => {
                let level = match pending.take() {
                    Some(name) if depth < depth_left && out.folders.len() < MAX_FOLDERS => {
                        out.folders.push((name, current));
                        (Some(out.folders.len() - 1), depth + 1)
                    }
                    Some(_) => {
                        out.skipped = out.skipped.saturating_add(1);
                        (current, depth)
                    }
                    None => (current, depth),
                };
                if stack.len() < MAX_NESTING {
                    stack.push(level);
                } else {
                    untracked += 1;
                }
            }
            (true, "dl") => {
                if untracked > 0 {
                    untracked -= 1;
                } else {
                    stack.pop();
                }
            }
            (false, "h3") => {
                let (text, next) = text_until(html, bytes, at, b"</h3");
                at = next;
                // A name without a list is an empty folder: dropped.
                pending = Some(clean_text(&text).unwrap_or_default());
            }
            (false, "a") => {
                let inside = (&html[lt + 1..end], &lower[lt + 1..end]);
                let href = attribute(inside.0, inside.1, "href");
                let added_ms = attribute(inside.0, inside.1, "add_date")
                    .and_then(|d| d.trim().parse::<u64>().ok())
                    .filter(|s| *s > 0)
                    .map(|s| coarse(s.saturating_mul(1000).min(now_ms)));
                let (text, next) = text_until(html, bytes, at, b"</a");
                at = next;
                match href.and_then(|h| clean_url(&h)) {
                    Some(url) if out.bookmarks.len() < MAX_BOOKMARKS => {
                        out.bookmarks.push(ParsedMark {
                            url,
                            title: clean_text(&text),
                            folder: current,
                            added_ms,
                        });
                    }
                    _ => out.skipped = out.skipped.saturating_add(1),
                }
            }
            _ => {}
        }
    }
    out
}

/// The index of the `>` closing the tag that starts at `lt`. A quote opens
/// a value only right after `=`, so a stray apostrophe in an unquoted
/// value is plain text. A quoted value with no closing quote within 8 KB
/// ends at the next `>`, so one broken tag cannot hide the rest of the
/// file. `None` when no `>` follows.
fn tag_end(bytes: &[u8], lt: usize) -> Option<usize> {
    let mut i = lt + 1;
    let mut after_eq = false;
    loop {
        match *bytes.get(i)? {
            b'>' => return Some(i),
            q @ (b'"' | b'\'') if after_eq => {
                let window = &bytes[i + 1..(i + 1 + 8 * 1024).min(bytes.len())];
                match memchr(q, window) {
                    Some(n) => i += n + 1,
                    None => return memchr(b'>', &bytes[i..]).map(|n| i + n),
                }
                after_eq = false;
            }
            b'=' => after_eq = true,
            b if b.is_ascii_whitespace() => {}
            _ => after_eq = false,
        }
        i += 1;
    }
}

/// Whether the tag closes, and its lower-case name.
fn tag_name(inside: &str) -> (bool, &str) {
    let (closing, rest) = match inside.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inside),
    };
    let len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    (closing, &rest[..len])
}

/// The text from `from` to the closing tag `close` (lower case), without
/// inline tags such as `<b>`, and where scanning goes on: after `close`,
/// or at the next structural tag (`<a`, `<dt`, `<dl`, `</dl`, `<h3`) if
/// `close` is missing, so one broken entry cannot swallow the rest of the
/// file. Each byte is read once.
fn text_until(html: &str, lower: &[u8], from: usize, close: &[u8]) -> (String, usize) {
    let mut text = String::new();
    let mut at = from;
    loop {
        let Some(lt) = memchr(b'<', &lower[at..]).map(|i| at + i) else {
            text.push_str(&html[at..]);
            return (text, lower.len());
        };
        text.push_str(&html[at..lt]);
        let rest = &lower[lt..];
        if rest.starts_with(close) {
            let end = memchr(b'>', rest).map_or(lower.len(), |i| lt + i + 1);
            return (text, end);
        }
        let (_, name) = tag_name(std::str::from_utf8(&rest[1..rest.len().min(8)]).unwrap_or(""));
        if matches!(name, "a" | "dt" | "dl" | "h3") || rest.starts_with(b"</dl") {
            return (text, lt);
        }
        // An inline tag: skip it.
        match memchr(b'>', rest) {
            Some(i) => at = lt + i + 1,
            None => return (text, lower.len()),
        }
        if text.len() > 4 * MAX_TITLE_BYTES {
            // Enough for any title; the rest of this entry is ignored.
            return (text, at);
        }
    }
}

/// The value of attribute `name` (lower case) in a tag's inside text.
fn attribute(inside: &str, lower: &str, name: &str) -> Option<String> {
    let b = lower.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_alphabetic() {
            i += 1;
            continue;
        }
        let start = i;
        while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'-') {
            i += 1;
        }
        let key = &lower[start..i];
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if b.get(i) != Some(&b'=') {
            continue;
        }
        i += 1;
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let (vstart, vend) = match b.get(i) {
            Some(&q @ (b'"' | b'\'')) => {
                let s = i + 1;
                (s, memchr(q, &b[s..]).map_or(b.len(), |n| s + n))
            }
            _ => {
                let s = i;
                let e = b[s..]
                    .iter()
                    .position(u8::is_ascii_whitespace)
                    .map_or(b.len(), |n| s + n);
                (s, e)
            }
        };
        if key == name {
            return Some(decode_entities(&inside[vstart..vend]));
        }
        i = vend + 1;
    }
    None
}

/// An `http(s)` URL that fits the store, or `None`.
fn clean_url(raw: &str) -> Option<String> {
    let url = raw.trim();
    (is_web_url(url) && url.len() <= MAX_URL_BYTES).then(|| url.to_owned())
}

/// Visible text: entities decoded, controls and runs of white space made
/// one space, trimmed, cut to `MAX_TITLE_BYTES`. `None` when empty.
fn clean_text(raw: &str) -> Option<String> {
    let decoded = decode_entities(raw);
    let mut out = String::with_capacity(decoded.len().min(MAX_TITLE_BYTES));
    for word in decoded.split(|c: char| c.is_whitespace() || c.is_control()) {
        if word.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
        if out.len() >= MAX_TITLE_BYTES {
            break;
        }
    }
    if out.len() > MAX_TITLE_BYTES {
        let mut cut = MAX_TITLE_BYTES;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
    }
    (!out.is_empty()).then_some(out)
}

/// Decode the entities bookmark files use; anything else stays as is.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        // Entity names are ASCII, so search bytes: a multi-byte character
        // within the window must not stop decoding.
        let window = &rest.as_bytes()[1..rest.len().min(12)];
        let decoded = window
            .iter()
            .position(|&b| b == b';')
            .and_then(|semi| entity(rest.get(1..1 + semi)?).map(|c| (c, semi + 2)));
        match decoded {
            Some((c, used)) => {
                out.push(c);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    let code = match name {
        "amp" => return Some('&'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        "nbsp" => return Some(' '),
        _ => match name.strip_prefix('#')? {
            hex if hex.starts_with(['x', 'X']) => u32::from_str_radix(&hex[1..], 16).ok()?,
            dec => dec.parse::<u32>().ok()?,
        },
    };
    char::from_u32(code).filter(|c| *c != '\0')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::MAX_FOLDER_DEPTH;

    const NOW: u64 = 1_700_000_000_000;

    fn read(html: &str) -> Parsed {
        parse(html, MAX_FOLDER_DEPTH, NOW)
    }

    fn mark(url: &str, title: &str, folder: Option<usize>) -> ParsedMark {
        ParsedMark {
            url: url.to_owned(),
            title: Some(title.to_owned()),
            folder,
            added_ms: None,
        }
    }

    const SAMPLE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<TITLE>Bookmarks</TITLE>
<!-- Bob's bookmarks, don't edit -->
<DL><p>
    <DT><H3 ADD_DATE="1">News &amp; <b>more</b></H3>
    <DL><p>
        <DT><A HREF="https://news.example/?a=1&amp;b=2" ADD_DATE="1600000123">Daily   News</A>
        <DT><H3>Deep</H3>
        <DL><p>
            <dt><a href='http://deep.example/' add_date=99999999999>Deep one</a>
        </DL><p>
    </DL><p>
    <DT><A HREF="javascript:alert(1)">Bad</A>
    <DT><A HREF="https://top.example/">&#x1F600; &#39;Top&#39;</A>
    <DT><A HREF="file:///etc/passwd">File</A>
</DL><p>"#;

    #[test]
    fn a_bookmark_file_gives_folders_dates_and_web_links_only() {
        let p = read(SAMPLE);
        assert_eq!(
            p.folders,
            [
                ("News & more".to_owned(), None),
                ("Deep".to_owned(), Some(0))
            ]
        );
        let news = ParsedMark {
            added_ms: Some(1_600_000_123_000 - 1_600_000_123_000 % 3_600_000),
            ..mark("https://news.example/?a=1&b=2", "Daily News", Some(0))
        };
        let deep = ParsedMark {
            added_ms: Some(coarse(NOW)),
            ..mark("http://deep.example/", "Deep one", Some(1))
        };
        assert_eq!(
            p.bookmarks,
            [
                news,
                deep,
                mark("https://top.example/", "\u{1F600} 'Top'", None)
            ],
            "a future date is read as now"
        );
        assert_eq!(p.skipped, 2, "javascript: and file: links are dropped");
    }

    #[test]
    fn folders_deeper_than_allowed_merge_into_their_parent() {
        let p = parse(SAMPLE, 1, NOW);
        assert_eq!(p.folders.len(), 1);
        assert_eq!(p.bookmarks[1].folder, Some(0), "the deep link lands one up");
        assert_eq!(p.skipped, 3);
        let flat = parse(SAMPLE, 0, NOW);
        assert!(flat.folders.is_empty());
        assert!(flat.bookmarks.iter().all(|b| b.folder.is_none()));
    }

    #[test]
    fn regression_entities_before_non_ascii_text_are_decoded() {
        let p = read("<a href='https://a.example/'>&amp;éééé &lt;中文标题示例</a>");
        assert_eq!(p.bookmarks[0].title.as_deref(), Some("&éééé <中文标题示例"));
    }

    #[test]
    fn regression_a_stray_quote_does_not_drop_the_rest_of_the_file() {
        for html in [
            "<a href=https://a.example/ title=it's>A</a><a href=https://b.example/>B</a>",
            "<a href=\"https://a.example/>A</a><a href=https://b.example/>B</a>",
            "<!-- it's --><a href=https://a.example/>A</a><a href=https://b.example/>B</a>",
        ] {
            let p = read(html);
            assert!(
                p.bookmarks.iter().any(|b| b.url == "https://b.example/"),
                "{html}"
            );
        }
    }

    #[test]
    fn broken_files_do_not_panic_or_swallow_entries() {
        for html in [
            "",
            "<",
            "<!--",
            "<a href=\"https://x.example/",
            "<DL><DL></DL></DL></DL>",
            "<h3>never closed<dl><a href='https://c.example/'>C</a>",
            "&#xFFFFFFFF; &#0; &bogus; &",
        ] {
            let p = read(html);
            assert!(p.bookmarks.len() <= 1);
        }
        let p = read("<a href=https://a.example/>A<a href=https://b.example/>B</a>");
        assert_eq!(p.bookmarks.len(), 2, "an unclosed link keeps the next one");
        assert_eq!(p.bookmarks[0].title.as_deref(), Some("A"));
    }

    #[test]
    fn nesting_is_bounded() {
        let html = format!(
            "{}<DT><H3>x</H3><DL><a href='https://a.example/'>a</a>{}",
            "<DL>".repeat(10_000),
            "</DL>".repeat(10_010)
        );
        assert_eq!(read(&html).bookmarks.len(), 1);
    }

    #[test]
    fn long_titles_are_cut_at_a_character_boundary() {
        let html = format!("<a href='https://a.example/'>{}</a>", "é".repeat(2_000));
        let p = read(&html);
        let title = p.bookmarks[0].title.as_deref().unwrap();
        assert!(title.len() <= MAX_TITLE_BYTES && title.starts_with('é'));
    }

    proptest::proptest! {
        #[test]
        fn any_input_parses_within_bounds(s in ".{0,400}") {
            let p = read(&s);
            let ok = p.bookmarks.iter().all(|b| {
                b.url.len() <= MAX_URL_BYTES
                    && is_web_url(&b.url)
                    && b.title.as_ref().is_none_or(|t| t.len() <= MAX_TITLE_BYTES)
                    && b.added_ms.is_none_or(|d| d <= NOW)
            });
            proptest::prop_assert!(ok);
        }

        #[test]
        fn tag_soup_parses_within_bounds(parts in proptest::collection::vec(
            proptest::sample::select(vec![
                "<DL>", "</DL>", "<H3>", "</H3>", "<A HREF=\"https://a.example/\">",
                "</A>", "<a href='http://b.example/x'>", "&amp;", "&#x41;", "x", "\"", "'",
                "<", ">", "=", "<!--", "-->", "<b>", "é",
            ]),
            0..200,
        )) {
            let html: String = parts.concat();
            let p = read(&html);
            proptest::prop_assert!(p.folders.len() <= MAX_FOLDERS);
            for (_, parent) in &p.folders {
                proptest::prop_assert!(parent.is_none_or(|i| i < p.folders.len()));
            }
        }
    }
}
