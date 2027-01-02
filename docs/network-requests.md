# Every request the browser makes

This page lists every network request the browser makes on its own, outside
the pages the user opens. Any new entry needs an ADR (CLAUDE.md, security
rule 1). Keep this page in step with the code; reviewers check it.

| Request | When | What is sent | Opt-in | ADR |
| --- | --- | --- | --- | --- |
| Page loads | The user opens or follows a link, or submits the address bar | What the site asks for, with GPC and HTTPS-only applied | User action | [0001](adr/0001-architecture.md) |
| Address-bar search | The user submits a search | The search terms, to the chosen non-profiling engine only | User action | [0004](adr/0004-engine-events-and-saved-data.md) |
| Filter-list bundle update | At most once a day, on unmetered networks, when the device is not in low-power mode | Nothing beyond the HTTPS request for one signed file; no identifier | On by default | [0007](adr/0007-signed-filter-lists.md) |
| Breakage report | The user reviews one report and confirms sending it | Site host, kind, app version, shields settings | Each report | [0009](adr/0009-fingerprinting-and-breakage-reports.md) |
| Video download | The user opens "Download video" (the manifests of the videos the page already loaded), then chooses one (its pieces) | What the page itself would send, with cookies only to the page's own site and only the page's origin as referrer | User action | [0031](adr/0031-video-downloads.md) |
| Update check | Only if the user turns it on (store builds update through the store) | The app version | Off by default | Not built yet |

On Android, Gecko's own background requests are switched off when the app
creates the engine (`shells/android/app/.../Runtime.kt`, [0029](adr/0029-android-shell.md)):
Safe Browsing, Remote Settings, captive-portal and connectivity checks,
prefetching, extension and DRM-module updates, and push. CI runs the app on
an emulator and counts its packets (`scripts/android-traffic.sh`): the run
fails if anything leaves the device before a test opens a real site, or if a
host is looked up that no test asked for.

The warnings about dangerous sites use a list inside the app ([0032](adr/0032-dangerous-site-warnings.md)):
no address is sent anywhere to be checked, and the list changes only with a
new version of the app.

On macOS, WebKit's fraudulent-website warning and link previews are off
(`shells/apple/Sources/Adapters/WebKitEngine.swift`, [0036](adr/0036-mac-shell.md)).

There is no telemetry, analytics or crash reporting, and no request is
made on the user's behalf in the background other than the list update.
Address-bar suggestions come from on-device history and bookmarks only.
