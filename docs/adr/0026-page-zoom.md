# 0026. Page zoom per site

- Status: Accepted
- Date: 2026-12-28

## Context

People zoom pages they find hard to read, and expect a site to stay
zoomed the next time they open it (Safari, Firefox and Chrome all
remember zoom per site). Both engines can zoom a view's pages
(`WKWebView.pageZoom` on WebKit; the session's page zoom on GeckoView,
where the engine version has one). The rule "logic lives in the core"
puts the choice of zoom, its steps and which tabs follow it in the core.

## Decision

- `EnginePort` gains `set_zoom(tab, percent)`. The zoom stays for later
  pages in that view until set again; a new view starts at 100%. An
  engine that cannot zoom pages returns `Unsupported`. The conformance
  suite accepts either; `FakeEngine` records it, and
  `FakeEngine::without_page_zoom` simulates an engine without it.
- `pb-privacy` gains `SiteZoom` (a bounded map, at most
  `MAX_ZOOM_SITES` = 1024 sites, keyed by `site_host`), the steps
  `ZOOM_LEVELS` (50% to 300%), `DEFAULT_ZOOM` (100) and `zoom_in` and
  `zoom_out`. Sites at 100% are not stored.
- `Core::zoom_in`, `zoom_out` and `reset_zoom(tab)` change the zoom of the
  site the tab shows, and every live tab of the same kind (normal or
  private) on that site follows. `page_zoom(tab)`, `zoomed_sites()` and
  `forget_site_zoom(site)` serve the zoom menu and the site settings
  screen.
- The core sets the right zoom on a view when the tab moves to another
  site (a load the core starts, or the engine's `UrlChanged`), when
  "Forget this site" removes a zoom, and when a view is created (new, woken, reopened
  or restored tab). It remembers the zoom it last set on each view (only
  views not at 100%), so a move between two unzoomed sites calls nothing.
- If the engine refuses the zoom for the tab the user zoomed, the change
  is undone and the error returned, so the menu never shows a zoom the
  page does not have. Other tabs are best effort and catch up on their
  next page.

## Privacy

A list of zoomed sites is a list of visited sites.
- Zoom from normal tabs is saved in the settings file (`"site_zoom"`:
  `{"site": percent}`), like remembered permissions. Older files import
  with none. Imported values are untrusted: each site and level is
  checked and the count is bounded.
- Zoom from private tabs is kept apart, in memory only, and forgotten
  when the last private tab closes.
- Burn and "Forget this site" forget it (the forget plan asks the shell
  to save the settings again). Site names never reach `Debug` output.

## Performance

Unzoomed browsing pays one map-emptiness check per URL change and no
URL parse. With zoomed sites, a URL change does one site lookup; the
`url_changed_zoomed_site_100_tabs` benchmark measures it (about 0.9 µs,
budget 3 µs). The view map holds only zoomed views and is pruned when
tabs close.

## Consequences

Breaking for adapters (new `EnginePort` method) and for code that builds
`Settings` field by field (new `site_zoom` field).
