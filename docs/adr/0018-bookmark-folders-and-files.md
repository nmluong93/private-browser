# 0018. Bookmark folders, bookmark files, and sealed bookmark order

- Status: Accepted
- Date: 2026-12-28

## Context

Bookmarks were one flat list. Each row kept its creation time (to the
hour) and a row id in the clear, so a copy of the file showed the order in
which pages were bookmarked. This was the last open item of threat model
T8 (ADR 0016). Users also expect three things every browser has:
- folders;
- editing a bookmark's address and title;
- moving their bookmarks in from another browser and out again.

Other browsers exchange bookmarks in the Netscape bookmark file format.
This is HTML-like text, so reading it means parsing untrusted input.

## Decision

- **Sealed metadata (schema version 4).**
  - Bookmark rows have no row id and are keyed by `url_key`.
  - A bookmark's `meta` holds three values: when it was added (to the
    hour), its place in the bookmark order, and its folder. `meta` is
    sealed with the store key and bound to the row (context `bm` plus the
    key).
  - Folders live in `bookmark_folders`, keyed by a random 64-bit id. The
    name is sealed (`fn`). The parent and creation place are sealed in
    `meta` (`fm`).
  - The file no longer holds any of these in the clear: bookmark times,
    bookmark order, folder names, or the folder tree.
  - The upgrade from version 3 keeps the old order (by time, then row id)
    and puts every bookmark at the top level. It then rebuilds the file
    like earlier upgrades, so no old values are left behind.
- **Tree in memory.** The store opens every `meta` once and keeps the
  tree in memory (`Marks`), as it does for the visit order.
  - Each folder holds its bookmarks in a sorted set.
  - A folder page decrypts only that page, about 270 µs for 50 bookmarks
    with 10,000 stored.
  - The tree takes under 2 MB at the limits.
- **Limits.**
  - At most 1,000 folders, nested at most 8 deep.
  - Names are limited to 1 KB, like titles.
  - A folder cannot move inside itself.
  - A tampered `meta` can create a missing parent or a loop. Such a folder
    is read as a top-level folder, and its bookmarks stay listed.
- **Forgiving edits.**
  - Removing a folder moves its bookmarks and subfolders up one level, so
    nothing is lost and shells need no confirmation (UX rule 6).
  - Editing a bookmark keeps its folder, time and place.
  - An edit that would duplicate another bookmark is refused with
    `AlreadyBookmarked`.
- **Our own bounded reader, no new dependency.**
  - `bookmark_html::parse` is not an HTML parser. It scans only for
    `<DL>`, `</DL>`, `<H3>` and `<A HREF>`, plus the few entities bookmark
    files use.
  - Files over 32 MB are refused. Real exports stay far below this; a
    store filled with 4 KB URLs exports to more and imports in parts.
  - Each byte is read a bounded number of times: comments are skipped, a
    quote opens a value only after `=`, and an unclosed quote ends at the
    next `>`, so a stray apostrophe cannot hide the rest of the file.
  - Nesting tracking is capped at 64 levels.
  - Folders deeper than the depth limit merge into their parent.
  - Entry counts stop at the store limits.
  - URLs must be `http(s)`, with no spaces or control characters, and at
    most 4 KB. This means a file cannot add a `javascript:`, `data:` or
    `file:` bookmark.
  - Titles are trimmed, have control characters removed, and are cut at
    a character boundary.
  - Proptests feed it random text and tag soup.
  - Imports run in one transaction and skip pages already bookmarked.
  - `ADD_DATE` is kept, rounded down to the hour and never later than
    the import, so moving between browsers keeps dates. The order is the
    file's order.
- **Only web addresses.** `add_bookmark`, `add_bookmark_in` and
  `update_bookmark` refuse anything but an `http(s)` address without
  spaces or control characters (`NotWebUrl`), the same rule as import, so
  every stored bookmark is safe to hand to navigation and survives an
  export and import.
- **Export** writes the same format, with every value escaped.
  - The file holds URLs and titles in the clear, because that is its
    purpose.
  - Shells write it only to a place the user picks, and never on their
    own.

## Alternatives considered

- **An HTML parser crate (`html5ever`, `scraper`).** These are large, and
  we only need four tags, so they would add binary size and attack surface
  for nothing.
- **A clear `folder` column.** This is simpler and allows indexed SQL
  queries, but the folder tree shows how a user organises their life.
  The sealed tree costs one pass at load, which is the cost already paid
  for history.
- **Deleting a folder's contents with it.** This is destructive and would
  need a confirmation or an undo stack. Moving the contents up needs
  neither.
- **Sequential folder ids.** These would leak folder creation order, so
  random ids are used instead.

## Consequences

- Threat model T8 has no open item left for bookmarks.
- `DataStore::bookmarks` takes `&mut self` (it loads the tree), and
  `Bookmark` gained `folder` (breaking, pre-1.0).
- The first bookmark call after launch opens every bookmark's `meta`, so
  shells call `warm_up` in the background as before.
- Benchmarks:
  - importing 10,000 bookmarks in 100 folders takes about 105 ms;
  - exporting them takes about 61 ms;
  - a star tap (add and remove) takes about 15 µs.
