# 0015. Site permissions

- Status: Accepted
- Date: 2026-12-28

## Context

Pages can ask for the camera, microphone, location and notifications.
WebKit and GeckoView both hand these requests to the app, and each shell
would otherwise invent its own prompt, its own memory of answers and its
own rules for private tabs. That is browser logic (architecture rule 2),
and it is privacy-sensitive: the list of sites with remembered answers is
a list of sites the user visited, and a grant given in a private tab must
not outlive it (privacy rule 4).

## Decision

- **The core decides; the shell asks and grants.** In the engine's
  permission callback the shell calls `Core::permission_prompt(tab,
  permission, page_url)`, which returns `Allow`, `Block` or `Ask { site }`.
  For `Ask`, the shell shows its native prompt naming `site` and calls
  `Core::answer_permission(tab, permission, page_url, site, answer)`,
  which returns whether to grant. Both are O(log sites + dismissals),
  bounded, on the UI thread.
- **The site is the tab's, never the engine's.** The core looks up the
  tab's own URL and uses `site_host` (the address bar's site), so a
  request from an embedded frame is answered for the site the user sees.
  The shell also passes the URL of the top-level document that asks, as
  the engine reports it; it can only narrow the answer: if its site is
  not the tab's, the request is refused. This covers the moment after a
  navigation starts, when the tab already shows the new address but the
  old page still runs and could otherwise borrow the new site's grants. If the tab has
  left `site` by the time the user answers, `answer_permission` fails with
  `PermissionSiteChanged`, nothing is remembered, and the shell refuses.
- **Only secure pages.** HTTPS pages and pages on this device
  (`localhost`, `127.0.0.1`, `[::1]`), as in every engine. Plain-HTTP
  pages and error pages get `Block` without a prompt.
- **Four answers.** `AllowOnce` (not remembered), `AllowAlways`,
  `NotNow` and `Never`. `NotNow` refuses quietly if the page asks again
  until the tab leaves the site (at most 64 remembered, oldest dropped),
  so a page cannot nag (UX rule 5). A page could get one more prompt by
  leaving the site and coming back, which takes a visible navigation. Nothing is pre-selected; the shells
  do not highlight an allowing answer over "Not now".
- **Private tabs.** Answers from private tabs live in a separate in-memory
  list, never exported, forgotten when the last private tab closes, and
  never visible to normal tabs (nor normal answers to private tabs).
  Notifications are always refused in private tabs: they arrive after the
  page is gone and would give a site a way to reach the user after the
  private session.
- **Storage.** Answers from normal tabs are part of the settings file
  (`site_permissions`), which is sealed at rest (ADR 0010). At most 1,024
  sites; a new site past the limit is refused rather than evicting an old
  answer (evicting a `Never` would bring the prompt back). The import is
  checked field by field; shells list the sites a file would allow
  anything on (`settings_allowed_permissions` over FFI,
  `SitePermissions::allows_any` in Rust) and confirm before importing.
- **Burn forgets every answer**, private and normal, and so does exit with
  clear-on-exit, since the list names visited sites. The shell saves the
  settings again after Burn, and when the exit or launch plan says
  `save_settings`.
- `Debug` output of the list and of `Ask` prints no site (security rule 2).

## Alternatives considered

- **Let each engine remember answers.** WebKit has no persistent store for
  them on iOS, GeckoView's differs, and neither knows our private-session
  or Burn rules.
- **Answer per requesting origin.** More precise for embedded frames, but
  the prompt would name a site the user cannot see. Chrome and Safari also
  key prompts by the top-level site.
- **Evict the oldest site at the limit.** Simpler, but would silently turn
  a `Never` back into a prompt.

## Consequences

- New `pb-privacy` module (`Permission`, `PermissionChoice`,
  `SitePermissions`) and `pb-api` calls; no new dependency or crate edge.
- Settings files gain `site_permissions`; older files import with none.
- A grant the engine already gave (a running camera stream) is not
  revoked by changing the answer; the shell stops it when an answer
  becomes `Block`.
- Shells still need the native prompts and settings screen, with UI tests,
  when they start.
