# 0029. The Android shell

- Status: Accepted
- Date: 2026-12-29

## Context

The core has only run against simulated engines. The first real shell is
Android: Kotlin and Jetpack Compose on GeckoView (ADR 0001). ADR 0019 left
open whether Gecko blocks from declarative rules or asks per request.

## Decision

- **Blocking asks the core per request.** A WebExtension built into the app
  sends each request to the core's matcher and gets allow, block or a
  stand-in back.
  - It uses the full filter syntax, redirects and element hiding, and it
    counts what was blocked. Declarative rules cannot report counts or
    hide elements.
  - The matcher runs on its own thread, not on the main thread.
  - Requests wait until the rules are ready after a cold start, so the
    first page is protected too. If the rules cannot be prepared, pages
    load and the shield says that blocking is off.
  - The declarative compiler stays, in case measurements on phones show
    that the round trip costs too much.
- **Filter lists ship in the app**: EasyList, EasyPrivacy and the EasyList
  cookie list, downloaded by the build at a pinned revision and checked
  against pinned hashes. The app's signature covers them. Signed updates
  (ADR 0007) need a publisher key and a host, and come later.
- **Gecko makes no request of its own.** Safe Browsing, Remote Settings,
  connectivity checks, prefetching, updates and push are off. CI captures
  the emulator's DNS lookups and fails on Mozilla or Safe Browsing hosts.
  Turning off Safe Browsing means no warning about known malicious pages.
- **HTTPS-only is enforced in the adapter.** Gecko's own HTTPS-only mode
  would also upgrade the plain-HTTP page the user chose (ADR 0013).
  Instead, links to `http` go back through the core, and a redirect to
  `http` is reported as `HttpsUnavailable`.
- **The address bar shows a page's own address.** An address the user chose
  shows at once. A load that the page starts shows only when Gecko shows
  the new page (`onLocationChange`); a page could otherwise stand under a
  bank's address while a load hangs. Permissions follow the same rule: they
  belong to the page on screen, not to the next one.
- **A private tab asks before a phone, mail or SMS link opens another app**,
  which may remember it.
- **Burn deletes Gecko's files and restarts the app.** Gecko forgets a
  cookie or a cached page when told to, but old copies stay in its database's
  journal and in deleted cache entries. Only deleting the files erases them,
  and Gecko needs a new process then. A mark written first finishes a Burn
  that was cut short. "Clear on exit" does the same. "Forget this site" cannot,
  because the files are shared by all sites: old copies of its cookies can
  stay until Gecko reuses the space.
- **The build checks what it downloads**: Gradle by checksum, every
  dependency against `gradle/verification-metadata.xml`, CI actions by
  commit.
- **Fingerprinting protection is Gecko's**, switched by the core's policy.
  The core's own plan (ADR 0009) needs scripts in the page's world, which
  is a later step.
- **New windows open as separate tabs**, without `window.opener`. The core
  numbers tabs, so the engine cannot create one. Some sign-in pop-ups will
  not work.
- **Clearing one site** uses Gecko's clear-by-registrable-domain. The core
  gains `registrable_domain`, so no shell carries a public suffix list.
- **Page zoom is unsupported**: GeckoView has no public API for it.

New dependencies, all pinned: GeckoView (engine), JNA (UniFFI's Kotlin
bindings need it), AndroidX core and activity, Compose with Material 3, and
kotlinx-coroutines.

## Alternatives considered

- **Declarative rules (ADR 0019).** No round trip, but no counts, no
  element hiding without the core, and a large rule list handed to Gecko.
- **Android System WebView.** Rejected in ADR 0001 for weak privacy control.

## Consequences

- The APK is large, because it carries its own engine.
- Security fixes in Gecko reach users only through app updates, so the
  GeckoView version must follow Firefox's releases.
- Every request crosses into Kotlin and Rust. This must be measured on a
  phone before a public release.
