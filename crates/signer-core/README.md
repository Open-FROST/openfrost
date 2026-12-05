# signer-core

`signer-core` is a FROST signer that speaks the
[Frostsnap Signer Protocol v1](https://github.com/frostsnap/frostsnap/pull/696), so the Frostsnap
app from the pinned protocol fork treats it like a USB signer. To build your own signer on it, bring a link to the app, a
screen with a way to confirm, and somewhere to keep an encrypted state directory.

Every piece of FROST, nonce and wallet-key logic comes from `frostsnap_core`. This crate adds only
what a signer around it needs, including the derivation of the device keypair and the sealed
storage. The planned [Android and iPhone apps](../../doc/design/phone-signer.md) share this core,
with phase 8b's offline envelope and QR exchange. Hardware sealing and phone bridges are planned
work. Fixes to `frostsnap_core` and `frost_backup` go openly into the pinned fork, with no upstream
Frostsnap changes planned.

| Module      | Purpose                                                                       |
| ----------- | ----------------------------------------------------------------------------- |
| `prf`       | The device secret, and the PRF `frostsnap_core` derives every key and nonce with |
| `storage`   | The state directory, sealed under the device password                         |
| `signer`    | `frostsnap_core`'s `FrostSigner`, loaded from and saved to the state directory |
| `flows`     | What the signer does with each message, and what it asks the user              |
| `session`   | The protocol: framing, the handshake and the message loop                     |
| `ui`        | The `SignerUi` trait your screen implements                                   |
| `transport` | The `Transport` trait your link implements                                    |
| `identity`  | The reference signer's announcement and USB strings                           |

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
  serial port or a pseudo-terminal. Write each frame in one call. If a frame can't reach the app
  whole, return `TimedOut`, and the session starts over and waits for the app's magic bytes.
- **`SignerUi`.** The screen has one method per thing the user must see or confirm. Each one puts
  a screen up and returns at once. The user's answer comes back through `poll`. The session keeps
  reading the app while a prompt is up, so a `Cancel` from the app can take down the prompt.
- **`StateDir`.** `StateDir::create` makes a new signer with a new device id, and `StateDir::open`
  unlocks an existing signer. If your hardware has a serial number, use `create_bound` and
  `open_bound` with a `Binding` made from the serial number. A state directory copied to another
  board then won't open on that board.

`signer-desktop` in this repository is a complete, small example.
[doc/manufacturers.md](https://github.com/Open-FROST/openfrost/blob/main/doc/manufacturers.md)
covers the announcement, the USB identity and
testing against the app's own code.

## Security rules

Keep these, or your signer can lose its user's funds.

1. **Show, then act.** The app can't see your screen. Show the user what the signer is about to do
   and act only on their answer on the signer. `flows` acts only on an answer to the prompt on
   screen, and your `SignerUi` must answer only with what the user actually pressed or typed.
   Never confirm without the user, and drop input the user typed or pressed before a prompt
   appeared. Text in a summary comes from the app, so show it in a way that can't move the
   cursor, hide text or start new lines.
2. **A signature share leaves only after its nonce state is on disk.** The nonce slots write each
   change to a temp file, fsync it, rename it and fsync the directory before `frostsnap_core` hands
   out a share. If a write fails the process stops. Don't swap in storage that skips any of these
   steps.
3. **One signer per state directory, and never restore or copy the directory.** `StateDir` locks its
   directory, so a second signer on it is refused. A signer started from an older or copied
   state directory can be led to sign twice with one nonce, which gives away its share. To move
   a share, restore it from its backup words onto a new signer. A fresh nonce stream on every
   start would close the rollback problem, but it needs a change in the pinned fork
   ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)).
4. **Nothing secret in plain text.** Everything in the state directory but its `header` is sealed
   with ChaCha20-Poly1305 under a key from the device password (Argon2id, 64 MiB). That includes
   the share backup a restore keeps in the log until the share is consolidated.
5. **Call it a device password.** Never call it a passphrase, because people read that word as a
   BIP39 25th word. A device password changes no keys and isn't part of any backup. If it is lost,
   the shares come back from their backup words.
6. **USB identity.** Set the USB product string to exactly `FROST Signer`. Keep your own vendor and
   product ids.
7. **Erasing makes a new signer.** After an erase, start again with `StateDir::create`. That
   makes a new device secret, and so a new device id. The old device id never returns.

The session already keeps the protocol's other rules. It waits for `AnnounceAck`, tells the user
to update the app after 5 seconds without one, and follows the magic-bytes rules. It starts over
when a frame doesn't decode, and ignores a message body it can't decode and the messages meant
only for Frostsnap firmware.

## Tests

`cargo test -p signer-core` runs the protocol against `frostsnap_coordinator`'s real
`UsbSerialManager`, and every flow against `frostsnap_core`'s coordinator with plain `FrostSigner`s
standing in for Frostsnap devices. `cargo test -p signer-core -- --ignored` runs the two rollback
tests that fail until frostsnap#694 is fixed.
