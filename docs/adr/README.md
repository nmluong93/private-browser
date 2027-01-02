# Architecture decision records

One file per decision: `NNNN-short-title.md`, numbered in order, never
renumbered. Copy `0000-template.md`. Superseded ADRs stay, with a link to the
one that replaces them.

An ADR is required for: a new crate, a new port or port method contract
change, a new dependency edge between our crates, a new external crate that
does networking, crypto or parsing of untrusted input, or a change to a
privacy default.

| ADR | Title | Status |
| --- | --- | --- |
| [0001](0001-architecture.md) | Shared Rust core with native shells (ports and adapters) | Accepted |
| [0002](0002-engineering-conventions.md) | Engineering conventions: modularity, tests, review | Accepted |
| [0003](0003-content-blocking-engine.md) | Content blocking with adblock-rust | Accepted |
| [0004](0004-engine-events-and-saved-data.md) | Engine events, address-bar input and saved data | Accepted |
| [0005](0005-uniffi-bindings.md) | Swift and Kotlin bindings with UniFFI in a `pb-ffi` crate | Accepted |
| [0006](0006-encrypted-local-data.md) | Encrypted history and bookmarks in a `pb-data` crate | Accepted |
| [0007](0007-signed-filter-lists.md) | Signed filter-list bundles with Ed25519 | Accepted |
| [0008](0008-cosmetics-cookie-banners-clear-on-exit.md) | Cosmetic filtering, cookie-banner lists and clear on exit | Accepted |
| [0009](0009-fingerprinting-and-breakage-reports.md) | Fingerprinting protection and opt-in breakage reports | Accepted |
| [0010](0010-sealed-files-and-supply-chain.md) | Encrypted session and settings files; supply-chain checks | Accepted |
| [0011](0011-history-retention-and-coarse-visit-times.md) | History retention, clearing recent history and coarse visit times | Accepted |
| [0012](0012-scriptlets.md) | Scriptlets from signed bundles | Accepted |
| [0013](0013-load-errors-and-https-fallback.md) | Load errors and the HTTPS-only fallback | Accepted |
| [0014](0014-redirect-stand-ins.md) | Redirect stand-ins from signed bundles | Accepted |
| [0015](0015-site-permissions.md) | Site permissions for camera, microphone, location and notifications | Accepted |
| [0016](0016-sealed-visit-counts-and-order.md) | Sealed visit counts and visit order in history | Accepted |
| [0017](0017-list-driven-link-cleaning.md) | Link cleaning from filter lists (`$removeparam`) | Accepted |
| [0018](0018-bookmark-folders-and-files.md) | Bookmark folders, bookmark files, and sealed bookmark order | Accepted |
| [0019](0019-gecko-declarative-rules.md) | GeckoView blocking with `declarativeNetRequest` rules | Accepted |
| [0020](0020-crash-safe-burn-and-forget-site.md) | Crash-safe Burn and "Forget this site" | Accepted |
| [0021](0021-live-tab-budget.md) | Live-tab budget, recent tabs and tab search | Accepted |
| [0022](0022-address-bar-rows.md) | Address bar rows and inline completion | Accepted |
| [0023](0023-protection-summary.md) | Protection summary counts | Accepted |
| [0024](0024-close-inactive-tabs.md) | Closing inactive tabs | Accepted |
| [0025](0025-find-in-page.md) | Find in page | Accepted |
| [0026](0026-page-zoom.md) | Page zoom per site | Accepted |
| [0027](0027-tab-audio.md) | Sound in tabs | Accepted |
| [0028](0028-desktop-site.md) | Request desktop site | Accepted |
| [0029](0029-android-shell.md) | The Android shell | Accepted |
| [0030](0030-stronger-ad-blocking.md) | Stronger ad blocking: more lists, pop-ups and procedural hiding | Accepted |
| [0031](0031-video-downloads.md) | Video downloads | Accepted |
| [0032](0032-dangerous-site-warnings.md) | Warnings about dangerous sites, from a list on the device | Accepted |
| [0033](0033-security-updates-and-signing.md) | Weekly security updates and one signing key | Accepted |
| [0034](0034-ad-windows-and-taps.md) | Ads that cover the page, and taps turned against the user | Accepted |
| [0035](0035-google-search.md) | Google as a search engine the user can choose | Accepted |
