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
