# Private Browser

A lightweight, privacy-first, ad-free browser for iOS, macOS and Android.

- Shared Rust **privacy core** (`core/`): tabs, navigation, privacy policy,
  content blocking, storage.
- Native **shells**: SwiftUI on WebKit for iOS and macOS, Kotlin on GeckoView
  for Android (`shells/`). Android and macOS have a first version.
- Architecture: [ADR 0001](docs/adr/0001-architecture.md).
  Conventions: [CLAUDE.md](CLAUDE.md) and [ADR 0002](docs/adr/0002-engineering-conventions.md).

## Develop

```sh
cd core
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
python3 ../scripts/check_architecture.py
```

## Working with Claude Code

- `CLAUDE.md` files hold the project rules; Claude reads them automatically.
- `/new-feature <desc>` and `/fix-bug <desc>` run the test-first workflow.
- `/review-changes` runs the `code-reviewer` agent on your branch.
- The `test-runner` agent (Haiku) runs the full check and reports only failures.
- Token-saving rules are in the "Token budget" section of `CLAUDE.md`.
- Every PR is also reviewed by the same agent in CI once the build passes
  (needs the `ANTHROPIC_API_KEY` repository secret; label `skip-claude-review`
  to skip it, `opus-review` for a deeper review).

## License

Not chosen yet. MPL-2.0 would match `adblock-rust` and GeckoView.
