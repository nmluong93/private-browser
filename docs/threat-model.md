# Threat model

What the browser protects, from whom, and how. Last reviewed 2026-12-28,
after ADR 0010. Review it whenever an ADR adds a request, a store, a
port or a new kind of untrusted input; the security checklist
([`security-privacy.md`](security-privacy.md)) is how each PR is held to
it.

## What we protect

| Asset | Where it lives | Promise |
| --- | --- | --- |
| Browsing activity (which sites, when) | Engine, history store, session file | Not visible to trackers; not stored for private tabs; erased by Burn |
| History and bookmarks | `pb-data` SQLite file | URLs and titles unreadable without the key in the platform secure store (ADR 0006) |
| Site logins and cookies | Engine data store | Not shared with third parties; erased by Burn and clear on exit |
| Device identity | The device | Not linkable across sites or sessions by fingerprinting (ADR 0009) |
| Filter rules | Signed bundle, compiled rules | Only rules signed by our key are used; no downgrade (ADR 0007) |
| The user's choices | Settings file | Defaults are the most private option; weakening is explicit |

## Who we defend against

| Adversary | Can | Cannot (by design) |
| --- | --- | --- |
| Third-party trackers and ad networks | Run scripts and frames in pages, set cookies, read fingerprintable APIs | Load when blocked; read third-party cookies; link sites by device values |
| A first-party site | Run any script on its own pages, ask for any URL | Learn about other sites; recognize the visitor after Burn or in a new private session |
| A network observer (Wi-Fi, ISP) | See and change unencrypted traffic, see hostnames | Read or change pages (HTTPS-only), inject filter rules (signed bundles) |
| A malicious or hijacked filter-list server | Serve any bytes | Get them used: unsigned, wrongly signed, older or oversized bundles are refused |
| Someone with the unlocked device later | Open the app | Find private-tab activity, or anything erased by Burn |
| Someone with a copy of the app's files (backup, stolen disk) | Read the files | Read history or bookmarks without the secure-store key |
| Us (the project) | Ship code | Receive data the user did not send: no telemetry, no identifiers (`network-requests.md`) |

Out of scope: an attacker with code running on the unlocked device or OS,
a compromised engine (WebKit or Gecko) or OS secure store, and nation-state
traffic analysis. These are noted so no feature claims to cover them.

## Trust boundaries

1. **Page and network → engine.** Everything a page sends is hostile.
   The engine sandboxes pages; we only decide what loads.
2. **Engine → core (`EnginePort` events, per-request checks).** URLs,
   titles and counts from the engine are untrusted: bounded, parsed with
   strict types, never `unwrap`ped (ADR 0004).
3. **Shell → core (UniFFI).** The shell is our code but its inputs (address
   bar, settings imports, app version) are checked again in the core.
4. **Filter-list server → core.** Bytes are verified (Ed25519,
   `verify_strict`) before parsing (ADR 0007).
5. **Core → disk.** Only encrypted data, settings and the session file
   are written, and never anything from a private tab.

## Threats and mitigations

| # | Threat | Mitigation | Where | Status |
| --- | --- | --- | --- | --- |
| T1 | Tracker loads on a page | Network rules (per-request and WebKit), cosmetic hiding | `pb-shields` | Done |
| T2 | Cross-site tracking with cookies | Third-party cookies blocked, storage partitioned | Engine via `apply_privacy` | Core done, shells pending |
| T3 | Fingerprinting across sites or sessions | Per-site, per-session noise seeds; independent private key | `pb-privacy`, shell script | Core done, shells pending |
| T4 | Tracking parameters in links | Link cleaning before load: built-in list, plus the signed lists' `$removeparam` rules on every engine; shells clean followed links and redirects through `clean_link` (ADR 0017) | `pb-privacy`, `pb-shields`, `pb-api` | Core done, shells pending |
| T5 | Downgrade to HTTP, or a `javascript:`/`file:` URL | HTTPS-only upgrade; only `http(s)` reaches the engine; plain HTTP only after the user's tap on an error page, per site, in memory for the session, separate for private tabs, never highlighted; certificate errors cannot be ignored (ADR 0013) | `prepare_navigation`, `pb-api` | Done |
| T6 | Malicious filter list (rules that break or exfiltrate) | Signed bundles, size limits, anti-rollback floor; CSS selector filtering for per-request engines (WebKit compiles selectors itself) | `pb-shields` | Done |
| T7 | Private tab leaves a trace | No history queue, no session entry, no exceptions or reports from private tabs; separate fingerprint key | `pb-api`, `pb-state` | Core done, shells pending |
| T8 | Data at rest read from a backup | History and bookmark URLs and titles: XChaCha20-Poly1305 per field, blind index, key in secure store, WAL scrub. Session and settings files: sealed with a separate derived key (ADR 0010). Visit and bookmark times kept only to the hour, history expires after 90 days by default (ADR 0011). Visit counts and visit order sealed per row, no row id in history (ADR 0016). Bookmark times, order, folders and folder names sealed, random folder ids, no row id (ADR 0018). Still in clear: the hour of each page's last visit, and, until the daily compaction, the write order hinted by row placement and the log. An old sealed session or settings file can be put back and will open (no rollback protection); this restores the user's own earlier data only | `pb-data` | Partial |
| T9 | Burn leaves data behind, or a crash part way brings it back | Clear, close, clear again; `BurnIncomplete` tells the user; the shell then clears the history store and deletes the session file; a durable marker set before the burn and cleared after the shell's clean-up makes the next launch burn again instead of restoring tabs (ADR 0020) | `pb-api`, `pb-data`, shells | Core done, shells pending |
| T10 | Sensitive data in logs or crash reports | Error types carry codes; `Debug` hides URLs, hosts, seeds, keys | All crates | Done, checked in review |
| T11 | Malformed input crashes the core | Bounded parsing, no `unwrap` in library code, property tests | All crates | Done |
| T12 | The browser itself phones home | Every request listed and ADR'd; breakage reports need per-report consent | `network-requests.md` | Done |
| T13 | Supply-chain compromise of a dependency | Committed lockfile; every dependency pinned exactly; ADR per crypto/network/parser crate; `cargo deny` for advisories, licenses, sources and banned crates (ADR 0010) | Workspace, CI | Done |
| T14 | Memory-unsafe code in the core | `unsafe` forbidden; FFI only through UniFFI glue | Workspace lints | Done |
| T15 | A list or resource runs harmful script in pages | Scriptlets only from signed bundles; only function-style resources, called with JSON-quoted arguments; `trusted-*` scriptlets and permissioned resources dropped; names, sizes and counts bounded; page scripts over 1 MiB dropped; off where shields are off (ADR 0012) | `pb-shields`, shell injection | Core done, shells pending |
| T15a | A hiding rule harms the page it runs on | Lists are pinned or signed; rules are data for a fixed set of steps, never code; `:style()` cannot leave its braces or load anything; the root and body are never hidden or removed; rules per page, elements per step and time are bounded (ADR 0030) | `pb-shields`, `procedural.js` | Done |
| T15b | A page turns a tap, or an ad's close button, into a visit to another site | The extension reports taps before the page's scripts run; the core refuses new tabs that are neither the page's site nor the tapped link's, and any other site after a tap that closes something; the user can open it anyway. Page data is bounded and can only hide or refuse, never open (ADR 0034) | `pb-shields`, `taps.js`, `overlays.js` | Done |
| T16 | A list serves harmful content in place of a blocked request | Stand-ins only from signed bundles; only plain content types, no permissions or `trusted-*`; a rule can only name one; served only for requests that are blocked anyway; off where shields are off (ADR 0014) | `pb-shields` | Core done, shells pending |
| T17 | A page gets the camera, microphone, location or notifications without a real choice, or a grant outlives a private tab | The core decides per address-bar site, secure pages only; answers for a site the tab left are refused; "Not now" stops repeated prompts; private answers stay in memory and end with the private session; no notifications in private tabs; Burn forgets all (ADR 0015) | `pb-api`, `pb-privacy` | Core done, shells pending |
| T18 | An imported bookmark file adds harmful links or crashes the core | Own bounded reader, no parser dependency: 8 MB cap, nesting and counts bounded, only `http(s)` links without spaces or controls, titles cut and cleaned, proptests; one transaction (ADR 0018) | `pb-data` | Core done, shells pending |
| T19 | "Forget this site" leaves the site's traces | Engine clears the site's and its subdomains' data first (nothing changes if it fails); the core drops permissions, HTTP allowances, closed tabs and unsaved history for it; the store removes its history pages and scrubs the log; never a whole public suffix; not crash-safe after the engine step, so the shell retries the store step (ADR 0020) | `pb-api`, `pb-data`, shells | Core done, shells pending |
| T20 | A video download leaks who is watching, or a hostile manifest does harm | Loads only on the user's tap; the core checks every address and redirect: `http(s)` only, no step down from HTTPS, cookies only to the page's own site, only an origin as referrer; a private tab's file is not named after its page; manifests bounded (8 MB, 20,000 pieces, no DTD), property tests; Android reads the media in its own sandboxed process; DRM is refused (ADR 0031) | `pb-media`, `pb-api`, Android shell | Done on Android |
| T21 | A known phishing or malware page opens | A list inside the app, asked before every main page, redirect and frame; the warning's main button leaves; opening anyway lasts for the session and that host only. Misses sites newer than the list (ADR 0032) | `pb-shields`, `pb-api`, shells | Android done |
| T22 | A fixed hole in the engine or a library stays in the app | Weekly check that proposes the update; one permanent key, so it installs over the old app; the key is only where no build code runs (ADR 0033) | CI | Done; people install by hand |

## Open items

- Shell-side mitigations for T2, T3 and T7, with UI tests, when the shells
  start.
- External security review before the open beta (roadmap #36).
