# 0032. Warnings about dangerous sites, from a list on the device

- Status: Accepted
- Date: 2026-12-30

## Context

Gecko's Safe Browsing is off (ADR 0029), because it downloads from Google
and sends Google hash prefixes of some addresses. So the browser opened known phishing
and malware pages without a word. The owner asked for a warning that tells
nobody which sites are visited.

## Decision

- **The list ships in the app.** It is HaGeZi's Threat Intelligence Feeds,
  medium size: about 260,000 domains collected from common phishing, malware
  and scam feeds. The build downloads it at a pinned revision, checks its
  hash, and the app's signature covers it, like the filter lists. The weekly
  update (ADR 0033) moves the pin. The app makes no new request.
- **We keep a copy of every list we ship**, in this repository's release
  `dangerous-sites`, named after its hash. The build looks there first and
  then at the pinned address. On 2026-12-31 the list's GitHub project went
  offline and no Android build worked. The weekly update asks its author's
  GitLab mirror next; that one forgets old revisions, so it alone is no copy.
- **The file holds hashes, not names**: the first 8 bytes of each domain's
  SHA-256, sorted (`tools/lists/dangerous.py`). It is 2 MB on disk and in
  memory; a lookup is a few hashes and binary searches. SHA-256 is used to
  shorten names, not to hide them.
- **A listed domain covers its subdomains.** The lookup stops at the
  registrable domain, so an entry for `github.io` does not cover everybody's
  pages there. A short list of very large sites is never flagged as a whole.
- **`SiteGuard` answers, the adapter asks.** The adapter asks before every
  main page, redirects included. It refuses the load and reports
  `LoadError::DangerousSite`. Frames are refused too, without a warning; on
  Android the request blocker does it, since it also sees their redirects. The guard has its own lock and never
  waits for the core, because engines ask from inside callbacks.
- **The first page waits for the list**, as it does for the blocker. If the
  list cannot be read, pages load and the shield says that something is off.
- **The warning is an error page** (ADR 0013). Its main button goes back to
  the page the user came from, which never went away, or closes a new tab.
  "Open it anyway" is the plain second button. It holds for that host, for
  private or normal tabs separately, in memory only, until the app exits,
  Burn, "Forget this site" or the end of the private session.
- **No setting turns it off.** It costs nothing and sends nothing.
- `dangerous-site.test` is always listed. The name can never exist, so tests
  and users can see the warning safely.

## Alternatives considered

- **Safe Browsing**, by Gecko or through a proxy of ours. Better coverage and
  fresher, but it contacts a third party, or needs a server we would run.
- **Daily signed downloads (ADR 0007).** Fresher than weekly. They need a
  signing key for lists and a place to host them; this can come later without
  changing the format.
- **The filter lists' own `badware` rules.** They cover few sites, and an ad
  blocker's block is not a warning.

## Consequences

- **The warning is a net with holes.** Phishing sites often live for hours; a
  list that is a week old misses the newest. The app must not claim more.
- The list names whole hosts. A bad page on a good site is not caught.
- A site can be listed by mistake; "Open it anyway" is the way out.
- The list is GPL 3.0, like most of the filter lists. The license review
  before a public release (ADR 0030) covers it too.
- WebKit shells can use the same guard from their navigation callbacks.
