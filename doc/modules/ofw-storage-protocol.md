# ofw-storage crash protocol

This page lists every step of the desktop wallet's create, create rollback, erase and resumed
erase. Each step names its calls and the state that is durable after the step. It also names the
app's next call after a crash at that point. [ofw-storage.md](ofw-storage.md) describes
the crate. Design 24's "Files", "Enrollment" and "Phone" erase sections set the rules that these
tables follow.

The call names are the fault points that `src/fault.rs` numbers. Each point runs before one call
that changes the disk, or before one keychain call. The disk points are `mkdir`, `fchmod`,
`setxattr`, `removexattr`, `create`, `write`, `wipe`, `sync`, `rename`, `unlink` and `rmdir`. The
keychain points are `kc.get`, `kc.set`, `kc.delete` and `kc.list`. Reads of the disk have no
point, because a read changes nothing.

## Invariants

1. **Directories.** Create, its rollback and erase never remove a directory that create found.
   Only a failed create removes a directory, and only a directory that this create made. Erase
   leaves the directory, because erase can't prove that the wallet made the directory.
2. **Ownership.** Nothing that belongs to a store goes without proof of ownership. A rollback
   proves ownership through the session that made the store. Erase proves ownership when one of
   the store's `pwslot` items opens this keyring at or above the floor. Only this directory's
   create, open and erase delete its `staging.<hash>` item.
3. **Record first, record last.** A fresh erase writes its record before it opens the keyring,
   and so before any keychain call. A rollback writes the record before its first deletion. Both
   delete the record only after every wipe and deletion that the record guards. Without a record,
   the wallet is therefore whole or gone.
4. **Reports.** A failed erase or rollback leaves its record, or a whole wallet. An erase that
   reports success leaves no record.
5. **Recovery.** Every crash leaves a state that the app's next call finishes. The probe reports
   `Empty`, and create runs. The probe reports `Locked`, and open or erase runs. The probe
   reports `ErasePending`, and erase runs.
6. **No secret outlives its wallet.** After an erase, no unlock item of the store stays, unless
   no item proves ownership. Only a crash before the first commit can leave an unlock item without
   a wallet: the directory's own staging item (residual 2).
7. **Undo.** A failed create that made no commit and met no crash restores a found directory. The
   directory gets back its mode, and loses the backup exclusion that create added. Each of the
   two restores runs, even when the other fails.

## Create

| Step | Calls | Durable after the step | Next call after a crash here |
| --- | --- | --- | --- |
| 1. Make an absent directory, or lock a found one | `mkdir`, `sync` | An empty `0700` directory | Create accepts the empty directory. |
| 2. Check the entries | none | Nothing new | Create runs again. |
| 3. Tighten the mode of a found directory | `fchmod` | The directory at `0700` | Create runs again (residual 1). |
| 4. Sweep an interrupted create's leftovers | `unlink`, `wipe`, `sync`, `rmdir` | No leftovers | Create runs again. |
| 5. Exclude the directory from Time Machine | `setxattr` | The exclusion | Create runs again. |
| 6. Stage the keychain secret and read it back | `kc.set`, `kc.get` | `staging.<hash>` | Create runs again and replaces the item (residual 2). |
| 7. Check that no floor names the new store | `kc.get` | Nothing new | Create runs again. |
| 8. Write `state-0000000000000001/state` | `mkdir`, `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync`, `sync` | The first state | Create sweeps the state in step 4. |
| 9. Write `keyring.tmp` | `kc.get`, `unlink`, `create`, `write`, `sync`, `sync` | `keyring.tmp` | Create sweeps `keyring.tmp` in step 4. |
| 10. Commit `keyring.tmp` as `keyring` | `rename`, `sync` | The wallet, with its secret in the staging item | Open recovers the secret from the staging item and promotes the secret. |
| 11. Raise the floor | `kc.get`, `kc.set` | `floor.<store>` | Open asks the user to confirm the missing floor. |
| 12. Promote the secret and read it back | `kc.set`, `kc.get` | `pwslot.<store>.<slot>` | Open uses the promoted item and sweeps the staging item. |
| 13. Delete the staging item | `kc.delete` | The finished keychain wallet | Open runs. |
| 14. Add the fallback password with `Store::add` | `kc.get`, then the commit of steps 9 and 10, then `kc.get`, `kc.set` | The second slot | Open runs with either slot. |

A failure between `mkdir` and the lock in step 1 or 2 removes the new directory again. A
`Store::create` failure without a commit deletes the staging item. A definite failure also
gives the directory back its state. An `Uncertain`, `Damaged` or `Cleanup` failure keeps every
file and the staging item, and open then finds the store if it exists. A failed step 12 keeps the
committed wallet and its staging item (design question D1).

## Create rollback

Step 14 can fail while the session still owns the new store: a password error, `InvalidSlot` or
`NotCommitted`. Create then rolls the new wallet back. Any other failure keeps the committed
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
| 1. Lock the directory and read the record | none | Nothing new | Erase runs again. |
| 2. Read and parse `keyring` on a fresh erase | none | Nothing new | Erase runs again. |
| 3. Write the erase record on a fresh erase | `unlink`, `create`, `write`, `sync`, `sync`, `rename`, `sync` | `erase` | Erase resumes. |
| 4. Open the keyring with each live `pwslot` item | `kc.get`, then `Store::open`'s floor reads, syncs and floor raise | The proof of ownership, or its absence | Erase resumes. |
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

## Resumed erase

A resumed erase runs erase's steps 4 to 8. A keyring that the wipe already reached, or a missing
keyring, skips step 4. The live items then went before the wipe, so nothing proves or needs
ownership. Any other keyring read failure stops the erase with the record kept, because the
keyring may still open with a live item. A crash during a resumed erase leaves the record, and the
next erase resumes again.

## Residuals

1. **Mode after a crash.** Create keeps a found directory's mode and exclusion only in memory. A
   crash after step 3 of create leaves the directory at `0700` with the exclusion. An interrupted
   rollback leaves the directory, made or found, at `0700`. The directory holds no wallet.
2. **Staging after a crash.** A crash between create's steps 6 and 10 leaves the staging item
   without a wallet. The next create in the directory replaces the item, and the next open deletes
   the item.
3. **Floor after an interrupted rollback.** A resumed rollback is an erase, and erase keeps
   `floor.<store>` (design question D2). A rollback that a crash stops can leave the floor item of
   a store that never reached the caller.
4. **Power loss.** The harness models a process crash. A power loss can also drop a write that no
   sync covered. The syncs in these tables and `ofw-keyslot`'s own crash harness cover that case.

## Harness

`src/tests_crash.rs` runs each operation once without faults and numbers its calls. It then runs
the operation again for every numbered call, once with only that call failing and once with a
crash at that call. After each run, it runs the app's recovery path and checks the invariants
above. The runs share out over up to eight threads, because the fault plan is per thread.

### Operations

- a keychain create in a new directory and in a found directory,
- a create rollback in a new directory and in a found directory,
- a fresh erase,
- a resumed erase, from a crash right after the record and from a crash right after the last
  keychain deletion.
