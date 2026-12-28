# 0027. Sound in tabs

- Status: Accepted
- Date: 2026-12-28

## Context

People need to see which tab is making noise and silence it without
finding the page's own controls. GeckoView reports media sessions and can
mute them; WebKit has no public per-view mute or audibility API. Two existing behaviours were also unkind to sound: the
live-tab budget (ADR 0021) and memory pressure could discard a
background tab that was playing music.

## Decision

- A new capability, `EngineCapabilities::tab_audio`, says the engine
  reports sound per tab and can mute. Without it the core refuses
  `SetTabMuted { muted: true }` with `Unsupported` (so no tab ever shows
  muted while it plays), and shells hide the mute control.
- `EngineEvent::AudioChanged { tab, playing }` reports sound starting
  and stopping. `EnginePort::set_muted(tab, muted)` mutes a view; the
  choice stays for later pages in that view, a new view starts unmuted,
  and an engine that cannot mute returns `Unsupported`. Conformance and
  `FakeEngine` cover it.
- `Tab::playing_audio` (from the engine) and `Tab::muted` (the user's
  choice). `Command::SetTabMuted { tab, muted }` produces
  `Effect::SetMuted`; a tab without a view only remembers the choice.
- Muting stays across pages in the tab. When a muted tab gets a new view
  (woken after a discard), the core mutes it right after the view opens
  and before the page loads, so autoplay stays silent. Discarding ends
  `playing_audio` but keeps `muted`. Closed, reopened and restored tabs
  come back unmuted: the choice is not part of the closed-tab list or
  the session file.
- Up to `MAX_AUDIBLE_SPARED` (4) tabs playing sound the user can hear
  (`Tab::audible`: playing and not muted) are spared by
  `DiscardBackgroundTabs` and by the live-tab budget, so pages cannot
  keep every tab alive by reporting sound. The active tab never uses a
  slot. The budget spares the most recently used audible tabs; memory
  pressure, which has no recency, spares the first ones in tab order. The OS may still end the app under real memory
  pressure; this only stops the browser from cutting the music itself.

## Privacy

Whether a tab plays sound is not stored or logged; both flags are memory
only and not in the session file.

## Performance

One flag check per tab in the discard paths; no new allocation.

## Consequences

Breaking for adapters (new `EnginePort` method) and for exhaustive
matches on `Command`, `Effect` and `EngineEvent`.
