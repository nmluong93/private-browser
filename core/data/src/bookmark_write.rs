//! Writing bookmark files in the Netscape bookmark format (ADR 0018).

use crate::marks::MAX_FOLDER_DEPTH;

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
    use crate::bookmark_read::{ParsedMark, parse};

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
        let p = parse(&html, MAX_FOLDER_DEPTH, u64::MAX);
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
                ParsedMark {
                    url: "https://a.example/?q=\"x\"&y=<z>".to_owned(),
                    title: Some("T <b>".to_owned()),
                    folder: Some(1),
                    added_ms: Some(3_600_000),
                },
                ParsedMark {
                    url: "https://b.example/".to_owned(),
                    title: Some("https://b.example/".to_owned()),
                    folder: None,
                    added_ms: None,
                },
            ]
        );
        assert!(html.contains("ADD_DATE=\"3600\""));
    }

    #[test]
    fn regression_non_ascii_text_after_an_entity_round_trips() {
        let folders = [("A & éééé", None)];
        let marks = [("https://a.example/", Some("中文 & 标题示例"), 0, Some(0))];
        let p = parse(&write(&folders, &marks), MAX_FOLDER_DEPTH, u64::MAX);
        assert_eq!(p.folders[0].0, "A & éééé");
        assert_eq!(p.bookmarks[0].title.as_deref(), Some("中文 & 标题示例"));
    }
}
