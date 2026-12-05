# Manufacturers

This guide is for manufacturers building signers for an open FROST wallet. OpenFROST's new
reference signers are planned [Android and iPhone apps](design/phone-signer.md), sharing
`signer-core` and initially exchanging animated QR codes with OpenFROST Wallet. Phone storage uses
StrongBox or TrustZone on Android and the Secure Enclave on iPhone, with honest assurance levels.

The Pi signer and egui laptop app are parked. Their code stays built and tested, but no more
work is planned on these implementations and neither is recommended for real funds. The laptop
returns as [OpenFROST Signer OS](roadmap.md#signer-os). The serial examples below remain useful
for implementing Signer Protocol v1. Offline signing will use
[PSBTs with OpenFROST fields](design/phone-signer.md#signing-exchange), with an open spec and
vectors planned for other manufacturers. Pairing, keygen, backups, restore and nonce top-ups
keep phase 8b's offline envelope, with phase 8c's shared QR codec.

## Protocol

The Signer Protocol v1 was proposed upstream in draft PR
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696). [protocol.md](protocol.md) holds
a copy. It sets out how the app finds a signer on USB, the framing, the handshake, versioning,
every message, and what the signer and the app each owe the user. Signer Protocol v1 and the
Nostr spec stay unchanged. OpenFROST no longer plans upstream Frostsnap changes. Shared-crate
fixes, including wiping secrets in `frostsnap_core` and `frost_backup`, go openly into the pinned
fork. This guide does not depend on the upstream PR merging.

The protocol names Rust types as its authority. Those types live in `frostsnap_comms` and
`frostsnap_core`, so today a signer in another language must match their bincode encoding byte for
byte. [design/adoption.md](design/adoption.md) lists what a language-neutral spec still needs.

## Rules

A signer that breaks one of these rules can lose its user's funds.

1. **Show, then act.** The app can't see the signer's screen. The signer shows its user what it is
   about to do, and acts only on the user's answer on the signer. That covers the keygen check,
   every signature, showing and checking a backup, and erasing ([section 6](protocol.md#6-confirmation)).
   The signer never confirms without the user, and it drops input that came before the prompt
   appeared.
2. **Show app text inert.** Every name, address and note in a request comes from the app. The
   signer shows it so that it can't move the cursor, hide text, reorder text or start new lines.
3. **Save nonce state first.** A signature share leaves the signer only after the nonce state it
   used is on disk. The write goes to a temporary file, which is fsynced and renamed, and then the
   directory is fsynced. If the write fails, the signer stops.
4. **Never use a nonce twice.** A nonce used in two signatures gives away the share. Only one
   signer may run on a state directory at a time. A signer must never start from an older or copied
   state, because the app would then ask it for nonces it has already used. The fix is a fresh nonce
   stream at every start, which needs a fix in the pinned fork tracked by
   [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694). Until then, tell users to
   move a share by restoring it from its backup words onto a new signer.
5. **Stay safe against a bad app.** The signer never relies on the app for its own safety. It
   checks each request against what it knows, and refuses a request it can't show truthfully.
   For example, `signer-core`
   refuses a Nostr request whose event id isn't the hash it would sign. It ignores the messages
   meant only for Frostsnap firmware ([section 4](protocol.md#frostsnap-only-messages)).
6. **Seal the state.** The signer encrypts its shares at rest. Call the secret that unlocks them a
   device password, never a passphrase, because people read "passphrase" as a BIP39 25th word. A
   device password changes no keys and isn't part of any backup.
7. **Review memory before code.** Every component touching key material needs a reviewed
   Secrets in memory section in its design before implementation. Account for copies in the UI,
   platform bridges, renderers and error paths as well as the core.
8. **Make a new signer after an erase.** An erased signer starts again with a new device secret,
   and so with a new device id. Nothing about the old signer carries over to the new device id.

The app has a duty too. It randomizes every signing session, so a signer can't leak its share
through the nonces in its published signatures ([section 7](protocol.md#7-randomization)).

## Announcement

A signer says what it is in its `AnnounceSigner` message, right after the app's magic bytes
([section 3](protocol.md#3-handshake)). The announcement has four fields. The field named `maker`
holds the manufacturer's name.

| Field              | Rule                                                         |
| ------------------ | ------------------------------------------------------------ |
| `protocol`         | `SIGNER_PROTOCOL_V1` for this version of the protocol        |
| `maker`            | Your name as a manufacturer, as users should see it          |
| `model`            | The signer's model                                           |
| `software_version` | The version of the signer's software                         |

Each string is 1 to 32 bytes of printable ASCII, with no space at either end. The app refuses an
announcement that breaks this rule. A signer's name, which the user gives in the app, follows the
same rule with 14 bytes as the limit. OpenFROST's signers announce the manufacturer `OpenFROST`,
with the model `Reference Signer` on the Pi and the desktop, and `Laptop Signer` on the laptop.

The signer appears on USB as a CDC-ACM serial device. Its USB product string is exactly
`FROST Signer`, because apart from Frostsnap's own USB ids, the app opens no other port. Keep
your own USB vendor and product ids. A
signer never uses Frostsnap's ids and never sends Frostsnap's `Announce` message. A signer sends
the reset signal (`0x03`) before it restarts. A signer on a serial cable should also send it
whenever it takes up or lets go of a port. A USB signer leaves the bus when it restarts, but a
serial adapter stays on it, so the app can't tell that the signer behind the adapter restarted.

## Building

`signer-core` holds everything a signer needs between its link to the app and `frostsnap_core`.
It speaks the protocol, runs every flow, and keeps the state directory sealed. A signer built on
it brings three things: a link, a screen with a way to confirm, and a folder for its state.

Add it, and `frostsnap_comms` for the announcement, as git dependencies. Use the `frostsnap_comms`
revision that this repository's `Cargo.toml` pins.

```toml
[dependencies]
signer-core = { git = "https://github.com/Open-FROST/openfrost" }
frostsnap_comms = { git = "https://github.com/ostermayer/frostsnap", rev = "ebb5996af7b193a025e74a2ad8549e60f7732b98", default-features = false }
```

A signer then opens its state, wraps it in `Flows` with its screen, and runs a `Session` over its
link with its own announcement.

```rust
use frostsnap_comms::signer_protocol::{SignerAnnouncement, SIGNER_PROTOCOL_V1};
use signer_core::flows::Flows;
use signer_core::session::Session;
use signer_core::signer::Signer;
use signer_core::storage::StateDir;
use signer_core::transport::Transport;
use signer_core::ui::SignerUi;
use std::path::Path;

fn announcement() -> SignerAnnouncement {
    SignerAnnouncement {
        protocol: SIGNER_PROTOCOL_V1,
        maker: "Acme".into(),
        model: "S1".into(),
        software_version: env!("CARGO_PKG_VERSION").into(),
    }
}

fn serve(
    link: impl Transport,
    ui: impl SignerUi,
    state_dir: &Path,
    device_password: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = StateDir::open(state_dir, device_password)?;
    let flows = Flows::new(Signer::open(state)?, ui);
    let session = Session::new(link, flows, announcement());
    // `run` returns once the user erases the signer, and hands back the link for a new signer.
    let _link = session.run()?;
    Ok(())
}
```

The three parts each have a contract.

- **`Transport`.** The link is a byte stream with read timeouts. `read` waits up to its timeout
  for the first byte and returns 0 if none came. `write_all` gets one whole frame per call. If a
  frame can't reach the app whole, because no app is listening or the app stopped reading, it
  returns an error of kind `TimedOut`. The session then starts over and sends nothing until the
  app's magic bytes come again. Any other error ends the session.
- **`SignerUi`.** The screen has one method per thing the user must see or confirm. Each method
  replaces whatever is on screen and returns at once. The user's answer comes back later through
  `poll`, so the session keeps reading the app while a prompt is up, and a `Cancel` from the app
  can take down the prompt. `poll` returns only what the user really pressed or typed, after the
  prompt appeared. `dismiss` goes back to the idle screen.
- **`StateDir`.** The state directory holds the device secret, the log of saved changes and the
  nonce slots, all sealed under the device password. `StateDir::create` makes a new signer with a
  new device id, and `StateDir::open` unlocks an existing signer. A signer whose hardware has a
  serial number can use `create_bound` and `open_bound` with a `Binding` made from it, so a copy of
  the directory won't open on other hardware. `StateDir` locks its directory, so a second signer on
  it is refused. `storage::erase_dir` erases a directory whose device password is lost.

`Session::run` handles the whole loop. A signer with a loop of its own calls `Session::step`,
checks `Session::connected` and `Session::name` for its home screen, and calls `Session::erase`
when a step returns `StepOutcome::Erase`.

The retained serial implementations show different parts of the shared core.

- [`signer-desktop`](../crates/signer-desktop) is the smallest. It runs in a terminal over a
  pseudo-terminal.
- The parked [`signer-pi`](../crates/signer-pi) draws on a small screen and reads buttons, binds its state to
  the board, and serves the app as a USB gadget.
- The parked [`signer-laptop`](../crates/signer-laptop) runs the session on a thread of its own in a window,
  over a serial cable whose port the user can change.

## Scratch

A signer that doesn't use `signer-core` still needs `frostsnap_core`'s signer for keygen, nonces
and signing. Frostsnap's keygen differs from ChillDKG and its signing hashes differ from BIP 445,
so no other FROST library can take part today. `frostsnap_core` builds without the standard
library, as in Frostsnap firmware, and its `FrostSigner` implements the signer's side of
every core message. Around it, the signer writes the framing, the handshake and the storage, as
[protocol.md](protocol.md) specifies. `signer-core`'s `session` and `storage` modules are a
reference implementation of those parts.

## Tests

`signer-core`'s tests run the signer against the app's own code, with no hardware. A signer of your
own can test itself the same way, with `frostsnap_coordinator` as a dev-dependency at the same
revision as `frostsnap_comms`.

- **The handshake.** `crates/signer-core/tests/session.rs` runs the session over an in-memory
  serial line. The app's end is the app's real `UsbSerialManager`, which opens the line through a
  stand-in for its `Serial` trait (`tests/common/wire.rs`). The tests check the announcement, the
  ack and the name, the 5-second rule for an old app, the magic-bytes rules, decode errors,
  Frostsnap-only messages and erasing. `tests/lost_frame.rs` checks what happens when a frame
  is lost.
- **The flows.** `crates/signer-core/tests/flows.rs` and the tests beside it run keygen, signing,
  address checks, backups, restores and erasing. The app is `frostsnap_core`'s `FrostCoordinator`,
  with plain `FrostSigner`s standing in for Frostsnap devices, and messages pass between them at
  the core level (`tests/common/net.rs`). A scripted user answers each prompt
  (`tests/common/ui.rs`).
- **Nonce safety.** `crates/signer-core/tests/nonce_safety.rs` checks that a crash between
  saving a nonce slot and sending the share is safe, and that making nonces never stops the
  signer hearing the app. Two ignored tests show the rollback problem tracked by frostsnap#694.
  `cargo test -p signer-core -- --ignored` runs them, and they fail.
- **The app's side.** The app's own tests for signers from other manufacturers are
  `frostsnap_coordinator/tests/third_party_signer.rs` on the protocol branch.

[try-it.md](try-it.md) explains how to try a signer with the Frostsnap app.
