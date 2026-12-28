# 0010. Encrypted session and settings files; supply-chain checks

- Status: Accepted
- Date: 2026-12-28

## Context

The threat model (T8) found that the saved session (open tabs' URLs and
titles) and settings (sites with shields off) were plain JSON on disk.
Anyone with a backup could read them, while history beside them was
encrypted. It also found (T13) that several crates used caret ranges and
nothing checked dependencies for advisories.

Running `cargo deny` for the first time found
[RUSTSEC-2026-0459](https://rustsec.org/advisories/RUSTSEC-2026-0459): the
SQLite bundled by `rusqlite` 0.37 can return uninitialized memory when it
opens a crafted database and WAL file pair.

## Decision

**Sealed files**

- `pb_data::FileSealer` encrypts the session and settings files. The shell
  seals the bytes before writing them and unseals them after reading.
- The format is `PBSEAL || version || kind || nonce || ciphertext`, using
  XChaCha20-Poly1305 with a fresh 24-byte random nonce.
- The key is derived from the `pb-data` master key (ADR 0006) with its own
  label (`pb-data/files/v1`), so it is never the history key.
- The header is authenticated, so a session cannot be read as settings.
  A changed, truncated, swapped or foreign file is refused, and the shell
  treats it as missing. Missing settings fall back to the defaults, which
  are the most private except `clear_on_exit` (off, ADR 0008), so the shell
  tells the user their settings were reset instead of failing silently.
- Opening the sealer reads the key from the secure store but does not open
  the database, so settings can be read at launch cheaply.
- Erasing the store deletes the master key, so sealed files written before
  can never be read again. A sealer opened before the erase keeps the old
  key, so shells drop it, open a new one and re-seal the settings.
- Creating the master key is serialized in-process, so the store and the
  sealer opening together on first launch cannot each create a different
  key.
- Plaintext is limited to 8 MiB.
- `FileSealer::is_sealed` lets a shell recognize a plain file from before
  this change and rewrite it sealed once. No release has shipped plain
  files, so no automatic migration is needed.

**Supply chain**

- Every workspace dependency is pinned exactly (`=x.y.z`). Updates are
  deliberate PRs.
- `core/deny.toml` configures `cargo deny check`. It fails on:
  - any RustSec advisory, unmaintained or yanked crate, unless it is
    ignored here with a written reason;
  - licenses outside a permissive list plus MPL-2.0;
  - registries other than crates.io, and git dependencies;
  - async runtimes, HTTP clients, crash reporters and OpenSSL in the core.
- `rusqlite` goes from 0.37.0 to 0.44.0 (bundled SQLite with the fix) and
  enables its `cache` feature, which is now separate from the defaults.
  The workspace MSRV goes from 1.85 to 1.89, which `rusqlite` 0.41+ needs.
  CI builds with the pinned toolchain (1.97).
- Two advisories are ignored, each with a reason in `deny.toml`:
  - `RUSTSEC-2026-0620` (curve25519-dalek AVX-512 backend): the affected
    backend is not compiled in on stable.
  - `RUSTSEC-2026-0374` (basic-toml unmaintained): only UniFFI's build-time
    binding generator uses it.

## Consequences

- Shells must seal before writing and unseal after reading. A shell that
  writes plain JSON still works: the core reads the plain bytes it is given.
  Review catches this, and the shells' tests will check the file on disk.
- Visit times and counts in the history table stay in clear, because
  ordering by time happens in SQL. They are listed as an open item in the
  threat model.
- CI will run `cargo deny check`; the job lands in a separate workflow PR
  so this one keeps its automated review. A new
  advisory can fail an unrelated PR; the fix is to update or to document
  an ignore.
