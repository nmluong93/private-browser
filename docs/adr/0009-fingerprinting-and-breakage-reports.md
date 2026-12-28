# 0009. Fingerprinting protection and opt-in breakage reports

- Status: Accepted
- Date: 2026-12-28

## Context

Blocking trackers does not stop fingerprinting. A script can read values
that differ slightly between devices: canvas and audio rendering, WebGL
output, CPU count. Combined, these values identify a device across sites
without any cookie. The two common defenses are making every browser
report the same values, which breaks pages that draw with canvas or
WebGL, and adding small noise ("farbling"), which Brave ships by default.

Privacy protections also break some sites. Users need a way to tell us
which site broke without the browser sending anything on its own.
CLAUDE.md security rule 1 says any new outgoing request needs an ADR.

## Decision

**Fingerprinting protection**

- `PrivacyPolicy::block_fingerprinting` is on by default. Turning it off
  counts as weakening.
- The core gives the shell a `FingerprintPlan` for each page:
  - a 32-byte seed;
  - a reported CPU count (4 or 8);
  - a reported device memory (8 GB).
- The shell's document-start script seeds small noise into canvas, audio
  and WebGL reads, and reports the plan's values. The script is shell
  code, because each engine injects scripts differently.
- The seed is an HMAC-SHA256 of the site (host without `www.`) under a
  32-byte session key. That gives three properties:
  - The values are stable on every page of a site within a session, so
    pages behave consistently.
  - Different sites get unrelated values, so they cannot link a visitor by
    comparing them.
  - Values change in every new session, so a site cannot recognize a
    returning visitor.
- Session keys come from the platform's secure random source at launch
  (`Core::start_fingerprinting`, 64 bytes). They are held in memory only
  and wiped on drop.
  - Normal and private tabs use independent keys; neither is derived from
    the other.
  - Each key is replaced only by an HMAC of itself. Burn replaces both, so
    no current key can recompute an earlier one.
  - Closing the last private tab replaces the private key, so each private
    session is a new identity.
- The plan is per top-level page. The shell applies it to every frame of
  that page, including third-party, `about:blank` and `blob:` frames, so a
  tracker iframe sees different values on each site that embeds it.
- If the protection is on and keys are missing, `fingerprint_plan` fails
  instead of returning nothing. The shell's script injection then fails
  visibly. Shells call `start_fingerprinting` before `on_launch`; the core
  does not block loads made before that call.
- When shields are off for a site, every protection is off there, so one
  switch fixes a broken site.
- `hmac` and `sha2` are already vetted in ADR 0006, at the same pinned
  versions. `pb-privacy` now depends on them and on `zeroize`. These are
  external crates; there is no new edge between our crates.

**Breakage reports**

- `Core::breakage_report(tab, kind, app_version)` builds a JSON report. It
  holds:
  - the report format version;
  - the site (host only, without `www.`);
  - one of five kinds;
  - the app version;
  - the shields state: on/off for the site, the strategy, the rules
    version, the cookie-banner and fingerprinting settings.

  It holds no path, query, title, cookie, identifier, history or device
  detail.
- The core never sends anything. The shell shows the exact bytes and the
  site, and sends them only when the user confirms that one report.
  - The request is an HTTPS POST to the project's report endpoint, with no
    cookies and no identifying headers.
  - It is never retried in the background or batched.
  - This is the only new outgoing request.
- Private tabs cannot make a report (`Error::PrivateTab`).
- The app version is checked against a strict character set and length,
  so the shell cannot smuggle other data into the report through it.

## Consequences

- The site's pages see noisy canvas, audio and WebGL values. Sites that
  rely on exact pixel reads, such as some image editors, may need shields
  off.
- The site is the host, not the registrable domain. Subdomains of one site
  get different seeds, which is harmless: it only makes them harder to
  link.
- The report endpoint and its server-side retention policy must be
  published in `docs/network-requests.md` before the first release that
  sends reports. The server keeps no IP addresses.
