# 0028. Request desktop site

- Status: Accepted
- Date: 2026-12-28

## Context

Some sites hide features from their mobile pages. Every mobile browser
offers "Request desktop site" per tab. Both engines support it publicly:
WebKit through `WKWebpagePreferences.preferredContentMode`, GeckoView
through the session's user-agent and viewport modes.

## Decision

- `EnginePort::set_desktop_mode(tab, desktop)` asks for desktop pages
  (or the platform default) for loads from then on; a new view starts
  in the default mode. Conformance and `FakeEngine` cover it.
- `Tab::desktop_mode` and `Command::SetDesktopMode { tab, desktop }`.
  Switching tells the engine, then reloads the page (`Effect::Reload`)
  so the user sees the change; a blank tab switches without a reload.
  A tab without a view only remembers the choice.
  If the reload fails, the command fails and the core switches the
  engine back, so the engine and the state agree (the same holds for
  mute).
- The mode stays across pages in the tab. A duplicate keeps it. When a
  desktop-mode tab gets a new view (woken after a discard, duplicated),
  the core sets the mode right after the view opens and before the page
  loads, together with mute (ADR 0027). Closed, reopened and restored
  tabs come back in the default mode.
- The choice is per tab, not per site: remembering sites would be one
  more list of visited sites to protect.

## Privacy

A desktop user agent is the engine's own desktop string, which is as
common as the mobile one; the core adds nothing to it. The flag is memory
only and not in the session file.

## Performance

A flag check per new view; no new allocation unless a tab uses it.

## Consequences

Breaking for adapters (new `EnginePort` method) and for exhaustive
matches on `Command` and `Effect`.
