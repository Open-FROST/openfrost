# signer-core

[The crate's README](../../crates/signer-core/README.md) holds the guide for manufacturers and
the security rules. This page covers internals.

## Session (`session.rs`, `session/framing.rs`)

The session moves through three states.

- `Waiting`. The session scans for the app's magic bytes.
- `Announced`. The session replied, and it sends nothing else.
- `Acked`. The session received the app's ack.

### Rules

- In the `Announced` state, the session treats up to 10 magic bytes as in-flight noise. At the
  11th, the session starts over (firmware's `MAGIC_BYTES_RESET_THRESHOLD`).
- Magic bytes in the `Acked` state mean that the app started over. The session then drops all
  work in progress, including the pending name, and replies again.
- A frame that doesn't decode, or that waits over a second for its next byte, puts the session
  back to `Waiting`. In `Waiting`, the session scans for magic bytes to find the frames again, and
  it sends nothing.
- The session goes back to `Waiting` after a frame that the link couldn't deliver whole
  (`write_all` returns `TimedOut`). The app can't find the frames after that frame, so the
  session sends nothing more until the app's magic bytes arrive.
- The session calls `SignerUi::app_too_old` when no ack comes within 5 seconds.
- Like the firmware, the session acts on messages that arrive before the ack. Its replies wait for
  the ack.
- A signer's own screen reads two values from the session. `connected()` is true from the ack
  until the session starts over. `name()` is the name that the signer saved.

## Flows (`flows.rs`, `flows/backup.rs`)

The flows keep one `Prompt` at a time, and the prompt holds the `frostsnap_core` phase that its
answer changes. A new prompt replaces the old prompt, and `Cancel` drops the prompt. Only an
answer that fits the prompt advances its phase. Each prompt leads to the outcome below when the
user confirms the prompt or answers it with backup words.

| Prompt        | Outcome                                                                              |
| ------------- | ------------------------------------------------------------------------------------ |
| KeygenCheck   | The flows call `keygen_ack`.                                                         |
| Sign          | The flows call `sign_ack`, which writes the nonce slot and then releases the shares. |
| VerifyAddress | The prompt closes.                                                                   |
| RevealBackup  | The flows decrypt and show the words.                                                |
| BackupShown   | The flows send `BackupRecorded`.                                                     |
| CheckBackup   | The flows send `BackupChecked` only when the words match.                            |
| EnterBackup   | The flows call `tell_coordinator_about_backup_load_result`.                          |
| Erase         | The session erases, sends `EraseConfirmed`, then sends `Reset`.                      |

A prompt goes away with its screen. Three events take a screen away.

- `Cancel`
- A name preview
- A flow that ends on the idle screen

The flows make nonces one slice per `poll`, as Frostsnap firmware makes nonces between messages.
A big request therefore never stops the session from hearing the app. `Cancel` drops the work.
The flows show a Nostr request only when the event's id is the hash to sign. The event's content
is the app's word.

Like the firmware, the signer confirms consolidation without asking the user. The signer saves
the previewed name and sends `SetName` when one of these events happens.

- Keygen finalizes.
- The signer saves a backup.
- The signer consolidates a share.

## Storage (`storage/`)

- The plain `header` holds six fields.
  - The magic `OFSD`
  - The format version (2)
  - The Argon2id cost (64 MiB, 3 passes, 1 lane)
  - A 16-byte salt
  - A 32-byte password check
  - A 32-byte board check
- Argon2id gives a root key and the password check. HMAC-SHA256 under the root key mixes in the
  `Binding` to give the sealing key and the board check. The `Binding` can hold a value such as a
  board's serial, and on the current signers it holds nothing. A wrong password gives
  `WrongPassword` on any board. The right password on another board gives `OtherBoard`.
- The files `secret`, `log` and `nonce-<n>` each hold a 12-byte random nonce, then
  ChaCha20-Poly1305 ciphertext. The associated data is the format version and the file name, so a
  renamed file fails to open.
- `StateDir` writes every file when it makes the directory, so a directory with a missing file is
  `Corrupt`. `StateDir` accepts only this build's exact Argon2id cost.
- `StateDir` holds a `flock` on the directory from the moment it makes the directory, and while
  any part of a signer can write. Only one signer therefore runs per directory. A directory
  without a `header` (setup cut short) is `Corrupt`, and an erase can remove such a directory.
- A write goes to `<name>.tmp`. The storage fsyncs that file and renames it over `<name>`, then
  fsyncs the directory.
- The log is one sealed file, and each append rewrites the whole file. A log cut short anywhere
  fails to open, so the signer never loads part of the state.
- A failed nonce slot write ends the process, because `NonceStreamSlot` can't return an error.

## Edge cases

- The signer sends a `Debug` note to the app's log for each core message that `frostsnap_core`
  rejects.
- The signer keeps its name and sends no message when no name is pending at the end of keygen.
- A restored or copied state directory can reuse a nonce, as [roadmap.md](../roadmap.md)
  explains.
