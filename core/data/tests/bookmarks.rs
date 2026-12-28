//! Bookmarks and folders end to end: editing, moving, nesting limits,
//! import and export, what the file shows, and upgrades.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use pb_data::{
    DataStore, Error, FolderId, HistoryUpdate, ImportSummary, MAX_FOLDER_DEPTH, MAX_IMPORT_BYTES,
};
use pb_ports::fakes::{FakePlatform, InMemorySecureStore};

const START: u64 = 1_700_000_000_000;
const HOUR: u64 = 60 * 60 * 1000;

fn store() -> (DataStore, Arc<FakePlatform>) {
    let p = Arc::new(FakePlatform::new(START));
    let s = DataStore::open_in_memory(&InMemorySecureStore::default(), p.clone()).unwrap();
    (s, p)
}

fn urls(marks: &[pb_data::Bookmark]) -> Vec<&str> {
    marks.iter().map(|b| b.url.as_str()).collect()
}

/// A file path unique to this test, removed when dropped.
struct TempDb(PathBuf);

impl TempDb {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("pb-data-marks-{}-{name}.db", std::process::id()));
        let db = Self(path);
        db.cleanup();
        db
    }

    fn cleanup(&self) {
        for suffix in ["", "-wal", "-shm"] {
            let mut p = self.0.clone().into_os_string();
            p.push(suffix);
            let _ = std::fs::remove_file(p);
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut bytes = std::fs::read(&self.0).unwrap();
        let mut wal = self.0.clone().into_os_string();
        wal.push("-wal");
        bytes.extend(std::fs::read(wal).unwrap_or_default());
        bytes
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        self.cleanup();
    }
}

#[test]
fn bookmarks_go_into_folders_and_list_newest_first() {
    let (mut s, _) = store();
    let news = s.create_folder("News", None).unwrap();
    let local = s.create_folder("Local", Some(news)).unwrap();
    s.add_bookmark("https://top.test/", Some("Top")).unwrap();
    s.add_bookmark_in("https://a.test/", None, Some(news))
        .unwrap();
    s.add_bookmark_in("https://b.test/", None, Some(news))
        .unwrap();
    s.add_bookmark_in("https://city.test/", None, Some(local))
        .unwrap();
    assert_eq!(
        urls(&s.bookmarks_in(None, 10, 0).unwrap()),
        ["https://top.test/"]
    );
    assert_eq!(
        urls(&s.bookmarks_in(Some(news), 10, 0).unwrap()),
        ["https://b.test/", "https://a.test/"]
    );
    assert_eq!(
        urls(&s.bookmarks_in(Some(news), 1, 1).unwrap()),
        ["https://a.test/"]
    );
    let all = s.bookmarks().unwrap();
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].folder, Some(local));
    assert_eq!(s.bookmark_count().unwrap(), 4);
    let folders = s.folders().unwrap();
    assert_eq!(folders.len(), 2);
    assert_eq!(
        (folders[0].name.as_str(), folders[0].parent),
        ("News", None)
    );
    assert_eq!(
        (folders[1].name.as_str(), folders[1].parent),
        ("Local", Some(news))
    );
    // Re-adding updates the title and keeps the folder.
    s.add_bookmark("https://a.test/", Some("A")).unwrap();
    let a = &s.bookmarks_in(Some(news), 10, 0).unwrap()[1];
    assert_eq!(a.title.as_deref(), Some("A"));
    assert_eq!(
        s.bookmarks_in(Some(FolderId(12345)), 10, 0),
        Err(Error::UnknownFolder)
    );
}

#[test]
fn editing_a_bookmark_keeps_its_place_folder_and_time() {
    let (mut s, p) = store();
    let f = s.create_folder("F", None).unwrap();
    s.add_bookmark_in("https://old.test/", Some("Old"), Some(f))
        .unwrap();
    p.advance_ms(3 * HOUR);
    s.add_bookmark_in("https://later.test/", None, Some(f))
        .unwrap();
    s.warm_up().unwrap();
    assert!(
        s.update_bookmark("https://old.test/", "https://new.test/", Some("New"))
            .unwrap()
    );
    let in_f = s.bookmarks_in(Some(f), 10, 0).unwrap();
    assert_eq!(urls(&in_f), ["https://later.test/", "https://new.test/"]);
    assert_eq!(in_f[1].title.as_deref(), Some("New"));
    assert_eq!(in_f[1].created_ms, START - START % HOUR);
    assert!(!s.is_bookmarked("https://old.test/").unwrap());
    assert!(s.is_bookmarked("https://new.test/").unwrap());
    // Suggestions follow the edit.
    assert!(s.suggest("old.test", 5).unwrap().is_empty());
    assert!(s.suggest("new.test", 5).unwrap()[0].bookmarked);
    assert_eq!(
        s.update_bookmark("https://new.test/", "https://later.test/", None),
        Err(Error::AlreadyBookmarked)
    );
    assert!(
        !s.update_bookmark("https://missing.test/", "https://x.test/", None)
            .unwrap()
    );
    // A title-only edit on the same URL.
    assert!(
        s.update_bookmark("https://new.test/", "https://new.test/", Some("Renamed"))
            .unwrap()
    );
    assert_eq!(s.bookmark_count().unwrap(), 2);
}

#[test]
fn moving_bookmarks_and_folders_respects_the_tree() {
    let (mut s, _) = store();
    let a = s.create_folder("A", None).unwrap();
    let b = s.create_folder("B", Some(a)).unwrap();
    s.add_bookmark("https://x.test/", None).unwrap();
    assert!(s.move_bookmark("https://x.test/", Some(b)).unwrap());
    assert_eq!(s.bookmarks_in(Some(b), 10, 0).unwrap().len(), 1);
    assert!(!s.move_bookmark("https://none.test/", Some(b)).unwrap());
    assert_eq!(
        s.move_bookmark("https://x.test/", Some(FolderId(9))),
        Err(Error::UnknownFolder)
    );
    assert_eq!(s.move_folder(a, Some(b)), Err(Error::FolderCycle));
    assert_eq!(s.move_folder(a, Some(a)), Err(Error::FolderCycle));
    assert!(s.move_folder(b, None).unwrap());
    assert!(s.move_folder(a, Some(b)).unwrap());
    let folders = s.folders().unwrap();
    assert_eq!(folders[0].parent, Some(b));
    assert!(s.rename_folder(a, "Renamed").unwrap());
    assert_eq!(s.folders().unwrap()[0].name, "Renamed");
    assert!(!s.rename_folder(FolderId(77), "x").unwrap());
}

#[test]
fn folders_nest_only_to_the_depth_limit() {
    let (mut s, _) = store();
    let mut parent = None;
    let mut chain = Vec::new();
    for n in 0..MAX_FOLDER_DEPTH {
        let id = s.create_folder(&format!("level {n}"), parent).unwrap();
        chain.push(id);
        parent = Some(id);
    }
    assert_eq!(s.create_folder("too deep", parent), Err(Error::TooDeep));
    // A two-level folder cannot go under the second-deepest one.
    let two = s.create_folder("two", None).unwrap();
    s.create_folder("inner", Some(two)).unwrap();
    assert_eq!(
        s.move_folder(two, Some(chain[MAX_FOLDER_DEPTH - 2])),
        Err(Error::TooDeep)
    );
    assert!(
        s.move_folder(two, Some(chain[MAX_FOLDER_DEPTH - 3]))
            .unwrap()
    );
    assert_eq!(
        s.create_folder(&"n".repeat(2_000), None),
        Err(Error::TooLong)
    );
}

#[test]
fn removing_a_folder_moves_what_it_held_up_one_level() {
    let (mut s, _) = store();
    let outer = s.create_folder("Outer", None).unwrap();
    let mid = s.create_folder("Mid", Some(outer)).unwrap();
    let inner = s.create_folder("Inner", Some(mid)).unwrap();
    s.add_bookmark_in("https://m.test/", None, Some(mid))
        .unwrap();
    s.add_bookmark_in("https://i.test/", None, Some(inner))
        .unwrap();
    assert!(s.remove_folder(mid).unwrap());
    assert!(!s.remove_folder(mid).unwrap());
    assert_eq!(
        urls(&s.bookmarks_in(Some(outer), 10, 0).unwrap()),
        ["https://m.test/"]
    );
    let folders = s.folders().unwrap();
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[1].id, inner);
    assert_eq!(folders[1].parent, Some(outer));
    assert_eq!(s.bookmark_count().unwrap(), 2, "nothing is lost");
}

#[test]
fn the_tree_and_order_survive_a_reopen() {
    let db = TempDb::new("reopen");
    let secrets = InMemorySecureStore::default();
    let p = Arc::new(FakePlatform::new(START));
    let f;
    {
        let mut s = DataStore::open(&db.0, &secrets, p.clone()).unwrap();
        f = s.create_folder("Saved", None).unwrap();
        for n in 0..5 {
            s.add_bookmark_in(&format!("https://{n}.test/"), None, Some(f))
                .unwrap();
            p.advance_ms(HOUR);
        }
        s.add_bookmark("https://top.test/", None).unwrap();
    }
    let mut s = DataStore::open(&db.0, &secrets, p.clone()).unwrap();
    assert_eq!(
        urls(&s.bookmarks_in(Some(f), 10, 0).unwrap()),
        [
            "https://4.test/",
            "https://3.test/",
            "https://2.test/",
            "https://1.test/",
            "https://0.test/"
        ]
    );
    let all = s.bookmarks().unwrap();
    assert_eq!(all[0].url, "https://top.test/");
    assert_eq!(all[5].created_ms, START - START % HOUR);
    // New bookmarks after a reopen still come first.
    s.add_bookmark("https://newest.test/", None).unwrap();
    assert_eq!(s.bookmarks().unwrap()[0].url, "https://newest.test/");
}

/// SQLite stores these times as 6-byte big-endian integers.
fn stored_form(ms: u64) -> [u8; 6] {
    let b = ms.to_be_bytes();
    [b[2], b[3], b[4], b[5], b[6], b[7]]
}

#[test]
fn regression_bookmark_times_order_and_folders_are_not_in_the_file() {
    let db = TempDb::new("sealed");
    let p = Arc::new(FakePlatform::new(START));
    let mut times = Vec::new();
    {
        let mut s = DataStore::open(&db.0, &InMemorySecureStore::default(), p.clone()).unwrap();
        let f = s.create_folder("Private folder name", None).unwrap();
        for n in 0..20 {
            times.push(START - START % HOUR + n * HOUR);
            s.add_bookmark_in(&format!("https://{n}.test/"), None, Some(f))
                .unwrap();
            p.advance_ms(HOUR);
        }
        s.compact().unwrap();
    }
    let bytes = db.bytes();
    for t in &times {
        assert!(
            !bytes.windows(6).any(|w| w == stored_form(*t)),
            "a bookmark time is in the file"
        );
    }
    assert!(
        !bytes.windows(19).any(|w| w == b"Private folder name"),
        "folder names are sealed"
    );
    let conn = rusqlite::Connection::open(&db.0).unwrap();
    for table in ["bookmarks", "bookmark_folders"] {
        let columns: Vec<String> = conn
            .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(
            !columns
                .iter()
                .any(|c| c == "created" || c == "id" && table == "bookmarks" || c == "parent"),
            "{table}: {columns:?}"
        );
        let rowid: Result<i64, _> =
            conn.query_row(&format!("SELECT rowid FROM {table}"), [], |r| r.get(0));
        assert!(rowid.is_err(), "{table} has a row id");
    }
}

#[test]
fn a_tampered_bookmark_is_still_listed_at_the_top_level() {
    let db = TempDb::new("tamper");
    let secrets = InMemorySecureStore::default();
    let p = Arc::new(FakePlatform::new(START));
    {
        let mut s = DataStore::open(&db.0, &secrets, p.clone()).unwrap();
        let f = s.create_folder("F", None).unwrap();
        s.add_bookmark_in("https://a.test/", None, Some(f)).unwrap();
        s.add_bookmark_in("https://b.test/", None, Some(f)).unwrap();
    }
    {
        // Swap the two rows' metadata: each is bound to its own row.
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "CREATE TEMP TABLE saved AS SELECT url_key, meta FROM bookmarks;
             UPDATE bookmarks SET meta = (SELECT meta FROM saved
                 WHERE saved.url_key != bookmarks.url_key);",
        )
        .unwrap();
    }
    let mut s = DataStore::open(&db.0, &secrets, p).unwrap();
    let all = s.bookmarks().unwrap();
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|b| b.folder.is_none() && b.created_ms == 0));
    assert_eq!(s.bookmarks_in(None, 10, 0).unwrap().len(), 2);
}

#[test]
fn regression_a_version_3_file_upgrades_with_its_real_bookmarks() {
    let db = TempDb::new("v3");
    let secrets = InMemorySecureStore::default();
    let p = Arc::new(FakePlatform::new(START));
    {
        let mut s = DataStore::open(&db.0, &secrets, p.clone()).unwrap();
        s.add_bookmark("https://a.test/", Some("A")).unwrap();
        s.add_bookmark("https://b.test/", None).unwrap();
        s.add_bookmark("https://c.test/", None).unwrap();
    }
    {
        // The previous release's table: clear times and a row id.
        let conn = rusqlite::Connection::open(&db.0).unwrap();
        conn.execute_batch(
            "CREATE TABLE old (id INTEGER PRIMARY KEY, url_key BLOB NOT NULL UNIQUE,
                 url BLOB NOT NULL, title BLOB, created INTEGER NOT NULL);
             INSERT INTO old (url_key, url, title, created)
                 SELECT url_key, url, title, 0 FROM bookmarks;
             DROP TABLE bookmarks;
             DROP TABLE bookmark_folders;
             ALTER TABLE old RENAME TO bookmarks;
             PRAGMA user_version = 3;",
        )
        .unwrap();
        conn.execute(
            "UPDATE bookmarks SET created = ?1 + id * ?2",
            rusqlite::params![START as i64, HOUR as i64],
        )
        .unwrap();
    }
    let mut s = DataStore::open(&db.0, &secrets, p).unwrap();
    let all = s.bookmarks().unwrap();
    assert_eq!(all.len(), 3);
    let mut times: Vec<u64> = all.iter().map(|b| b.created_ms).collect();
    assert!(times.windows(2).all(|w| w[0] >= w[1]), "newest first");
    times.dedup();
    assert_eq!(times.len(), 3, "each kept its own hour");
    assert!(all.iter().any(|b| b.title.as_deref() == Some("A")));
    assert!(all.iter().all(|b| b.folder.is_none()));
    // The upgrade's cleanup ran: no clear times are left.
    let bytes = db.bytes();
    for h in 1..=3u64 {
        let t = START + h * HOUR;
        assert!(!bytes.windows(6).any(|w| w == stored_form(t - t % HOUR)));
    }
}

const BROWSER_FILE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE>
<H1>Bookmarks</H1>
<DL><p>
    <DT><H3 ADD_DATE="1600000000" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
    <DL><p>
        <DT><A HREF="https://docs.test/" ADD_DATE="1600000000">Docs</A>
        <DT><H3>Recipes</H3>
        <DL><p>
            <DT><A HREF="https://soup.test/">Soup</A>
        </DL><p>
    </DL><p>
    <DT><A HREF="https://exists.test/">Already here</A>
    <DT><A HREF="javascript:steal()">Evil</A>
    <DT><A HREF="https://docs.test/">Same link twice</A>
</DL><p>
"#;

#[test]
fn a_browser_export_imports_into_folders_and_skips_unsafe_links() {
    let (mut s, _) = store();
    s.add_bookmark("https://exists.test/", None).unwrap();
    let into = s.create_folder("Imported", None).unwrap();
    s.warm_up().unwrap();
    let summary = s.import_bookmarks_html(BROWSER_FILE, Some(into)).unwrap();
    assert_eq!(
        summary,
        ImportSummary {
            bookmarks: 2,
            folders: 2,
            skipped: 3
        }
    );
    let folders = s.folders().unwrap();
    let names: Vec<&str> = folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["Imported", "Bookmarks bar", "Recipes"]);
    assert_eq!(folders[1].parent, Some(into));
    assert_eq!(folders[2].parent, Some(folders[1].id));
    assert_eq!(
        urls(&s.bookmarks_in(Some(folders[2].id), 10, 0).unwrap()),
        ["https://soup.test/"]
    );
    assert!(s.suggest("soup", 5).unwrap()[0].bookmarked);
    assert!(!s.is_bookmarked("javascript:steal()").unwrap());
    // Importing again adds nothing new but folders.
    let again = s.import_bookmarks_html(BROWSER_FILE, None).unwrap();
    assert_eq!(again.bookmarks, 0);
}

#[test]
fn an_export_imports_back_into_an_empty_store() {
    let (mut s, _) = store();
    let f = s.create_folder("Reading <list> & \"more\"", None).unwrap();
    s.add_bookmark_in("https://a.test/?x=1&y=<2>", Some("A & B"), Some(f))
        .unwrap();
    s.add_bookmark("https://b.test/", None).unwrap();
    let html = s.export_bookmarks_html().unwrap();
    let (mut t, _) = store();
    let summary = t.import_bookmarks_html(&html, None).unwrap();
    assert_eq!(
        (summary.bookmarks, summary.folders, summary.skipped),
        (2, 1, 0)
    );
    let folders = t.folders().unwrap();
    assert_eq!(folders[0].name, "Reading <list> & \"more\"");
    let inside = t.bookmarks_in(Some(folders[0].id), 10, 0).unwrap();
    assert_eq!(inside[0].url, "https://a.test/?x=1&y=<2>");
    assert_eq!(inside[0].title.as_deref(), Some("A & B"));
}

#[test]
fn imports_are_bounded() {
    let (mut s, _) = store();
    let big = "x".repeat(MAX_IMPORT_BYTES + 1);
    assert_eq!(s.import_bookmarks_html(&big, None), Err(Error::TooLarge));
    assert_eq!(
        s.import_bookmarks_html("", Some(FolderId(3))),
        Err(Error::UnknownFolder)
    );
    // Folders nested past the limit merge into the deepest one allowed.
    let deep = format!(
        "{}<DT><A HREF=\"https://deep.test/\">d</A>{}",
        "<DT><H3>f</H3><DL>".repeat(MAX_FOLDER_DEPTH + 4),
        "</DL>".repeat(MAX_FOLDER_DEPTH + 4)
    );
    let summary = s.import_bookmarks_html(&deep, None).unwrap();
    assert_eq!(summary.folders as usize, MAX_FOLDER_DEPTH);
    assert_eq!(summary.bookmarks, 1);
    let deepest = s.folders().unwrap().last().unwrap().id;
    assert_eq!(s.bookmarks_in(Some(deepest), 1, 0).unwrap().len(), 1);
}

#[test]
fn clearing_history_keeps_folders_and_bookmarks() {
    let (mut s, _) = store();
    let f = s.create_folder("F", None).unwrap();
    s.add_bookmark_in("https://a.test/", None, Some(f)).unwrap();
    s.record(&[HistoryUpdate {
        url: "https://a.test/".into(),
        title: None,
        new_visit: true,
    }])
    .unwrap();
    s.clear_history().unwrap();
    assert_eq!(s.bookmarks_in(Some(f), 10, 0).unwrap().len(), 1);
    assert_eq!(s.folders().unwrap().len(), 1);
}

#[test]
fn only_web_addresses_can_be_bookmarked() {
    let (mut s, _) = store();
    for bad in [
        "javascript:alert(1)",
        "example.com",
        "file:///etc/passwd",
        "https://a.test/with space",
        "data:text/html,x",
    ] {
        assert_eq!(s.add_bookmark(bad, None), Err(Error::NotWebUrl), "{bad}");
    }
    s.add_bookmark("HTTPS://Upper.test/", None).unwrap();
    assert_eq!(
        s.update_bookmark("HTTPS://Upper.test/", "javascript:x", None),
        Err(Error::NotWebUrl)
    );
    assert!(s.is_bookmarked("HTTPS://Upper.test/").unwrap());
}

#[test]
fn the_folder_limit_holds_for_new_folders_and_imports() {
    let (mut s, _) = store();
    for n in 0..pb_data::MAX_FOLDERS - 1 {
        s.create_folder(&n.to_string(), None).unwrap();
    }
    // One folder of room: the second folder in the file merges into it.
    let html = "<DT><H3>One</H3><DL><DT><H3>Two</H3><DL>\
                <DT><A HREF=\"https://in-two.test/\">x</A></DL></DL>";
    let summary = s.import_bookmarks_html(html, None).unwrap();
    assert_eq!(
        (summary.folders, summary.bookmarks, summary.skipped),
        (1, 1, 1)
    );
    let one = s.folders().unwrap().last().unwrap().id;
    assert_eq!(s.bookmarks_in(Some(one), 10, 0).unwrap().len(), 1);
    assert_eq!(s.create_folder("more", None), Err(Error::TooManyFolders));
}

#[test]
fn imports_stop_at_the_bookmark_limit() {
    let (mut s, _) = store();
    let html: String = (0..pb_data::MAX_BOOKMARKS + 5)
        .map(|n| format!("<DT><A HREF=\"https://{n}.test/\">{n}</A>\n"))
        .collect();
    let summary = s.import_bookmarks_html(&html, None).unwrap();
    assert_eq!(summary.bookmarks as usize, pb_data::MAX_BOOKMARKS);
    assert_eq!(summary.skipped, 5);
    assert_eq!(
        s.add_bookmark("https://one-more.test/", None),
        Err(Error::TooManyBookmarks)
    );
}

#[test]
fn imported_bookmarks_keep_their_dates_to_the_hour() {
    let (mut s, _) = store();
    let html = "<DT><A HREF=\"https://old.test/\" ADD_DATE=\"1600000123\">Old</A>\
                <DT><A HREF=\"https://future.test/\" ADD_DATE=\"99999999999\">F</A>\
                <DT><A HREF=\"https://undated.test/\">U</A>";
    s.import_bookmarks_html(html, None).unwrap();
    let all = s.bookmarks().unwrap();
    let date = |url: &str| all.iter().find(|b| b.url == url).unwrap().created_ms;
    assert_eq!(
        date("https://old.test/"),
        1_600_000_123_000 - 1_600_000_123_000 % HOUR
    );
    assert_eq!(date("https://future.test/"), START - START % HOUR);
    assert_eq!(date("https://undated.test/"), START - START % HOUR);
    // The order is the file's order, whatever the dates say.
    assert_eq!(all[2].url, "https://old.test/");
}

#[test]
fn every_imported_bookmark_is_suggested_when_the_index_is_warm() {
    let (mut s, _) = store();
    s.warm_up().unwrap();
    let html: String = (0..50)
        .map(|n| format!("<DT><A HREF=\"https://page{n}.imported.test/\">Imported {n}</A>\n"))
        .collect();
    assert_eq!(s.import_bookmarks_html(&html, None).unwrap().bookmarks, 50);
    let found = s.suggest("imported", 100).unwrap();
    assert_eq!(found.len(), 50);
    assert!(found.iter().all(|f| f.bookmarked));
}
