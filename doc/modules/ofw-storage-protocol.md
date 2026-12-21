# ofw-storage crash protocol

This page lists every step of the desktop wallet's create, create rollback, open, erase and resumed
erase. Each step names its calls and the state that is durable after the step. Each step also
names the app's next call after a crash at that point. [ofw-storage.md](ofw-storage.md) describes
the crate. Design 24's "Files", "Enrollment" and "Wallet" sections set the rules for these
tables. ADR 49 in [decisions.md](../decisions.md) records the desktop's amendments to design 24.

The call names are the fault points that `src/fault.rs` numbers. Each point runs before one disk
change, one keychain call, or one read that decides what undo or erase may delete.

- The disk points are `mkdir`, `flock`, `fchmod`, `setxattr`, `create`, `write`, `wipe`, `sync`,
  `rename`, `unlink` and `rmdir`. Each 8 KiB chunk of a wipe is one `wipe` call.
  Each `fsetxattr` call is one `setxattr` call. An `fchmod` call changes a wallet folder's mode
  through the locked descriptor.
- The read points are `read`, `readdir`, `readdir.states`, `readdir.erase`, `lstat`, `fstat` and
  `fstatat`. A `read` call reads `keyring`, `erase` or a `state` file. A `readdir` call lists the
  directory before create writes its record, so the listing decides what a rollback may wipe.
- A `readdir.states` call lists the state folders for `ofw-keyslot`'s cleanup. A
  `readdir.erase` call lists the state folders that erase's wipe removes. An `lstat` call reads a
  new directory's mode, device and inode right after `mkdir`. An `fstat` call reads a directory's mode
  after create's mode fix. An `fstatat` call reads an entry's type, links and mode before a wipe or a removal.
- The keychain points are `kc.get`, `kc.has`, `kc.set`, `kc.delete` and `kc.list`. A `kc.has` call
  checks for an item without reading the item's value. The harness adds the item's kind to each
  name: `floor`, `pwslot`, `staging`, or `unlock` for a listing of the unlock service.

## Keychain items

Two services hold the desktop wallet's items. Each account names the store or the folder in
lowercase hex. The folder's hash is the SHA-256 of the canonical folder path.

| Service | Account | Value | Purpose |
| --- | --- | --- | --- |
| `org.openfrost.wallet.unlock` | `pwslot.<store>.<slot>` | The 32-byte keychain secret | Opens the slot that create enrolled for the keychain |
| `org.openfrost.wallet.unlock` | `staging.<folder hash>` | The same secret | Keeps the secret until create promotes the secret |
| `org.openfrost.wallet.floor` | `floor.<store>` | The highest generation seen, as 8 little-endian bytes | Refuses an older copy of the keyring |

The wallet still uses the keychain secret as a password slot's password. Switching to the native
keychain factor in `ofw-keyslot` needs OS adapters and wallet support for native item recovery
and erase (see `doc/roadmap.md`). Every listing of a service returns at most 4,096 accounts. Above that
cap, macOS fails the listing with `InvalidData`. Open's sweep then reports the failure, and erase
stops with its record kept. Probe and the live-item proof name each item, so the cap never affects
these checks.

## Invariants

1. **Directories.** Create, its rollback and erase never remove a directory that create found.
   Only a failed create removes a directory, and only a directory that this create made and
   locked. Create knows the made directory by the device and inode that `lstat` reads after
   `mkdir`. A locked directory with another pair counts as found. Erase leaves the directory,
   because erase can't prove that the wallet made the directory.
2. **Ownership.** Nothing that belongs to a store goes without proof of ownership. A rollback
   proves ownership through the session that made the store. Erase accepts one proof: a `pwslot`
   item of the store opens this keyring at or above the floor. Only this folder's create, open and
   erase delete the folder's own `staging` item. Erase never deletes another folder's staging item.
3. **Copies.** Every copy of a store shares the store's `pwslot` items. Erasing one copy deletes
   the items, so every other copy loses its keychain unlock. A copy without a fallback password
   then no longer opens. The app shows `WalletProbe::erase_warning` before the erase.
4. **Floor.** No call deletes `floor.<store>`. A restored archive of an erased store thus can't
   open below its last generation. A rolled-back create keeps its floor item too, and the item
   holds no secret. A floor raise reads the floor back and raises the floor again while the stored
   value is lower.
5. **Record first, record last.** A fresh erase writes its record before it opens the keyring,
   and so before any keychain call. Create writes its record right after its entry check, its
   mode fix and its Time Machine exclusion, before any keychain call and any wallet file. Both
   delete the record last. Each therefore has three intervals. Before the record's `rename`, a
   failure leaves the wallet or the empty folder. While the record exists, every failure keeps the
   record or finishes the rollback. Once the record's `unlink` succeeds, nothing rolls back. Erase
   is then done. Create still syncs the directory and returns `CreateNotDurable` if the sync fails.
6. **Reports.** A failed erase leaves its record, or a whole wallet. A failed create leaves its
   record and returns `ErasePending`, or rolls back and returns its failure. Only
   `CreateNotDurable` leaves the whole new wallet without the record. Erase reports success only
   after the record's `unlink`. Create reports success only after the `unlink` and its sync.
7. **Recovery.** Every crash leaves a state that the app's next call finishes. The probe reports
   `Empty`, and create runs. The probe reports `Locked`, and open or erase runs. The probe
   reports `ErasePending`, and erase runs. The probe reports `PermissionsChanged` for a found
   folder that create didn't reach with its mode fix. The repair then clears the extra bits, and
   create runs. A crash under a narrowing umask can leave a folder that needs the user (residual 7).
8. **No secret outlives its proof.** Erase deletes every unlock item of the store once a live
   item proves ownership. Without the proof, the items stay. A staging item can outlive a create
   that never committed, and the folder's move (residual 2).
9. **Rollback.** Every create failure while the record exists erases the new wallet under the
   record. The erase deletes the store's `pwslot` items, the folder's staging item and the files,
   and the record goes last. A made directory then goes too. A found directory stays empty, at
   `0700` and excluded from Time Machine. A failed exclusion only becomes a backup warning, so the
   exclusion stays only after a successful `setxattr`. A failure before the record leaves a found
   directory with at most the mode fix and the exclusion. A failure before the lock leaves the
   directory untouched.
10. **Consent.** Storage changes a wallet folder's mode only with the user's consent. Open, probe
    and erase refuse a folder whose permission and special bits aren't exactly `0700` with
    `PermissionsChanged`. The check reads the folder's `lstat` before the open, so a folder that
    the owner can't read gets the same answer. The error names the user's fix, `chmod 700`.
    Storage never adds an owner bit, and it clears group, other and special bits in two places
    only. The repair clears them after the user's consent. Create clears them on the folder that
    the user picked. Every mode change runs through a descriptor of the locked folder.

## Create

Create takes only an absent or empty directory. A regular file `erase.tmp` passes as well. A crash
in step 6 leaves the file, and the next step 6 replaces the file.
Every other entry refuses create and stays. A record refuses with `ErasePending`, a keyring with
`AlreadyExists` and any other entry with `Io("create_dir", DirectoryNotEmpty)`. A found directory
without an owner bit refuses with `PermissionsChanged`. Create reads the directory's own mode
before the open and again after the lock, so the answer is the same on every system.

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Make an absent directory and read its mode, device and inode | `mkdir`, `lstat` | An empty `0700` directory | Create accepts the empty directory, or refuses a directory without an owner bit (residual 7). |
| 2. Lock the directory and sync the directory's entry in the parent | `flock`, `sync` | The directory's entry | Create runs again. |
| 3. Check that the directory is empty | `read`, `readdir` | Nothing new | Create runs again. |
| 4. Clear a found directory's group, other and special bits | `fchmod`, `fstat` | The directory at `0700` | Create runs again (residual 1). |
| 5. Exclude the directory from Time Machine | `setxattr` | The exclusion | Create runs again (residual 1). |
| 6. Write the erase record through `erase.tmp` | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase`, holding `OFERASE1` | Erase removes the record, and create runs. |
| 7. Stage the keychain secret and read the secret back | `kc.set`, `kc.get` | `staging.<hash>` | Erase finishes the rollback and deletes the item. |
| 8. Check that no keyring exists and no floor names the new store | `read`, `kc.get` | Nothing new | Erase finishes the rollback. |
| 9. Write `state-0000000000000001/state` | `read`, `fstatat`, `mkdir`, `lstat`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, `sync` | The first state | Erase finishes the rollback and wipes the state. |
| 10. Write `keyring.tmp` | `read`, `kc.get`, `read`, `unlink`, `create`, `write`, `sync`, `sync` | `keyring.tmp` | Erase finishes the rollback and wipes the file. |
| 11. Commit `keyring.tmp` as `keyring` | `rename`, `sync` | The wallet, under the record | Erase finishes the rollback and wipes the wallet. |
| 12. Adopt the first state | `read` | Nothing new | Erase finishes the rollback. |
| 13. Raise the floor and read the floor back | `kc.get`, `kc.set`, `kc.get` | `floor.<store>` | Erase finishes the rollback and keeps the floor item. |
| 14. Promote the secret and read the item back | `kc.set`, `kc.get` | `pwslot.<store>.<slot>` | Erase proves ownership through the item and deletes the item. |
| 15. Delete the staging item | `kc.delete` | No staging item | Erase finishes the rollback. |
| 16. Add the fallback password with `Store::add` | `kc.get`, three pairs of `kc.get` and `read`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, then step 13's floor calls, then one more `kc.get` | The second slot | Erase finishes the rollback. |
| 17. Delete the record | `unlink`, `sync` | The finished wallet | Open runs. |

A password create skips steps 7, 14, 15 and 16. Before step 8 it deletes a stale staging item of
the folder with `kc.delete`. Step 16 reuses the session's state, so `Store::add` writes no state.
With `NoKeychain`, a password create also skips the floor calls of steps 8, 10 and 13 and the
staging deletion. A keychain create refuses `NoKeychain` before step 1.

Every new folder and file gets its mode from `mkdir` with `0700` or `open` with `0600`, and no
`fchmod`. Each new entry's mode check refuses a umask that clears an owner bit, before any write.
The entry goes again (`rmdir` and `sync`, or `unlink`), and create rolls back and returns
`RestrictiveUmask`. A found directory keeps its mode until step 3 passes.

A failure before the lock in step 2 leaves a new directory, because another session may hold the
lock. A later failure before the record removes a made directory and leaves a found directory with
at most step 4's mode and step 5's exclusion. Step 2 syncs a found directory's entry too. A create
that stopped between `mkdir` and the sync leaves a directory that only the page cache may hold. The
sync opens the parent for reading. A parent without the read bit stops create with
`Io("sync_parent", PermissionDenied)` before any change. Every failure from step 6 on, while the
record exists, runs the rollback below, whatever the failure. `Uncertain`, `Damaged` and `Cleanup`
roll back too, because the record still guards the new wallet. A failed staging deletion in step 15
only leaves the staging item. `OpenedWallet::keychain_cleanup_issue` reports the failure, and the
next open deletes the item again.

A power loss after a failed sync in step 17 could bring the record back over a wallet that the
caller already filled. So create hands out the wallet only after that sync. A failed `unlink`
keeps the record, and the rollback below runs under the record. A failed sync after the `unlink`
changes nothing more, and create returns `CreateNotDurable`. More writes on a disk that just
failed a sync would only add failure orders. After a power loss the folder holds the record or
the whole wallet, which nobody received yet. The probe then reports `ErasePending` or `Locked`,
and the app runs erase or open. The app tells the user that create may not have finished.

## Create rollback

The rollback is an erase whose proof of ownership is the session that made the store.

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Delete the store's orphaned items and then its live item | `kc.list`, `kc.delete` | No `pwslot` item of the store | Erase finishes the rollback. |
| 2. Delete the folder's staging item | `kc.delete` | No staging item | Erase finishes the rollback. |
| 3. Wipe the files | `readdir.erase`, `fstatat`, `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase finishes the rollback. |
| 4. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |
| 5. Remove a made directory | `rmdir`, `sync` | No directory | Create runs. |

Step 1 runs only after the store's commit. The rollback keeps the floor item, as invariant 4 says. A
failure in steps 1 to 3 or of step 4's `unlink` keeps the record, and create returns `ErasePending`.
The app's next erase then finishes the rollback. Otherwise create returns the failure that started
the rollback. A failed sync after step 4's `unlink` only lets a power loss bring the record back,
and the next erase then finishes.

A failed step 6 of create first reads the record (`read`), because a failure after the record's
`rename` leaves the record. With the record, the rollback runs. Without the record, create wrote
nothing else, so only a made directory goes. A failed read leaves the directory, and create
returns `ErasePending`. The probe then picks the next call.

## Open

Open runs these steps in this order under the lock.

1. Refuse a changed mode with `PermissionsChanged`, before the open and again after `flock`.
2. Refuse an erase record with `ErasePending` (`read`). `ofw-keyslot`'s start then sweeps
   `keyring.tmp` (`unlink`) and reads `keyring` (`read`). The exclusion follows (`setxattr`).
3. `Store::open` opens a slot with a live `pwslot` item, the folder's staging item or the
   password. Inside, `Store::open` checks the floor and runs `ofw-keyslot`'s cleanup with
   `readdir.states`. The cleanup also raises the floor with a read-back, as in create's step 13.
4. Read the floor once more (`kc.get`), because another copy can change the item during the
   open. A floor above the copy's generation refuses the copy with `BelowFloor`. A missing or
   malformed floor refuses the open with `MissingFloor` unless the caller passed
   `MissingFloor::Accept`. A lower floor, or an accepted missing floor, gets the raise again
   (`kc.get`, `kc.set`). One more read must then show the generation. `NoKeychain` skips this
   step.
5. Promote a staged secret that opened the keyring to the `pwslot` item, as in create's steps
   14 and 15.
6. Adopt the state (`read`).
7. Delete the folder's staging item and every `pwslot` item of the store without a slot.

A failed adoption in step 6 leaves what steps 3 and 5 made durable. The floor stands raised,
the promoted item exists and the staging item is gone. The next open uses the promoted item. A
failure in step 7 leaves the wallet open. `OpenedWallet::keychain_cleanup_issue` reports the first
failure, and the next open tries again. Desktop storage re-keys only on an explicit
change, such as a password replacement. Automatic monthly re-keys stay on the phone.

## Probe and repair

Probe reads `erase` and `keyring` and never writes. It checks each item by name with `kc.has`, so
probe reads no secret and lists no service.

- `has_keychain_unlock` is true when a password slot has its `pwslot` item. It is also true when
  the keyring has a password slot and the folder's staging item exists. A keyring without password
  slots reports false, because no slot could take the staged secret.
- `has_fallback_password` is `Some(false)` only when every password slot has its `pwslot` item.
  It is `None` otherwise, because a slot without an item holds a user password or a keychain
  secret whose item is gone. A staging item never counts as an item of a slot. The app offers
  password entry whenever the value is `None`.

`repair_wallet_permissions` runs only after the user confirms the repair. It checks the owner
and the owner bits, opens the folder, takes the lock and checks the owner bits again. A folder
without an owner bit keeps its mode, and the repair returns `PermissionsChanged`. Otherwise the
repair clears the group, other and special bits with `fchmod` and checks the mode with `fstat`.
The repair only takes bits away, so it needs no proof of a wallet. Open, probe and erase then run
as usual.

## Erase

Erase starts fresh, or resumes when the directory holds a valid record. The record check opens
`erase` only as an owned single-link regular file without group or other bits. A `0400` record thus
counts too. Such a file with other content stops erase, open, probe and create with
`Io("erase_record", InvalidData)`. Another type, a hard link, another owner, or a group or other bit
stops them with the open's own kind. Examples are `InvalidInput` and `PermissionDenied`. Storage
leaves the owner's read bit to the system. The system refuses to open a record without the bit,
except for a process with root's file access.

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Lock the directory and read the record, and sync a found record's directory | `flock`, `read`, `sync` | A found record | Erase runs again. |
| 2. Read and parse `keyring` | `read` | Nothing new | Erase runs again. |
| 3. Write the erase record on a fresh erase | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase` | Erase resumes. |
| 4. Prove ownership | `kc.get` and `Store::open`, with `readdir.states`, per live `pwslot` item | The proof of ownership, or its absence | Erase resumes. |
| 5. With the proof, delete the orphaned items and then the live items | `kc.list`, `kc.delete` | No unlock item of the store | Erase resumes. |
| 6. Delete the folder's staging item | `kc.delete` | No staging item of the folder | Erase resumes. |
| 7. Wipe the files | `readdir.erase`, `fstatat`, `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase resumes. |
| 8. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |

Step 7 changes no mode. It removes an empty entry without an owner bit with `unlink` or `rmdir`,
without a wipe. A written file without the owner's write bit stops erase with the record kept.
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

Step 5 deletes the live items after the orphaned items, so a crash between the deletions leaves
the proof for the resumed erase. Every copy of the store shares the deleted items, as invariant 3
says.

`Store::open` also runs `ofw-keyslot`'s cleanup inside the record. The cleanup can wipe and remove
obsolete state directories before step 5. A cleanup failure that `Store::open` only records
doesn't stop erase, because step 7 wipes the files anyway.

## Resumed erase

A resumed erase runs steps 1 and 2, skips step 3 and runs steps 4 to 8. Its step 1 syncs the
directory, because a crash can leave the record in the page cache only. A failed sync stops the
erase before any change, and the record stays. A missing keyring, or a keyring whose first byte is
zero, skips steps 4 and 5. The wipe writes zeros from the first byte, and every keyring starts
with the magic `OFKR`. The unlock items went before the wipe, so nothing proves or needs
ownership. Any other read or parse failure stops the erase with the record kept, because the
keyring may still open with a live item. A keyring in a newer format after a downgrade
is one example. A crash before the record's `unlink` leaves the record, and the next erase resumes
again.

## Residuals

1. **A found directory's mode.** Create sets a found directory to `0700` and excludes the
   directory from Time Machine. A failed or crashed create keeps both, and create never restores
   the prior mode. ADR 49 accepts this residual, because `0700` is the private mode.
2. **Staging of a moved folder.** The staging item's name holds the folder's path. A folder that
   moves after a crashed create leaves its staging item behind, because erase deletes only the
   folder's own staging item. Open at the old path finds no keyring and leaves the item. The
   next create at the old path replaces the item.
3. **A writer that ignores the lock.** The record covers every wallet entry of the folder. A
   keyring that another writer adds during create goes with the rollback. Every process of the
   app takes the lock first.
4. **Power loss.** The harness models a process crash. A power loss can also drop a write that no
   sync covered. The syncs in these tables and `ofw-keyslot`'s own crash harness cover that case.
   Erase's step 8 ignores a failed sync after the record's `unlink`. A power loss can then bring
   the record back, and the next erase finishes again. Create checks the same sync and returns
   `CreateNotDurable` when the sync fails.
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

## Harness

`src/tests_crash.rs` and `src/tests_crash_erase.rs` run each operation
once without faults and number its calls. They then run the operation again for every numbered
call, once with only that call failing and once with a crash at that call. Each sweep runs in one
thread. The default run sweeps four representative operations. The command
`cargo test -p ofw-storage -- --include-ignored every_call_of` runs all 17 sweeps. `src/tests_crash_checks.rs` and
`src/tests_crash_guards.rs` hold the checks, and `src/tests_crash_recover.rs` runs recovery.
`src/tests_crash_scenario.rs` and `src/tests_crash_fixtures.rs` make the scenarios.

- **Before recovery.** Every success leaves a whole wallet with the exact floor, or a finished
  erase. The check runs after a crash run's success too, so a failure that a call swallows can't
  hide behind recovery. A failing scenario never reports success. No create crash run succeeds,
  because the crash also fails the sync of create's last step. A create survives the failure of
  one call only for the exclusion's `setxattr` and the staging deletion, which become warnings. A
  failed create that kept its record reports `ErasePending`, also after a crash. A failed create
  without its record rolls back as invariant 9 says. Only `CreateNotDurable` leaves a keyring
  without the record, and that keyring holds the whole wallet. A committed keyring outlives every
  run without a record. A failed erase keeps its record once the record existed, or else every
  wallet file byte for byte and every unlock item. Each erase
  scenario names its floor item and value. The item keeps the value, and only a start without the
  item lacks the item before an open.
- **Required syncs.** The baseline's trace names the syncs whose failure must stop the run. The
  open's cleanup syncs between its state listings only record a failure. So do the syncs after the
  record's removal. Every other failed sync stops an erase with an error, and a rollback with its
  record and `ErasePending`. Only the removal of a temporary file may follow the failed sync, so
  even a crash run shows an ignored sync.
- **Record guards.** The plan notes before each call whether the directory holds a record and a
  keyring. It also notes whether an `unlink` or `rmdir` targets `erase.tmp`, `keyring.tmp` or
  `state.tmp`. Every keychain call, wipe and `unlink` of a create or an erase needs the record.
  No such call runs after the record went away. Only the `unlink` of a temporary file is exempt. An `rmdir` removes only an empty directory, so
  no `rmdir` needs the record.
- **Order and branches.** A create's `setxattr` comes before its record and its first keychain
  call. A rollback
  deletes a seeded orphan and the live item. A fresh erase's open wipes an obsolete state folder
  before the first keychain deletion. A fresh erase's trace holds `readdir.states`, `readdir.erase`
  and the `fstatat` reads.
- **Recovery.** Probe picks the app's next call, as invariant 7 says. An empty directory gets a new
  wallet, which an erase then removes. A committed wallet opens with each credential that its
  scenario gave it before the erase. A keychain wallet, a rollback's included, must open with its
  live item. That open never reads the staging item, so staging recovery can't hide a broken live
  item. Each required open refuses with `MissingFloor` exactly when the floor item is gone, and the
  open then confirms the floor. A create run that leaves a keyring names the store's floor item from
  the keyring's store ID. After recovery the item holds the keyring's generation. A run that keeps
  its record may stop before the floor's raise, and names no item.
- **After recovery.** The directory is empty, and is still the found directory by device and
  inode. No unlock item of the wallet stays, and the floor item keeps its value.
  The keychain items of other wallets stay, and so does every item that a scenario must keep.

### Operations

- a keychain create in a new directory and in a found directory,
- a create with a fallback password, and a create rollback after a fallback mismatch,
- a password create, and a failed password create,
- a keychain create whose floor read fails,
- a fresh erase with an orphaned item and an obsolete state folder,
- an erase without a floor item, and an erase without a keychain item,
- an erase of a moved and unpromoted wallet, and an erase of a copy below the floor,
- a resumed erase, from a crash right after the record, after the last keychain deletion, after
  the keyring's wipe and after the keyring's `unlink`.
