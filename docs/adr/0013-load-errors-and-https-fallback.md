# 0013. Load errors and the HTTPS-only fallback

- Status: Accepted
- Date: 2026-12-28

## Context

HTTPS-only is on by default: the core rewrites every `http` navigation to
`https` (`prepare_navigation`). The policy promised to "warn before any
HTTP fallback", but nothing told the UI that a load failed, so a site
without HTTPS showed a blank page with no way forward. More generally the
engines had no way to report a failed load: `LoadFinished` stood for both
success and failure, so failed pages could be saved to history and the UI
could not design its error states (UX rule 7).

## Decision

- **Failures are an event with a code.** `EngineEvent::LoadFailed { tab,
  error: LoadError }`. `LoadError` is a code (`Offline`, `HostNotFound`,
  `ConnectionFailed`, `TimedOut`, `InsecureConnection`, `HttpsUnavailable`,
  `Other`); the engine's message is never passed on, since it can name the
  host (security rule 2). The tab keeps `load_error` until the next load
  starts (a new navigation, retry, or the engine's `LoadStarted`).
- **Failed pages are not visits.** A tab with a load error queues no
  history visit or title update, even if the engine also sends
  `LoadFinished`.
- **The core decides what the error page offers** (UX rule 10):
  `Core::error_page(tab)` returns the error and a primary and optional
  secondary `ErrorAction` (`Retry`, `GoBack`, `CloseTab`,
  `ContinueOverHttp`). The shell only maps codes to localized words.
  - Ordinary failures: Retry first, Back if possible.
  - `InsecureConnection` (bad certificate, failed handshake): Back (or
    Close) first, Retry second. There is no way to ignore it.
  - `HttpsUnavailable`: Back (or Close) first; `ContinueOverHttp` second.
    The weaker choice is never the highlighted one (UX rule 5).
- **When HTTPS is "unavailable".** The core remembers, per tab, the URL it
  upgraded from `http`. If that same URL fails with `ConnectionFailed`,
  `TimedOut`, `InsecureConnection` or `Other` (failures plain HTTP might
  not share), the core reports `HttpsUnavailable` instead. `Offline` and
  `HostNotFound` stay as they are. A redirect (the URL changed), a
  successful load, Back or Forward forget the upgrade; an engine that
  also "finishes" a failed load keeps it, so Retry still falls back. A
  page typed as `https://` never offers HTTP. Engines that know better (an
  HTTPS-only mode) may report `HttpsUnavailable` themselves.
- **Every load is checked, not only navigations.** Typed `http://`
  addresses, navigations and new tabs are upgraded when the command is
  prepared. URLs the core stored earlier (a reopened closed tab, a woken
  discarded tab, a restored session, a page that redirected to `http`)
  are kept as they are until they load, and then upgraded and tracked the
  same way. So the engine is only ever asked for plain HTTP for a site the
  user allowed in that kind of tab, this session. A property test drives
  random sessions (address bar, redirects, close and reopen, memory
  pressure, private tabs, Burn) and checks every engine load.
- **An error belongs to the page that failed.** Back, Forward, a new load,
  or the engine showing another page (`UrlChanged` to a different valid
  URL) clear it, so "Continue over HTTP" can only ever downgrade the page
  that failed.
- **Plain HTTP is the user's choice, per site, per session.**
  `Core::continue_over_http(tab)` is called only from the user's tap. It
  allows the site (`site_host`, so `www.` is included) over plain HTTP and
  reloads the page over `http`. Other pages of the site then load over
  HTTP; other sites are still upgraded. The choice:
  - is kept only in memory, never written to disk or exported;
  - is separate for private and normal tabs, and private choices are
    forgotten when the private session ends;
  - is forgotten by Burn (also the exit burn, even when the engine
    refuses to clear its data) and when the app exits;
  - is bounded to `MAX_HTTP_SITES` (64) sites, oldest first.
- **Engine contract.** `load_url` loads the main page exactly as given,
  plain `http` included; the engine-wide `https_only` setting still
  applies to subresources and redirects. Adapters report a failed main
  page with `LoadFailed`.

## Consequences

- No new request and no new setting: the only way to weaken HTTPS-only is
  a tap on a page that already failed, and it lasts for the session.
- A site allowed over HTTP may still look broken if the engine refuses its
  plain-HTTP subresources under `https_only`. Shells measure this in the
  Phase 0 spikes; widening the exception to subresources would need a
  port method and an update to this ADR.
- `EngineEvent` and `Tab` gain a variant and a field (breaking for
  exhaustive matches and struct literals, pre-1.0).
- `dispatch` looks up the tab only for plain-HTTP URLs and checks loads
  with a 5-byte prefix test, so the navigation benchmark is unchanged
  (2.55 µs before and after, 100 tabs). `Tab` is one field larger, which
  made switching tabs slower through more cache misses in the tab scan;
  switching now scans the tabs once instead of twice, so it went from
  122 to 106 ns (100 tabs, budget 400 ns). Closing commands also drop
  tracked entries for closed tabs (entries x tabs, with entries rarely
  more than one).
- The core remembers the upgraded URL of a tab only until its load
  succeeds or the tab closes; nothing about a closed tab stays in memory.
