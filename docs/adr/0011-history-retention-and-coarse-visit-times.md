# 0011. History retention, clearing recent history and coarse visit times

- Status: Accepted
- Date: 2026-12-28

## Context

History URLs and titles are encrypted (ADR 0006), but the database still
held each page's exact last visit time in clear. Anyone who reads a backup
learns when, to the millisecond, the user was browsing (threat model T8).
History was also kept until the 10,000-page limit pushed pages out, which
can be years for a light user. And users could only clear one page or all
history, not "the last hour".

## Decision

- **Visit times are stored to the hour.** `last_visit` is rounded down to
  the hour when written. Order inside an hour comes from a visit counter
  (`seq`), which says which page came after which, but not when. The
  history list and eviction now order by `seq`. Suggestions rank recency in
  days, so they are unchanged.
- **Bookmark times too.** `bookmarks.created` is rounded the same way; the
  list keeps its order through the row id.
- **Schema version 2.** A version 1 database is upgraded in place, in one
  transaction: visits are numbered in their old order, then every time is
  rounded. `secure_delete` and a log checkpoint are not enough here:
  rewriting a row can leave its old bytes in the file's slack space. So the
  same transaction creates a `pending_scrub` marker table, and the store
  then runs `VACUUM`, truncates the write-ahead log and drops the marker.
  If the app dies before that, the marker is still there and the next open
  runs the cleanup again. A file-backed regression test scans the database
  and log bytes for the old times.
- **Clear recent history.** `DataStore::clear_history_range` takes the last
  hour, day, week, four weeks or everything. Because times are rounded, it
  may remove up to an hour more than asked, never less. A page visited both
  before and inside the range is removed with all its visits; the store
  keeps only the last visit, so it cannot remove part of a page's history.
- **Clearing always scrubs the log.** Even when a clear finds nothing to
  remove, so a retry after a failed scrub still scrubs.
- **Shortening retention is confirmed.** It deletes history for good on the
  next expiry, so `PrivacyPolicy::shortens_history_retention` tells shells
  to confirm first (UX rule 6), for the settings screen and for imports.
- **History retention.** `PrivacyPolicy::history_retention` picks 1 day,
  7 days, 30 days, 90 days, a year or forever. `DataStore::expire_history`
  removes pages older than that. It keeps a page up to an hour longer,
  never shorter. The shell runs it on the store's background queue after
  launch (`LaunchPlan::expire_history_older_than_ms`), and again when the
  user shortens the setting (`Core::history_max_age_ms`). There is no
  timer (performance rule 9): a browser left open for weeks expires on its
  next launch.
- **Default: 90 days.** The most private choice would keep no history,
  which is what private tabs and clear-on-exit already give. A 90-day
  default is still more private than before, when history had no time
  limit. It keeps enough history for address-bar suggestions to be useful.
  Like `clear_on_exit` (ADR 0008), this is a documented exception to "the
  most private default". Choosing a longer retention counts as weaker in
  `PrivacyPolicy::is_weaker_than`, so an imported file that keeps history
  longer asks the user first.

## Consequences

- An existing install that updates gets the 90-day default and, on its
  first launch, loses history older than that without a prompt. This is
  intended while the browser has not shipped (no installs exist). Before a
  release that changes the default for existing users, shells must confirm
  first, as they do when the user shortens the setting.

- The history screen can show the hour of a visit, not the minute.
- Visit counts stay in clear. They show how often an unknown page was
  visited, not which page; encrypting them would need a decrypt per row to
  rank suggestions, which the in-memory index already avoids. This is
  noted as a remaining part of T8.
- `LaunchPlan`, `PolicyInfo` and `LaunchInfo` gain a field (pre-1.0 API
  change, see `core/api/CHANGELOG.md`).
