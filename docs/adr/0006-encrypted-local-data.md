# 0006. Encrypted history and bookmarks in a `pb-data` crate

- Status: Accepted
- Date: 2026-12-28

## Context

History, bookmarks and address-bar suggestions are core logic (rule 2) and
must be encrypted at rest (security rule 7). ADR 0001 planned an encrypted
SQLite store. The usual choice, SQLCipher, needs OpenSSL or a platform
crypto library linked into SQLite. That means a second crypto stack per
platform, a larger binary, and on Android an extra native dependency. Burn
(roadmap #30) also needs the engine to delete its website data, and keys
need cryptographic randomness, which no port offered yet.

## Decision

- New crate **`pb-data`** (`core/data`) with edges `pb-data -> pb-ports`
  and `pb-api -> pb-data`. It does no networking.
- **Storage:** `rusqlite =0.37.0` with bundled SQLite (no system library
  differences), WAL journal, `secure_delete=ON`, and a `user_version`
  schema version. A newer schema is refused, never guessed at.
- **Field-level encryption** instead of SQLCipher. Every URL and title is
  sealed with **XChaCha20-Poly1305** (`chacha20poly1305 =0.10.1`, RustCrypto,
  audited). Each value has a random 24-byte nonce. Its associated data
  binds it to its column and row, so ciphertexts cannot be swapped between
  rows. A row that fails to decrypt is skipped, never shown.
- **Lookup without plaintext:** each URL has a 16-byte blind index,
  HMAC-SHA256 under a separate derived key (`hmac =0.12.1`,
  `sha2 =0.10.9`). It is used for "is this bookmarked" and for updating a
  visit in place.
- **Keys:** one 32-byte master key in the platform secure store
  (`SecureStore`, name `pb.data.master-key.v1`), created on first use from
  the new `PlatformPort::fill_random` (the OS CSPRNG). Encryption and index
  keys are derived from it with HMAC-SHA256 and distinct labels. Key
  material is wiped from memory on drop (`zeroize`).
- **Bounds:** at most 10,000 history pages (least recently visited are
  evicted) and 10,000 bookmarks. URLs up to 4 KiB (longer pages are left
  out of history), titles up to 1 KiB. Deletes run a WAL checkpoint
  (`TRUNCATE`) so deleted rows do not survive in the write-ahead log.
- **Suggestions:** an in-memory index built off the UI thread
  (`warm_up`) and kept current on every write. A keystroke is one SIMD
  substring scan (`memchr`, already in the build through `adblock`) over
  dense entries, with top-k selection: about 0.3 ms for 10,000 pages.
- **History comes from the core.** `Core` queues a visit when a normal tab
  finishes loading and a title update when a title arrives after the load.
  The queue holds at most 256 updates. Private tabs never queue anything.
  The shell takes the queue with `take_history_updates` and records it on a
  background thread.
- **Burn:** `Command::Burn` runs a new `Effect::ClearWebsiteData`
  (`EnginePort::clear_website_data`) first. If it fails, nothing changes and
  the user is told. Then it closes every tab, forgets closed tabs, and
  clears website data again, because live pages could write cookies and
  storage until they closed. If only that last clear fails, the browser is
  empty and `BurnIncomplete` asks the user to burn again. The
  shell also clears history and deletes the saved session. Bookmarks and
  settings are kept. **Erase all data** (`DataStore::erase`) goes further:
  it deletes the key first, so any leftover copy of the file is unreadable,
  then the database files.

## Consequences

- Page structure (row counts, visit counts, timestamps, value lengths) is
  visible to someone with the file. URLs and titles are not. This is the
  accepted cost of not using SQLCipher. Timestamps are needed for ranking
  and eviction without decrypting every row.
- One crypto stack (RustCrypto) for all platforms. SQLite is built from
  source, adding about 1 MB to the binary. That is less than SQLCipher with
  OpenSSL.
- The secure store must be available before the data store opens. If it
  fails, history and bookmarks are unavailable, not silently unencrypted.
- Losing the key (app reinstall, Keychain reset) makes old rows unreadable.
  They are skipped and evicted over time.
- Burn spans two objects: the shell calls `BrowserCore` burn first, then
  `BrowserData::clear_history` on the same serial background queue that
  records visits, so a visit taken before the burn cannot be written after
  it. A crash between the two steps can keep history; a persisted
  burn-pending marker is a follow-up.
- `BrowserData::suggest` never waits for the store lock, so it is safe on
  the UI thread. While the store is busy or not warmed up it returns no
  suggestions.
- There is no setting to turn history off yet. Adding one needs care:
  rule 3 says privacy defaults must be the most private, and the default
  for history is to keep it.
