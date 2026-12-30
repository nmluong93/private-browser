//! The address bar's drop-down (ADR 0022): Enter's row, switch-to-tab
//! rows, saved pages and the inline completion, merged in the core.

#![allow(clippy::unwrap_used)]

mod support;

use pb_api::{AddressRow, Command, EngineEvent, MAX_TAB_ROWS, Suggestion, TabId};
use pb_ports::fakes::FakeEngine;
use support::{Browser, EngineKind, caps};

fn browser() -> Browser {
    let kind = EngineKind::PerRequest;
    Browser::new(kind, FakeEngine::with_capabilities(caps(kind)))
}

fn open(b: &mut Browser, url: &str, title: &str, private: bool) -> TabId {
    let tab = b
        .core
        .dispatch(Command::OpenTab {
            url: Some(url.into()),
            private,
        })
        .unwrap()
        .active()
        .unwrap();
    b.core.handle_engine_event(EngineEvent::TitleChanged {
        tab,
        title: title.into(),
    });
    tab
}

fn saved(url: &str, bookmarked: bool) -> Suggestion {
    Suggestion {
        url: url.into(),
        title: Some("Saved".into()),
        bookmarked,
    }
}

fn kinds(rows: &[AddressRow]) -> Vec<String> {
    rows.iter().map(|r| format!("{r:?} {}", r.url())).collect()
}

#[test]
fn enter_comes_first_then_open_tabs_then_saved_pages() {
    let mut b = browser();
    let docs = open(&mut b, "https://docs.example/rust", "Rust docs", false);
    let current = open(&mut b, "https://news.example/", "News", false);
    let rows = b.core.address_bar_rows(
        "rust",
        false,
        Some(current),
        &[saved("https://book.example/rust", true)],
        10,
    );
    assert_eq!(
        kinds(&rows.rows),
        [
            "Search https://duckduckgo.com/?q=rust",
            "SwitchToTab https://docs.example/rust",
            "Page https://book.example/rust",
        ]
    );
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == docs));
    assert!(matches!(
        rows.rows[2],
        AddressRow::Page {
            bookmarked: true,
            ..
        }
    ));
}

#[test]
fn a_typed_address_goes_first_and_is_not_repeated() {
    let mut b = browser();
    let current = open(&mut b, "https://news.example/", "News", false);
    let rows = b.core.address_bar_rows(
        "shop.example",
        false,
        Some(current),
        &[
            saved("https://shop.example/", false),
            saved("https://shop.example/cart", false),
        ],
        10,
    );
    assert_eq!(
        kinds(&rows.rows),
        ["Go https://shop.example/", "Page https://shop.example/cart"]
    );
}

#[test]
fn a_saved_page_open_in_a_tab_becomes_a_switch_row_in_its_own_mode_only() {
    let mut b = browser();
    let normal = open(&mut b, "https://mail.example/inbox", "Inbox", false);
    let private = open(&mut b, "https://mail.example/inbox", "Inbox", true);
    let s = [saved("https://mail.example/inbox", false)];
    // The tab search finds the tab by title too, so the saved copy is
    // not shown again.
    let rows = b.core.address_bar_rows("inb", false, None, &s, 10);
    assert_eq!(rows.rows.len(), 2);
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == normal));
    let rows = b.core.address_bar_rows("inb", true, None, &s, 10);
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == private));
    // A saved page matched by the store but not by the tab search still
    // turns into a switch row.
    let rows = b
        .core
        .address_bar_rows("mail ex", false, Some(private), &s, 10);
    assert!(
        rows.rows
            .iter()
            .any(|r| matches!(r, AddressRow::SwitchToTab { tab, .. } if *tab == normal))
    );
}

#[test]
fn the_current_tab_is_never_offered() {
    let mut b = browser();
    let current = open(&mut b, "https://docs.example/", "Docs", false);
    let rows = b.core.address_bar_rows(
        "docs",
        false,
        Some(current),
        &[saved("https://docs.example/", false)],
        10,
    );
    assert!(
        rows.rows
            .iter()
            .all(|r| !matches!(r, AddressRow::SwitchToTab { .. }))
    );
    assert_eq!(rows.rows.last().unwrap().url(), "https://docs.example/");
}

#[test]
fn tab_rows_and_the_total_are_bounded() {
    let mut b = browser();
    for i in 0..6 {
        open(
            &mut b,
            &format!("https://t{i}.example/"),
            "Same topic",
            false,
        );
    }
    let s: Vec<_> = (0..20)
        .map(|i| saved(&format!("https://s{i}.example/"), false))
        .collect();
    let rows = b.core.address_bar_rows("topic", false, None, &s, 8);
    let tabs = rows
        .rows
        .iter()
        .filter(|r| matches!(r, AddressRow::SwitchToTab { .. }))
        .count();
    assert_eq!(tabs, MAX_TAB_ROWS);
    assert_eq!(rows.rows.len(), 8);
    assert!(
        b.core
            .address_bar_rows("topic", false, None, &s, 0)
            .rows
            .is_empty()
    );
}

#[test]
fn inline_completion_uses_open_and_saved_hosts() {
    let mut b = browser();
    open(&mut b, "https://www.github.com/nm", "Code", false);
    let rows = b.core.address_bar_rows("git", false, None, &[], 10);
    assert_eq!(rows.completion.as_deref(), Some("github.com/"));
    let rows = b.core.address_bar_rows(
        "wik",
        false,
        None,
        &[
            saved("https://en.wikipedia.org/", false),
            saved("https://wiki.example/", false),
        ],
        10,
    );
    assert_eq!(rows.completion.as_deref(), Some("wiki.example/"));
    let rows = b.core.address_bar_rows("git", true, None, &[], 10);
    assert_eq!(
        rows.completion, None,
        "a private window never completes from normal tabs"
    );
}

#[test]
fn rows_never_print_addresses() {
    let mut b = browser();
    open(&mut b, "https://secret.example/", "Secret", false);
    let rows = b.core.address_bar_rows("secret", false, None, &[], 10);
    let shown = format!("{rows:?}");
    assert!(!shown.contains("secret"), "{shown}");
}

#[test]
fn enter_loads_what_the_completion_shows() {
    let mut b = browser();
    open(&mut b, "https://github.com/nm", "Code", false);
    let rows = b.core.address_bar_rows("git", false, None, &[], 10);
    assert_eq!(rows.completion.as_deref(), Some("github.com/"));
    assert_eq!(kinds(&rows.rows)[0], "Go https://github.com/");
    // Completion survives a limit of one, and so does Enter's row.
    let rows = b.core.address_bar_rows("git", false, None, &[], 1);
    assert_eq!(rows.completion.as_deref(), Some("github.com/"));
    assert_eq!(kinds(&rows.rows), ["Go https://github.com/"]);
}

#[test]
fn a_typed_address_already_open_offers_a_switch_too() {
    let mut b = browser();
    let shop = open(&mut b, "https://shop.example/", "Shop", false);
    let current = open(&mut b, "https://news.example/", "News", false);
    let rows = b.core.address_bar_rows(
        "https://shop.example/",
        false,
        Some(current),
        &[saved("https://shop.example/", false)],
        10,
    );
    assert_eq!(rows.rows.len(), 2);
    assert_eq!(kinds(&rows.rows)[0], "Go https://shop.example/");
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == shop));
}

#[test]
fn copies_of_one_page_take_one_tab_row() {
    let mut b = browser();
    for _ in 0..3 {
        open(&mut b, "https://same.example/", "Topic", false);
    }
    open(&mut b, "https://other.example/", "Topic", false);
    open(&mut b, "https://third.example/", "Topic", false);
    let rows = b.core.address_bar_rows("topic", false, None, &[], 10);
    let urls: Vec<_> = rows.rows.iter().skip(1).map(AddressRow::url).collect();
    assert_eq!(
        urls,
        [
            "https://same.example/",
            "https://other.example/",
            "https://third.example/"
        ]
    );
}

#[test]
fn tabs_on_a_matching_host_come_first() {
    let mut b = browser();
    for i in 0..3 {
        open(
            &mut b,
            &format!("https://blog{i}.example/git-tips"),
            "Git tips",
            false,
        );
    }
    let gh = open(&mut b, "https://github.com/", "Code", false);
    let rows = b.core.address_bar_rows("git", false, None, &[], 10);
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == gh));
    assert_eq!(rows.completion.as_deref(), Some("github.com/"));
}

#[test]
fn nothing_to_load_means_no_enter_row() {
    let mut b = browser();
    open(&mut b, "https://a.example/", "A", false);
    assert!(
        b.core
            .address_bar_rows("", false, None, &[], 10)
            .rows
            .is_empty()
    );
    let rows = b
        .core
        .address_bar_rows("javascript:alert(1)", false, None, &[], 10);
    assert!(rows.rows.is_empty() && rows.completion.is_none());
}

#[test]
fn long_or_non_ascii_input_is_safe() {
    let mut b = browser();
    open(&mut b, "https://bücher.example/", "Bücher", false);
    let rows = b.core.address_bar_rows("bü", false, None, &[], 10);
    assert_eq!(rows.completion, None);
    assert!(
        rows.rows
            .iter()
            .any(|r| matches!(r, AddressRow::SwitchToTab { .. }))
    );
    let long = "a".repeat(10_000);
    let rows = b.core.address_bar_rows(&long, false, None, &[], 10);
    assert_eq!(rows.completion, None);
    assert!(rows.rows.len() <= 1);
}

#[test]
fn regression_non_ascii_input_longer_than_four_bytes_does_not_panic() {
    let mut b = browser();
    let t = open(&mut b, "https://jp.example/", "日本語", false);
    let rows = b.core.address_bar_rows("日本", false, None, &[], 10);
    assert!(matches!(rows.rows[1], AddressRow::SwitchToTab { tab, .. } if tab == t));
    assert_eq!(rows.completion, None);
}

#[test]
fn a_refused_completion_leaves_enter_with_what_was_typed() {
    let mut b = browser();
    open(&mut b, "https://github.com/", "GitHub", false);
    let rows = b
        .core
        .address_bar_rows_as_typed("git", false, None, &[], 10);
    assert_eq!(rows.completion, None);
    assert!(matches!(rows.rows[0], AddressRow::Search { .. }));
    assert_eq!(rows.rows[1].url(), "https://github.com/");
}

#[test]
fn recent_pages_skip_the_current_one_and_never_show_in_private() {
    let mut b = browser();
    let tab = open(&mut b, "https://here.example/", "Here", false);
    let history = [
        saved("https://here.example/", false),
        saved("https://a.example/", false),
        saved("https://b.example/", false),
        saved("https://c.example/", false),
    ];
    let rows = b.core.address_bar_recent(false, Some(tab), &history, 2);
    let urls: Vec<_> = rows.iter().map(AddressRow::url).collect();
    assert_eq!(urls, ["https://a.example/", "https://b.example/"]);
    assert!(
        b.core
            .address_bar_recent(true, None, &history, 6)
            .is_empty()
    );
}
