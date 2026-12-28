# ofw-storage crash protocol

This page lists every step of the desktop wallet's create, create rollback, open, repair, erase and
resumed erase. Each step names its calls, the sync that makes the step durable (or why it needs no
sync) and the state that is durable after the step. Each step also names the app's next call after
a crash at that point. [ofw-storage.md](ofw-storage.md) describes the crate. Design 24's "Files",
"Enrollment" and "Wallet" sections set the rules for these tables. ADR 49 in
[decisions.md](../decisions.md) records the desktop's amendments to design 24.

`src/fault.rs` numbers the calls at fault points. Each point runs before one disk
change, one keychain call, or one read that decides what undo or erase may delete.

- The disk points are `mkdir`, `flock`, `fchmod`, `setxattr`, `create`, `write`, `wipe`, `sync`,
  `rename`, `unlink` and `rmdir`. Each 8 KiB chunk of a file wipe is one `wipe` call. For
  `keyring`, the 4-byte magic is its own first `wipe` call before the remaining chunks.
  Each `fsetxattr` call is one `setxattr` call. An `fchmod` call changes a wallet folder's mode
  through the locked descriptor.
- The read points are `read`, `readdir`, `readdir.states`, `readdir.erase`, `lstat`, `fstat` and
  `fstatat`. A `read` call reads `keyring`, `erase` or a `state` file. A `readdir` call lists the
  directory before create writes its record, so the listing decides what a rollback may wipe.
- A `readdir.states` call lists the state folders for `ofw-keyslot`'s cleanup. A
  `readdir.erase` call lists the state folders that erase's wipe removes. Both listings fail
  with `InvalidData` above 4,096 entries, counting even names they skip. An `lstat` call reads
  a new directory's mode, device and inode after `mkdir`. An `fstat` call reads the mode after
  create or repair. An `fstatat` call checks for `keyring.tmp` under the locked directory on a
  partial restore or reads an entry's type, links and mode before a wipe or a removal.
- The keychain points are `kc.get`, `kc.has`, `kc.set`, `kc.delete` and `kc.list`. A `kc.has` call
  checks for an item without reading the item's value. The harness adds the item's kind to each
  name. It uses `floor`, `pwslot`, `staging` or `unlock` for a listing of the unlock service.

## Durability model

Every step table below is checked against these ten rules:

1. **Atomic rename.** `rename` replaces a directory entry atomically. After a crash or power loss,
   the target name points to either the old inode or the new inode, never a half-renamed state.
2. **File bytes need `fsync`.** Bytes written to a file, including a new file's bytes and zero-wipe
   writes, are durable only after `fsync` (`sync_all`) on that file succeeds.
3. **Partial and reordered file writes.** Writes to one file before its `fsync` may persist in any
   order and in part, even inside the four-byte magic, or stay unwritten.
4. **Directory entries need `fsync`.** Creating (`mkdir`, `open(O_CREAT)`), renaming (`rename`) or
   removing (`unlink`, `rmdir`) a directory entry is durable only after `fsync` on the directory
   that holds the entry succeeds.
5. **Directory metadata needs `fsync`.** Changing a directory's mode (`fchmod`) or extended
   attributes (`fsetxattr`) is durable only after `fsync` on that directory succeeds.
6. **Ordering across objects needs a sync between them.** Without an `fsync` between two changes on
   different files, directories or the keychain, a power loss can persist the later change while
   dropping the earlier one.
7. **A failed sync leaves state unknown.** When `fsync` fails, or the process crashes before
   `fsync` returns, the preceding writes or directory changes may or may not have reached stable
   storage. Recovery must stay safe under both outcomes.
8. **Conditional keychain persistence.** The tables assume a successful `kc.set` or `kc.delete`
   survives power loss. The macOS backend cannot establish this. A read-back checks current
   visibility only. A failed or interrupted call may or may not have taken effect.
9. **Process crash vs. power loss.** After a process crash without power loss, the OS page cache
   keeps completed syscalls. After a power loss, any change not covered by a completed `fsync` or
   completed keychain call may revert, and an unsynced file write may persist in part.
10. **Logical state scope.** These rules cover logical filesystem state. Copy-on-write filesystems
    (such as APFS snapshots) and flash wear leveling can still retain earlier physical blocks after
    a logical zero-wipe.

## Keychain items

Two services hold the desktop wallet's items. Each account names the store or the folder in
lowercase hex. The folder's hash is the SHA-256 of the canonical folder path.

| Service | Account | Value | Purpose |
| --- | --- | --- | --- |
| `org.openfrost.wallet.unlock` | `pwslot.<store>.<slot>` | The 32-byte keychain secret | Opens the slot that create enrolled for the keychain |
| `org.openfrost.wallet.unlock` | `staging.<folder hash>` | The same secret | Stages the secret for design 24's read-back during create. Open never promotes it. |
| `org.openfrost.wallet.floor` | `floor.<store>` | The highest generation seen, as 8 little-endian bytes | Refuses an older copy of the keyring |

The wallet still uses the keychain secret as a password slot's password. Switching to the native
keychain factor in `ofw-keyslot` needs OS adapters and wallet support for native item recovery
and erase (see `doc/roadmap.md`). Every listing of a service returns at most 4,096 accounts. Above
that
cap, macOS fails the listing with `InvalidData`. Open's sweep then reports the failure, and erase
stops with its record kept. Probe and the live-item proof name each item, so the cap never affects
these checks.

## Invariants

1. **Directories.** Create, its rollback and erase never remove a directory that create found.
   Only a failed create attempts to remove the wallet directory, and only one it made and locked.
   Create knows the made directory by the device and inode that `lstat` reads after
   `mkdir`. A locked directory with another pair counts as found. Erase leaves the directory,
   because erase can't prove that the wallet made the directory.
2. **Ownership.** Nothing that belongs to a store goes without proof of ownership. A rollback
   proves ownership through the session that made the store. Erase requires that a `pwslot`
   item of the store open this keyring at or above the floor. Only this folder's create, open and
   erase delete the folder's own `staging` item. Erase never deletes another folder's staging item.
3. **Copies.** Every copy of a store shares the store's `pwslot` items. Erasing a copy that proves
   ownership deletes these items. Other copies then lose keychain unlock. A copy without a
   fallback password
   then loses its only credential. This guarantee requires every reader to ignore staging
   on unlock (residual 2) and depends on rule 8. The app shows
   `WalletProbe::erase_warning` before fresh and resumed erase. A pending record always warns.
   It might come from a snapshot taken after promotion, while another copy still relies on that
   item.
4. **Floor.** No call deletes `floor.<store>`. A restored archive of an erased store thus can't
   open below its last generation. A rolled-back create keeps its floor item too, and the item
   holds no secret. A floor raise reads the floor back and raises the floor again while the stored
   value is lower.
5. **Record first, record last.** A fresh erase writes its record before it opens the keyring,
   and so before any keychain call. Create writes its record right after its entry check, its
   mode fix and its Time Machine exclusion, before any keychain call and any wallet file. Both
   delete the record last. Rename publishes the record to the running system. Only the
   following directory sync establishes that it survives power loss. Before the record's `rename`, a
   failure leaves the wallet or the empty folder with no record. From the record's `rename` through
   its `unlink`, every failure keeps the record or finishes the rollback (except a failed record
   read right after a failed record write in create, which leaves the folder to the probe). Once
   the record's `unlink` succeeds, nothing rolls back. Erase is then done. Create still syncs the
   directory and returns `CreateNotDurable` if the sync fails.
6. **Reports.** A failed erase leaves its record or a whole wallet. A failed create that
   rolls back reports its original failure. A pending rollback returns `ErasePending`.
   A failed record write followed by a failed read also returns `ErasePending`. In that
   case probe may find only `erase.tmp`. Only `CreateNotDurable` leaves the whole new
   wallet without the record. Erase requires a successful unlink. Create also requires its sync.
7. **Recovery.** Probe picks the next call under these assumptions. Create can retry on `Empty`.
   A `Locked` wallet can open or begin erase. On `ErasePending`, show the warning and request
   consent before resuming. A partial restore can report `NeedsRecovery`. Restore the matching
   keyring. A found folder can report `PermissionsChanged` before the mode fix. Confirm the
   repair before retrying. A narrowing umask can require user action (residual 7).
8. **Revocation.** Erase deletes every searchable unlock item of the store once a live
   item proves ownership. Without the proof, the items stay. Only create promotes staging.
   A leftover staging item remains a secret even after erase.
9. **Rollback.** Every create failure after step 6 completes, while the record exists, erases the
   new wallet under the record. The erase deletes the store's `pwslot` items, the folder's staging
   item and the files, and the record goes last. Removing a made folder is best effort.
   A found folder stays empty at `0700`. Time Machine exclusion requires a successful
   `setxattr`. A failure before the record's
   `rename` can leave `erase.tmp`, the mode fix and any successful exclusion in a found folder.
   Directory changes become durable at the next successful sync. Failure before locking can leave
   a newly made directory.
10. **Consent.** Storage changes a wallet folder's mode only with the user's consent. Open, probe
    and erase refuse a folder whose permission and special bits aren't exactly `0700` with
    `PermissionsChanged`. The check reads the folder's `lstat` before the open, so a folder that
    the owner can't read gets the same answer. The error names the user's fix, `chmod 700`.
    Storage never adds an owner bit, and it clears group, other and special bits in two places
    only. The repair clears them after the user's consent and syncs the folder. Create clears them
    on the folder that the user picked. Every mode change runs through a descriptor of the locked
    folder.

## Create

Create takes only an absent or empty directory. A regular file `erase.tmp` passes as well. A crash
in step 6 can leave the file, and the next step 6 replaces the file. Every other entry refuses create
and stays. A record refuses with `ErasePending`, a keyring with `AlreadyExists` and any other entry
with `Io("create_dir", DirectoryNotEmpty)`. A found directory without an owner bit refuses with
`PermissionsChanged`. Create reads the directory's own mode before the open and again after the
lock, so the answer is the same on every system.

| Step | Calls | Sync (or why none) | Durable after the step | Next call after a crash or power loss |
| --- | --- | --- | --- | --- |
| 1. Make an absent directory and read its mode, device and inode | `mkdir`, `lstat` | Step 2 locks the folder and syncs the parent entry before any write (rules 4 and 6). | Nothing new | Create accepts an absent or empty directory, or refuses a directory without an owner bit (residual 7). |
| 2. Lock the directory and sync the directory's entry in the parent | `flock`, `sync` | Required `sync` on the parent directory (rule 4). | The directory's entry in its parent | Create runs again (and syncs the parent again on retry). |
| 3. Check that the directory is empty | `read`, `readdir` | Read-only check. | Nothing new | Create runs again. |
| 4. Clear a found directory's group, other and special bits | `fchmod`, `fstat` | Step 6 syncs successful changes to the wallet directory before creating any secret (rules 5 and 6). | Nothing new | Probe reports `Empty` or `PermissionsChanged`. Confirm any repair before retrying create (residual 1). |
| 5. Exclude the directory from Time Machine | `setxattr` | Step 6 syncs successful changes to the wallet directory before creating any secret (rules 5 and 6). | Nothing new | Create runs again (residual 1). |
| 6. Write the erase record through `erase.tmp` | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | Required `sync` on `erase.tmp` (rule 2), pre-rename `sync` on wallet dir (rules 4 and 5) and post-rename `sync` on wallet dir (rule 4). | `erase` holding `OFERASE1`, step 4's `0700` mode and step 5's exclusion (after a successful `setxattr`) | Before rename, retry create. Until the last `sync`, power loss can leave just `erase.tmp` or the record. Probe sees `Empty` or `ErasePending`. After sync, resume erase. |
| 7. Stage the keychain secret and read the secret back | `kc.set`, `kc.get` | Keychain call (rule 8), verified by read-back. | `staging.<hash>` | Erase finishes the rollback and deletes the item. |
| 8. Check that no keyring exists and no floor names the new store | `read`, `kc.get` | Read-only check. | Nothing new | Erase finishes the rollback. |
| 9. Write `state-0000000000000001/state` | `read`, `fstatat`, `mkdir`, `lstat`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, `sync` | Required `sync` on `state.tmp` (rule 2), pre- and post-rename `sync` on `state-0000000000000001` (rule 4), then `sync` on wallet dir (rule 4). | `state-0000000000000001/state` and its folder entry | Erase finishes the rollback and wipes the state. |
| 10. Write `keyring.tmp` | `read`, `kc.get`, `read`, `unlink`, `create`, `write`, `sync`, `sync` | Required `sync` on `keyring.tmp` (rule 2), then `sync` on wallet dir (rule 4). | `keyring.tmp` | Erase finishes the rollback and wipes the file. |
| 11. Commit `keyring.tmp` as `keyring` | `rename`, `sync` | Required `sync` on wallet dir (rules 1 and 4). Step 10 synced the bytes. | The wallet, under the record | Erase finishes the rollback and wipes the wallet. |
| 12. Adopt the first state | `read`, `unlink`, `sync`, `sync` | Required `sync` on `state-0000000000000001/state` and `state-0000000000000001` (shared `adopt_state` barriers, rules 2 and 4). | Adopted state bytes and entry (already synced in step 9) | Erase finishes the rollback. |
| 13. Raise the floor and read the floor back | `kc.get`, `kc.set`, `kc.get` | Keychain call (rule 8), verified by read-back. | `floor.<store>` | Erase finishes the rollback and keeps the floor item. |
| 14. Promote the secret and read the item back | `kc.set`, `kc.get` | Keychain call (rule 8), verified by constant-time read-back. | `pwslot.<store>.<slot>` | Erase proves ownership through the item and deletes the item. |
| 15. Delete the staging item and check absence | `kc.delete`, `kc.has` | Keychain calls (rule 8). Failure leaves a cleanup warning only. | Staging is gone on success. A failed delete or absence check can leave it behind. | Erase finishes the rollback. |
| 16. Add the fallback password with `Store::add` | `kc.get`, three pairs of `kc.get` and `read`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, step 13's floor calls, one more `kc.get` | Required `sync` on `keyring.tmp` (rule 2), pre- and post-rename `sync` on wallet dir (rule 4), then floor keychain calls (rule 8). | The second slot and raised floor | Erase finishes the rollback. |
| 16a. Verify the live secret again after staging cleanup and any fallback | `kc.get` | Constant-time read-back under the record (rule 8) | Nothing new | Erase finishes the rollback. |
| 17. Delete the record | `unlink`, `sync` | Required `sync` on wallet dir (rules 4 and 7). Sync failure returns `CreateNotDurable`. | The finished wallet | Resume erase before `unlink`. Until `sync`, probe can see `ErasePending` or `Locked`. After `sync`, open runs. |

A password create skips steps 7, 14, 15, 16 and 16a. Before step 8 it tries to delete a stale
staging item of
the folder with `kc.delete` and checks absence with `kc.has`. Step 16 reuses the session's state, so `Store::add` writes no state.
With `NoKeychain`, a password create also skips the floor calls of steps 8, 10 and 13 and the
staging deletion. A keychain create refuses `NoKeychain` before step 1.

Every new folder and file gets its mode from `mkdir` with `0700` or `open` with `0600`, and no
`fchmod`. Each new entry's mode check refuses a umask that clears an owner bit, before any write.
The entry goes again (`rmdir` and `sync`, or `unlink`), and create rolls back and returns
`RestrictiveUmask`. A found directory keeps its mode until step 3 passes.

A failure before the lock in step 2 leaves a new directory, because another session may hold the
lock. A later failure before step 6's rename attempts to remove a made directory.
A found folder can retain `erase.tmp`, step 4's mode and step 5's successful exclusion. Step 2
syncs a found directory's entry
too. A create that stopped between `mkdir` and that sync leaves a directory that only the page
cache may hold. The sync opens the parent for reading. A parent without the read bit stops create
with `Io("sync_parent", PermissionDenied)` before any change. Every failure after step 6 completes,
while the record exists, runs the rollback below, whatever the failure. `Uncertain`, `Damaged` and
`Cleanup` roll back too, because the record still guards the new wallet. A failed step 6 whose
follow-up record read also fails runs no rollback, leaves the directory as is (possibly without a
record, holding at most `erase.tmp`) and returns `ErasePending`. The app must probe the folder to
pick the next call. A failed staging deletion in step 15 can leave the staging item.
`OpenedWallet::keychain_cleanup_issue` reports the failure, and the next open retries the
deletion. Current readers never promote this item on open.

A power loss after a failed sync in step 17 could bring the record back over a wallet that the
caller already filled (rule 7). So create hands out the wallet only after that sync. A failed
`unlink` keeps the record, and the rollback below runs under the record. A failed sync after the
`unlink` changes nothing more, and create returns `CreateNotDurable`. More writes on a disk that
just failed a sync would only add failure orders. After a power loss the folder holds the record or
the whole wallet, which nobody received yet. The probe then reports `ErasePending` or `Locked`,
and the app runs erase or open. The app tells the user that create may not have finished.

## Create rollback

The rollback is an erase whose proof of ownership is the session that made the store.

| Step | Calls | Sync (or why none) | Durable after the step | Next call after a crash or power loss |
| --- | --- | --- | --- | --- |
| 1. Delete the store's orphaned items and then its live item | `kc.list`, `kc.delete`, `kc.has` | Keychain calls (rule 8). Orphans go before the live item. | No `pwslot` item of the store | Erase finishes the rollback. |
| 2. Delete the folder's staging item | `kc.delete`, `kc.has` | Keychain call (rule 8). | No staging item of the folder | Erase finishes the rollback. |
| 3. Wipe the files | `readdir.erase`, `fstatat`, `wipe`, `sync`, `unlink`, `rmdir`, `sync` | Required `sync` on each wiped file (rules 2 and 3). The wipe of `keyring` zeroes and syncs its 4-byte magic first, and then wipes and syncs the rest. Required `sync` on each opened state dir before `rmdir` (rule 4). Required final `sync` on wallet dir after the last entry removal and before step 4 (rules 4 and 6). | No wallet file or state directory | Erase finishes the rollback. |
| 4. Delete the record | `unlink`, `sync` | Tolerated `sync` on wallet dir. Step 3 synced all earlier removals (rule 7). | Wallet data is gone. The record can return after a failed directory sync. | Probe sees `Empty` (create runs) or `ErasePending` (erase removes the record, then create runs). |
| 5. Try to remove a made directory | `rmdir`, `sync` | Tolerated `sync` on parent dir. A folder that survives can be empty or hold the record. | A failed `rmdir` leaves the folder. After removal only a successful parent sync establishes durable absence. | Probe sees `Empty` or `ErasePending`. |

Step 1 requires a committed keychain slot. Steps 1 and 2 need a keychain backend.
An empty state directory lacking owner bits needs only `rmdir` and the final wallet sync.
Step 5 tolerates both removal and parent sync failures. The rollback keeps the floor item, as
invariant 4 says.
A failure in steps 1 to 3 or of step 4's `unlink` keeps the record, and create returns
`ErasePending`. The app's next erase then finishes the rollback. Otherwise create returns the
failure that started the rollback. A failed sync after step 4's `unlink` only lets a power loss
bring the record back, and the next erase then finishes.

A failed step 6 of create first reads the record (`read`), because a failure after the record's
`rename` leaves the record. With the record, the rollback runs. Without the record, create wrote
nothing else, so it tries to remove only a made directory. A failed read runs no rollback, leaves
the directory
(with or without a record, holding at most `erase.tmp`) and returns `ErasePending`. The probe then
picks the next call.

## Open

Open runs these steps in this order under the lock.

| Step | Calls | Sync (or why none) | Durable after the step | Next call after a crash or power loss |
| --- | --- | --- | --- | --- |
| 1. Check folder mode and lock the directory | `flock` | Read only | Nothing new | Open runs again or the user confirms a repair. |
| 2. Refuse a record and read the keyring | `read`, `read`, on absence `readdir.states` and possibly `fstatat` | Read only | Nothing new | Probe distinguishes a pending erase, a partial restore, a locked wallet and an empty folder. |
| 3. Open a slot with a live item or password | `kc.get` or password ordering via `kc.list`, `read`, `sync`, `sync`, `readdir.states`, floor reads and possible `kc.set` with read-back | Required `sync` on `keyring` and wallet dir after authentication (rules 2, 4 and 6). A deferred generation removal can add another root sync and listing. | Keyring under rules 2 and 4. Any raised floor under rule 8. | Open runs again. |
| 4. Confirm the floor once more (`settle_floor`) | `kc.get`, optional `kc.get` + `kc.set` + `kc.get` | Keychain call (rule 8). | `floor.<store>` at or above keyring generation | Open runs again. |
| 5. Adopt the active state (`adopt_state`) | `read`, `unlink` (`state.tmp`), `sync`, `sync` | Required `sync` on the descriptor that supplied the active `state` file (rule 2) and then the active `state-<state_gen>` dir (rules 4 and 6). This makes any unsynced restored `state` bytes and any unsynced `state` rename from a poisoned live write or crash durable before handing out the wallet. | Active `state` bytes, entry and any `state.tmp` removal | Open runs again. |
| 5a. Remove `keyring.tmp` and apply backup exclusion | `unlink`, `setxattr`, `sync` | Required wallet directory sync (rules 4 and 5) | Removal and any successful exclusion | Open runs again. |
| 6. Sweep leftover unlock items | `kc.delete`, `kc.has` (`staging`), `kc.list`, `kc.delete`, `kc.has` (each orphan) | Keychain calls (rule 8). Failures become `keychain_cleanup_issue`. | Only successful deletions stand. A failed sweep can leave staging or orphan items. | Open runs again. |

A generation name or `keyring.tmp` without a record or keyring means `NeedsRecovery`.
Probe and both opens leave the folder untouched. Restore the matching keyring before retrying.
Desktop open skips `start`, which would erase these files as creation leftovers. Even an
authenticated keyring can point at a missing state. The locked root refuses generation removals
during ordinary open and reports any such attempt through `cleanup_issue`. A later explicit
change or recorded erase can remove those generations.

Open never promotes a `staging.<hash>` item. Create always writes and verifies the live `pwslot`
item under its erase record before removing the record, so ordinary creation cannot finish before
promotion. When `open_with_keychain` finds no live `pwslot` item that opens
the keyring (or finds a keyring without password slots), it tries to delete the leftover
`staging.<hash>`
item and returns `NoKeychainSlot`, `WrongCredentials` or `UnsupportedFactor`.

Adoption always attempts the descriptor-relative removal of `state.tmp`. Only a missing entry
counts as success without removal. Any other error stops adoption before either sync.
A failed adoption in step 5 leaves the synced keyring and any raised floor. A failure of step 5a's
unlink or sync stops open. A failed exclusion only warns.
A failure in step 6 leaves the wallet open.
`OpenedWallet::keychain_cleanup_issue` reports the first failure, and the next open tries again.
Desktop storage re-keys only on an explicit change, such as a password replacement. Automatic
monthly re-keys stay on the phone.

Live state writes (`WalletSnapshotStore::save`, TLS pins, secrets, configs, events) stage into
`state.tmp` and run `sync` on `state.tmp` (rule 2). Next come pre-rename `sync` on
`state-<state_gen>` (rule 4), `rename` to `state` (rule 1) and post-rename `sync` on
`state-<state_gen>` (rule 4). A failure before `rename` rolls back memory. A failed post-rename
`sync` leaves the renamed state's durability unknown (rule 7), keeps memory aligned and poisons
further writes (`StorageError::Poisoned`) until reopen. Reopening runs step 5's `sync` on `state`
and `state-<state_gen>` before handing out the wallet. After a poisoned snapshot save, the caller
must reopen and reload before saving again.

## Probe and repair

Probe reads `erase` and `keyring` and never writes, so it needs no sync. It checks each password
slot's live `pwslot` item by name with `kc.has`, so probe reads no secret and lists no service.

- `has_keychain_unlock` is true only when at least one password slot has its live `pwslot` item. A
  leftover `staging.<hash>` item never counts as keychain unlock. A keyring without password slots
  reports false.
- `has_fallback_password` is `Some(false)` only when every password slot has its live `pwslot`
  item. It is `None` otherwise, because a slot without an item holds a user password or a keychain
  secret whose item is gone. The app offers password entry whenever the value is `None`.

`repair_wallet_permissions` runs only after the user confirms the repair.

| Step | Calls | Sync (or why none) | Durable after the step | Next call after a crash or power loss |
| --- | --- | --- | --- | --- |
| 1. Check owner and owner bits, lock the folder and clear shared and special bits | `flock`, `fchmod`, `fstat`, `sync` | Required `sync` on the locked wallet directory (rule 5), even when the mode is already `0700` in page cache. | The directory at `0700` | Probe sees `PermissionsChanged` (repair runs again) or the wallet's normal state. |

A folder without an owner bit keeps its mode, and the repair returns `PermissionsChanged`. The
repair only takes bits away, so it needs no proof of a wallet. Open, probe and erase then run as
usual.

## Erase

Erase starts fresh, or resumes when the directory holds a valid record. The record check opens
`erase` only as an owned single-link regular file without group or other bits. A `0400` record thus
counts too. Such a file with other content stops erase, open, probe and create with
`Io("erase_record", InvalidData)`. Another type, a hard link, another owner, or a group or other
bit stops them with the open's own kind. Examples are `InvalidInput` and `PermissionDenied`.
Storage leaves the owner's read bit to the system. The system refuses to open a record without the
bit, except for a process with root's file access.

| Step | Calls | Sync (or why none) | Durable after the step | Next call after a crash or power loss |
| --- | --- | --- | --- | --- |
| 1. Lock the directory and check for a record | `flock`, `read` | Read-only check. A resumed erase keeps the descriptor of the validated `erase` file for step 3. | Nothing new | Erase runs again (or probe before resuming). |
| 2. Read, parse and sync `keyring` | `read`, `sync` (when `keyring` exists) | Required `sync` on the descriptor that supplied the `keyring` bytes (rules 2, 3 and 6). It comes before step 3 on every erase. A resumed erase syncs a half-wiped `keyring` too. Only an absent `keyring` skips the sync. A failed sync returns `Io("sync_keyring", kind)` with nothing changed. | Checked `keyring` bytes (when present) | Erase runs again (or probe before resuming). |
| 3. Write the erase record on a fresh erase, or sync the found record on a resumed one | Fresh: `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`. Resumed: `sync`, `sync`. | Fresh: required `sync` on `erase.tmp` (rule 2), pre-rename `sync` on wallet dir (rule 4) and post-rename `sync` on wallet dir (rule 4). Resumed: required `sync` on the validated `erase` file and then on wallet dir (rules 2, 4 and 7). | `erase` holding `OFERASE1`. A resumed erase also makes the existing wallet directory entries durable. | Before rename, probe sees `Locked`. Until the last `sync`, power loss can leave the whole wallet with `erase.tmp` or with the record. Probe sees `Locked` or `ErasePending`. After sync, resume erase. On a resumed erase, probe again before resuming. |
| 4. Prove ownership | `kc.get` and `Store::open` (with `sync`, `sync`, `readdir.states`) per live `pwslot` item | Open step 3's `sync` on `keyring` and wallet dir (rules 2 and 4). Erase-only housekeeping adds cleanup syncs (rule 4). The floor raise is a keychain call (rule 8). Proof itself stays in memory. | Any successful floor raise. Only completed and synced cleanup is durable. | Erase resumes. |
| 5. With the proof, delete the orphaned items and then the live items | `kc.list`, `kc.delete`, `kc.has` | Keychain calls (rule 8). Orphans go before live items so a retry keeps its proof. | No `pwslot` item of the store | Erase resumes. |
| 6. Delete the folder's staging item | `kc.delete`, `kc.has` | Keychain call (rule 8). | No staging item of the folder | Erase resumes. |
| 7. Wipe the files | `readdir.erase`, `fstatat`, `wipe`, `sync`, `unlink`, `rmdir`, `sync` | Required `sync` on each wiped file (rules 2 and 3). The wipe of `keyring` zeroes and syncs its 4-byte magic first, and then wipes and syncs the rest. Required `sync` on each opened state dir before `rmdir` (rule 4). Required final `sync` on wallet dir after the last entry removal and before step 8 (rules 4 and 6). | No wallet file or state directory | Erase resumes. |
| 8. Delete the record | `unlink`, `sync` | Tolerated `sync` on wallet dir. Step 7 synced all earlier removals (rule 7). | Wallet data is gone. The record can return after a failed directory sync. | Probe sees `Empty` (create runs) or `ErasePending` (erase removes the record again). |

Step 5 requires a live proof. Steps 5 and 6 need a keychain backend. Step 7 changes no mode. It
removes an empty entry without an owner bit with `unlink` or `rmdir`,
without a wipe. A regular file at the generation name itself gets the same checks and
wipe as a `state` file. A written file without the owner's write bit stops erase with the record kept.
Erase reports success once the record's `unlink` succeeds. A failed directory sync after the
`unlink` only lets a power loss bring the record back, and the next erase then finishes.

### Ownership in step 4

- **Owned.** A live `pwslot` item opens the keyring at or above the floor. A missing floor counts
  as confirmed, because erase deletes the store.
- **Not owned.** No live item opens the keyring. A keyring below the floor proves nothing through
  its items, because the newer keyring owns the items. A forged keyring opens with no item. Erase
  deletes only the folder's staging item.
- **Unknown.** A keychain error, a failed floor read, a failed sync or a failed floor raise stops
  erase. The record stays, and the next erase tries again.

The macOS delete query requests all matches for the exact service and account. A listing can
collapse duplicate names across file keychains. Erase and rollback check each deletion with
`kc.has`. Any match or query error stops the operation with its record intact. These checks
cover the current search list. They cannot revoke an offline keychain or prevent a later restore.

Step 5 deletes the live items after the orphaned items, so a crash between the deletions leaves
the proof for the resumed erase. Every copy of the store shares the deleted items, as invariant 3
says.

`Store::open` also runs `ofw-keyslot`'s cleanup inside the record. The cleanup can wipe and remove
obsolete state directories before step 5. A cleanup failure that `Store::open` only records
doesn't stop erase, because step 7 wipes the files anyway.

## Resumed erase

A resumed erase runs the same steps, but step 3 syncs the found record instead of writing one. A
copied folder may still have unsynced record or keyring bytes. Step 1 validates the record. Step 2
then syncs the descriptor that supplied the `keyring` bytes, whether `keyring` parses or its wipe
began. Step 3 syncs the descriptor that supplied the record bytes, and then the directory. These
syncs come before ownership proof, keychain deletions and the wipe. Without a `keyring`, only
step 3 syncs.

The keyring sync matters on an unsynced copy. Without it, a power loss during erase could leave a
torn body under an intact `OFKR` magic. It could also leave a half-wiped `keyring` of fewer than
four bytes. A `keyring` that no longer parses blocks every retry with `KeyslotStart(Format)`. A torn
one that still parses fails the ownership proof. Erase then finishes, but it leaves the store's
unlock items in the keychain. Any failed sync in step 2 or in a resumed step 3 stops erase with
nothing changed. A resumed erase then keeps its record.

Only under a record may a missing keyring or a torn wipe skip steps 4 and 5.
Step 7 writes zeros over `OFKR` and syncs the file before touching the suffix.
If none of that write persists, the entire original keyring parses. A torn wipe leaves
at least one zero and every remaining byte in its original position. Corruption with
that exact pattern is indistinguishable from a torn wipe. After the sync, the zero magic
survives any partial suffix write. Keychain work came first. Any other read or parse failure stops the
erase with the record kept, because the keyring may still open with a live item. A keyring in a
newer format after a downgrade is one example. A crash before the record's `unlink` leaves the
record, and the next erase resumes again.

## Residuals

1. **A found directory's mode.** Create sets a found directory to `0700` and excludes the
   directory from Time Machine. The mode fix and any successful exclusion become durable after a
   directory
   sync. Create never restores the prior mode. ADR 49 accepts this residual, because
   `0700` is the private mode.
2. **Staging of a moved folder.** The staging item's name holds the folder's path. A folder that
   moves after a crashed create or a failed staging deletion leaves its staging item behind,
   because erase deletes only the folder's own staging item. Current readers ignore staging
   during unlock. An older reader that promotes staging can recreate the shared live item
   by opening a surviving copy at the old path. Even a current reader can then unlock with
   the recreated item. The next create at the old path tries to overwrite or delete staging.
3. **A writer that ignores the lock.** The record covers every wallet entry of the folder. A
   keyring that another writer adds during create goes with the rollback. Every process of the
   app takes the lock first.
4. **Power loss.** The crash harness models process crashes and single-call failures. Power loss
   adds unsynced reversion and partial file writes, as the
   [Durability model](#durability-model) states. The sync declarations check order and targets.
   `tests_erase_wipe.rs` simulates torn writes. Neither test establishes physical persistence.
   Erase's step 8 tolerates a failed sync
   after the record's `unlink`, because a power loss only brings the record back in an empty
   directory. Create checks step 17's sync and returns `CreateNotDurable` when it fails.
5. **The made directory's identity.** POSIX has no call that makes and opens a directory at once.
   A same-user process that swaps the new directory between `mkdir` and `lstat` makes create
   treat the swapped directory as made. Such a process can change the folder anyway.
6. **Owner bits.** Storage never adds an owner bit. Open, probe, erase and the repair report
   `PermissionsChanged` for a folder without an owner bit, and so does create on a found folder.
   The user runs `chmod 700` on the folder outside the app.
7. **A crash under a narrowing umask.** A crash between `mkdir` and the mode check leaves an
   empty folder without an owner bit. A crash between a file's `create` and its check leaves such
   an empty file. Erase removes such entries inside a wallet folder. A made wallet folder without
   an owner bit stays, and the user removes the folder.
8. **Keychain persistence.** A wallet directory sync covers no keychain item. Loss of the promoted
   item after the last read-back can strand a finished keychain-only wallet. A fallback password
   remains usable if enrolled. A lost floor raise can weaken rollback detection. A reverted
   deletion can restore unlock to a surviving copy. The harness checks visible results only.

## Harness

`src/tests_crash.rs`, `src/tests_crash_erase.rs`, `src/tests_crash_session.rs` and
`src/tests_snapshot_crash.rs` run each operation once without faults and number its calls. They
then run the operation again for every numbered call, once with a failure and once with a crash.
Each sweep runs in one thread. The default run sweeps nine representative operations, including
standalone open and `WalletStore` saves. The command
`cargo test -p ofw-storage -- --include-ignored every_call_of` runs all 23 sweeps.
Standalone open starts with both temporary files present. Each trace checks the order of
their removals, the exclusion attempt and the syncs on the active folder and wallet folder.
A successful open must remove both temporary files.
`src/tests_crash_checks.rs`, `src/tests_crash_guards.rs` and `src/tests_crash_syncs.rs` hold the
checks, and `src/tests_crash_recover.rs` runs recovery. `src/tests_crash_scenario.rs` and
`src/tests_crash_fixtures.rs` make the scenarios.

- **Sync targets.** At each numbered sync the plan matches the descriptor's device and inode
  against the watched wallet, its parent and its entries. It records the relative path before
  the call can fail or the entry can move. `tests_crash_targets.rs` compares the ordered paths
  with the expected files and folders. Create declares paths by scenario. Erase takes its
  wipe list from the starting fixture. A faulted run must match this trace through the
  failed call, including its target. The plan also records the file at each write and
  wipe, and the directory at each unlink. Every attempted sync in a faulted run must
  cover the object required by the preceding operation. This includes rollback work
  that only runs after a failure. Removing a made folder under a restrictive umask
  requires a sync on its parent. A wrong descriptor or missing baseline wipe fails the check.
- **Standalone operations.** Repair must retry a failed sync even after the mode changed.
  Open checks both wallet syncs, the live keyring, the active state file and the active
  generation folder. Each failed barrier
  refuses the session. Live writes check the temporary file and both generation directory
  syncs. Reopen must see the old snapshot before rename and the new one after rename.
- **Before recovery of create and erase.** Every success leaves a whole wallet with the exact
  floor, or a finished erase. The check runs after a crash run's success too, so a failure that a call swallows can't
  hide behind recovery. A failing scenario never reports success. No create crash run succeeds,
  because the crash also fails the sync of create's last step. A create survives the failure of
  one call only for the exclusion's `setxattr` and staging cleanup (delete or absence check), which become warnings. A
  failed create that kept its record reports `ErasePending`, also after a crash. A failed create
  without its record rolls back as invariant 9 says (unless the follow-up record read also fails,
  returning `ErasePending`). Only `CreateNotDurable` leaves a keyring without the record, and that
  keyring holds the whole wallet. A committed keyring outlives every run without a record. A failed
  erase keeps its record once the record existed, or else every wallet file byte for byte and every
  unlock item. Each erase scenario names its floor item and value (when a floor existed). The item
  keeps the value, and only a start without the item lacks the item before an open.
- **Required syncs.** `src/tests_crash_syncs.rs` checks the positions of create and erase
  barriers. For create these are the parent sync, the record write syncs, the state write syncs,
  the keyring commit syncs, the adoption syncs (file and directory) and the final post-unlink sync.
  For erase these are the keyring sync, the fresh record's write syncs or the found record's file
  and directory syncs, and `Store::open`'s pre-cleanup syncs. Each wipe adds every file wipe sync,
  the keyring's magic-first sync and rest sync, and each state-dir sync before `rmdir`. It ends
  with the wallet-dir sync before the record's `unlink`.
  Every sync has a classification. Only
  `Store::open`'s housekeeping cleanup syncs between its first and last state listings,
  `ofw-keyslot`'s pre-commit rollback syncs before create's own recorded rollback, and post-record
  syncs on erase and create rollback are non-required. Every required wipe or erase sync stops
  erase with an error and rollback with `ErasePending` and a kept record. Only the removal of a
  temporary file may follow the failed sync, so even a crash run shows an ignored sync.
- **Record guards.** The plan notes before each call whether the directory holds a record and a
  keyring. It also notes whether an `unlink` or `rmdir` targets `erase.tmp`, `keyring.tmp` or
  `state.tmp`. Every keychain call, wipe and `unlink` of a create or an erase needs the record.
  No such call runs after the record went away. Only the `unlink` of a temporary file is exempt. An
  `rmdir` removes only an empty directory, so no `rmdir` needs the record.
- **Order and branches.** A create's `setxattr` comes before its record and its first keychain
  call. A rollback deletes a seeded orphan and the live item. A fresh erase's open wipes an
  obsolete state folder before the first keychain deletion. A fresh erase's trace holds
  `readdir.states`, `readdir.erase` and the `fstatat` reads. The two temp-file erase fixtures check
  that `state.tmp`, `keyring.tmp` and `erase.tmp` are all zero-wiped and synced before unlinking.
- **Recovery.** Probe picks the app's next call, as invariant 7 says. An empty directory gets a new
  wallet, which an erase then removes. A committed wallet opens with each credential that its
  scenario gave it before the erase. A keychain wallet, a rollback's included, must open with its
  live item and never reads a staging item. Each required open refuses with `MissingFloor` exactly
  when the floor item is gone, and the open then confirms the floor. A create run that leaves a
  keyring names the store's floor item from the keyring's store ID. After recovery the item holds
  the keyring's generation. A run that keeps its record may stop before the floor's raise, and
  names no item.
- **After recovery.** The directory is empty, and is still the found directory by device and
  inode. No unlock item of the wallet stays, and the floor item keeps its value. The keychain items
  of other wallets stay, and so does every item that a scenario must keep.

### Operations

- a permission repair, a standalone open, a live state write and a `WalletStore` snapshot save,
- a keychain create in a new directory and in a found directory,
- a create with a fallback password, and a create rollback after a fallback mismatch,
- a password create, and a failed password create,
- a keychain create whose floor read fails,
- a fresh erase with an orphaned item and an obsolete state folder,
- an erase without a floor item, and an erase without a keychain item,
- a resumed erase after a crash at `kc.set.pwslot` and a folder rename, keeping the original
  staging item byte for byte, and an erase of a copy below the floor,
- a resumed erase from a crash right after the record, after the last keychain deletion, after
  the keyring's wipe and after the keyring's `unlink`,
- a resumed erase of an interrupted create with populated `state.tmp`, `keyring.tmp` and
  `erase.tmp`, and a resumed erase of a committed wallet with populated temporary files.
