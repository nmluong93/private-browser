# pb-api changelog

All notable changes to the public API of the core. This crate follows
[Semantic Versioning](https://semver.org/); breaking changes need a major
version bump and a migration note here.

## 0.1.0 (unreleased)

- Initial `Core` facade: `new`, `dispatch`, `snapshot`, `blocking_strategy`.
- `dispatch` is atomic: on any error the state is unchanged and tabs opened
  for the failed command are closed.
- Navigation URLs must be `http(s)`; `http` is upgraded to `https` when
  `https_only` is on.
- `Core::new` takes the shields target as `Arc<dyn ShieldsTarget>` so the
  core can apply rule updates later (was `&dyn ShieldsTarget`).
- Content blocking: `compile` (run off the UI thread), `Core::install_rules`,
  `Core::check_request` and `Core::request_matcher`. New re-exports:
  `Compiled`, `Decision`, `FilterList`, `Matcher`, `RequestInfo`,
  `ResourceType`, `SharedMatcher`, `ShieldsError`. `request_matcher` returns a
  `SharedMatcher` that sees later rule updates.
