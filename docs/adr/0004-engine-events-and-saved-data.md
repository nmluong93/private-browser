# 0004. Engine events, address-bar input and saved data

- Status: Accepted
- Date: 2026-12-21

## Context

The core now takes three new kinds of untrusted input:

1. **Engine events** (`EngineEvent`): URLs and titles reported by the
   engine come from web pages and can be crafted to spoof the address bar
   or hide text (control and bidi-override characters, huge strings).
2. **Address-bar input**: anything the user types or pastes, including
   `javascript:` and `data:` URLs.
3. **Saved data**: the settings export and the session file are read back
   from disk or a user-picked file and may be corrupt or hostile.

Each needs strict parsing with bounded sizes (security rule 5), and saved
data must never include private tabs (rule 4).

## Decision

- **Events** go through `BrowserState::apply_event`. Titles are cleaned by
  `pb_state::sanitize_title` (control and bidi characters removed,
  whitespace collapsed, at most 256 characters). URLs are checked by
  `pb_privacy::validate_page_url` (http(s) only, at most 64 KiB). A URL
  that fails the check clears the tab's address instead of leaving the old
  one on screen, so a page cannot keep a misleading address shown.
  `EngineEvent`'s `Debug` prints ids only.
- **Address bar**: `pb_privacy::interpret_input` (input at most 8 KiB)
  prepares `http(s)` URLs like any navigation, turns bare hosts into
  `https://` URLs, rejects script and local schemes, and searches anything
  else with a non-profiling `SearchEngine` (DuckDuckGo by default; ADR 0035
  adds Google as a choice).
- **Saved data** is versioned JSON parsed with `serde_json`, which the
  workspace already uses (ADR 0003); no new crate. Each format has a size
  limit (settings 256 KiB, session 8 MiB), every field is type checked,
  unknown versions are rejected, and missing settings take their most
  private default. Session entries with an unusable URL are skipped; titles
  are re-sanitized. Errors carry a `DataError` code, never data.
- **Sessions** hold normal tabs only. Restored tabs are placeholders
  (`Tab::discarded`); only the focused tab gets an engine view and loads,
  so startup cost does not grow with the number of saved tabs.
- **Per-site shields** are a bounded, sorted host set
  (`pb_shields::SiteExceptions`, at most 1,000 sites). Per-request engines
  check it in `SharedMatcher` with no allocation; WebKit gets one final
  `ignore-previous-rules` rule with `if-domain`, for which compiled lists
  keep one rule slot free.

## Consequences

- Shells forward engine callbacks as `EngineEvent`s and never show engine
  data the core did not pass back in a snapshot.
- Declarative engines recompile their rule list when site exceptions
  change; the core keeps the last compiled payload so that it can add
  exceptions without recompiling filter lists. This holds one copy of the
  compiled rules in memory.
- The settings and session formats are now a compatibility surface:
  changing them needs a new `version` and a migration in the reader.
