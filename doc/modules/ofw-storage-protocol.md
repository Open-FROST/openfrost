# ofw-storage crash protocol

This page lists every step of the desktop wallet's create, create rollback, erase and resumed
erase. Each step names its calls and the state that is durable after the step. It also names the
app's next call after a crash at that point. [ofw-storage.md](ofw-storage.md) describes
the crate. Design 24's "Files", "Enrollment" and "Phone" erase sections set the rules that these
tables follow.

The call names are the fault points that `src/fault.rs` numbers. Each point runs before one disk
change, one keychain call, or one read that decides what undo or erase may delete. The disk points are `mkdir`, `flock`, `fchmod`, `setxattr`, `removexattr`,
`create`, `write`, `wipe`, `sync`, `rename`, `unlink` and `rmdir`. Each 8 KiB chunk of a wipe is
one `wipe` call. The read points are `read`, for every read of `keyring`, `erase` or a `state`
file, and `fstat`, for the mode check after `fchmod`. The keychain points are `kc.get`, `kc.set`,
`kc.delete` and `kc.list`.

## Invariants

1. **Directories.** Create, its rollback and erase never remove a directory that create found.
   Only a failed create removes a directory, and only a directory that this create made and
   locked. Erase leaves the directory, because erase can't prove that the wallet made the
   directory.
2. **Ownership.** Nothing that belongs to a store goes without proof of ownership. A rollback
   proves ownership through the session that made the store. Erase proves ownership when one of
   the store's `pwslot` items opens this keyring at or above the floor. Only this directory's
   create, open and erase delete its `staging.<hash>` item.
3. **Record first, record last.** A fresh erase writes its record before it opens the keyring,
   and so before any keychain call. A rollback writes the record before its first deletion. Both
   delete the record only after every wipe and deletion that the record guards. Erase therefore
   has three intervals. Before the record's `rename`, a failure leaves the whole wallet. While the
   record exists, every failure keeps the record. Once the record's `unlink` succeeds, erase is
   done.
4. **Reports.** A failed erase or rollback leaves its record, or a whole wallet. An erase that
   reports success leaves no record.
5. **Recovery.** Every crash leaves a state that the app's next call finishes. The probe reports
   `Empty`, and create runs. The probe reports `Locked`, and open or erase runs. The probe
   reports `ErasePending`, and erase runs.
6. **No secret outlives its wallet.** After an erase, no unlock item of the store stays, unless
   no item proves ownership. Only the directory's own staging item can outlive a create that never
   committed (residual 2).
7. **Undo.** A create failure other than `Uncertain`, `Damaged` or `Cleanup` undoes create's
   changes once the directory holds nothing. A found directory gets back its mode, and loses the
   backup exclusion only when create added the attribute. Each of the two restores runs, even
   when the other fails. Creation leftovers keep the directory at `0700` and excluded until the
   next create sweeps the leftovers. A failure before the lock leaves the directory untouched.

## Create

| Step | Calls | Durable after the step | Next call after a crash after the step |
| --- | --- | --- | --- |
| 1. Make an absent directory | `mkdir` | An empty `0700` directory | Create accepts the empty directory. |
| 2. Lock the directory and sync a new directory's entry | `flock`, `sync` | Nothing new | Create runs again. |
| 3. Check the entries | `read` | Nothing new | Create runs again. |
| 4. Tighten the mode of a found directory | `fchmod`, `fstat` | The directory at `0700` | Create runs again (residual 1). |
| 5. Sweep an interrupted create's leftovers | `unlink`, `read`, `wipe`, `sync`, `rmdir` | No leftovers | Create runs again. |
| 6. Exclude the directory from Time Machine | `setxattr` | The exclusion | Create runs again (residual 1). |
| 7. Stage the keychain secret and read it back | `kc.set`, `kc.get` | `staging.<hash>` | Create runs again and replaces the item (residual 2). |
| 8. Check that no keyring exists and no floor names the new store | `read`, `kc.get` | Nothing new | Create runs again. |
| 9. Write `state-0000000000000001/state` | `read`, `mkdir`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, `sync` | The first state | Create sweeps the state in step 5. |
| 10. Write `keyring.tmp` | `read`, `kc.get`, `read`, `unlink`, `create`, `write`, `sync`, `sync` | `keyring.tmp` | Create sweeps `keyring.tmp` in step 5. |
| 11. Commit `keyring.tmp` as `keyring` | `rename`, `sync` | The wallet, with its secret in the staging item | Open asks the user to confirm the missing floor, then recovers the secret from the staging item. |
| 12. Adopt the first state | `read` | Nothing new | Open asks the user to confirm the missing floor, then recovers the secret from the staging item. |
| 13. Raise the floor | `kc.get`, `kc.set` | `floor.<store>` | Open recovers the secret from the staging item and promotes the secret. |
| 14. Promote the secret and read it back | `kc.set`, `kc.get` | `pwslot.<store>.<slot>` | Open uses the promoted item and sweeps the staging item. |
| 15. Delete the staging item | `kc.delete` | The finished keychain wallet | Open runs. |
| 16. Add the fallback password with `Store::add` | `kc.get` for the reauthentication, three pairs of `kc.get` and `read` for the floor and keyring checks, the commit of steps 10 and 11, then `kc.get`, `kc.set` | The second slot | Open runs with either slot. |

A failure before the lock in step 2 leaves a new directory, because another session may hold the
lock. A `Store::create` failure without a commit deletes the staging item. Any failure but
`Uncertain`, `Damaged` or `Cleanup` then undoes create's changes under the lock, as invariant 7
says. That undo removes a directory that create made. `Uncertain`, `Damaged` and `Cleanup` keep
every file and the staging item, and open then finds the store if the store exists. A failed
step 14 keeps the committed wallet and its staging item (design question D1). A failed step 15
leaves the staging item, and `OpenedWallet::keychain_cleanup_issue` reports the failure.

## Create rollback

Step 16 can fail while the session still owns the new store, after a password error,
`InvalidSlot` or `NotCommitted`. Create then rolls the new wallet back. Any other failure keeps the committed
keychain wallet.

| Step | Calls | Durable after the step | Next call after a crash here |
| --- | --- | --- | --- |
| 1. Write the erase record through `erase.tmp` | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase`, holding `OFERASE1` | Erase resumes. |
| 2. Delete the staging item | `kc.delete` | No staging item | Erase resumes. |
| 3. Delete the store's orphaned items | `kc.list`, `kc.delete` | No orphaned item | Erase resumes. |
| 4. Delete the floor item | `kc.delete` | No `floor.<store>` | Erase resumes (residual 3). |
| 5. Delete the live item | `kc.delete` | No unlock item of the store | Erase resumes. |
| 6. Wipe the files | `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase resumes. |
| 7. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |
| 8. Remove a directory that create made, or restore a found one | `rmdir`, `sync`, or `removexattr`, `fchmod` | The directory as create found it | Create runs. |

## Erase

Erase starts fresh, or resumes when the directory holds a valid record. Other content in `erase`
stops erase, open, probe and create with `Io("erase_record", InvalidData)`.

| Step | Calls | Durable after the step | Next call after a crash here |
| --- | --- | --- | --- |
| 1. Lock the directory and read the record | `flock`, `read` | Nothing new | Erase runs again. |
| 2. Read and parse `keyring` | `read` | Nothing new | Erase runs again. |
| 3. Write the erase record on a fresh erase | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase` | Erase resumes. |
| 4. Open the keyring with each live `pwslot` item | `kc.get`, then `Store::open`'s reads, floor reads, syncs, floor raise and cleanup | The proof of ownership, or its absence | Erase resumes. |
| 5. Delete the staging item | `kc.delete` | No staging item | Erase resumes. |
| 6. Delete the orphaned items, then the live items | `kc.list`, `kc.delete` | No unlock item of the store | Erase resumes. |
| 7. Wipe the files | `wipe`, `sync`, `unlink`, `rmdir` | No wallet file | Erase resumes. |
| 8. Delete the record | `unlink`, `sync` | An empty directory | Create runs. |

Erase reports success once the record's `unlink` succeeds. A failed directory sync after the
`unlink` only lets a power loss bring the record back, and the next erase then finishes.

### Ownership in step 4

- **Owned.** An item opens the keyring. A missing floor counts as confirmed, because erase deletes
  the store. Steps 5 and 6 delete the store's items.
- **Not owned.** No item exists, no item opens the keyring, or the keyring is below the floor.
  Erase deletes only the staging item, because another copy of the store may own the items.
- **Unknown.** A keychain error, a failed floor read, a failed sync or a failed floor raise stops
  erase. The record stays, and the next erase tries again.

`Store::open` also runs `ofw-keyslot`'s cleanup inside the record. The cleanup can wipe and remove
obsolete state directories before step 5. A cleanup failure that `Store::open` only records
doesn't stop erase, because step 7 wipes the files anyway.

## Resumed erase

A resumed erase runs erase's steps 4 to 8. A missing keyring, or a keyring whose first byte is
zero, skips step 4. The wipe writes zeros from the first byte, and every keyring starts with the
magic `OFKR`. The live items then went before the wipe, so nothing proves or needs ownership. Any
other read or parse failure stops the erase with the record kept, because the keyring may still
open with a live item. A keyring in a newer format after a downgrade is one example. A crash
before the record's `unlink` leaves the record, and the next erase resumes again.

## Residuals

1. **Mode after a crash.** Create keeps a found directory's mode and exclusion only in memory. A
   crash after step 4 of create leaves a found directory at `0700`, and a crash after step 6 also
   leaves the exclusion. An interrupted rollback leaves the directory, made or found, at `0700`.
   A failed create that leaves creation leftovers keeps the directory at `0700` too. The next
   create records `0700` as the prior mode (design question D4).
2. **Staging without a wallet.** A crash between create's steps 7 and 11 leaves the staging item
   without a wallet. A keychain failure that hits both the read-back in step 7 and the cleanup
   after the read-back does the same. The next create in the directory replaces the item. Open
   finds no keyring there, so open returns `NotFound` and leaves the item. A staging item stays
   behind too when its directory moves, because the account name hashes the path (design
   question D9).
3. **Floor after an interrupted rollback.** A resumed rollback is an erase, and erase keeps
   `floor.<store>` (design question D2). A rollback that a crash stops can leave the floor item of
   a store that never reached the caller.
4. **Power loss.** The harness models a process crash. A power loss can also drop a write that no
   sync covered. The syncs in these tables and `ofw-keyslot`'s own crash harness cover that case.
5. **Damaged genuine keyring.** Erase counts a keyring whose slot records no longer open as not
   owned, so the store's live item stays (design question D10).

## Harness

`src/tests_crash.rs` and `src/tests_crash_erase.rs` run each operation once without faults and
number its calls. They then run the operation again for every numbered call, once with only that
call failing and once with a crash at that call. The runs share out over up to eight threads,
because the fault plan is per thread. `src/tests_crash_checks.rs` holds the checks.

- **Before recovery.** A success leaves a whole wallet or a finished erase. A failed create leaves
  its record, a committed wallet with an unlock item, or the undo of invariant 7. A failed erase
  leaves its record, or the whole wallet with every unlock item.
- **Record guards.** The plan notes before each call whether the directory holds a record. Every
  floor and `pwslot` deletion of a rollback, and every keychain call and wipe of an erase, must
  run while the record exists.
- **Recovery.** The app's next call runs, as invariant 5 says. An empty or restored directory gets
  a new wallet, which an erase then removes. A committed wallet opens with each of its
  credentials before the erase.
- **After recovery.** The directory is empty, and kept when create found the directory. No unlock
  item of the wallet stays. The keychain items of other wallets stay.

### Operations

- a keychain create in a new directory, in a found directory and over creation leftovers,
- a create with a fallback password,
- a create rollback in a new directory and in a found directory,
- a password create, and a failed password create in a new and in a found directory,
- a keychain create in a found directory whose floor read fails,
- a fresh erase with an orphaned item, an erase without a floor item and an erase without a
  keychain item,
- a resumed erase, from a crash right after the record, after the last keychain deletion, after
  the keyring's wipe and after the keyring's `unlink`.
