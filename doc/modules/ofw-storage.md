# ofw-storage

This page covers the desktop wallet storage crate in `wallet/crates/ofw-storage`. The crate seals
wallet state into one whole-file ChaCha20-Poly1305 log per generation directory under an
`ofw-keyslot` format 1 keyring. It also implements macOS Keychain FFI, password and keychain
unlock flows, `ofw_wallet::WalletStore` and `ofw_tls::PinStore`.

[ofw-storage-protocol.md](ofw-storage-protocol.md) lists every step of create, create rollback
and erase, with the invariants that hold after a crash at any step.

The crate root enables `#![deny(unsafe_op_in_unsafe_fn)]`,
`#![deny(clippy::undocumented_unsafe_blocks)]` and `#![warn(missing_docs)]`. Every pure-Rust
submodule and both fuzz targets declare `#![forbid(unsafe_code)]`. Unsafe FFI stays isolated to
`src/fs_unix.rs` with its `src/fs_unix/time_machine.rs`, `src/mac_cf.rs`, `src/mac_keychain.rs`
and test-only `src/mac_tests.rs`.

## Directory layout and filesystem rules (`layout.rs`, `fs_*.rs`, `root.rs`)

Each desktop wallet lives inside one dedicated `0700` directory owned by the current user.

```text
<wallet_dir>/                     (mode 0700, exclusive flock, macOS Time Machine xattr)
  keyring                         (ofw-keyslot format 1 OFKR, mode 0600, <= 192 KiB)
  keyring.tmp                     (atomic staging file for keyring, mode 0600)
  state-<state_gen:016x>/         (mode 0700, active generation directory)
    state                         (sealed OFWS v1 file rewritten whole, mode 0600)
    state.tmp                     (atomic staging file for state, mode 0600)
  erase                           (erase-pending record "OFERASE1", during create and erase)
  erase.tmp                       (atomic staging file for the record, mode 0600)
```

- **Path validation.** `validate_no_follow_path` rejects empty paths, embedded NUL bytes, trailing
  `/` separators and `.` or `..` final components before `symlink_metadata` or `open`. Trailing
  slashes and dot segments therefore cannot bypass `O_NOFOLLOW` on symlinked wallet paths.
- **Exclusive locking and canonical anchoring.** `HardenedRoot::open_existing` reads the folder's
  `lstat` first and requires `uid == geteuid()` and exact `0700` permission and special bits. Any
  other mode fails with `StorageError::PermissionsChanged`, also for a folder that the owner can't
  read. It then opens `<wallet_dir>` with `O_DIRECTORY | O_NOFOLLOW | O_NONBLOCK` and checks the
  mode again. The error names the user's fix, `chmod 700`. Storage never adds an owner bit. After
  the user confirms, `repair_wallet_permissions` clears the group, other and special bits through
  the locked descriptor and syncs the directory so the `0700` mode survives a power loss. A folder
  without an owner bit keeps its mode, and the repair returns
  `PermissionsChanged` again. Open takes a non-blocking exclusive `flock` and anchors the canonical
  path. A second opener fails with `StorageError::InUse`. `Drop` calls `unlock` before closing the
  descriptor. `HardenedRoot::open_existing` performs zero writes, so `probe_wallet` stays free of
  side effects.
- **Partial restores.** Without a keyring or erase record, a generation name of either case or
  `keyring.tmp` makes probe report `WalletProbe::NeedsRecovery`. Both unlock paths return
  `StorageError::NeedsRecovery`. Restore the matching keyring before retrying. An isolated
  `erase.tmp` still permits a new create. Ordinary open preserves other generations even when
  the slot opens. A deferred generation removal appears in `OpenedWallet::cleanup_issue`.
  Only after unsealing the active state does open remove temporary files and set the exclusion.
- **Empty directory creation and mode tightening.** `create_wallet` takes only an absent
  directory or an empty one that this user owns. A regular `erase.tmp` passes too, because a crash
  in the record write leaves the file. A `keyring` refuses with `AlreadyExists`, an `erase` record
  with `ErasePending` and any other entry with `DirectoryNotEmpty`. The entry stays. A found
  folder without an owner bit refuses with `PermissionsChanged`, from its own mode before the open
  and again after the lock.
  `HardenedRoot::create_empty` makes an absent directory and reads its device and inode with
  `lstat`. It locks the directory and treats the directory as made only when the pair matches. It
  then syncs the parent of a made or found directory, because an earlier create may have stopped
  before its sync. A parent that the sync can't open for reading stops create before any change.
  It checks the entries without a mode change, so a refused folder keeps its mode. It then tightens
  a found folder's mode to `0700` through the locked descriptor. New folders get exactly `0700`
  from `mkdir` and new files exactly `0600` from `open`, with no mode change. Each new entry's
  check refuses a umask that clears an owner bit that the entry needs. The entry goes again, and
  create returns `RestrictiveUmask`. A slot change reports `RestrictiveUmask` only for a change
  that never committed. An owner guard's error, such as `BelowFloor`, keeps its own report. A
  failure before the lock leaves the directory, because another session may hold the lock. A
  later failure before the record's rename tries to remove a made directory. If the record
  write and follow-up read both fail, create leaves the folder for probe with `ErasePending`.
  A found directory may retain `erase.tmp`, the `0700` fix and any successful backup exclusion.
- **Ownership, link and identity checks.** Every read open checks `symlink_metadata` before the
  open and `fstat` after the open. The file must be regular with `nlink == 1`,
  `uid == geteuid()` and `mode & 0o077 == 0`, and its `(dev, ino)` must not change. A new file
  comes from an exclusive create with `O_NOFOLLOW` and mode `0600`. Its `fstat` checks both owner
  bits, the type, the link count, the owner and `mode & 0o077 == 0`. No earlier entry exists, so
  the create compares no `(dev, ino)`. The wipe's open checks the type, the link count, the owner
  and `(dev, ino)`. It accepts group and other bits, so erase can still wipe a file whose mode
  changed. `HardenedRoot` and `WalletStates` verify
  `(dev, ino)` against the held `dir_fd` before path operations. `WalletStates::read_and_unseal`
  also opens `state-<state_gen>` with `open_dir_hardened` before reading `state`.
- **State listings.** Both startup and erase count all wallet folder entries, including
  unrelated names. Above 4,096 entries the listing fails with `InvalidData`. Erase collects
  its full list before wiping files, so it never wipes a partial list.
- **Atomic durability.** Live writes stage into `state.tmp` or `keyring.tmp` with
  `create_new(true)` and mode `0o600`, then run `file.sync_all()`. Next come pre-rename
  `dir_fd.sync_all()`, `rename` and post-rename `dir_fd.sync_all()`. Pre-rename failures roll back
  memory and preserve the previous committed file. Post-rename `sync_all` failures align memory
  with disk and poison further writes until reopen. Adoption unlinks `state.tmp` through the
  active directory descriptor. Only an absent name is harmless. Adoption then syncs
  the `state` file descriptor and the active state directory so an unsynced restored `state` file
  or an unsynced `state` rename from a poisoned live write or crash is durable before open hands
  out the wallet.
  Every removal of `keyring.tmp`, `state.tmp` or a `state-<16 hex>` directory runs through `*at`
  calls on the locked descriptor. A state directory loses only `state` and `state.tmp`, and any
  other entry makes the final `unlinkat` fail. No removal follows a path or descends further.
- **Close on exec.** Every descriptor that `openat` returns carries `O_CLOEXEC`, so a child
  process never inherits a wallet descriptor.
- **Resumable erase (`wallet_erase.rs`, `erase_record.rs`).** `erase_wallet` follows design 24's
  record rule. A fresh erase requires a parseable format 1 desktop `keyring`, so a non-wallet
  directory fails closed. Erase checks for a record, reads `keyring` and syncs the descriptor that
  supplied the bytes. The steps then run in this order.
  1. Write and sync the record `erase` (exactly `OFERASE1`) through `erase.tmp` and a rename. A
     resumed erase syncs the found record and then the folder instead.
  2. Prove ownership (`erase_owner.rs`). A live `pwslot` item must open this keyring at or above
     the floor, and a missing floor counts as confirmed. The keyring header isn't authenticated,
     so a forged keyring never costs another wallet its unlock item. With the proof, delete the
     store's `pwslot.<store>.*` items. Every copy of the store shares the items, so the app shows
     `WalletProbe::erase_warning` before asking for confirmation (ADR 49). Every pending record
     receives the warning too. A copy taken during enrollment may share the only unlock item.
     Then delete the folder's own `staging.<hash>` item. A keychain error stops erase with the
     record kept.
     Orphaned items go first and the authenticating items last, so a retry can authenticate again.
  3. Zero-wipe (up to 32 MiB per file) and unlink only `state-<16 hex>/{state,state.tmp}`,
     `keyring.tmp`, `keyring` and `erase.tmp` through `*at` calls on the locked descriptor. The step
     ends with a required directory `sync_all` before the record goes. For `keyring`, the wipe
     zeroes and syncs the 4-byte `OFKR` magic first. It then overwrites and syncs the remaining
     bytes. A power loss thus never leaves a zeroed later sector next to an intact magic. Hard-linked
     files are unlinked without changes to their targets. A regular file in place of a generation
     folder gets the same checks and wipe as a `state` file.
  4. Delete the record, last. The directory stays, because erase can't prove that the wallet
     made the directory. The caller can remove the empty directory.

  While the record exists, `probe_wallet` reports `WalletProbe::ErasePending`, and every open and
  create refuses with `StorageError::ErasePending`. A failure before the record's `rename` leaves
  the whole wallet. After rename, power loss can still leave a locked wallet without a record
  until the directory sync. On resume, erase validates the record and then syncs any `keyring` it
  found, also a half-wiped one. It syncs the record next, and then the folder. All of this comes
  before any proof, deletion or wipe. If one of these syncs fails, erase stops with nothing changed.
  Resume skips ownership proof for a missing keyring or a four-byte magic with one or
  more bytes of `OFKR` replaced by zero. Other parse failures keep the record.
  After unlink, a failed sync can let a power loss restore the record alone. Unrelated
  user files stay in the directory. Create, open, probe and erase check the record through one
  function, `read_erase_record`. The check opens `erase` like every read open, so a `0400` record
  counts too. Such a file with other content is reported as `Io("erase_record", InvalidData)` by
  all four calls, and never read as an erase. Any other entry is reported with the open's own
  kind. Erase doesn't replace the content either, because a newer app may have written the entry.
- **Time Machine exclusion.** On macOS, `create_wallet` and authenticated `open_with_*` set
  `com.apple.metadata:com_apple_backup_excludeItem` on the open directory descriptor via
  `fsetxattr` (decision 22). Create sets the attribute right before its erase record, so a
  failure of the record leaves a found folder excluded too. One `fsetxattr` writes the sticky
  value, whether or not the attribute exists. A failed create keeps the attribute. A failed
  `fsetxattr` only becomes a warning, so every promise of an exclusion holds only after a
  successful `fsetxattr`.
  Unsupported filesystems surface `BackupWarning::TimeMachineExclusionFailed` without blocking
  unlock.

## Sealed format (`record.rs`, `codec/`, `seal.rs`)

Each generation directory holds one `OFWS` v1 envelope rewritten whole on every write (decision 2).

- **Outer envelope (`OFWS` v1).** Bytes are `OFWS` (4 bytes), version `1` (1 byte), a non-zero
  random 12-byte nonce, ciphertext and a 16-byte Poly1305 tag. The overhead is 33 bytes. The 19-byte
  AEAD associated data holds `OFWS\x01state\x00` followed by `state_gen` as little-endian `u64`.
  `StateKey` derives from `store_id` and the master key, which a re-key replaces. The associated
  data binds `state_gen`. Cross-store and post-re-key `state` swaps therefore fail authentication.
  Adding a slot raises `keyring.generation` and the floor, but keeps `state_gen`
  and `StateKey`. A local writer with directory access can revert `state` until the next re-key
  rotates `state_gen` and `StateKey`.
- **Inner log (`OFWL` v1).** The decrypted plaintext starts with `OFWL` (4 bytes), version `1`
  (1 byte), a 21-byte `RekeyClock`, `next_seq` (`u64 >= 1`) and `record_count` (`u32`).
  `unix_to_clock` derives both `latest_clock` seconds and UTC `confirmed_day` from `now_unix`.
  `validate_clock` requires `latest_clock >= rekey_clock >= 0`. Each record holds strictly
  increasing `seq` (`1 <= seq < next_seq`), a 1-byte kind tag, a 4-byte little-endian payload
  length and payload bytes.
- **Record kinds, section budgets and limits.** Total plaintext fits within 18 MiB
  (`MAX_PLAINTEXT_BYTES`), and the outer file fits within 18 MiB plus 33 bytes
  (`MAX_SEALED_FILE_BYTES`). A compile-time assertion checks that
  `ofw_storage::MAX_SNAPSHOT_BYTES` equals `ofw_wallet::MAX_SNAPSHOT_BYTES` (16 MiB). Another
  compile-time assertion confirms that worst-case valid `WalletData` fits inside 18 MiB. That
  worst case combines a 16 MiB snapshot, 256 max-length TLS pins, 32 max-size secrets, 1 MiB of
  configs and 768 KiB of events. It encodes to 18,823,411 plaintext bytes and 18,823,444 sealed
  file bytes. Both stay 50,957 bytes below their caps.
  - `0x01` (`Snapshot`) holds at most one canonical snapshot up to 16 MiB, decoded directly into
    `ofw_secret::Secret`.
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

- **Persistence.** Create reads the promoted secret back at promotion and just before deleting
  the record. A mismatch rolls back the wallet. These checks establish current visibility only.
  Power-loss recovery assumes completed keychain changes persist. The macOS backend cannot
  verify that assumption. A lost live item can strand a keychain-only wallet. A lost deletion
  can restore unlock on a copy. A lost floor update can allow an older generation.
- **Service domains.** `KeychainDomain::UnlockSecret` uses `org.openfrost.wallet.unlock`, and
  `KeychainDomain::VersionFloor` uses `org.openfrost.wallet.floor`.
  `MacKeychain::with_service_prefix` overrides the reverse-DNS prefix for isolated testing.
- **Account schema.** Live keychain unlock slots use `pwslot.<store_id>.<slot_id>`, staying
  separate from the `ks.<store_id>.` prefix that `ofw-keyslot` uses for native `0x06` factors.
  Crash-safe creation staging uses `staging.<sha256(canonical_path)>`. Desktop version floors use
  `floor.<store_id>` with 8-byte little-endian monotone values.
- **macOS login-keychain semantics.** Every `SecItemAdd`, `SecItemCopyMatching`, `SecItemUpdate`
  and `SecItemDelete` dictionary sets `kSecAttrSynchronizable = kCFBooleanFalse`, preventing iCloud
  Keychain sync. `kSecUseDataProtectionKeychain` is omitted so ad-hoc signed development builds and
  Developer ID notarized builds work without provisioning-profile entitlements. Items therefore
  live in macOS's legacy file-based login keychain, protected by the login-keychain password and
  ACLs. On that legacy keychain, `Security.framework` ignores `kSecAttrAccessible`, so
  `ThisDeviceOnly` non-migration waits for signed `kSecUseDataProtectionKeychain` builds. Queries
  also search the user's keychain search list. Deletion requests every match for the exact
  service and account. Erase and rollback verify absence by name before wiping files. A remaining
  duplicate or failed check keeps the record for retry. Create, open and slot replacement
  also check for surviving matches during cleanup. They report the first failure through
  `keychain_cleanup_issue` and keep the wallet open.
- **Runtime type checks and listing caps.** `mac_cf.rs` checks `CFGetTypeID` before every `CFData`,
  `CFString`, `CFArray` and `CFDictionary` read. `cf_data_to_secret` borrows `CfTypeRef` and copies
  bytes straight into a bounded `ofw_secret::Secret`, while `MacKeychain::get` drops `CfOwned` to
  call `CFRelease`. `cf_string_to_string` caps UTF-16 length before allocating. `parse_account_list`
  caps results at `4,096` entries and skips stray items whose `kSecAttrAccount` is absent or fails
  `validate_account`. Above the cap, a listing fails with `InvalidData`. Open's sweep then reports
  the failure, and erase stops with its record kept. Probe names each item, so the cap never
  affects probe.
- **Keychain creation and crash staging (`wallet_create.rs`, `keychain_enroll.rs`).** Create
  checks `supports_floor()` before it makes a directory. It acquires `HardenedRoot`'s exclusive
  `flock`, checks that the directory is empty and writes the erase record before staging
  `staging.<hash>`. Following design 24's enrollment step 5, it reads the staged secret back. The
  first enrollment pass uses the secret in memory, and the second pass uses the readback. After
  `Store::create` commits, the secret goes to `pwslot.<store_id>.<slot_id>`. The staging item is
  deleted only after the promoted item reads back equal in constant time. A failed deletion shows
  in `OpenedWallet::keychain_cleanup_issue`. Create hands out the wallet only after the record's
  removal and directory sync. Current readers never promote staging. They attempt to delete
  leftovers after unlock or a keychain miss.
- **Older readers.** A leftover staging item still contains a valid slot password. An older reader
  that promotes it can recreate the deleted live item from the original path. Current readers
  could then open another copy again. Revocation assumes every reader ignores staging on unlock.
- **Failed creation (`new_wallet.rs`).** Create writes the erase record right after its entry check,
  its mode fix and its backup exclusion. It deletes the record as its last step, after the fallback
  password. Every failure after the record write completes, while the record exists, rolls the new
  wallet back, `Uncertain`, `Damaged` and `Cleanup` included. If the record write itself fails,
  create checks whether the record exists. If so, rollback runs. Otherwise create tries to
  remove only a made folder. If the follow-up read fails too, create skips rollback and returns
  `ErasePending`. Probe may find the record or a folder holding at most `erase.tmp`.
  The rollback runs `erase_entries` under the record. The session that made the store proves
  ownership. Rollback deletes the store's `pwslot` items and then the folder's staging item.
  It wipes the files, syncs the wallet directory and deletes the record. Finally, it tries to
  remove a directory that create made.
  A failed removal can leave the folder behind. Rollback keeps the floor item,
  like every erase. After a rollback, a found directory stays empty, at `0700` and excluded once
  the exclusion succeeded. A rollback that keeps its record returns `ErasePending`, and the next
  erase finishes the rollback. Otherwise create returns the failure that started the rollback. A
  failed removal of the record keeps the record and rolls back. A failed sync after the removal
  writes nothing more and returns `CreateNotDurable`. After a power loss the folder holds the
  record or the whole wallet, so the app probes the folder again.

  During the initial record write, power loss after rename but before the directory sync
  can leave only `erase.tmp` or the record. The former permits
  another create. The latter requires confirmation before erase. After the sync the record
  survives until unlink. Stale `staging.<hash>` cleanup runs on password-only
  creation, on failed keychain opens and on verified opens. Every create reports a failed staging
  deletion through `keychain_cleanup_issue`.
- **Probe.** `probe_wallet` reads nothing secret. It checks each password slot's live `pwslot` item
  by name with `KeychainBackend::contains`, so a probe needs no keychain unlock and lists no
  service. A leftover `staging.<hash>` item never counts as keychain unlock. Keychain secrets and
  user passwords are both password slots. Probe therefore reports `has_fallback_password` as `None`
  unless every password slot has its live item. A keyring without password slots reports no
  keychain unlock.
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

## Wallet snapshot store (`snapshot.rs`)

`OpenedWallet::wallet_store(now_unix)` returns `WalletSnapshotStore`, implementing
`ofw_wallet::WalletStore` with `Error = StorageError`. `set_now_unix` updates the timestamp
across saves. `OpenedWallet::save_snapshot` is crate-internal, so external callers always save
through `WalletSnapshotStore`.

- **Locked, poisoned and erased sessions.** `load` returns `Ok(None)` only when the session is
  unlocked, unpoisoned and has never saved a snapshot. Locked and poisoned sessions return
  `StorageError::Locked` and `StorageError::Poisoned` on both `load` and `save`. Neither returns
  `Ok(None)`, so an app never mistakes a failed session for a new wallet. An erased or
  erase-pending folder refuses open with `StorageError::NotFound` or `StorageError::ErasePending`.
- **Clock handling.** `WalletStore` passes no time, so the caller passes `now_unix` into
  `wallet_store` or `set_now_unix`. Desktop wallets run no automatic monthly re-keys. A zero or
  backward clock leaves `RekeyClock::latest_clock` unchanged. A far-future clock saturates at
  `i64::MAX` and latches `latest_clock` until the next explicit slot replacement resets the clock.
  Neither case breaks `save` or `load`.
- **Wallet identity.** `ofw-storage` owns folder-to-wallet continuity on save. On each save,
  `WalletSnapshotStore::save` encodes the incoming wallet once into a wiped `WipingVec` buffer.
  When a snapshot already exists, it walks `OFWS`, pinned version `1` and the two length-prefixed
  fields in both snapshots. It compares the network and descriptor bytes directly, without parsing
  `WalletDescriptor` or making extra plaintext copies. Differing bytes fail with
  `StorageError::WalletMismatch` before mutating memory or disk. A stored header that cannot be
  walked fails closed with `FormatError`. A compile-time assertion pins
  `ofw_wallet::SNAPSHOT_VERSION` to `1` so a future version requires a header reader for old
  folders. On load, `WalletState::from_snapshot_bytes` in `ofw-wallet` checks the expected network,
  descriptor grammar, headers, transactions, labels and canonical round-trip. The app owns binding
  an empty folder on first save and checking any known descriptor after load.
- **Faults and rollback.** Each `save` commits through the crate-internal `save_snapshot`. Any
  fault before rename rolls back memory, keeps the previous snapshot intact and lets a later save
  succeed. A post-rename directory sync failure aligns memory with disk and returns
  `StorageError::Poisoned`, reporting an uncertain commit. Further `load` and `save` calls fail
  with `StorageError::Poisoned` until reopen. Reopen syncs `state` and its directory and returns
  the new snapshot, or the old one if a power loss came first. After an uncertain commit, the caller must reopen and reload before saving
  again, because its live state can be older than the stored snapshot.
  Rolling back the folder to an earlier keyring generation refuses open with
  `StorageError::BelowFloor` when a Keychain floor exists. With a real keychain and an absent
  floor, `MissingFloor::Refuse` refuses open with `StorageError::MissingFloor`.
  `MissingFloor::Accept` opens the older folder and writes the floor at that generation. Without a
  floor (`NoKeychain`), open loads the older snapshot silently.
  The rollback line for the `state` file itself is a re-key (`replace_password_slot`), not
  `keyring.generation`. Cross-re-key `state` swaps fail with `StorageError::AuthFailed` even
  without a floor, because re-key rotates `state_gen` and `StateKey`. `add_password_slot` raises
  `keyring.generation` and the floor, but keeps `state_gen` and `StateKey`. Reverting only `state`
  within one `state_gen`, including across a slot add, still authenticates and loads the older
  snapshot until a re-key.

## Secrets in memory

Every secret type omits `Clone`, omits `Copy`, omits `Display` and redacts `Debug`. Error types
carry no file paths, account names, secret bytes or secret lengths.

| Type | Backing storage | Wipe point | Proof |
| --- | --- | --- | --- |
| Keychain unlock secret (`32` B) | `ofw_secret::Secret` | `Drop` after draw or CF copy | `entropy::tests` and `mac_tests` via `drop-hook` |
| Keychain hex password (`64` B) | `ofw_keyslot::Password` (`Secret`) | `Drop` after keyslot call | `ofw-keyslot` `password::tests` via `drop-hook` |
| Active `StateKey` (`32` B) | `ofw_secret::Secret` in `WalletStates` | `lock()`, `adopt` and `Drop` | `tests_lifecycle_ops` (`lock()`) via `drop-hook` |
| `OFWL` plaintext buffer | Exact-capacity `ofw_secret::Secret` | `Drop` right after in-place AEAD | `tests_codec` via `ofw_secret::watch` |
| Stored wallet snapshot (`<= 16` MiB) | Exact-capacity `ofw_secret::Secret` in `WalletData` | Overwrite, pre-rename rollback, `lock()` and `Drop` | `tests_snapshot_limits` via `drop-hook` and `ofw_secret::watch` |
| Snapshot save encoding buffer | `WipingVec` in `WalletSnapshotStore::save` | `ofw_secret::wipe` on `Drop` (return or unwind) | `tests_snapshot_limits` via `WipingVec` drop check |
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
- **Snapshot copies outside `ofw-storage`.** `WalletState::to_snapshot_bytes` grows a plain `Vec<u8>`
  internally inside `ofw-wallet`, so earlier heap allocations from vector growth are not wiped.
  `WalletSnapshotStore::load` must return `Vec<u8>` to satisfy `ofw_wallet::WalletStore`, so that
  returned buffer is owned by the caller and not wiped by `ofw-storage`. While unlocked, the app's
  live `WalletState` also holds watch-only descriptors, addresses, amounts, transactions and labels
  in plain heap memory.
- **Keyslot crypto residuals.** Keyring creation, opening and re-keying delegate to `ofw-keyslot`,
  whose HPKE, P-256, HKDF, SHA-256 and Argon2id stack residuals appear in
  `doc/modules/ofw-keyslot.md`.

## Tests and fuzz targets

- **Unit tests (`wallet/crates/ofw-storage/src/`).** Default `cargo test` runs deterministic
  tests on macOS with zero live OS keychain writes. `StorageDraw` names every random draw, and a
  test traces the draws. `FaultyKeychain` wraps
  `MemoryKeychain` and fails, drops or replaces single calls, so tests reach every create, erase
  and sweep failure path. `FloorRace` lets another copy change the floor item before a floor
  read. The crash sweeps are in `tests_crash.rs`, `tests_crash_erase.rs`, `tests_crash_session.rs`
  and `tests_snapshot_crash.rs`. The harness compares each synced descriptor against the expected file or folder, including on
  cleanup paths after an injected failure. It fails or crashes every
  numbered call of create, rollback, open, live write, snapshot save, repair and erase, as
  [ofw-storage-protocol.md](ofw-storage-protocol.md) describes. Each sweep runs in one thread.
  The default run sweeps nine representative operations, including standalone open and
  `WalletStore` saves. Run
  `cargo test -p ofw-storage -- --include-ignored every_call_of` for all 23 sweeps (including
  resumed-erase fixtures with populated temporary files). `tests_erase_wipe.rs` tests partial
  persistence and all byte combinations of a torn keyring magic. Child
  processes run create and the slot changes of an open wallet under the umasks `0477`, `0277` and
  `0177`. Create and a replacement expect `RestrictiveUmask` under each umask, because both make
  a folder. An add makes only a `0600` file, so the add expects `RestrictiveUmask` under `0477`
  and `0277` and succeeds under `0177`. Another child checks exact modes under the umask `0000`.
  Keychain tests cover OS
  entropy, `MemoryKeychain`, `NoKeychain`, `KeychainFloor`, CoreFoundation type guards and
  `Security.framework` dictionary attributes. Filesystem tests cover path validation, `0700`/`0600`
  modes, `flock`, symlinks, hard links, FIFOs, sync faults, allowlisted erasure and Time Machine
  xattrs. Storage tests cover `OFWL`/`OFWS` round-trips, all-bit flips, section budgets, event
  pruning, `DropHook` wipes, staging locks, lifecycle flows, `PinStore` and canary redaction.
  `WalletStore` tests cover fixed v1 headers, identity checks, 16 MiB boundaries, worst-case
  sealing and buffer wipes. They also cover crash sweeps with retry and rollback across slot adds,
  re-keys and floor modes.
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
