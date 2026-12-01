# signer-core

The manufacturer-facing guide and security rules are in [the crate's
README](../../crates/signer-core/README.md). This page covers internals.

## Session (`session.rs`, `session/framing.rs`)

The session moves through three states: `Waiting` (scanning for the app's magic bytes), `Announced`
(replied, and nothing else goes out) and `Acked`.

These rules govern the session.

- While `Announced`, up to 10 magic bytes are in-flight noise, and the 11th starts over (firmware's
  `MAGIC_BYTES_RESET_THRESHOLD`). Magic bytes while `Acked` mean the app started over, so the session drops
  everything in progress, the pending name included, and replies again.
- A frame that doesn't decode, or waits over a second for its next byte, puts the session back to
  `Waiting`, where the scan for magic bytes finds the frames again. Nothing is sent meanwhile.
- A frame the link couldn't deliver whole (`write_all` returns `TimedOut`) also puts the session
  back to `Waiting`. The app can't find the frames after it, so nothing more goes out until its
  magic bytes.
- If no ack comes within 5 seconds, the session calls `SignerUi::app_too_old`.
- Like the firmware, the session acts on messages before the ack too, but replies wait for it.
- A signer's own screen reads two things from the session. `connected()` is true from the ack
  until the session starts over, and `name()` is the name the signer has saved.

## Flows (`flows.rs`, `flows/backup.rs`)

The flows keep one `Prompt` at a time, and the prompt holds the `frostsnap_core` phase its answer
acts on. A new prompt replaces the old one, and `Cancel` drops it. Only an answer that fits the
prompt moves it on. This table gives the outcome when the user confirms a prompt or enters words
for it.

| Prompt        | Outcome                                                                   |
| ------------- | ------------------------------------------------------------------------- |
| KeygenCheck   | The flows call `keygen_ack`.                                              |
| Sign          | The flows call `sign_ack`, which writes the nonce slot, then hands out shares. |
| VerifyAddress | The prompt closes.                                                        |
| RevealBackup  | The flows decrypt the words and show them.                                |
| BackupShown   | The flows send `BackupRecorded`.                                          |
| CheckBackup   | The flows send `BackupChecked`, but only if the words match.              |
| EnterBackup   | The flows call `tell_coordinator_about_backup_load_result`.               |
| Erase         | The session erases, sends `EraseConfirmed`, then sends `Reset`.           |

A screen that goes away takes its prompt with it: `Cancel`, a name preview, or a flow ending on
the idle screen. Nonces are made a slice per `poll`, as Frostsnap firmware makes them between
messages, so a big request never stops the session hearing the app. `Cancel` drops them. A Nostr request is shown only
when the event's id is the hash being signed. Its content is the app's word.

Like the firmware, the signer confirms consolidation without asking. The previewed name is saved, and
`SetName` sent, when keygen finalizes, a backup is saved, or a share is consolidated.

## Storage (`storage/`)

The state directory works like this.

- The plain `header` holds the magic `OFSD`, the format version (2), the Argon2id cost (64 MiB,
  3 passes, 1 lane), a 16-byte salt, a 32-byte password check and a 32-byte board check.
- Argon2id gives a root key and the password check. HMAC-SHA256 under the root key mixes in the
  `Binding` (the board's serial on a Pi, nothing on the desktop) to give the sealing key and the
  board check. A wrong password is `WrongPassword` on any board, and the right one on another
  board is `OtherBoard`.
- Each of `secret`, `log` and `nonce-<n>` holds a 12-byte random nonce, then ChaCha20-Poly1305
  ciphertext. The associated data is the format version and the file name, so a file moved onto another name
  fails to open.
- Every file is written when the directory is made, so a missing one is `Corrupt`. Only this build's
  exact Argon2id cost is accepted.
- The directory itself is `flock`ed from the moment it is made, and while any part of a signer can
  write, so only one signer runs per directory. A directory without a `header` (setup cut short)
  is `Corrupt`, and can be erased.
- A write goes to `<name>.tmp`, which is fsynced and renamed over `<name>`. Then the directory is
  fsynced.
- The log is one sealed file, rewritten whole on each append: cut short anywhere, it fails to
  open instead of loading part of the state.
- A nonce slot write that fails ends the process: `NonceStreamSlot` can't return an error.

## Edge cases

- A core message `frostsnap_core` rejects gets a `Debug` note to the app's log.
- If no name is pending when keygen ends, the signer keeps its name and sends nothing.
- A restored or copied state directory can reuse a nonce, as [roadmap.md](../roadmap.md)
  explains.
