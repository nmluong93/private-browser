# 0020. Crash-safe Burn and "Forget this site"

- Status: Accepted
- Date: 2026-12-28

## Context

Burn spans objects the core does not own:
- the engine's website data;
- the core's tabs;
- the history store;
- the shell's session and settings files.

ADR 0006 noted the risk: if the app stops between `Core::burn` and the
shell's clean-up, history and the saved session survive. Worse, the next
launch restores the burned tabs. A privacy action that a crash can undo is
a privacy bug (rule 4 in `docs/security-privacy.md`).

Users also want to erase one site without a full Burn. Common cases are a
shop, a news site, or a search they regret. Other browsers call this
"Forget about this site".

## Decision

### Crash-safe Burn

The history store keeps a durable marker. Its presence is the
`burn_pending` table.

The shell's order is:

1. `DataStore::begin_burn`. It is committed with `synchronous = FULL`, so
   it survives power loss.
2. `Core::burn`.
3. `DataStore::clear_history`.
4. Delete the saved session.
5. Save the settings again.
6. `DataStore::finish_burn`.

At launch the shell passes `DataStore::burn_pending` to
`Core::on_launch(saved_session, burn_pending)`. If it is set, the core
burns again, exactly as with clear-on-exit after a missed exit, and
restores nothing. `LaunchPlan::finish_burn` tells the shell to clear the
marker once its own clean-up is done.

The marker carries no user data. The table name is fixed.

### Forget this site

`Core::forget_site(page_url)` takes the page's site (`site_host`, so
`www.` is dropped) and covers the site and its subdomains:

1. **Engine data.** `EnginePort::clear_site_data(site)` deletes the site's
   cookies, caches and storage. This is a new port method, with a fake
   and a conformance case. WebKit implements it with `WKWebsiteDataStore`
   records; GeckoView with `StorageController.clearDataFromBaseDomain`.
   An engine that can only clear the whole registrable domain may do so,
   because clearing more is never less private. If the engine fails,
   nothing else changes.
2. **In the core.** The core forgets:
   - the site's remembered permissions, saved and private, and any
     "not now" answers;
   - its plain-HTTP allowances;
   - closed tabs that undo could reopen;
   - history not yet handed to the store.
3. **In the shell.** The core returns a `ForgetPlan`. The shell then:
   - calls `DataStore::forget_site(site)` on the store's background queue.
     It decrypts every page to find the site's pages (about 90 ms for
     10,000 pages), removes them in one transaction, updates suggestions,
     and scrubs the log as every delete does;
   - saves the settings again if permissions changed.

Kept on purpose:
- Open tabs on the site stay open. Closing them would lose the user's work.
- Bookmarks and the user's shields choice for the site stay. They are
  choices, not traces.
- Fingerprinting seeds are per site, derived from a session key. Old ones
  cannot be linked once the session key rotates, so nothing is stored to
  forget.

## Consequences

- The `EnginePort` contract grows by one method. Every adapter must
  implement it and pass the updated conformance suite.
- `Core::on_launch` and `RestoredTab` are breaking changes in a
  pre-1.0 API. They are recorded in `core/api/CHANGELOG.md`.
- A crash at any point of a Burn now leads to a second Burn at the next
  launch, never to restored tabs or history. A Burn that runs twice costs
  only time.
- "Forget this site" costs one full decrypt pass over history, in the
  background. If history ever grows past its 10,000-page limit, an index
  of hosts by keyed hash could replace the scan.
