# 0022. Address bar rows and inline completion

- Status: Accepted
- Date: 2026-12-28

## Context

The address bar's drop-down mixes several sources:
- what Enter will do (load the address, or search);
- open tabs (`BrowserState::find_tabs`, ADR 0021);
- history and bookmarks (`DataStore::suggest`).

Each shell would otherwise merge and rank these itself. The two shells
would drift apart, and the logic would not be unit tested (UX rule 10).
Users also expect inline completion: typing `git` fills in `github.com/`.

## Decision

`Core::address_bar_rows(input, private, current, saved, limit)` returns
the rows and the completion. It does no I/O; the shell passes the store's
suggestions for the same input, which it already fetches off the UI
thread without waiting (`BrowserData::suggest`).

Rows, best first:
1. What Enter does: `Go` with the prepared address, or `Search` with the
   chosen engine's results URL. There is no row when there is nothing
   to load (empty input, or a refused scheme).
2. Up to `MAX_TAB_ROWS` (3) `SwitchToTab` rows for open tabs of the
   window's mode, never the current tab. They are distinct by address,
   and tabs whose host starts with the input come first.
3. Saved pages. A saved page that is open in a tab of the same mode
   becomes a `SwitchToTab` row instead, so the user does not open a
   second copy.

No address appears twice, with one exception: a typed address that is
already open keeps both its Enter row and its switch row. There are at
most `limit` rows. Only the first `MAX_SAVED_ROWS` (32) saved pages are
looked at.

Inline completion:
- It only completes a bare host prefix: ASCII, with no spaces, `/`, `:`,
  `?` or `#`.
- It completes from the open-tab and saved-page rows, in order, never
  from the Enter row. It is computed before `limit` cuts any rows.
- It keeps the port (`loc` gives `localhost:3000/`). It never completes
  an address with user info.
- When there is a completion, the Enter row loads the completed
  address, so Enter does what the field shows.
- `www.` is skipped unless the user typed it, or typed a prefix of it
  that matches nothing else.
- The typed characters keep the user's case. The shell shows the added
  part selected, and only while the user types forward.

Privacy:
- Private and normal tabs never mix, so a private window never offers or
  completes a normal tab, and the reverse.
- Whether to pass history to a private window is the shell's choice,
  made with the user's settings. Reading history writes nothing.
- `AddressRow`, `AddressRows` and the FFI types print no addresses or
  titles in `Debug`.

## Consequences

- Both shells show the same rows, tested once in the core.
- 10.8 µs per keystroke with 100 tabs and 8 saved suggestions (budget
  30 µs). Turning saved pages into switch rows compares each saved page
  with the open tabs. That is bounded by `limit` times the tab count,
  and costs little at these sizes.
- Remote search suggestions are not included: they would send each
  keystroke to the search engine, a new outgoing request that needs its
  own ADR and the user's opt-in.
