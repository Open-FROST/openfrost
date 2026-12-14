# ofw-storage

This page covers the desktop wallet storage crate in `wallet/crates/ofw-storage`. The crate seals
wallet state into one whole-file ChaCha20-Poly1305 log per generation directory under an
`ofw-keyslot` format 1 keyring. It also implements macOS Keychain FFI, password and keychain
unlock flows, and `ofw_tls::PinStore`.

[ofw-storage-protocol.md](ofw-storage-protocol.md) lists every step of create, create rollback
and erase, with the invariants that hold after a crash at any step.

The crate root enables `#![deny(unsafe_op_in_unsafe_fn)]`,
`#![deny(clippy::undocumented_unsafe_blocks)]` and `#![warn(missing_docs)]`. Every pure-Rust
submodule and both fuzz targets declare `#![forbid(unsafe_code)]`. Unsafe FFI stays isolated to
`src/fs_unix.rs` with its `src/fs_unix/time_machine.rs`, `src/mac_cf.rs`, `src/mac_keychain.rs`
and test-only `src/mac_tests.rs`.

## Directory layout and filesystem rules (`layout.rs`, `fs_*.rs`, `root.rs`, `dir_origin.rs`)

Each desktop wallet lives inside one dedicated `0700` directory owned by the current user.

```text
<wallet_dir>/                     (mode 0700, exclusive flock, macOS Time Machine xattr)
  keyring                         (ofw-keyslot format 1 OFKR, mode 0600, <= 192 KiB)
  keyring.tmp                     (atomic staging file for keyring, mode 0600)
  state-<state_gen:016x>/         (mode 0700, active generation directory)
    state                         (sealed OFWS v1 file rewritten whole, mode 0600)
    state.tmp                     (atomic staging file for state, mode 0600)
  erase                           (erase-pending record "OFERASE1", only while erasing)
  erase.tmp                       (atomic staging file for the record, mode 0600)
```

- **Path validation.** `validate_no_follow_path` rejects empty paths, embedded NUL bytes, trailing
  `/` separators and `.` or `..` final components before `symlink_metadata` or `open`. Trailing
  slashes and dot segments therefore cannot bypass `O_NOFOLLOW` on symlinked wallet paths.
- **Exclusive locking and canonical anchoring.** `HardenedRoot::open_existing` reads the folder's
  `lstat` first and requires `uid == geteuid()` and exact `0700` permission and special bits. Any
  other mode fails with `StorageError::PermissionsChanged`, also for a folder that the owner can't
  read. It then opens `<wallet_dir>` with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK` and checks the
  mode again. After the user confirms, `repair_wallet_permissions` sets the mode back to `0700`
  through the locked descriptor. The repair requires a valid erase record or a `keyring` that
  parses. On macOS, it opens a folder that the owner may only search with `O_SEARCH`. It adds a
  missing owner search bit for the check, and puts the old mode back when the check fails. A
  folder without the owner's read and search bits opens no descriptor, and the user restores the
  bits outside the app. Open takes a non-blocking exclusive `flock` and anchors the canonical
  path. A second opener fails with `StorageError::InUse`. `Drop` calls `unlock` before closing the
  descriptor. `HardenedRoot::open_existing` performs zero writes, so `probe_wallet` stays free of
  side effects.
- **Empty directory creation and mode tightening.** `create_wallet` requires a new owned directory,
  or an existing one that holds only an interrupted create's leftovers. Those leftovers are a
  non-directory `keyring.tmp` and `state-<16 hex>` directories that `ofw_keyslot::start`'s sweep
  can clean. Such a directory belongs to this user. When the owner may list the directory, it
  holds only `state` and `state.tmp` entries. Each entry is a symlink, or a regular file that this
  user owns. The sweep runs under the lock. It gives an owned state directory `0700` and an owned
  single-link file the owner's write bit before the wipe. Before the sweep wipes an entry,
  `fstatat` checks the entry's type and links without opening the entry. A hard link, a socket
  or a FIFO only loses its name. A `keyring` refuses with `AlreadyExists`, an `erase` record with
  `ErasePending` and any other entry with `DirectoryNotEmpty`. `HardenedRoot::create_empty` makes
  an absent directory and reads its device and inode with `lstat`. It locks the directory and
  treats the directory as made only when the pair matches. It records the mode in a `DirOrigin`
  and tightens the mode to `0700` through the locked descriptor. A directory that the owner may
  not list gets the owner's read and search bits for the entry check. A failed check puts the old
  mode back. New folders get exactly `0700` and new files exactly `0600` under any umask that
  lets create open the new folder, each through a descriptor. Other systems need the owner's read
  bit for the open, and macOS needs the owner's search bit. Under a umask that clears the needed
  bit, create removes the folder that create made and returns `RestrictiveUmask`. Create excludes the folder from backups right after the lock, before the
  sweep. A failure
  before the lock leaves the directory, because another session may hold the lock. A later
  failure runs `DirOrigin::restore` under the lock. After a definite create failure,
  `DirOrigin::restore` removes a directory that create made. A found directory gets back its mode,
  and loses the exclusion only when create added the attribute. Restore refuses a directory that
  still holds an entry, so creation leftovers stay private until the next create. The mode goes
  back even when the exclusion removal fails.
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
  Every removal of `keyring.tmp`, `state.tmp` or a `state-<16 hex>` directory runs through `*at`
  calls on the locked descriptor. A state directory loses only `state` and `state.tmp`, and any
  other entry makes the final `unlinkat` fail. No removal follows a path or descends further.
- **Close on exec.** Every descriptor that `openat` returns carries `O_CLOEXEC`, so a child
  process never inherits a wallet descriptor.
- **Resumable erase (`wallet_erase.rs`, `erase_record.rs`).** `erase_wallet` follows design 24's
  record rule. A fresh erase requires a parseable format 1 desktop `keyring`, so a non-wallet
  directory fails closed. The steps run in this order.
  1. Write and sync the record `erase` (exactly `OFERASE1`) through `erase.tmp` and a rename.
  2. Prove ownership (`erase_owner.rs`). A live `pwslot` item opens this keyring at or above the
     floor, the registry lists this folder, or a staging item opens this keyring. A missing floor
     counts as confirmed. The keyring header isn't authenticated, so a forged keyring never costs
     another wallet its unlock item. Delete the store's `pwslot.<store>.*` items and the staging
     items that open the keyring only when the registry lists no other folder (ADR 49). Then
     delete the folder's own `staging.<hash>` item and the folder's registration, last. A
     keychain error or another failure that can pass stops erase with the record kept. Orphaned
     items go first and the authenticating items last, so a retry can authenticate again.
  3. Zero-wipe (up to 32 MiB per file) and unlink only `state-<16 hex>/{state,state.tmp}`,
     `keyring.tmp`, `keyring` and `erase.tmp` through `*at` calls on the locked descriptor.
     Hard-linked files are unlinked without changes to their targets.
  4. Delete the record, last. The directory stays, because erase can't prove that the wallet
     made the directory. The caller can remove the empty directory.

  While the record exists, `probe_wallet` reports `WalletProbe::ErasePending`, and every open and
  create refuses with `StorageError::ErasePending`. A failure before the record's `rename` leaves
  the whole wallet. A failure after that leaves the record, and the next `erase_wallet` call
  resumes. A resumed erase skips the proof of ownership only for a missing keyring, or one whose
  first byte is zero because the wipe began. Any other unparseable keyring stops the resumed erase
  with the record kept. Unrelated user files
  stay in the directory. Create, open, probe and erase check the record through one function,
  `read_erase_record`. Other content in `erase` is reported as `Io("erase_record", InvalidData)`
  by all four calls, and never read as an erase. Erase doesn't replace the content either,
  because a newer app may have written the entry.
- **Time Machine exclusion.** On macOS, `create_wallet` and post-keyring-check `open_with_*` set
  `com.apple.metadata:com_apple_backup_excludeItem` on the open directory descriptor via
  `fsetxattr` (decision 22). Create sets the attribute before any secret reaches the disk. The
  first `fsetxattr` uses `XATTR_CREATE`, so its success tells create that the attribute is new.
  On `EEXIST` a second call writes the sticky value, and undo keeps the attribute.
  Unsupported filesystems surface `BackupWarning::TimeMachineExclusionFailed` without blocking
  unlock.

## Sealed format (`record.rs`, `codec/`, `seal.rs`)

Each generation directory holds one `OFWS` v1 envelope rewritten whole on every write (decision 2).

- **Outer envelope (`OFWS` v1).** Bytes are `OFWS` (4 bytes), version `1` (1 byte), a non-zero
  random 12-byte nonce, ciphertext and a 16-byte Poly1305 tag. The overhead is 33 bytes. The 19-byte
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

- **Service domains.** `KeychainDomain::UnlockSecret` uses `org.openfrost.wallet.unlock`,
  `KeychainDomain::VersionFloor` uses `org.openfrost.wallet.floor` and
  `KeychainDomain::Directories` uses `org.openfrost.wallet.dirs`.
  `MacKeychain::with_service_prefix` overrides the reverse-DNS prefix for isolated testing.
- **Account schema.** Live keychain unlock slots use `pwslot.<store_id>.<slot_id>`, staying
  separate from `ofw-keyslot`'s reserved `ks.<store_id>.` prefix for future native `0x06` factors.
  Crash-safe creation staging uses `staging.<sha256(canonical_path)>`. Desktop version floors use
  `floor.<store_id>` with 8-byte little-endian monotone values. The folder registry
  (`dir_registry.rs`) holds one `dirs.<store_id>.<sha256(canonical_path)>` item per folder that
  holds a copy of the store. Create registers the folder after the commit, and every open
  registers the folder again.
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
  `validate_account`. Above the cap, a listing fails with `InvalidData`. Open's sweep then reports
  the failure, and erase stops with its record kept. Probe names each item, so the cap never
  affects probe.
- **Keychain creation and crash staging (`wallet_create.rs`, `new_wallet.rs`,
  `keychain_enroll.rs`).** `create_wallet` checks `supports_floor()` before creating directories,
  acquires `HardenedRoot`'s exclusive `flock` and confirms `Start::Empty` before staging
  `staging.<hash>`. Following design 24's enrollment step 5, it reads the staged secret back. The
  first enrollment pass uses the secret in memory, and the second pass uses the readback. After
  `Store::create` commits, the secret goes to `pwslot.<store_id>.<slot_id>`. The staging item is
  deleted only after the promoted item reads back equal in constant time. A failed deletion shows
  in `OpenedWallet::keychain_cleanup_issue`. Staged-secret recovery at open uses the same verified
  promotion, and the open's sweep reports a failed deletion of the staging item. A create that
  commits but can't finish returns `StorageError::CreatedIncomplete`, which names the missing part
  with `Incomplete`. The wallet stays. `FallbackPassword` means the password is missing, and the
  app can offer to add the password. `FallbackCommitted` means the password slot committed and
  the change's cleanup didn't finish. `FallbackUnconfirmed` means the commit is unknown, so the app
  checks the slot count first.
- **Failed creation.** A failed `Store::create` never wipes a file, because `ofw-keyslot` already
  rolled back what it made or couldn't prove ownership. After `Uncertain`, `Damaged` or `Cleanup`
  everything stays, the staging item included. Otherwise the staging item goes, and the
  directory goes back to its prior state once the directory holds nothing. The check reads the
  disk, because `ofw-keyslot` reports a rollback as `NotCommitted` even when one of its wipes
  failed. `KeychainWithPasswordFallback` then enrolls the fallback password via
  `Store::add`. It rolls the new wallet back only on `Password`, `InvalidSlot` or `NotCommitted`,
  where this session still owns the store. The rollback runs the recorded erase. Inside the
  record, the erase deletes the store's `floor.<store_id>` item before the live item. The
  directory goes back to its prior state once the record is gone. A rollback whose record never
  appeared keeps the whole keychain wallet and returns `CreatedIncomplete(FallbackPassword)`. A
  rollback that leaves its record returns `ErasePending`, and the next erase finishes the
  rollback. Any other failure keeps the committed keychain wallet and returns one of the three
  fallback parts of `Incomplete`. Stale `staging.<hash>` items are swept on
  password-only creation, on keychain opens that no password slot can match and on verified opens.
  Every create reports a failed staging deletion through `keychain_cleanup_issue`.
- **Probe.** `probe_wallet` reads nothing secret. It checks each `pwslot` item and the folder's
  staging item by name with `KeychainBackend::contains`, so a probe needs no keychain unlock and
  lists no service. Keychain secrets and user passwords are both password slots. Probe therefore
  reports `has_fallback_password` as `None` unless every password slot has its item. A keyring
  without password slots reports no keychain unlock.
- **Re-keys and orphan sweeps.** Desktop storage re-keys only on an explicit change, such as
  `replace_password_slot` (ADR 49). `replace_password_slot` sweeps orphaned `pwslot.*` items only
  after a verified commit while the session stays unlocked. After each committed change, the
  session reads the floor once more. A floor above the new generation means that another copy
  committed meanwhile. The change then returns `Cleanup(BelowFloor)`, the session locks and no
  sweep runs.
  Open sweeps too. A sweep tries every deletion, and `OpenedWallet::keychain_cleanup_issue`
  reports its first keychain failure while the wallet stays open. A change that commits and then
  locks still updates `generation()`, `state_gen()` and `slot_ids()`. After a `Damaged` or
  `Uncertain` change, the locked session returns `None` from all three, because the commit may
  have happened. The caller reopens the wallet to learn the metadata.
- **State errors.** Open keeps the redacted cause of a failed state load. A missing state reports
  `Io("read_state", NotFound)`, a bad envelope its `FormatError` and a failed tag `AuthFailed`.
- **Version floor concurrency and recovery.** `KeychainFloor::raise` serializes concurrent
  in-process raises with a process-wide mutex. `KeychainFloor::read` maps wrong-length or
  `KeychainError::InvalidData` floor items to `Ok(None)`, so `ofw-keyslot` asks the user to
  confirm `MissingFloor`. Each raise reads the floor back and raises the floor again while the
  stored value is lower. After `Store::open` returns, `settle_floor` reads the floor once more.
  A higher floor refuses the stale copy with `BelowFloor`. A missing floor needs the caller's
  `MissingFloor::Accept`, and a lower or accepted missing floor gets the raise again.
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
- **Cross-process floor raises.** Two processes that open copies of one store in different
  directories hold different directory locks. Their read-compare-set raises can interleave, and the
  later write can lower the floor by one step.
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

- **Unit tests (`wallet/crates/ofw-storage/src/`).** Default `cargo test` runs 132 deterministic
  tests on macOS with zero live OS keychain writes. `StorageDraw` names every random draw, and a
  test traces the draws. `FaultyKeychain` wraps
  `MemoryKeychain` and fails, drops or replaces single calls, so tests reach every create, erase
  and sweep failure path. `FloorRace` lets another copy change the floor item before a floor
  read. The crash harness in `tests_crash.rs` and `tests_crash_erase.rs` fails
  or crashes every numbered call of create, rollback and erase, as
  [ofw-storage-protocol.md](ofw-storage-protocol.md) describes. Each sweep runs in one thread.
  The default run sweeps four representative operations in about a minute on three cores. Run
  `cargo test -p ofw-storage -- --include-ignored every_call_of` for all 25 sweeps. Two sweeps
  run create and erase in a child process under a restrictive umask, `0477` on macOS and `0377`
  elsewhere. A test runs create under the umask `0577` and expects `RestrictiveUmask`. Keychain tests cover OS
  entropy, `MemoryKeychain`, `NoKeychain`, `KeychainFloor`, CoreFoundation type guards and
  `Security.framework` dictionary attributes. Filesystem tests cover path validation, `0700`/`0600`
  modes, `flock`, symlinks, hard links, FIFOs, sync faults, allowlisted erasure and Time Machine
  xattrs. Storage tests cover `OFWL`/`OFWS` round-trips, all-bit flips, section budgets, event
  pruning, `DropHook` wipes, staging locks, lifecycle flows, `PinStore` and canary redaction.
- **Isolated live macOS Keychain test.** `mac_tests::live_mac_keychain_round_trip_isolated` is
  marked `#[ignore]`. The smoke test uses an isolated service prefix from the process ID and the
  clock, and removes test items on `Drop`.
  Run `cargo test -p ofw-storage -- --ignored live_mac_keychain` to execute the smoke test.
- **Fuzz targets (`wallet-tools/fuzz/`).** The crate gates `fuzz_decode_plaintext`,
  `fuzz_unseal_state`, `fuzz_seal_empty` and `fuzz_seal_raw` behind the `fuzzing` feature.
  `storage_plaintext_parse` fuzzes `fuzz_decode_plaintext` and asserts deterministic re-encoding.
  `storage_unseal` fuzzes `fuzz_unseal_state` across raw inputs, mutated envelopes and valid-tag
  plaintexts while asserting wrong `state_gen` AAD rejection. Run
  `cargo +nightly fuzz check --fuzz-dir .` inside `wallet-tools/fuzz/`.
