# core/ (Rust workspace)

Read the root `CLAUDE.md` first. Rules specific to the core:

- Run every cargo command from this directory.
- Each crate: `src/lib.rs` declares modules and re-exports the public API;
  `src/error.rs` holds its `thiserror` `Error`; unit tests sit in a
  `#[cfg(test)] mod tests` at the bottom of the file they test; cross-module
  tests go in `tests/`.
- Shared test doubles live in `pb_ports::fakes` (feature `fakes`). Do not write
  ad-hoc fakes of ports inside other crates; extend the shared ones.
- `pb-state` is pure: no ports called, no I/O, no time. It returns `Effect`s
  that `pb-api` executes.
- `pb-privacy` has no dependency on other core crates.
- Add external crates to `[workspace.dependencies]` in `Cargo.toml` and use
  `dep.workspace = true` in the crate. Prefer small, well-maintained crates;
  anything doing networking, crypto or parsing untrusted input needs an ADR.
- Hot paths (URL cleaning, request matching) must not allocate per call more
  than needed; benchmarks live in the crate's `benches/` (see
  `docs/performance.md`).
