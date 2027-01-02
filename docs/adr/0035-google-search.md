# 0035. Google as a search engine the user can choose

- Status: Accepted
- Date: 2027-01-02

## Context

ADR 0004 offers only search engines that do not profile their users. People
who want Google's results open google.com and search there, so leaving
Google out of the setting does not keep their searches from Google. It only
makes the address bar less useful. The user asked for the choice.

## Decision

- `SearchEngine::Google` joins the setting, last in the list. DuckDuckGo
  stays the default, also for settings files that name no engine.
- Google is used only after the user picks it. The browser never suggests it.
- A policy that moves searches to Google counts as weaker in
  `is_weaker_than`, so an imported settings file cannot do it unasked.
- The list says in one line what the choice costs: Google may save searches
  and link them to the user. There is no second question.
- The search address carries the search terms and nothing else: no client
  name, partner code or language.
- Nothing else changes for Google. Shields, cookie rules, link cleaning and
  private tabs work on its pages as on any other. Typing still sends nothing;
  suggestions come from the device (ADR 0022).

## Consequences

- With Google chosen, Google sees each address-bar search and the device's IP
  address, in private tabs too, as the other engines do.
- Every shell shows the note next to Google.
- Another engine that profiles its users needs its own ADR.
