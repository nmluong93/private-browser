# 0025. Find in page

- Status: Accepted
- Date: 2026-12-28

## Context

Users search for text in the page they are reading. Both engines can
highlight matches and count them (`WKWebView.find(_:configuration:)` and
the find interaction on WebKit, `SessionFinder` on GeckoView). The rule
"logic lives in the core" means the search itself, its query and the
match counts belong in the core's state, so the find bar is drawn from
the snapshot like everything else.

## Decision

- `EnginePort` gains `find(tab, &FindRequest)`, with `FindRequest`
  `Start(query)`, `Next`, `Previous` and `Stop`. Next, previous and stop
  with no active search are no-ops; an unknown tab is `UnknownTab`. The
  conformance suite and `FakeEngine` cover it. Adapters report matches
  with the new `EngineEvent::FindResult { tab, current, total }`.
- `Tab::find: Option<FindInPage { query, current, total }>` holds the
  search. New commands `FindInPage { tab, query }`, `FindNext`,
  `FindPrevious` and `StopFinding` produce `Effect::Find`.
  - An empty query stops the search. A query is cut to
    `MAX_FIND_QUERY_CHARS` (256) characters, on a character boundary.
  - The same query again does nothing, so typing that changes nothing
    does not restart the search. Shells send `FindNext` for Enter (and
    `FindPrevious` for Shift-Enter), not the query again.
  - Next and previous do nothing unless a search is active. Stop always
    reaches a live tab: a load ends the search in the core, but a load
    that never replaced the page (stopped, a download) leaves its
    highlights, and only the engine can clear them.
- The engine's numbers are untrusted: a `FindResult` is applied only
  while a search is active, and `current` is clamped to `total`.
- A load (`Navigate`, `Reload`, `LoadStarted`) or discarding the tab ends the search; a
  late result for the old page is ignored. A discarded tab has no page,
  so a search there does nothing.

## Privacy

The query is what the user typed. It is kept in memory only: it is not
in the session file, history, logs or `Debug` output (`FindInPage`,
`Command`, `Effect`, `FindRequest`, `FindInfo` and `FindRequestInfo`
print counts or step names only). Adapters must not log it. No network
request is made.

## Performance

Each step is O(1) on one tab plus one bounded string copy for a new
query. Unchanged results do not copy the tab or produce a new snapshot.

## Consequences

Breaking for adapters (new `EnginePort` method) and for exhaustive
matches on `Command`, `Effect` and `EngineEvent`.
