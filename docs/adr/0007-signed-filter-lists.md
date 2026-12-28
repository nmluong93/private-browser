# 0007. Signed filter-list bundles with Ed25519

- Status: Accepted
- Date: 2026-12-28

## Context

Filter-list updates are one of the few requests the browser may make on
its own (security rule 1). They must be rejected unless signed, and a bad
update must not leave the user without blocking (rule 6). Whoever controls
the download path (a CDN, a captive portal, a compromised mirror) must not
be able to inject rules, or to roll the lists back to an old version that
misses new trackers.

## Decision

- Updates come only as a **bundle**: magic, a `u64` version, up to 16
  lists, and an **Ed25519** signature over a domain-separation label plus
  everything before the signature. The layout is in `pb_shields::bundle`.
- Verify with **`ed25519-dalek =2.2.0`** (dalek-cryptography, audited,
  pure Rust), `default-features = false`: verification only, no
  precomputed tables (smaller binary, and verification runs once a day).
  It uses `sha2 0.10`, which the build already has for `pb-data`. Use
  `verify_strict`, which rejects malleable signatures and small-order keys.
  Weak trusted keys are refused.
- The app ships up to 4 trusted public keys, to allow rotation. Private
  keys never enter the repository or the app. Tests and benchmarks use keys
  from fixed seeds that sign nothing real.
- Nothing is parsed before the signature verifies. The size limit (32 MiB)
  is checked first. After verification every length is bounds-checked and
  every list must be UTF-8 within the existing list limits.
- **Anti-rollback:** a bundle must be newer than the installed version. It
  is checked at verification (`compile_bundle(..., installed)`) and again at
  install (`Core::install_bundle`), in case a newer bundle was installed in
  between. The shell saves the version with the bundle, and at launch calls
  `restore_rules_version` before installing anything. That way, after a
  restart, an older bundle cannot be installed ahead of the saved one.
- **Rollback on failure:** verification and compiling happen off the UI
  thread and change nothing. Install keeps the old rules if the engine
  refuses the new ones (the `ShieldsTarget` contract). So a bad update
  leaves the old rules in force.

## Consequences

- The download itself (HTTPS client, schedule, metered-network checks) is
  shell work for now and will get its own ADR. The core only accepts or
  refuses bytes.
- Lists shipped inside the app still install through `install_rules`
  without a signature, since they are part of the signed app binary.
- A leaked signing key is handled by shipping an app update without it.
  There is no online revocation, because that would be another outgoing
  request.
