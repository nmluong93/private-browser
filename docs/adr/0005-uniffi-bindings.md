# 0005. Swift and Kotlin bindings with UniFFI in a `pb-ffi` crate

- Status: Accepted
- Date: 2026-12-21

## Context

The Apple and Android shells need to call the Rust core, and the core
needs to call back into their engines (`EnginePort`, `ShieldsTarget`).
ADR 0001 chose UniFFI and planned the glue in `pb-api`. But the generated
scaffolding uses `unsafe`, while the workspace sets
`unsafe_code = "forbid"`. A crate cannot loosen `forbid`, and loosening it
for `pb-api` would let hand-written `unsafe` into the facade.

## Decision

- Add **`pb-ffi`** (`core/ffi`), the only crate shells link. It depends on
  `pb-api` only (new allowed edge `pb-ffi -> pb-api`, enforced by
  `scripts/check_architecture.py`), and no crate depends on it.
- Use **UniFFI `=0.33.0`** (Mozilla, MPL-2.0, used in Firefox) with
  proc macros only, no UDL. Features: `macro-scaffolding`; the
  `uniffi-bindgen` binary is behind the crate's `bindgen` feature, so
  shipped builds do not compile the generator. UniFFI does no networking,
  crypto or parsing of web input.
- `pb-ffi` sets `unsafe_code = "deny"` instead of the workspace's
  `forbid`, and every hand-written module begins with
  `#![forbid(unsafe_code)]`. Generated code is the only `unsafe`.
- `pb-ffi` holds no logic. It converts records and enums
  (`BrowserSnapshot`, `BrowserCommand`, `EngineEventInfo`, ...) and
  forwards to `pb-api`. Foreign traits `EngineAdapter` and
  `ShieldsAdapter` are bridged to the ports. The bridge is checked against
  the port conformance suite.
- Errors cross as typed codes (`BrowserError`, `AdapterError`). An
  unexpected foreign error keeps no text. `Debug` of records with URLs or
  titles prints ids only.
- `BrowserCore` wraps `Core` in a mutex. Every method is quick, except
  `compile_rules`, which shells call on a background thread. It only reads
  the strategy under the lock and compiles outside it.
- CI generates the Swift and Kotlin sources on every core change and keeps
  them as an artifact, so a change that breaks the bindings fails in review.

## Consequences

- Shells get idiomatic, generated APIs (`BrowserCore`, Swift protocols
  and Kotlin interfaces for adapters) and never see Rust types directly.
- Snapshots cross the boundary as whole records. With the 500-tab limit
  this is small, but per-tab diffs are the next step if profiling shows it
  matters (performance rule 6).
- Upgrading UniFFI is a deliberate change: the version is pinned and the
  generated code must be regenerated in both shells.
