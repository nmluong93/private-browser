# 0019. GeckoView blocking with `declarativeNetRequest` rules

- Status: Accepted
- Date: 2026-12-28

## Context

On Android, the browser runs on GeckoView. A built-in WebExtension can
block requests in two ways:
- **Per request.** It asks the core about each request over messaging.
- **Declarative.** It loads `declarativeNetRequest` (DNR) rules that Gecko
  matches natively, with no round trip per request.

`RuleFormat::GeckoExtension` existed, but it had no compiler, so Gecko
could only use the per-request path. Spike #2 needs to compare both, and
the roadmap lists the Gecko compiler as part of #16.

Gecko's DNR limits are preferences (`extensions.dnr.*`), not fixed
constants:
- at least 30,000 static rules are guaranteed;
- 5,000 dynamic rules by default;
- 1,000 regex rules.

An embedder can raise these preferences for its own built-in extension.

## Decision

- **One DNR rule per network rule.** `urlFilter` uses the Adblock Plus
  pattern syntax (`||`, `|`, `^`, `*`), so patterns pass through
  unchanged. Only `||*` is rewritten, to `*`, because DNR refuses it.
- **Options map to conditions:**
  - `third-party`/`first-party` become `domainType`;
  - `domain=`/`from=` become `initiatorDomains` and
    `excludedInitiatorDomains`;
  - `to=` and `denyallow=` become `requestDomains` and
    `excludedRequestDomains`;
  - type options become `resourceTypes` or `excludedResourceTypes`.
    Negated types never mean pages, so `main_frame` is always added to
    `excludedResourceTypes` (DNR would otherwise match navigations);
  - `match-case` becomes `isUrlFilterCaseSensitive`, which is written on
    every rule so no browser default matters. Like `adblock`, a
    `match-case` rule without a regex is left out.
- **Priorities decide what wins.**

  | Rule | Priority |
  |---|---|
  | Block | 1 |
  | Exception (`allow`, or `allowAllRequests` for `$document`) | 2 |
  | `$important` block | 3 |
  | The user's per-site "shields off" (one `allowAllRequests` rule for those sites' top pages, id 1) | 4 |

  The user's rule covers `main_frame` only. With `sub_frame` too, an
  excepted site framed by any other site would load unfiltered there.

  This matches how the per-request matcher ranks rules.
- **Left out, so they never block too much.**
  - Cosmetic rules.
  - `csp=`, `removeparam=`, `popup`, and any other option DNR cannot
    honour.
  - Domains Gecko does not take as canonical hosts (an `example.*`
    wildcard, a port, non-ASCII, empty). An include like that is left out
    of its list, which only narrows the rule; the rule is dropped if no
    include is left, or if an exclude cannot be written.
  - Regex rules beyond 1,000 (exceptions get the slots first, since a
    dropped exception blocks too much), and regexes Gecko might refuse.
    Gecko compiles `regexFilter` with JavaScript's `RegExp` (bug 1745760;
    w3c/webextensions#344) and rejects a
    whole list for one bad regex, so a regex must use only syntax both it
    and the `regex` crate read alike (no inline flags, named groups or
    POSIX classes) and must compile with `regex` (no look-around or
    back-references). `regex` is already in the dependency tree through
    `adblock`, so this adds no new code.
  - Patterns with `|` after a leading `*`: `adblock` reads that `|` as
    text, DNR as an anchor.
  - Block rules with no pattern and no domain, which would block the
    whole web.
- **Other rule handling.**
  - `$redirect=` rules block, as on WebKit (ADR 0014).
  - `badfilter` is resolved here. Option order, aliases and case are
    ignored, as `adblock-rust` ignores them.
- **Element hiding comes from the core.** DNR cannot hide elements.
  - For Gecko, `compile_bundle` also builds a cosmetic-only matcher
    (`Matcher::cosmetics_only`, about 1 ms).
  - `Core::page_cosmetics` and the new `Core::cosmetic_matcher` answer
    Gecko's content script, as they answer per-request engines.
  - Installing plain lists without a bundle clears it, as it clears
    scriptlets.
- **Output limit.** At most 300,000 rules, as a JSON array. The shell sets
  the `extensions.dnr.*` preferences for its built-in extension to
  match, and loads the list as dynamic rules.

## Alternatives considered

- **Convert `adblock-rust`'s WebKit output into DNR.** This would give
  regex-only rules, which hit Gecko's 1,000-regex limit at once.
- **Per-request only on Android.** This works, but every request crosses
  into the core. Spike #2 should measure both before the gate.
- **A full ABP parser crate.** This adds a dependency that parses untrusted
  input, for a mapping that is mostly pass-through.

## Consequences

- Every simulation test now runs on three engine kinds: per-request,
  WebKit and Gecko.
  - `SimulatedGeckoTarget` in `pb_ports::fakes` follows the DNR rules for
    priority, actions and conditions. It refuses what Gecko refuses.
  - A property test checks that the matcher and the Gecko rules block the
    same requests. It covers the same rule forms as the WebKit test.
- Compiling the 34,000-rule benchmark list takes about 133 ms, in the
  background. WebKit takes about 120 ms.
- If the spike finds lower limits than this ADR assumes, only
  `MAX_GECKO_RULES` and the shell's preferences change.
