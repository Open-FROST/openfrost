# ofw-storage

This page covers the desktop wallet storage crate in `wallet/crates/ofw-storage`. The crate seals
wallet state into one whole-file ChaCha20-Poly1305 log per generation directory under an
`ofw-keyslot` format 1 keyring. It also implements macOS Keychain FFI, password and keychain
unlock flows, and `ofw_tls::PinStore`.

The crate root enables `#![deny(unsafe_op_in_unsafe_fn)]`, `#![deny(clippy::undocumented_unsafe_blocks)]`
and `#![warn(missing_docs)]`. Every pure-Rust submodule and both fuzz targets declare
`#![forbid(unsafe_code)]`. Unsafe FFI stays isolated to `src/fs_unix.rs`, `src/mac_cf.rs`,
`src/mac_keychain.rs` and test-only `src/mac_tests.rs`.

## Directory layout and filesystem rules (`fs_unix.rs`, `fs_open.rs`, `fs_atomic.rs`, `root.rs`)

Each desktop wallet lives inside one dedicated `0700` directory owned by the current user.

```text
<wallet_dir>/                     (mode 0700, exclusive flock, macOS Time Machine xattr)
  keyring                         (ofw-keyslot format 1 OFKR, mode 0600, <= 192 KiB)
  keyring.tmp                     (atomic staging file for keyring, mode 0600)
  state-<state_gen:016x>/         (mode 0700, active generation directory)
    state                         (sealed OFWS v1 file rewritten whole, mode 0600)
    state.tmp                     (atomic staging file for state, mode 0600)
```

- **Path validation.** `validate_no_follow_path` rejects empty paths, embedded NUL bytes, trailing
  `/` separators and `.` or `..` final components before `symlink_metadata` or `open`. Trailing
  slashes and dot segments therefore cannot bypass `O_NOFOLLOW` on symlinked wallet paths.
- **Exclusive locking and canonical anchoring.** `HardenedRoot::open_existing` opens `<wallet_dir>`
  with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK`, checking `uid == geteuid()` and
  `mode & 0o077 == 0`. It takes a non-blocking exclusive `flock` and anchors the canonical path. A
  second opener fails with `StorageError::InUse`. `Drop` calls `unlock` before closing the
  descriptor. `HardenedRoot::open_existing` performs zero writes, so `probe_wallet` stays free of
  side effects.
- **Empty directory creation and mode tightening.** `create_wallet` requires a new or empty owned
  directory. `HardenedRoot::create_empty` tightens any permissive empty directory to `0700` via
  `fchmod` after locking and flushes the parent directory entry on creation.
- **Ownership, link and identity checks.** Every file open checks `symlink_metadata` and post-open
  `fstat` metadata. Each file must be regular with `nlink == 1`, `uid == geteuid()`,
  `mode & 0o077 == 0` and unchanged `(dev, ino)`. `HardenedRoot` and `WalletStates` verify
  `(dev, ino)` against the held `dir_fd` before path operations. `WalletStates::read_and_unseal`
  also opens `state-<state_gen>` with `open_dir_hardened` before reading `state`.
- **Atomic durability.** Live writes stage into `state.tmp` or `keyring.tmp` with
  `create_new(true)` and mode `0o600`, then run `file.sync_all()`. Next come pre-rename
  `dir_fd.sync_all()`, `rename` and post-rename `dir_fd.sync_all()`. Pre-rename failures roll back
  memory and leave disk untouched. Post-rename `sync_all` failures align memory with disk and
  poison further writes until reopen. `States::adopt` removes any leftover `state.tmp` file.
- **Allowlisted wallet erasure.** `erase_wallet` requires a parseable format 1 desktop `keyring`,
  failing closed on non-wallet directories or read errors. It erases only allowlisted wallet
  entries (`keyring`, `keyring.tmp`, `state-<16 hex>/{state,state.tmp}`) through `*at` descriptors
  anchored to the locked `root_fd`. Each single-link owned regular file is zero-wiped (up to
  32 MiB) and synced before unlinking, propagating wipe errors instead of ignoring failures.
  Hard-linked files are unlinked without modifying external targets. `fs::remove_dir` then fails
  closed if unrelated user files remain, and successful removal syncs the parent directory.
  `erase_wallet` is an unauthenticated local cleanup keyed on the verified `keyring` header and has
  no separate erase-in-progress marker.
- **Time Machine exclusion.** On macOS, `create_wallet` and post-keyring-check `open_with_*` set
  `com.apple.metadata:com_apple_backup_excludeItem` on the open directory descriptor via
  `fsetxattr` (decision 22). Unsupported filesystems surface
  `BackupWarning::TimeMachineExclusionFailed` without blocking unlock.

## Sealed format (`record.rs`, `codec/`, `seal.rs`)

Each generation directory holds one `OFWS` v1 envelope rewritten whole on every write (decision 2).

- **Outer envelope (`OFWS` v1).** Bytes are `OFWS` (4 bytes), version `1` (1 byte), a non-zero
  random 12-byte nonce, ciphertext and a 16-byte Poly1305 tag (33 bytes of overhead). The 19-byte
  AEAD associated data holds `OFWS\x01state\x00` followed by `state_gen` as little-endian `u64`.
  `StateKey` binds `store_id` inside `ofw-keyslot`, so cross-store and cross-generation swaps fail
  authentication. `VersionFloor` tracks `keyring.generation`, so a local writer with directory
  access can revert `state` within the same generation until the next re-key advances the floor.
- **Inner log (`OFWL` v1).** The decrypted plaintext starts with `OFWL` (4 bytes), version `1`
  (1 byte), a 21-byte `RekeyClock`, `next_seq` (`u64 >= 1`) and `record_count` (`u32`).
  `unix_to_clock` derives both `latest_clock` seconds and UTC `confirmed_day` from `now_unix`.
  `validate_clock` requires `latest_clock >= rekey_clock >= 0`. Each record holds strictly
  increasing `seq` (`1 <= seq < next_seq`), a 1-byte kind tag, a 4-byte little-endian payload
  length and payload bytes.
- **Record kinds, section budgets and limits.** Total plaintext fits within 18 MiB
  (`MAX_PLAINTEXT_BYTES`), and the outer file fits within 18 MiB plus 33 bytes
  (`MAX_SEALED_FILE_BYTES`). A compile-time assertion guarantees that worst-case valid `WalletData`
  fits strictly inside 18 MiB.
  - `0x01` (`Snapshot`) holds at most one canonical snapshot up to 16 MiB.
  - `0x02` (`TlsPin`) holds up to 256 unique pins with port, canonical `ServerName`, kind (`1`
    leaf or `2` SPKI) and 32-byte SHA-256 digest.
  - `0x04` (`ScopedSecret`) holds up to 32 unique keys with values up to 4 KiB decoded directly
    into `ofw_secret::Secret`.
  - `0x05` (`ConfigBlob`) holds up to 64 unique keys, up to 64 KiB each, within a 1 MiB combined
    encoded budget (`MAX_CONFIGS_SECTION_BYTES`).
  - `0x06` (`AppendedEvent`) holds up to 4,096 entries, up to 64 KiB each, within a 768 KiB
    combined encoded budget (`MAX_EVENTS_SECTION_BYTES`). `OpenedWallet::prune_events_before`
    atomically compacts older events to reclaim log space.
- **Pre-allocation bounds.** `decode_plaintext` and `measure_plaintext` enforce remaining slice
  bytes, per-kind limits and section budgets before allocating any collection or `Secret`.
  Non-canonical hostnames, duplicate unique keys, invalid `RekeyClock` fields and trailing bytes
  fail closed with `FormatError`.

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
- **macOS login-keychain semantics.** Every `SecItemAdd`, `SecItemCopyMatching`, `SecItemUpdate`
  and `SecItemDelete` dictionary sets `kSecAttrSynchronizable = kCFBooleanFalse`, preventing iCloud
  Keychain sync. `kSecUseDataProtectionKeychain` is omitted so ad-hoc signed development builds and
  Developer ID notarized builds work without provisioning-profile entitlements. Items therefore
  live in macOS's legacy file-based login keychain, protected by the login-keychain password and
  ACLs. On that legacy keychain, `Security.framework` ignores `kSecAttrAccessible`, so
  `ThisDeviceOnly` non-migration waits for signed `kSecUseDataProtectionKeychain` builds. Queries
  also search the user's keychain search list.
- **Runtime type checks and listing caps.** `mac_cf.rs` checks `CFGetTypeID` before every `CFData`,
  `CFString`, `CFArray` and `CFDictionary` read. `cf_data_to_secret` borrows `CfTypeRef` and copies
  bytes straight into a bounded `ofw_secret::Secret`, while `MacKeychain::get` drops `CfOwned` to
  call `CFRelease`. `cf_string_to_string` caps UTF-16 length before allocating. `parse_account_list`
  caps results at `4,096` entries and skips stray items whose `kSecAttrAccount` is absent or fails
  `validate_account`.
- **Keychain creation and crash staging.** `create_wallet` checks `supports_floor()` before
  creating directories, acquires `HardenedRoot`'s exclusive `flock` on an empty directory and
  confirms `Start::Empty` before staging `staging.<hash>`. `Keychain` and
  `KeychainWithPasswordFallback` enroll the keychain slot first via `Store::create`, promote
  `staging.<hash>` to `pwslot.<store_id>.<slot_id>` and delete `staging.<hash>`.
  `KeychainWithPasswordFallback` then enrolls the fallback password slot via `Store::add`, rolling
  back newly created files and unlock items cleanly on definite uncommitted failures. Stale
  `staging.<hash>` items are swept on password-only creation, non-matching keychain opens and
  verified opens.
- **Monthly re-key and orphan sweeps.** `run_monthly_rekey` checks `is_rekey_due(now_unix)` before
  calling `Rekey::Monthly` and returns `Ok(false)` when no rotation is due. `replace_password_slot`
  sweeps orphaned `pwslot.*` items only after a verified commit while the session stays unlocked.
- **Version floor concurrency and recovery.** `KeychainFloor::raise` serializes concurrent
  in-process raises with a process-wide mutex and relies on `HardenedRoot`'s exclusive `flock`
  across processes. `KeychainFloor::read` maps wrong-length or `KeychainError::InvalidData` floor
  items to `Ok(None)` so `ofw-keyslot` triggers `MissingFloor` user confirmation.
- **Floor preservation on erase.** `erase_wallet` preserves `VersionFloor` items so archived copies
  of an erased store cannot bypass the recorded floor.
- **Persistent TLS pins.** `OpenedWallet::pin_store` returns `WalletPinStore` implementing
  `ofw_tls::PinStore`. `record_first_use` refuses overwrites, commits atomically to `state` and
  rolls back memory on pre-rename disk errors.

## Secrets in memory

Every secret type omits `Clone`, omits `Copy`, omits `Display` and redacts `Debug`. Error types
carry no file paths, account names, secret bytes or secret lengths.

| Type | Backing storage | Wipe point | Proof |
| --- | --- | --- | --- |
| Keychain unlock secret (`32` B) | `ofw_secret::Secret` | `Drop` after draw or CF copy | `entropy::tests` and `mac_tests` via `drop-hook` |
| Keychain hex password (`64` B) | `ofw_keyslot::Password` (`Secret`) | `Drop` after keyslot call | `ofw-keyslot` `password::tests` via `drop-hook` |
| Active `StateKey` (`32` B) | `ofw_secret::Secret` in `WalletStates` | `lock()`, `adopt` and `Drop` | `tests_lifecycle_ops` (`lock()`) via `drop-hook` |
| `OFWL` plaintext buffer | Exact-capacity `ofw_secret::Secret` | `Drop` right after in-place AEAD | `tests_codec` via `ofw_secret::watch` |
| `ScopedSecret` values (`<= 4` KiB) | `ofw_secret::Secret` in `BTreeMap` | Overwrite, remove, `lock()` and `Drop` | `tests_lifecycle_ops` (overwrite, `lock()`) via `drop-hook` |
| `MemoryKeychain` stored items | `ofw_secret::Secret` in `BTreeMap` | Overwrite, delete and `Drop` | `floor::tests` (overwrite) via `drop-hook` |

### Residuals

These copies live inside OS frameworks, filesystems, vendored crypto crates or Rust stack moves
that this crate cannot safely wipe.

- **CoreFoundation `CFData`.** `cf_data_from_bytes` allocates an immutable `CFData` inside
  CoreFoundation's heap for `SecItemAdd` and `SecItemUpdate`. `SecItemCopyMatching` also returns a
  CoreFoundation `CFData` buffer. `CfOwned::drop` calls `CFRelease`, while CoreFoundation does not
  guarantee volatile zeroing before freeing those heap allocations.
- **Copy-on-write filesystems and flash storage.** Zero-wiping during erasure overwrites logical
  file bytes before unlinking. Copy-on-write filesystems (such as APFS snapshots) and SSD wear
  leveling can still retain earlier ciphertext blocks on physical media.
- **Stack and register temporaries.** `secret_32_to_password` pushes individual nibbles through
  CPU registers and stack slots. `ChaCha20Poly1305` runs in place inside `Secret`. The vendored
  `chacha20poly1305`, `chacha20` and `poly1305` crates leave SIMD and round temporaries on the
  stack (see `doc/modules/ofw-keyslot.md`). `ofw-storage` enables `poly1305`'s `zeroize` feature so
  Poly1305 key and accumulator state wipe on drop.
- **Keyslot crypto residuals.** Keyring creation, opening and re-keying delegate to `ofw-keyslot`,
  whose HPKE, P-256, HKDF, SHA-256 and Argon2id stack residuals appear in
  `doc/modules/ofw-keyslot.md`.

## Tests and fuzz targets

- **Unit tests (`wallet/crates/ofw-storage/src/`).** Default `cargo test` runs 51 deterministic
  tests on macOS (44 on non-macOS Unix) with zero live OS keychain writes. Keychain tests cover OS
  entropy, `MemoryKeychain`, `NoKeychain`, `KeychainFloor`, CoreFoundation type guards and
  `Security.framework` dictionary attributes. Filesystem tests cover path validation, `0700`/`0600`
  modes, `flock`, symlinks, hard links, FIFOs, sync faults, allowlisted erasure and Time Machine
  xattrs. Storage tests cover `OFWL`/`OFWS` round-trips, all-bit flips, section budgets, event
  pruning, `DropHook` wipes, staging locks, lifecycle flows, `PinStore` and canary redaction.
- **Isolated live macOS Keychain test.** `mac_tests::live_mac_keychain_round_trip_isolated` is
  marked `#[ignore]`. The smoke test uses a random service prefix and removes test items on `Drop`.
  Run `cargo test -p ofw-storage -- --ignored` to execute the smoke test.
- **Fuzz targets (`wallet-tools/fuzz/`).** The crate gates `fuzz_decode_plaintext`,
  `fuzz_unseal_state`, `fuzz_seal_empty` and `fuzz_seal_raw` behind the `fuzzing` feature.
  `storage_plaintext_parse` fuzzes `fuzz_decode_plaintext` and asserts deterministic re-encoding.
  `storage_unseal` fuzzes `fuzz_unseal_state` across raw inputs, mutated envelopes and valid-tag
  plaintexts while asserting wrong `state_gen` AAD rejection. Run
  `cargo +nightly fuzz check --fuzz-dir .` inside `wallet-tools/fuzz/`.
