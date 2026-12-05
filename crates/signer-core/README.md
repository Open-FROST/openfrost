# signer-core

`signer-core` is a FROST signer that speaks the
[Frostsnap Signer Protocol v1](https://github.com/frostsnap/frostsnap/pull/696). The Frostsnap app
from the pinned protocol fork therefore treats it like a USB signer. To build your own signer on
`signer-core`, bring three parts.

- A link to the app
- A screen with a way to confirm
- A place to keep an encrypted state directory

Every piece of FROST, nonce and wallet-key logic comes from `frostsnap_core`. This crate adds only
what a signer around it needs, including the derivation of the device keypair and the sealed
storage. The planned [Android and iPhone apps](../../doc/design/phone-signer.md) share this core,
with phase 8b's offline envelope and QR exchange. The project plans hardware sealing and phone
bridges. Fixes to `frostsnap_core` and `frost_backup` go openly into the pinned fork. The project
plans no changes to upstream Frostsnap.

| Module      | Purpose                                                                                  |
| ----------- | ---------------------------------------------------------------------------------------- |
| `prf`       | The device secret, and the PRF that `frostsnap_core` uses to derive every key and nonce |
| `storage`   | The state directory, sealed under the device password                                    |
| `signer`    | `frostsnap_core`'s `FrostSigner`, loaded from and saved to the state directory           |
| `flows`     | What the signer does with each message, and what it asks the user                        |
| `session`   | The protocol, with framing, the handshake and the message loop                           |
| `ui`        | The `SignerUi` trait your screen implements                                              |
| `transport` | The `Transport` trait your link implements                                               |
| `identity`  | The reference signer's announcement and USB strings                                      |

## Building

```rust,no_run
use signer_core::flows::Flows;
use signer_core::session::Session;
use signer_core::signer::Signer;
use signer_core::storage::StateDir;
use signer_core::transport::Transport;
use signer_core::ui::SignerUi;
use std::path::Path;

fn serve(
    link: impl Transport,
    ui: impl SignerUi,
    state_dir: &Path,
    device_password: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = StateDir::open(state_dir, device_password)?;
    let flows = Flows::new(Signer::open(state)?, ui);
    // Announce your own manufacturer, model and version here.
    let session = Session::new(link, flows, signer_core::identity::announcement());
    // Returns once the user erases the signer, handing back the link for a new signer.
    let _link = session.run()?;
    Ok(())
}
```

**Parts**

- **`Transport`.** The link is a byte stream with read timeouts, such as a USB CDC-ACM gadget, a
  serial port or a pseudo-terminal. Write each frame in one call. Return `TimedOut` when a frame
  can't reach the app whole. The session then starts over and waits for the app's magic bytes.
- **`SignerUi`.** The screen has one method for each item that the user must see or confirm. Each
  method shows a screen and returns at once. The user's answer comes back through `poll`. The
  session keeps reading the app while a prompt is up, so a `Cancel` from the app can remove the
  prompt.
- **`StateDir`.** `StateDir::create` makes a new signer with a new device id, and `StateDir::open`
  unlocks an existing signer. On hardware with a serial number, use `create_bound` and
  `open_bound` with a `Binding` made from the serial number. A state directory copied to another
  board then won't open on that board.

`signer-desktop` in this repository is a complete, small example.
[doc/manufacturers.md](https://github.com/Open-FROST/openfrost/blob/main/doc/manufacturers.md)
covers the announcement, the USB identity and testing against the app's own code.

## Security rules

Follow these rules, or your signer can lose its user's funds.

1. **Show, then act.** The app can't see your screen. Show the user the action that the signer is
   about to take. Act only on the user's answer on the signer. `flows` acts only on an answer to
   the prompt on screen, and your `SignerUi` must answer only with what the user pressed or typed.

   Never confirm without the user. Drop any input that the user typed or pressed before a prompt
   appeared. Text in a summary comes from the app. Show that text in a way that can't move the
   cursor, hide text or start new lines.
2. **A signature share leaves only after its nonce state is on disk.** The nonce slots take these
   steps for each change before `frostsnap_core` releases a share.
   1. They write the change to a temp file.
   2. They fsync the temp file.
   3. They rename the temp file.
   4. They fsync the directory.

   A failed write stops the process. Don't replace the storage with storage that skips any of
   these steps.
3. **One signer per state directory, and never restore or copy the directory.** `StateDir` locks
   its directory, so it refuses a second signer on that directory. An attacker can make a signer
   that started from an older or copied state directory sign twice with one nonce. Two signatures
   with one nonce give away the share. To move a share, restore it from its backup words onto a
   new signer. A fresh nonce stream on every start would close the rollback problem, but it needs
   a change in the pinned fork ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)).
4. **Nothing secret in plain text.** The storage seals everything in the state directory except
   its `header`. It uses ChaCha20-Poly1305 under a key from the device password (Argon2id,
   64 MiB). The sealed data includes the share backup that a restore keeps in the log until the
   signer consolidates the share.
5. **Call it a device password.** Never call it a passphrase, because people read that word as a
   BIP39 25th word. A device password changes no keys and isn't part of any backup. A user who
   loses the device password restores the shares from their backup words.
6. **USB identity.** Set the USB product string to exactly `FROST Signer`. Keep your own vendor and
   product ids.
7. **Erasing makes a new signer.** After an erase, start again with `StateDir::create`.
   `StateDir::create` makes a new device secret, and so a new device id. The old device id never
   returns.

The session itself keeps the protocol's other rules.

- It waits for `AnnounceAck`.
- It tells the user to update the app after 5 seconds without an `AnnounceAck`.
- It follows the magic-bytes rules.
- It starts over when a frame doesn't decode.
- It ignores a message body that it can't decode, and the messages meant only for Frostsnap
  firmware.

## Tests

`cargo test -p signer-core` runs the protocol against `frostsnap_coordinator`'s real
`UsbSerialManager`. It runs every flow against `frostsnap_core`'s coordinator, with plain
`FrostSigner`s in place of Frostsnap devices. `cargo test -p signer-core -- --ignored` runs the
two rollback tests, which fail until a fix for frostsnap#694 lands.
