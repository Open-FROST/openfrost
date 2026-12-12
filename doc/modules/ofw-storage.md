# ofw-storage

This page covers the desktop wallet storage crate in `wallet/crates/ofw-storage`. The crate seals
wallet state into one whole-file ChaCha20-Poly1305 log per generation directory under an
`ofw-keyslot` format 1 keyring. It also implements macOS Keychain FFI, password and keychain
unlock flows, and `ofw_tls::PinStore`.

The crate root enables `#![deny(unsafe_op_in_unsafe_fn)]`, `#![deny(clippy::undocumented_unsafe_blocks)]`
and `#![warn(missing_docs)]`. Every pure-Rust submodule and both fuzz targets declare
`#![forbid(unsafe_code)]`. Unsafe FFI stays isolated to `src/fs_unix.rs`, `src/mac_cf.rs`,
`src/mac_keychain.rs` and test-only `src/mac_tests.rs`.

## Directory layout and filesystem rules (`fs_unix.rs`, `fs_atomic.rs`, `root.rs`)

Each desktop wallet lives inside one dedicated directory owned by the current user.

```text
<wallet_dir>/                     (mode 0700, exclusive flock, macOS Time Machine xattr)
  keyring                         (ofw-keyslot format 1 OFKR, mode 0600, <= 192 KiB)
  keyring.tmp                     (atomic staging file for keyring, mode 0600)
  state-<state_gen:016x>/         (mode 0700, active generation directory)
    state                         (sealed OFWS v1 file rewritten whole, mode 0600)
    state.tmp                     (atomic staging file for state, mode 0600)
```

- **Exclusive locking.** `HardenedRoot` opens `<wallet_dir>` with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`
  and takes a non-blocking exclusive `flock`. A second opener fails with `StorageError::InUse`.
  `Drop` calls `unlock` explicitly before closing the descriptor.
- **Ownership and link checks.** Every file open checks `symlink_metadata` and post-open `fstat`
  metadata. Reads, writes and replacements require a regular file with `nlink == 1`, matching
  `uid == geteuid()` and unchanged `(dev, ino)`. Symlinks, FIFOs and hard links fail closed
  without blocking.
- **Atomic durability.** Live writes stage into `state.tmp` or `keyring.tmp` with `create_new(true)`
  and mode `0o600`, then run `file.sync_all()`. Next come pre-rename `dir_fd.sync_all()`, `rename`
  and post-rename `dir_fd.sync_all()`. Pre-rename failures roll back memory and leave disk
  untouched. Post-rename `sync_all` failures align memory with disk and poison further writes until
  reopen.
- **Verified erasure.** `erase_dir_verified` and `HardenedRoot::erase_locked_dir` verify
  `(dev, ino)` before removing directories. Single-link owned regular files are zero-wiped and
  synced before unlinking. Hard-linked files are unlinked without modifying shared external targets.
- **Time Machine exclusion.** On macOS, `HardenedRoot` sets the extended attribute
  `com.apple.metadata:com_apple_backup_excludeItem` on the open directory descriptor via `fsetxattr`
  (decision 22). Unsupported filesystems surface `BackupWarning::TimeMachineExclusionFailed`
  without blocking unlock.

## Sealed format (`record.rs`, `codec/`, `seal.rs`)

Each generation directory holds one `OFWS` v1 envelope rewritten whole on every write (decision 2).

- **Outer envelope (`OFWS` v1).** Bytes are `OFWS` (4 bytes), version `1` (1 byte), a non-zero
  random 12-byte nonce, ciphertext and a 16-byte Poly1305 tag. The 19-byte AEAD associated data
  holds `OFWS\x01state\x00` followed by `state_gen` as little-endian `u64`. `StateKey` already
  binds `store_id` inside `ofw-keyslot`, so cross-store and cross-generation swaps fail
  authentication.
- **Inner log (`OFWL` v1).** The decrypted plaintext starts with `OFWL` (4 bytes), version `1`
  (1 byte), a 21-byte `RekeyClock`, `next_seq` (`u64 >= 1`) and `record_count` (`u32`). Each
  record holds strictly increasing `seq` (`1 <= seq < next_seq`), a 1-byte kind tag, a 4-byte
  little-endian payload length and payload bytes.
- **Record kinds and limits.** Total plaintext stays within 18 MiB (`MAX_PLAINTEXT_BYTES`), and
  the outer file stays within 18 MiB plus 64 bytes (`MAX_SEALED_FILE_BYTES`).
  - `0x01` (`Snapshot`) holds at most one canonical snapshot up to 16 MiB.
  - `0x02` (`TlsPin`) holds up to 256 unique pins with port, canonical `ServerName`, kind (`1`
    leaf or `2` SPKI) and 32-byte SHA-256 digest.
  - `0x04` (`ScopedSecret`) holds up to 32 unique keys with values up to 4 KiB decoded directly
    into `ofw_secret::Secret`.
  - `0x05` (`ConfigBlob`) holds up to 64 unique keys with opaque values up to 64 KiB.
  - `0x06` (`AppendedEvent`) holds up to 4,096 retained append-only entries with payloads up to
    64 KiB.
- **Pre-allocation bounds.** `decode_plaintext` checks remaining slice bytes and per-kind caps
  before allocating any collection or `Secret`. Non-canonical hostnames, duplicate unique keys,
  invalid `RekeyClock` flags and trailing bytes fail closed with `FormatError`.

## Keychain items and unlock flows (`keychain.rs`, `floor.rs`, `mac_*.rs`, `unlock*.rs`, `wallet_*.rs`)

`KeychainBackend` injects platform keychain storage so default tests use `MemoryKeychain` with
zero live OS keychain writes. `NoKeychain` disables keychain storage and version-floor checks for
explicit password-only environments. Real keychains always return `supports_floor() == true` so a
locked or unavailable keychain fails closed rather than bypassing rollback checks.

- **Service domains.** `KeychainDomain::UnlockSecret` uses `org.openfrost.wallet.unlock` and
  `KeychainDomain::VersionFloor` uses `org.openfrost.wallet.floor`. `MacKeychain::with_service_prefix`
  overrides the reverse-DNS prefix for isolated testing.
- **Account schema.** Live keychain unlock slots use `pwslot.<store_id>.<slot_id>`, staying
  separate from `ofw-keyslot`'s reserved `ks.<store_id>.` prefix for future native `0x06` factors.
  Crash-safe creation staging uses `staging.<sha256(canonical_path)>`. Desktop version floors use
  `floor.<store_id>` with 8-byte little-endian monotone values.
- **macOS Security attributes.** Every `SecItemAdd`, `SecItemCopyMatching`, `SecItemUpdate` and
  `SecItemDelete` dictionary sets `kSecAttrSynchronizable = kCFBooleanFalse`, preventing iCloud
  Keychain sync. Add and update dictionaries set `kSecAttrAccessibleWhenUnlockedThisDeviceOnly`.
  `kSecUseDataProtectionKeychain` is omitted so ad-hoc signed development builds and Developer ID
  notarized builds both work without provisioning-profile entitlements.
- **Runtime type checks.** `mac_cf.rs` checks `CFGetTypeID` before every `CFData`, `CFString`,
  `CFArray` and `CFDictionary` read. `cf_data_to_secret` copies bytes straight from
  `CFDataGetBytePtr` into a bounded `ofw_secret::Secret` and releases the `CFData` object.
- **Keychain unlock and crash staging.** A keychain unlock slot draws 32 random bytes from
  `ofw_os::random_bytes` into a `Secret` and pushes 64 lowercase hex nibbles directly into
  `ofw_keyslot::Password::push`. Creation stages the 32-byte secret under `staging.<hash>` before
  touching disk, promotes to `pwslot.<store_id>.<slot_id>` after `Store::create`, and deletes the
  staging item. If power fails between keyring rename and promotion, `open_with_keychain` opens
  with the staged secret and promotes on verification.
- **Floor preservation on erase.** `erase_wallet` takes the exclusive directory lock, deletes
  matching `pwslot.*` and `staging.*` items, and zero-wipes and removes `<wallet_dir>`.
  `erase_wallet` preserves `VersionFloor` items so archived copies of an erased store cannot bypass
  the recorded floor.
- **Persistent TLS pins.** `OpenedWallet::pin_store` returns `WalletPinStore` implementing
  `ofw_tls::PinStore`. `record_first_use` refuses overwrites, commits atomically to `state`, and
  rolls back memory on pre-rename disk errors.

## Secrets in memory

Every secret type omits `Clone`, omits `Copy`, omits `Display` and redacts `Debug`. Error types
carry no file paths, account names, secret bytes or secret lengths.

| Type | Backing storage | Wipe point | Proof |
| --- | --- | --- | --- |
| Keychain unlock secret (`32` B) | `ofw_secret::Secret` | `Drop` after staging or open | `Secret::drop` (`ofw-secret`), `tests_canary` |
| Keychain hex password (`64` B) | `ofw_keyslot::Password` (`Secret`) | `Drop` after keyslot call | `ofw-keyslot` `password::tests` via `drop-hook` |
| Active `StateKey` (`32` B) | `ofw_secret::Secret` in `WalletStates` | `adopt`, `lock()` and `Drop` | `tests_lifecycle_ops` via `drop-hook` |
| `OFWL` plaintext buffer | Exact-capacity `ofw_secret::Secret` | `Drop` right after in-place AEAD | `tests_codec` via `ofw_secret::watch` |
| `ScopedSecret` values (`<= 4` KiB) | `ofw_secret::Secret` in `BTreeMap` | Overwrite, remove, `lock()` and `Drop` | `tests_lifecycle_ops` via `drop-hook` |
| `MemoryKeychain` stored items | `ofw_secret::Secret` in `BTreeMap` | Overwrite, delete and `Drop` | `Secret::drop` (`ofw-secret`), `floor::tests` |

### Residuals

These copies live inside OS frameworks, vendored crypto crates or Rust stack moves that this crate
cannot safely wipe.

- **CoreFoundation `CFData`.** `cf_data_from_bytes` allocates an immutable `CFData` inside
  CoreFoundation's heap for `SecItemAdd` and `SecItemUpdate`. `SecItemCopyMatching` also returns a
  CoreFoundation `CFData` buffer. `CfOwned::drop` calls `CFRelease`, while CoreFoundation does not
  guarantee volatile zeroing before freeing those heap allocations.
- **Stack and register temporaries.** `secret_32_to_password` pushes individual nibbles through
  CPU registers and stack slots. `ChaCha20Poly1305` runs in place inside `Secret`. The vendored
  `chacha20poly1305`, `chacha20` and `poly1305` crates leave SIMD and round temporaries on the stack
  (see `doc/modules/ofw-keyslot.md`). `ofw-storage` enables `poly1305`'s `zeroize` feature so
  Poly1305 key and accumulator state wipe on drop.
- **Keyslot crypto residuals.** Keyring creation, opening and re-keying delegate to `ofw-keyslot`,
  whose HPKE, P-256, HKDF, SHA-256 and Argon2id stack residuals appear in
  `doc/modules/ofw-keyslot.md`.

## Tests and fuzz targets

- **Unit tests (`wallet/crates/ofw-storage/src/`).** Default `cargo test` runs 37 deterministic
  tests with zero live OS keychain writes. Tests cover OS entropy, `MemoryKeychain`, `NoKeychain`,
  `KeychainFloor`, CoreFoundation type guards and `Security.framework` dictionary attributes.
  Filesystem tests cover `0700`/`0600` modes, `flock`, symlinks, hard links, FIFOs, sync faults,
  verified erasure and Time Machine xattrs. Storage tests cover `OFWL`/`OFWS` round-trips, bit
  flips, `DropHook` wipes, lifecycle flows, `PinStore` and canary redaction.
- **Isolated live macOS Keychain test.** `mac_tests::live_mac_keychain_round_trip_isolated` is
  marked `#[ignore]`. The smoke test uses a random service prefix and removes test items on `Drop`.
  Run `cargo test -p ofw-storage -- --ignored` to execute the smoke test.
- **Fuzz targets (`wallet-tools/fuzz/`).** `storage_plaintext_parse` fuzzes `fuzz_decode_plaintext`
  and checks deterministic re-encoding. `storage_unseal` fuzzes `fuzz_unseal_state` across raw
  inputs and mutated valid `OFWS` envelopes. Run `cargo +nightly fuzz check --fuzz-dir .` inside
  `wallet-tools/fuzz/`.
