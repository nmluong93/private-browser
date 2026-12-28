//! Bookmark files in the Netscape bookmark format, the one every browser
//! imports and exports (ADR 0018).
//!
//! The reader is a small, bounded scanner, not an HTML parser: it looks
//! only for `<DL>`, `</DL>`, `<H3>` (folder names) and `<A HREF>`
//! (bookmarks), and treats the file as hostile. Input size, nesting,
//! entry counts and value lengths are all bounded; only `http(s)` links
//! are kept, so an imported file cannot add a `javascript:` or `file:`
//! bookmark.

use memchr::memchr;

use crate::marks::{MAX_FOLDER_DEPTH, MAX_FOLDERS};
use crate::store::{MAX_BOOKMARKS, MAX_TITLE_BYTES, MAX_URL_BYTES};

/// Largest bookmark file read, in bytes. A file with every bookmark at
/// the limit is about 3 MB.
pub const MAX_IMPORT_BYTES: usize = 8 * 1024 * 1024;

/// `<DL>` levels tracked; deeper ones are read as part of the level above.
const MAX_NESTING: usize = 64;

/// A file's folders and bookmarks, in file order. Folder references are
/// indexes into `folders`; `None` is the folder imported into.
#[derive(Default)]
pub(crate) struct Parsed {
    pub(crate) folders: Vec<(String, Option<usize>)>,
    pub(crate) bookmarks: Vec<(String, Option<String>, Option<usize>)>,
    pub(crate) skipped: u32,
}

/// Read a bookmark file. `depth_left` is how many folder levels fit below
/// the folder imported into; deeper folders are merged into their parent.
pub(crate) fn parse(html: &str, depth_left: usize) -> Parsed {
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
                let (text, next) = text_until(html, &lower, at, "</h3");
                at = next;
                // A name without a list is an empty folder: dropped.
                pending = Some(clean_text(&text).unwrap_or_default());
            }
            (false, "a") => {
                let href = attribute(&html[lt + 1..end], &lower[lt + 1..end], "href");
                let (text, next) = text_until(html, &lower, at, "</a");
                at = next;
                match href.and_then(|h| clean_url(&h)) {
                    Some(url) if out.bookmarks.len() < MAX_BOOKMARKS => {
                        out.bookmarks.push((url, clean_text(&text), current));
                    }
                    _ => out.skipped = out.skipped.saturating_add(1),
                }
            }
            _ => {}
        }
    }
    out
}

/// The index of the `>` closing the tag that starts at `lt`, skipping
/// quoted attribute values.
fn tag_end(bytes: &[u8], lt: usize) -> Option<usize> {
    let mut quote = None;
    for (i, &b) in bytes.iter().enumerate().skip(lt + 1) {
        match (quote, b) {
            (None, b'"' | b'\'') => quote = Some(b),
            (Some(q), _) if b == q => quote = None,
            (None, b'>') => return Some(i),
            _ => {}
        }
    }
    None
}

/// Whether the tag closes, and its lower-case name.
fn tag_name(inside: &str) -> (bool, &str) {
    let (closing, rest) = match inside.strip_prefix('/') {
        Some(rest) => (true, rest),
        None => (false, inside),
    };
    let len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric())
        .count();
    (closing, &rest[..len])
}

/// The text from `from` up to the closing tag `close` (lower case), and
/// where scanning goes on. Stops at the next tag if the closing one is
/// missing, so one broken entry cannot swallow the rest of the file.
fn text_until(html: &str, lower: &str, from: usize, close: &str) -> (String, usize) {
    let rest = &lower[from..];
    let stop = rest.find('<').map_or(rest.len(), |i| i);
    let end = if rest[stop..].starts_with(close) {
        stop
    } else {
        return (html[from..from + stop].to_owned(), from + stop);
    };
    (html[from..from + end].to_owned(), from + end)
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
                let e = memchr(q, &b[s..]).map_or(b.len(), |n| s + n);
                (s, e)
            }
            _ => {
                let s = i;
                let e = b[s..]
                    .iter()
                    .position(|c| c.is_ascii_whitespace())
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
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    let web = lower.starts_with("https://") || lower.starts_with("http://");
    let plain = url.bytes().all(|b| b > b' ' && b != 0x7f);
    (web && plain && url.len() <= MAX_URL_BYTES).then(|| url.to_owned())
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
    truncate(&mut out, MAX_TITLE_BYTES);
    (!out.is_empty()).then_some(out)
}

fn truncate(s: &mut String, max: usize) {
    if s.len() > max {
        let mut cut = max;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
    }
}

/// Decode the entities bookmark files use; anything else stays as is.
fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let decoded = rest
            .get(1..rest.len().min(12))
            .and_then(|r| r.find(';').map(|semi| (&r[..semi], semi + 2)))
            .and_then(|(name, used)| entity(name).map(|c| (c, used)));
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

/// Escape text for an HTML attribute value or element text.
fn escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// One bookmark to write: URL, title, creation time in ms, folder index.
pub(crate) type ExportMark<'a> = (&'a str, Option<&'a str>, u64, Option<usize>);

/// Write folders (name, parent index) and bookmarks as a bookmark
/// file. Linear in the number of entries.
pub(crate) fn write(folders: &[(&str, Option<usize>)], marks: &[ExportMark<'_>]) -> String {
    let mut out = String::with_capacity(128 + marks.len() * 120);
    out.push_str(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n",
    );
    // Slot 0 is the top level, slot i + 1 is folder i.
    let slot = |f: Option<usize>| f.map_or(0, |i| i + 1);
    let mut sub: Vec<Vec<usize>> = vec![Vec::new(); folders.len() + 1];
    for (i, (_, parent)) in folders.iter().enumerate() {
        if *parent != Some(i) && parent.is_none_or(|p| p < folders.len()) {
            sub[slot(*parent)].push(i);
        }
    }
    let mut inside: Vec<Vec<usize>> = vec![Vec::new(); folders.len() + 1];
    for (i, m) in marks.iter().enumerate() {
        if m.3.is_none_or(|f| f < folders.len()) {
            inside[slot(m.3)].push(i);
        }
    }
    let level = Level {
        folders,
        marks,
        sub: &sub,
        inside: &inside,
    };
    level.write(0, 0, &mut out);
    out
}

struct Level<'a, 'b> {
    folders: &'a [(&'b str, Option<usize>)],
    marks: &'a [ExportMark<'b>],
    sub: &'a [Vec<usize>],
    inside: &'a [Vec<usize>],
}

impl Level<'_, '_> {
    fn write(&self, slot: usize, depth: usize, out: &mut String) {
        let pad = "    ".repeat(depth);
        out.push_str(&pad);
        out.push_str("<DL><p>\n");
        if depth <= MAX_FOLDER_DEPTH {
            for &i in &self.sub[slot] {
                out.push_str(&pad);
                out.push_str("    <DT><H3>");
                escape(self.folders[i].0, out);
                out.push_str("</H3>\n");
                self.write(i + 1, depth + 1, out);
            }
        }
        for &i in &self.inside[slot] {
            let (url, title, created_ms, _) = self.marks[i];
            out.push_str(&pad);
            out.push_str("    <DT><A HREF=\"");
            escape(url, out);
            out.push_str("\" ADD_DATE=\"");
            out.push_str(&(created_ms / 1000).to_string());
            out.push_str("\">");
            escape(title.unwrap_or(url), out);
            out.push_str("</A>\n");
        }
        out.push_str(&pad);
        out.push_str("</DL><p>\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<TITLE>Bookmarks</TITLE>
<DL><p>
    <DT><H3 ADD_DATE="1">News &amp; more</H3>
    <DL><p>
        <DT><A HREF="https://news.example/?a=1&amp;b=2" ADD_DATE="1">Daily   News</A>
        <DT><H3>Deep</H3>
        <DL><p>
            <dt><a href='http://deep.example/'>Deep one</a>
        </DL><p>
    </DL><p>
    <DT><A HREF="javascript:alert(1)">Bad</A>
    <DT><A HREF="https://top.example/">&#x1F600; &#39;Top&#39;</A>
    <DT><A HREF="file:///etc/passwd">File</A>
</DL><p>"#;

    #[test]
    fn a_bookmark_file_gives_folders_and_web_links_only() {
        let p = parse(SAMPLE, MAX_FOLDER_DEPTH);
        assert_eq!(
            p.folders,
            [
                ("News & more".to_owned(), None),
                ("Deep".to_owned(), Some(0))
            ]
        );
        assert_eq!(
            p.bookmarks,
            [
                (
                    "https://news.example/?a=1&b=2".to_owned(),
                    Some("Daily News".to_owned()),
                    Some(0)
                ),
                (
                    "http://deep.example/".to_owned(),
                    Some("Deep one".to_owned()),
                    Some(1)
                ),
                (
                    "https://top.example/".to_owned(),
                    Some("\u{1F600} 'Top'".to_owned()),
                    None
                ),
            ]
        );
        assert_eq!(p.skipped, 2, "javascript: and file: links are dropped");
    }

    #[test]
    fn folders_deeper_than_allowed_merge_into_their_parent() {
        let p = parse(SAMPLE, 1);
        assert_eq!(p.folders.len(), 1);
        assert_eq!(p.bookmarks[1].2, Some(0), "the deep link lands one up");
        assert_eq!(p.skipped, 3);
        let flat = parse(SAMPLE, 0);
        assert!(flat.folders.is_empty());
        assert!(flat.bookmarks.iter().all(|b| b.2.is_none()));
    }

    #[test]
    fn broken_files_do_not_panic_or_swallow_entries() {
        for html in [
            "",
            "<",
            "<a href=\"https://x.example/",
            "<DL><DL></DL></DL></DL>",
            "<a href=https://a.example/>A<a href=https://b.example/>B</a>",
            "<h3>never closed<dl><a href='https://c.example/'>C</a>",
            "&#xFFFFFFFF; &#0; &bogus; &",
        ] {
            let p = parse(html, MAX_FOLDER_DEPTH);
            assert!(p.bookmarks.len() <= 2);
        }
        let p = parse(
            "<a href=https://a.example/>A<a href=https://b.example/>B</a>",
            MAX_FOLDER_DEPTH,
        );
        assert_eq!(p.bookmarks.len(), 2, "an unclosed link keeps the next one");
    }

    #[test]
    fn nesting_is_bounded() {
        let html = format!(
            "{}<DT><H3>x</H3><DL><a href='https://a.example/'>a</a>{}",
            "<DL>".repeat(10_000),
            "</DL>".repeat(10_010)
        );
        let p = parse(&html, MAX_FOLDER_DEPTH);
        assert_eq!(p.bookmarks.len(), 1);
    }

    #[test]
    fn long_titles_are_cut_at_a_character_boundary() {
        let html = format!("<a href='https://a.example/'>{}</a>", "é".repeat(2_000));
        let p = parse(&html, MAX_FOLDER_DEPTH);
        let title = p.bookmarks[0].1.as_deref().unwrap();
        assert!(title.len() <= MAX_TITLE_BYTES && title.starts_with('é'));
    }

    #[test]
    fn written_files_escape_and_read_back_the_same() {
        let folders = [("A <&> \"B\"", None), ("Inner", Some(0))];
        let marks = [
            (
                "https://a.example/?q=\"x\"&y=<z>",
                Some("T <b>"),
                3_600_000,
                Some(1),
            ),
            ("https://b.example/", None, 0, None),
        ];
        let html = write(&folders, &marks);
        assert!(!html.contains("<b>"));
        let p = parse(&html, MAX_FOLDER_DEPTH);
        assert_eq!(
            p.folders,
            [
                ("A <&> \"B\"".to_owned(), None),
                ("Inner".to_owned(), Some(0))
            ]
        );
        assert_eq!(
            p.bookmarks,
            [
                (
                    "https://a.example/?q=\"x\"&y=<z>".to_owned(),
                    Some("T <b>".to_owned()),
                    Some(1)
                ),
                (
                    "https://b.example/".to_owned(),
                    Some("https://b.example/".to_owned()),
                    None
                ),
            ]
        );
        assert!(html.contains("ADD_DATE=\"3600\""));
    }

    proptest::proptest! {
        #[test]
        fn any_input_parses_within_bounds(s in ".{0,400}") {
            let p = parse(&s, MAX_FOLDER_DEPTH);
            let ok = p.bookmarks.iter().all(|(u, t, _)| {
                let lower = u.to_ascii_lowercase();
                u.len() <= MAX_URL_BYTES
                    && t.as_ref().is_none_or(|t| t.len() <= MAX_TITLE_BYTES)
                    && (lower.starts_with("http://") || lower.starts_with("https://"))
            });
            proptest::prop_assert!(ok);
        }

        #[test]
        fn tag_soup_parses_within_bounds(parts in proptest::collection::vec(
            proptest::sample::select(vec![
                "<DL>", "</DL>", "<H3>", "</H3>", "<A HREF=\"https://a.example/\">",
                "</A>", "<a href='http://b.example/x'>", "&amp;", "&#x41;", "x", "\"", "'", "<", ">",
            ]),
            0..200,
        )) {
            let html: String = parts.concat();
            let p = parse(&html, MAX_FOLDER_DEPTH);
            proptest::prop_assert!(p.folders.len() <= MAX_FOLDERS);
            for (_, parent) in &p.folders {
                proptest::prop_assert!(parent.is_none_or(|i| i < p.folders.len()));
            }
        }
    }
}
