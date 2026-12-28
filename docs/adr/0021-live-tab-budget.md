# 0021. Live-tab budget, recent tabs and tab search

- Status: Accepted
- Date: 2026-12-28

## Context

Each engine view (a `WKWebView` or a GeckoView session) holds its page,
scripts and caches, often tens of megabytes. People keep many tabs open
but use a few. Until now a background tab was discarded only on the OS
memory-pressure signal (`DiscardBackgroundTabs`). By then the OS may
already have killed the app or its web content process, and every tab
reloads at once.

The performance rules require bounded memory that does not grow with
browsing time (rule 5). The UX rules require that UI decisions, such as
which tab gets focus, live in the core and are tested (rule 10).

## Decision

### Live-tab budget

The core keeps at most `live_tab_limit` normal tabs live, the active tab
included. The default is `DEFAULT_LIVE_TABS` (8).
- When a command makes a tab live (open, wake, duplicate, reopen,
  restore), the least recently used background tabs over the budget are
  discarded. They keep their address and title and reload when used,
  like a tab discarded under memory pressure.
- Private tabs are never counted or discarded: a discarded private tab
  would lose its page for good, since nothing private is saved.
- A background tab that is still loading is spared until its load ends
  (a load cut short loses its page and its history visit). When a load
  ends, the budget is applied again.
- A sleeping background tab that the user loads (navigate or reload
  without switching to it) is woken, counts as used just now (second
  only to the active tab), and is never put back to sleep by the same
  command.
- The discard runs after the command's own effects and is best effort,
  like the other bulk closes. A tab the engine fails to close is still
  marked discarded, so the command never fails because of the budget.
- `Core::set_live_tab_limit` changes the budget and applies it at once.
  `0` turns it off. Shells may lower it on devices with little memory;
  that is a device fact passed as a number, not a platform check.

### Recent tabs

The core records which tabs were most recently active, in memory only.
- `Core::recent_tabs(limit)` returns open tabs, most recent first, for
  "switch to the previous tab" and a recent-first switcher.
- Closed tabs leave the list, and Burn clears it.
- The list lives in `pb-api`, not in `BrowserState`, so the per-frame
  snapshot stays the same size and a tab switch copies nothing.

### Tab search

`BrowserState::find_tabs(query, private, limit)` finds open tabs whose
title or address contains the query, ignoring case.
- It serves the tab switcher's search field and the address bar's
  "switch to tab" rows.
- Passing the window's mode keeps private and normal tabs apart, so a
  private window never suggests normal tabs and the reverse.
- ASCII queries allocate nothing per tab. Queries over
  `MAX_TAB_QUERY_BYTES` match nothing.

## Consequences

- Memory for normal tabs stays bounded by the budget, not by the number
  of open tabs. Private tabs are the exception: they are not counted,
  and memory pressure does not discard them either, so up to `MAX_TABS`
  private views can be live. Closing private tabs is the user's lever.
- A background tab may still be doing something the user relies on:
  playing audio, uploading, or holding typed form input. The core cannot
  see this yet. Before the shells ship, engines must report it (a new
  `EngineEvent`, decided in the shells' engine ADR) and the budget must
  spare such tabs, like loading tabs.
- Switching to a sleeping tab reloads it and loses its back/forward
  history and scroll position. This is the same trade-off as the
  memory-pressure discard. Engines that can keep a serialized session
  state may restore more in a shell later; the core's contract does not
  change.
- Waking a tab and finishing its load costs one sort over the open tabs
  (3.9 µs with 100 tabs). Searching 100 tabs costs 7.2 µs, or 26 µs for
  non-ASCII input. All are in `tools/perf/budgets.toml`.
- Search matches addresses as stored (punycode hosts, percent-encoded
  paths), so non-ASCII input finds a tab by its title only.
- New public API in `pb-api` and `pb-ffi`: additive, no breaking change.
