# 0027. Sound in tabs

- Status: Accepted
- Date: 2026-12-28

## Context

People need to see which tab is making noise and silence it without
finding the page's own controls. Both engines report media playback and
can mute a view. Two existing behaviours were also unkind to sound: the
live-tab budget (ADR 0021) and memory pressure could discard a
background tab that was playing music.

## Decision

- `EngineEvent::AudioChanged { tab, playing }` reports sound starting
  and stopping. `EnginePort::set_muted(tab, muted)` mutes a view; the
  choice stays for later pages in that view, a new view starts unmuted,
  and an engine that cannot mute returns `Unsupported`. Conformance and
  `FakeEngine` cover it.
- `Tab::playing_audio` (from the engine) and `Tab::muted` (the user's
  choice). `Command::SetTabMuted { tab, muted }` produces
  `Effect::SetMuted`; a tab without a view only remembers the choice.
- Muting stays across pages in the tab. When a muted tab gets a new view
  (woken, restored), the core mutes it again. Discarding ends
  `playing_audio` but keeps `muted`.
- Tabs playing sound are spared by `DiscardBackgroundTabs` and by the
  live-tab budget. The OS may still end the app under real memory
  pressure; this only stops the browser from cutting the music itself.

## Privacy

Whether a tab plays sound is not stored or logged; both flags are memory
only and not in the session file.

## Performance

One flag check per tab in the discard paths; no new allocation.

## Consequences

Breaking for adapters (new `EnginePort` method) and for exhaustive
matches on `Command`, `Effect` and `EngineEvent`.
