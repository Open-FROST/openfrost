# ofw-storage crash protocol

This page lists every step of the desktop wallet's create, create rollback, open, erase and resumed
erase. Each step names its calls and the state that is durable after the step. Each step also
names the app's next call after a crash at that point. [ofw-storage.md](ofw-storage.md) describes
the crate. Design 24's "Files", "Enrollment" and "Wallet" sections set the rules for these
tables. ADR 49 in [decisions.md](../decisions.md) records the desktop's amendments to design 24.

The call names are the fault points that `src/fault.rs` numbers. Each point runs before one disk
change, one keychain call, or one read that decides what undo or erase may delete.

- The disk points are `mkdir`, `flock`, `fchmod`, `setxattr`, `removexattr`, `create`, `write`,
  `wipe`, `sync`, `rename`, `unlink` and `rmdir`. Each 8 KiB chunk of a wipe is one `wipe` call.
  Each `fsetxattr` call is one `setxattr` call.
- The read points are `read`, `readdir` and `fstat`. A `read` call reads `keyring`, `erase` or a
  `state` file. A `readdir` call lists the directory before undo restores the directory. An `fstat`
  call reads a directory's mode for create. A failed `readdir` keeps the directory at `0700` and
  excluded, and the next create runs again.
- The keychain points are `kc.get`, `kc.has`, `kc.set`, `kc.delete` and `kc.list`. A `kc.has` call
  checks for an item without reading the item's value. The harness adds the item's kind to each
  name: `floor`, `dirs`, `pwslot`, `staging`, or `unlock` for a listing of the unlock service.

## Keychain items

Three services hold the desktop wallet's items. Each account names the store and the folder in
lowercase hex. The folder's hash is the SHA-256 of the canonical folder path.

| Service | Account | Value | Purpose |
| --- | --- | --- | --- |
| `org.openfrost.wallet.unlock` | `pwslot.<store>.<slot>` | The 32-byte keychain secret | Opens the slot that create enrolled for the keychain |
| `org.openfrost.wallet.unlock` | `staging.<folder hash>` | The same secret | Keeps the secret until create promotes the secret |
| `org.openfrost.wallet.floor` | `floor.<store>` | The highest generation seen, as 8 little-endian bytes | Refuses an older copy of the keyring |
| `org.openfrost.wallet.dirs` | `dirs.<store>.<folder hash>` | One version byte | Lists the folders that hold a copy of the store |

The keychain secret is a password slot's password until `ofw-keyslot` gains the native keychain
factor (`doc/roadmap.md`). Every listing of a service returns at most 4,096 accounts. Above that
cap, macOS fails the listing with `InvalidData`. Open's sweep then reports the failure, and erase
stops with its record kept. Probe, the live-item proof and the registry proof name each item, so
the cap never affects these checks. The staging proof and the last-folder check list a service.

## Invariants

1. **Directories.** Create, its rollback and erase never remove a directory that create found.
   Only a failed create removes a directory, and only a directory that this create made and
   locked. Erase leaves the directory, because erase can't prove that the wallet made the
   directory.
2. **Ownership.** Nothing that belongs to a store goes without proof of ownership. A rollback
   proves ownership through the session that made the store. Erase accepts three proofs. A
   `pwslot` item of the store opens this keyring at or above the floor. A `staging` item opens
   this keyring at or above the floor. The store's registry lists this folder. Only this folder's
   create, open and erase delete the folder's own `staging` item. Erase deletes another folder's
   staging item only on the store's last folder, and only when the item opens this keyring.
3. **Last folder.** Erase deletes a store's unlock items only when the registry lists no other
   folder for the store. Erasing a copy removes the copy's files and the copy's registration, and
   every other copy keeps its unlock items.
4. **Floor.** Erase keeps `floor.<store>`, so a restored archive of an erased store can't open
   below its last generation. Only a rollback deletes a floor item, because the rollback's store
   never reached the caller. A floor raise reads the floor back and raises the floor again while
   the stored value is lower.
5. **Record first, record last.** A fresh erase writes its record before it opens the keyring,
   and so before any keychain call. A rollback writes the record before its first deletion. Both
   delete the record only after every wipe and deletion that the record guards. Erase therefore
   has three intervals. Before the record's `rename`, a failure leaves the whole wallet. While the
   record exists, every failure keeps the record. Once the record's `unlink` succeeds, erase is
   done.
6. **Reports.** A failed erase or rollback leaves its record, or a whole wallet. An erase that
   reports success leaves no record. A create that commits but can't finish returns
   `CreatedIncomplete`.
7. **Recovery.** Every crash leaves a state that the app's next call finishes. The probe reports
   `Empty`, and create runs. The probe reports `Locked`, and open or erase runs. The probe
   reports `ErasePending`, and erase runs.
8. **No secret outlives its last folder.** Erase deletes every unlock item of the store with the
   store's last registered folder. Without a proof of ownership, the items stay. Only a create's
   own staging item can outlive a create that never committed (residual 2).
9. **Undo.** A create failure other than `Uncertain`, `Damaged` or `Cleanup` undoes create's
   changes once the directory holds nothing. A found directory gets back its mode, and loses the
   backup exclusion only when create added the attribute. Each of the two restores runs, even
   when the other restore fails. Creation leftovers keep the directory at `0700` and excluded until
   the next create sweeps the leftovers. A failure before the lock leaves the directory untouched.
10. **Consent.** Storage changes a wallet folder's mode only with the user's consent. Open, probe
    and erase refuse a folder whose mode isn't exactly `0700` with `PermissionsChanged`. The app
    asks the user and then calls `repair_wallet_permissions`. Create tightens only the folder that
    the user picked for the new wallet.

## Create

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Make an absent directory | `mkdir` | An empty `0700` directory | Create accepts the empty directory. |
| 2. Lock the directory, record its mode and sync a new directory's entry | `flock`, `fstat`, `sync` | Nothing new | Create runs again. |
| 3. Check the entries | `read` | Nothing new | Create runs again. |
| 4. Set a found directory's mode to exactly `0700` | `fchmod`, `fstat` | The directory at `0700` | Create runs again (residual 1). |
| 5. Exclude the directory from Time Machine | `setxattr`, and a second `setxattr` when the attribute exists | The exclusion | Create runs again (residual 1). |
| 6. Sweep an interrupted create's leftovers | `unlink`, `read`, `wipe`, `sync`, `rmdir` | No leftovers | Create runs again. |
| 7. Stage the keychain secret and read the secret back | `kc.set`, `kc.get` | `staging.<hash>` | Create runs again and replaces the item (residual 2). |
| 8. Check that no keyring exists and no floor names the new store | `read`, `kc.get` | Nothing new | Create runs again. |
| 9. Write `state-0000000000000001/state` | `read`, `mkdir`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, `sync` | The first state | Create sweeps the state in step 6. |
| 10. Write `keyring.tmp` | `read`, `kc.get`, `read`, `unlink`, `create`, `write`, `sync`, `sync` | `keyring.tmp` | Create sweeps `keyring.tmp` in step 6. |
| 11. Commit `keyring.tmp` as `keyring` | `rename`, `sync` | The wallet, with its secret in the staging item | Open asks the user to confirm the missing floor, then recovers the secret from the staging item. |
| 12. Adopt the first state | `read` | Nothing new | Open asks the user to confirm the missing floor, then recovers the secret from the staging item. |
| 13. Raise the floor and read the floor back | `kc.get`, `kc.set`, `kc.get` | `floor.<store>` | Open recovers the secret from the staging item and promotes the secret. |
| 14. Register the folder | `kc.set` | `dirs.<store>.<hash>` | Open recovers the secret from the staging item and promotes the secret. |
| 15. Promote the secret and read the item back | `kc.set`, `kc.get` | `pwslot.<store>.<slot>` | Open uses the promoted item and sweeps the staging item. |
| 16. Delete the staging item | `kc.delete` | The finished keychain wallet | Open runs. |
| 17. Add the fallback password with `Store::add` | `kc.get`, three pairs of `kc.get` and `read`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, then step 13's floor calls | The second slot | Open runs with either slot. |

A password create skips steps 7, 15, 16 and 17. Before step 8 it deletes a stale staging item of
the folder with `kc.delete`. Step 17 reuses the session's state, so `Store::add` writes no state.

A failure before the lock in step 2 leaves a new directory, because another session may hold the
lock. A failed `fstat` in step 2 removes a made directory under the lock, and leaves a found
directory untouched. A `Store::create` failure without a commit deletes the staging item. Any
failure but `Uncertain`, `Damaged` or `Cleanup` then undoes create's changes under the lock, as
invariant 9 says. That undo removes a directory that create made. `Uncertain` keeps every file and
the staging item, and open then finds the store if the store exists.

A create that commits but can't finish returns `CreatedIncomplete`, and the wallet stays.

- `Damaged` or `Cleanup` from steps 12 and 13 returns `CreatedIncomplete(Commit)`. The staging
  item keeps the secret, and the next keychain open promotes the secret.
- A failed step 15 returns `CreatedIncomplete(KeychainItem)`. The staging item keeps the secret
  too. A fallback create that stops there has no fallback password.
- A failed step 17 that the session no longer owns returns `CreatedIncomplete(FallbackPassword)`.
  The app opens the wallet and offers to add the fallback password.

A failed step 14 or step 16 only leaves an item. `OpenedWallet::keychain_cleanup_issue` reports
the failure, and the next open registers the folder or deletes the staging item again.

## Create rollback

Step 17 can fail while the session still owns the new store, after a password error,
`InvalidSlot` or `NotCommitted`. Create then rolls the new wallet back. Any other failure keeps the
committed keychain wallet.

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Write the erase record through `erase.tmp` | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase`, holding `OFERASE1` | Erase resumes. |
| 2. List the store's other folders | `kc.list` | Nothing new | Erase resumes. |
| 3. Delete the store's orphaned items | `kc.list`, `kc.delete` | No orphaned item | Erase resumes. |
| 4. Delete the floor item | `kc.delete` | No `floor.<store>` | Erase resumes (residual 3). |
| 5. Delete the live item | `kc.delete` | No `pwslot` item of the store | Erase resumes. |
| 6. Delete the staging item | `kc.delete` | No staging item | Erase resumes. |
| 7. Delete the folder's registration | `kc.delete` | No `dirs.<store>.<hash>` | Erase resumes. |
| 8. Wipe the files | `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase resumes. |
| 9. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |
| 10. Remove a made directory, or restore a found directory | `rmdir`, `sync`, or `readdir`, `removexattr`, `fchmod` | The directory in its prior state | Create runs. |

Steps 3 to 5 run only when step 2 finds no other folder.

## Open

Open runs `Store::open` under the lock and then finishes the session.

1. Lock the folder. A folder whose mode isn't exactly `0700` fails with `PermissionsChanged`.
2. Refuse an erase record with `ErasePending`, and sweep an interrupted create's leftovers.
3. Open a slot with a live `pwslot` item, the folder's staging item or the password. A staged
   secret that opens the keyring becomes the `pwslot` item, as in create's steps 15 and 16.
4. Check the floor, adopt the state and raise the floor with a read-back, as in create's step 13.
5. Register the folder in `dirs.<store>.<hash>`.
6. Delete the folder's staging item and every `pwslot` item of the store without a slot.

A failure in steps 5 or 6 leaves the wallet open. `OpenedWallet::keychain_cleanup_issue` reports
the first failure, and the next open tries again. Desktop storage re-keys only on an explicit
change, such as a password replacement. Automatic monthly re-keys stay on the phone.

## Probe and repair

Probe reads `erase` and `keyring` and never writes. It checks each item by name with `kc.has`, so
probe reads no secret and lists no service.

- `has_keychain_unlock` is true when a password slot has its `pwslot` item, or the folder's staging
  item exists.
- `has_fallback_password` is `Some(false)` only when every password slot has its `pwslot` item.
  It is `None` otherwise, because a slot without an item holds a user password or a keychain
  secret whose item is gone. A staging item never counts as an item of a slot. The app offers
  password entry whenever the value is `None`.

`repair_wallet_permissions` runs only after the user confirms the repair. It opens the folder,
checks the owner, takes the lock and requires a `keyring` or an `erase` record. It then sets the
mode to `0700` with `fchmod` and checks the mode with `fstat`. Open, probe and erase then run as
usual.

## Erase

Erase starts fresh, or resumes when the directory holds a valid record. Other content in `erase`
stops erase, open, probe and create with `Io("erase_record", InvalidData)`.

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Lock the directory and read the record | `flock`, `read` | Nothing new | Erase runs again. |
| 2. Read and parse `keyring` | `read` | Nothing new | Erase runs again. |
| 3. Write the erase record on a fresh erase | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase` | Erase resumes. |
| 4. Prove ownership and list the store's other folders | `kc.get` and `Store::open` per live `pwslot` item, `kc.has` for the registry, `kc.list` for the other folders, then `kc.list` and `kc.get` with `Store::open` per staging item | The proof of ownership, or its absence | Erase resumes. |
| 5. On the last folder, delete the orphaned items, the live items and the staging items that open the keyring | `kc.list`, `kc.delete` | No unlock item of the store | Erase resumes. |
| 6. Delete the folder's staging item | `kc.delete` | No staging item of the folder | Erase resumes. |
| 7. Delete the folder's registration | `kc.delete` | No `dirs.<store>.<hash>` | Erase resumes. |
| 8. Wipe the files | `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase resumes. |
| 9. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |

Erase reports success once the record's `unlink` succeeds. A failed directory sync after the
`unlink` only lets a power loss bring the record back, and the next erase then finishes.

### Ownership in step 4

- **Owned.** A live `pwslot` item or a staging item opens the keyring, or the registry lists this
  folder for the keyring's store. A missing floor counts as confirmed, because erase deletes the
  store. Step 4 tries the registry only when no live item opens the keyring. It tries the staging
  items only when neither proof holds, or when step 5 must delete the staging items.
- **Not owned.** No proof exists. A keyring below the floor proves nothing through its items,
  because the newer keyring owns the items. Erase deletes only the folder's staging item.
- **Unknown.** A keychain error, a failed floor read, a failed sync or a failed floor raise stops
  erase. The record stays, and the next erase tries again.

The registry proof covers a genuine keyring whose slots no longer open. A forged keyring can name
another store, but the registry lists this folder only for a store that opened in the folder.
Step 5 deletes the live items before the staging items, and step 7 deletes the registration last.
Each proof thus outlives the weaker proofs, and a crash between the steps leaves a proof for the
resumed erase. A store without a registration for any folder counts as having no other folder.

`Store::open` also runs `ofw-keyslot`'s cleanup inside the record. The cleanup can wipe and remove
obsolete state directories before step 5. A cleanup failure that `Store::open` only records
doesn't stop erase, because step 8 wipes the files anyway.

## Resumed erase

A resumed erase runs erase's steps 4 to 9. A missing keyring, or a keyring whose first byte is
zero, skips steps 4, 5 and 7. The wipe writes zeros from the first byte, and every keyring starts
with the magic `OFKR`. The unlock items and the registration went before the wipe, so nothing
proves or needs ownership. Any other read or parse failure stops the erase with the record kept,
because the keyring may still open with a live item. A keyring in a newer format after a downgrade
is one example. A crash before the record's `unlink` leaves the record, and the next erase resumes
again.

## Residuals

1. **Mode after a crash.** Create keeps a found directory's mode and exclusion only in memory. A
   crash after step 4 of create leaves a found directory at `0700`, and a crash after step 5 also
   leaves the exclusion. An interrupted rollback leaves the directory, made or found, at `0700`.
   A failed create that leaves creation leftovers keeps the directory at `0700` too. The next
   create records `0700` as the prior mode. ADR 49 accepts this residual, because `0700` is the
   private mode.
2. **Staging without a wallet.** A crash between create's steps 7 and 11 leaves the staging item
   without a wallet. A keychain failure that hits both the read-back in step 7 and the cleanup
   after the read-back does the same. The next create in the directory replaces the item. Open
   finds no keyring there, so open returns `NotFound` and leaves the item. Erase deletes a staging
   item of a moved folder only when the item's secret opens the keyring. An item from before a
   commit opens nothing, so the item stays.
3. **Floor after an interrupted rollback.** A resumed rollback is an erase, and erase keeps
   `floor.<store>`. A rollback that a crash stops can leave the floor item of a store that never
   reached the caller. The item holds no secret, and ADR 49 accepts the residual.
4. **Power loss.** The harness models a process crash. A power loss can also drop a write that no
   sync covered. The syncs in these tables and `ofw-keyslot`'s own crash harness cover that case.
5. **A moved folder's registration.** The registry stores hashes of paths, so the registry can't
   tell a moved folder from a copy. A wallet that moves keeps its old registration, and an erase of
   the moved folder then keeps the unlock items.
6. **Registry races.** Two processes can erase two copies of one store, or erase one copy while
   another copy's first open registers. The first case can keep the unlock items after both
   erases. The second case can delete the items that the newly registered copy needs.

## Harness

`src/tests_crash.rs` and `src/tests_crash_erase.rs` run each operation once without faults and
number its calls. They then run the operation again for every numbered call, once with only that
call failing and once with a crash at that call. Each sweep runs in one thread. The default run
sweeps four representative operations, and `cargo test -p ofw-storage -- --ignored every_call_of`
sweeps every operation. `src/tests_crash_checks.rs` and `src/tests_crash_guards.rs` hold the
checks, and `src/tests_crash_fixtures.rs` makes the erase scenarios.

- **Before recovery.** A success leaves a whole wallet with the exact floor and a registration, or
  a finished erase. A failed create leaves its record, a committed wallet with an unlock item, or
  the undo of invariant 9. A committed create that fails without a crash reports
  `CreatedIncomplete` or `Uncertain`. A committed keyring outlives every run without a record.
  Once create sets the private mode and the exclusion, leftovers keep both. A failed erase keeps its
  record once the record existed, or else the whole wallet with every unlock item.
- **Record guards.** The plan notes before each call whether the directory holds a record and a
  keyring. Every deletion of a store item needs the record. After a rollback's promotion, every
  wipe, `unlink`, `rmdir` and staging deletion needs the record too. Every keychain call, wipe,
  `unlink` and `rmdir` of an erase needs the record. The `unlink` before a temporary file's
  `create` is exempt, and so is the removal of a made directory after the record.
- **Order.** The first `setxattr` of a create comes before the sweep's first `unlink`. A
  rollback deletes a seeded orphan and the live item. A fresh erase's open wipes an obsolete state
  folder before the first keychain deletion.
- **Recovery.** The app's next call runs, as invariant 7 says. An empty or restored directory gets
  a new wallet, which an erase then removes. A committed wallet opens with each of its credentials
  before the erase. Each open refuses a missing floor first, and confirms the floor only when the
  floor item is gone.
- **After recovery.** The directory is empty, and is still the found directory by device and
  inode. No unlock item or registration of the wallet stays. The keychain items of other wallets
  stay, and so does every item that a scenario must keep.

### Operations

- a keychain create in a new directory, in a found directory and over creation leftovers,
- a create with a fallback password,
- a create rollback in a new directory and in a found directory,
- a password create, and a failed password create in a new and in a found directory,
- a keychain create in a found directory whose floor read fails,
- a fresh erase with an orphaned item and an obsolete state folder,
- an erase without a floor item, and an erase without a keychain item or a registration,
- an erase that only the registry proves, and an erase of one of two registered copies,
- an erase of a moved and unpromoted wallet, and an erase of a copy below the floor,
- a resumed erase, from a crash right after the record, after the last keychain deletion, after
  the keyring's wipe and after the keyring's `unlink`.
