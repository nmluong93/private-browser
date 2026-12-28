# 0016. Sealed visit counts and visit order

- Status: Accepted
- Date: 2026-12-28

## Context

History URLs and titles are encrypted per field (ADR 0006), and visit
times are kept only to the hour (ADR 0011). The threat model (T8) still
listed three things in the clear in the history file:

- **visit counts**, which show how often a page was opened, even though
  the page itself is encrypted;
- the **visit counter** (`seq`), which shows the exact order of last
  visits, within an hour too;
- the **row id**, which shows the order in which pages were first
  visited.

Someone with a backup of the file could learn a browsing pattern ("this
page, opened 300 times, right before that one") without the key.

## Decision

- **Schema 3.** The history table has no row id (`WITHOUT ROWID`, keyed
  by the keyed URL hash), so no stored value carries first-visit order. Visit count
  and visit order move into one sealed `meta` column: 12 bytes (count,
  place) under XChaCha20-Poly1305, with the column tag and the row's key
  as associated data, so a value cannot be moved to another row. Every
  `meta` has the same size, whatever the count. Only the hour of the last
  visit stays in the clear, for expiry and "clear recent history" in SQL.
- **The order lives in memory.** `VisitOrder` (a sorted set plus a hash
  map, bounded by `MAX_HISTORY`, about 2 MB when full) is read from the
  file once per store, by `warm_up` or the first write, on the store's
  background thread. Listing history and evicting the oldest page use it;
  deletes keep it in step. Before it is read, `history()` reads the order
  just for that call.
- **Upgrade.** A version 1 or 2 file is rebuilt into the new table in one
  transaction (the sealing needs the key, so the key now loads before the
  migration), then the existing pending-scrub step vacuums the file and
  truncates the log, so the clear counts and order are gone from free
  pages too. An interrupted cleanup runs again on the next open.
- Rows whose `meta` does not open (tampered with or damaged) are not
  shown, sort oldest, and are evicted first.
- **Physical layout (residual).** SQLite places a new or grown row's cell
  inside its page in write order, and the write-ahead log keeps frames
  in commit order until a checkpoint. So a copy of the file can still
  hint at which rows were written recently, and in which order, even
  though no value says so. `DataStore::compact` (VACUUM, then a log
  truncate) rewrites the file in key order and removes that trace.
  Shells run it once a day on the store's background queue, whatever
  the retention setting: at launch when a day has passed, and from the
  platform's daily background-task scheduler while the app stays open
  (batched, per the battery rule). The trace covers the writes since the
  last compaction, normally under a day of browsing.
  The upgrade compacts too. Hiding placement fully would need a
  different storage engine, which is out of scope.

## Alternatives considered

- **Bucket the counts** (1, 2–4, 5–19, 20+). That still says "visited
  often", loses ranking for suggestions, and leaves the order.
- **Seal only the count.** The order and the row id would still show the
  sequence of pages.
- **Order in SQL on a keyed or noisy value.** Any value that sorts in SQL
  shows the order to whoever reads the file.

## Consequences

- Recording a visit with full history got faster (229 µs to 29 µs,
  `record_one_visit_full_history`), because eviction no longer scans an
  index for every write. A new page with full history takes 27 µs.
- Listing the first 50 pages takes 280 µs instead of 143 µs (each row is
  read by key, and one more value is opened). This is the history screen,
  on a background thread, far below the 100 ms feedback limit. Before
  `warm_up` (which shells already call after launch for suggestions),
  each `history()` call reads the whole order: about 26 ms with full
  history. `warm_up` itself reads the order once, about the same.
- `compact` rewrites the whole file (tens of MB at most), so it runs at
  most once a day, in the background.
- About 2 MB more memory when history is full and the store is warm.
- Bookmarks keep their clear creation hour and row id: bookmarks are an
  explicit list the user made, and their order is shown to them anyway.
  The threat model keeps this as an open item.
