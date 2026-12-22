# Manufacturers

This guide is for manufacturers who want their signer to hold a share of a FROST wallet. The signer
works next to Frostsnap devices, OpenFROST's reference signers and signers from other manufacturers.
A signer can
build on `signer-core`, or it can speak the protocols with its own code. Either way, it must keep
the rules below. The Frostsnap app's own code can test the signer before any hardware exists.

## Links

| Link | Protocol | Wallet app | Status |
| --- | --- | --- | --- |
| USB | [Signer Protocol v1](protocol.md) | The Frostsnap app, and OpenFROST Wallet for v1 signers | Not merged upstream |
| USB | [Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`) | OpenFROST Wallet | Planned |
| Animated QR codes or files | Offline envelope and FROST PSBT fields ([v2](protocol.md#signer-protocol-v2)) | OpenFROST Wallet | Planned |

Frostsnap hasn't merged the Signer Protocol, so the Frostsnap app doesn't open signers from other
manufacturers. OpenFROST's fork of the app has the code, and `signer-core`'s Rust tests pass
against that code. Nobody has run the app built from the fork with a real signer from another
manufacturer.

An offline signer will sign PSBT style, in one round trip. The PSBT carries
[OpenFROST's FROST fields](design/phone-signer.md#signing-exchange), and OpenFROST will publish
their spec with test vectors for other manufacturers. Pairing, keygen, backups, restore and nonce
top-ups use the offline envelope, with a shared QR codec.
[compatibility.md](compatibility.md) lists which wallet apps support which signers.

## Protocol

OpenFROST wrote Signer Protocol v1 for Frostsnap in draft PR
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696), but Frostsnap hasn't merged the
PR. OpenFROST plans no more upstream changes to Frostsnap. [protocol.md](protocol.md) holds a copy
of v1 and names OpenFROST's [Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`)
extension for signer-owned nonce generations, whose full specification lands with the release
that adopts it. It sets out how a wallet app finds a signer on USB,
the framing, the handshake, versioning and every message. The protocol says what the signer and the wallet app each owe the user.
Fixes to `frostsnap_core` and `frost_backup`, such as secret wipes in memory, go openly into the
pinned fork.

The protocol names Rust types as its authority. Those types live in `frostsnap_comms` and
`frostsnap_core`, so a signer in another language must match their bincode encoding byte for
byte. [design/adoption.md](design/adoption.md) lists what a language-neutral spec still needs.

## Rules

A signer that breaks one of these rules can lose its user's funds.

1. **Show, then act.** The wallet app can't see the signer's screen. The signer shows its user
   what it will do, and acts only on the user's answer on the signer. The rule covers the keygen
   check, every signature, the display and check of a backup, and an erase
   ([section 6](protocol.md#6-confirmation)). The signer never confirms without the user, and it
   drops input from before the prompt appeared.
2. **Show app text inert.** Every name, address and note in a request comes from the wallet app.
   The signer shows the text so that it can't move the cursor, hide text, reorder text or start
   new lines.
3. **Save nonce state first.** A signature share leaves the signer only after its nonce state is
   on disk. The signer writes a temporary file, fsyncs and renames the file, and then fsyncs the
   directory. A failed write stops the signer.
4. **Never use a nonce twice.** A nonce used in two signatures gives away the share. Only one
   signer may run on a state directory at a time. A signer must never start from older or copied
   state, because a v1 wallet app would then ask for nonces that the signer already used.
   [Signer Protocol v2](protocol.md#signer-protocol-v2) fixes this with signer-owned nonce
   generations at every start, restore and import, replacing the upstream wait in
   [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694). OpenFROST's signers and
   wallet will adopt v2 in a coming release. Until adoption lands, tell users to move a share by
   a restore from its backup words onto a new signer.
5. **Stay safe against a bad wallet app.** The signer never relies on the wallet app for its own
   safety. It checks each request against what it knows, and refuses a request that it can't show
   truthfully. For example, `signer-core` refuses a Nostr request whose event id isn't the hash
   that it would sign. It ignores the messages for Frostsnap firmware only
   ([section 4](protocol.md#frostsnap-only-messages)).
6. **Seal the state.** The signer encrypts its shares at rest. Call the secret that unlocks them a
   device password, never a passphrase, because people read "passphrase" as a BIP39 25th word. A
   device password changes no keys and isn't part of any backup.
7. **Review memory before code.** Every component that touches key material needs a reviewed
   Secrets in memory section in its design before any code. Count the copies in the UI, platform
   bridges, renderers, error paths and the core.
8. **Make a new signer after an erase.** An erased signer starts again with a new device secret,
   and so with a new device id. Nothing about the old signer carries over to the new device id.

The wallet app has a duty too. It randomizes every signing session, so a signer can't leak its
share through the nonces in its published signatures ([section 7](protocol.md#7-randomization)).

## Announcement

A signer says what it is in its `AnnounceSigner` message, right after the wallet app's magic bytes
([section 3](protocol.md#3-handshake)). The announcement has four fields. The field named `maker`
holds the manufacturer's name.

| Field              | Rule                                                         |
| ------------------ | ------------------------------------------------------------ |
| `protocol`         | `SIGNER_PROTOCOL_V1` for v1, or `0x4f02` for [v2](protocol.md#signer-protocol-v2) once adopted |
| `maker`            | Your name as a manufacturer, as users should see it          |
| `model`            | The signer's model                                           |
| `software_version` | The version of the signer's software                         |

Each string is 1 to 32 bytes of printable ASCII, with no space at either end. The wallet app
refuses an announcement that breaks this rule. A signer's name, which the user gives in the wallet
app, follows the same rule with a limit of 14 bytes. OpenFROST's signers announce the manufacturer
`OpenFROST`. The model is `Reference Signer` on the desktop signer and `Laptop Signer` on the
laptop signer.

The signer appears on USB as a CDC-ACM serial device. Its USB product string is exactly
`FROST Signer`, because the Frostsnap app opens no other port apart from Frostsnap's own USB ids.
Keep your own USB vendor and product ids. A signer never uses Frostsnap's ids and never sends
Frostsnap's `Announce` message.

A signer sends the reset signal (`0x03`) before it restarts. A signer on a serial cable also sends
the signal whenever it takes or releases a port. A USB signer leaves the bus when it restarts, but
a serial adapter stays on the bus. Without the signal, the wallet app can't know that the signer
behind the adapter restarted.

## Building

`signer-core` holds everything a signer needs between its link to the wallet app and
`frostsnap_core`. It speaks the protocol, runs every flow, and keeps the state directory sealed.
A signer on `signer-core` brings a link, a screen with a way to confirm, and a folder for its state.

Add `signer-core` and `frostsnap_comms` as git dependencies. Use the `frostsnap_comms` revision
that this repository's `Cargo.toml` pins.

```toml
[dependencies]
signer-core = { git = "https://github.com/Open-FROST/openfrost" }
frostsnap_comms = { git = "https://github.com/ostermayer/frostsnap", rev = "ebb5996af7b193a025e74a2ad8549e60f7732b98", default-features = false }
```

A signer then opens its state, wraps the state in `Flows` with its screen, and runs a `Session`
over its link with its own announcement.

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

Each of the three parts has a contract.

- **`Transport`.** The link is a byte stream with read timeouts. `read` waits up to its timeout
  for the first byte, and returns 0 after a timeout with no byte. `write_all` gets one whole frame
  per call. It returns an error of kind `TimedOut` for a frame that can't reach the wallet app
  whole. The
  session then starts over and sends nothing until the wallet app's magic bytes come again. Any
  other error ends the session.
- **`SignerUi`.** The screen has one method for each thing that the user must see or confirm. Each
  method replaces the screen and returns at once. The user's answer comes back later through
  `poll`, so the session keeps reading while a prompt shows on the screen. A `Cancel` from the
wallet app can
  then take down the prompt. `poll` returns only what the user pressed or typed after the prompt
  appeared. `dismiss` goes back to the idle screen.
- **`StateDir`.** The state directory holds the device secret, the log of saved changes and the
  nonce slots, all sealed under the device password. `StateDir::create` makes a new signer with a
  new device id, and `StateDir::open` unlocks an existing signer. A signer whose hardware has a
  serial number can use `create_bound` and `open_bound` with a `Binding` from that serial. A copy
  of the directory then won't open on other hardware. `StateDir` locks its directory and refuses a
  second signer. `storage::erase_dir` erases a directory after the user loses its device password.

`Session::run` handles the whole loop. A signer with its own loop calls `Session::step`. It checks
`Session::connected` and `Session::name` for its home screen. It calls `Session::erase` when a step
returns `StepOutcome::Erase`.

Two signers in this repository show different parts of the shared core.

- [`signer-desktop`](../crates/signer-desktop) is the smallest. It runs in a terminal over a
  pseudo-terminal.
- The parked [`signer-laptop`](../crates/signer-laptop) runs the session on its own thread in a
  window, over a serial cable whose port the user can change.

## Scratch

A signer without `signer-core` still needs `frostsnap_core`'s signer for keygen, nonces and
signatures. Frostsnap's keygen differs from ChillDKG, and its signature hashes differ from BIP 445.
No other FROST library can therefore take part yet. `frostsnap_core` builds without the standard
library, as in Frostsnap firmware, and its `FrostSigner` implements the signer's side of every core
message. Around it, the signer writes the framing, the handshake and the storage, as
[protocol.md](protocol.md) specifies. `signer-core`'s `session` and `storage` modules are a
reference implementation of those parts.

## Tests

`signer-core`'s tests run the signer against the Frostsnap app's own code, with no hardware. Your
signer can test itself the same way, with `frostsnap_coordinator` as a dev-dependency at the same
revision as `frostsnap_comms`.

- **Handshake.** `crates/signer-core/tests/session.rs` runs the session over an in-memory serial
  line. The wallet app's end is the app's real `UsbSerialManager`, which opens the line through a
  stand-in for its `Serial` trait (`tests/common/wire.rs`). The tests check the announcement, the
  ack and the name, and the 5-second rule for an old app. They also check the magic-bytes rules,
  decode errors, Frostsnap-only messages and erases. `tests/lost_frame.rs` checks a lost frame.
- **Flows.** `crates/signer-core/tests/flows.rs` and the tests beside it run keygen, signatures,
  address checks, backups, restores and erases. The wallet app is `frostsnap_core`'s
  `FrostCoordinator`, with plain `FrostSigner`s in place of Frostsnap devices. Messages pass
  between them at the core level (`tests/common/net.rs`). A scripted user answers each prompt
  (`tests/common/ui.rs`).
- **Nonces.** `crates/signer-core/tests/nonce_safety.rs` checks that a crash between the save of a
  nonce slot and the send of the share is safe. It also checks that new nonces never stop the
  signer from reading the wallet app. Two ignored tests show the rollback problem that
  frostsnap#694 tracks. `cargo test -p signer-core -- --ignored` runs them, and they fail.
- **App.** The Frostsnap app's own tests for signers from other manufacturers are in
  `frostsnap_coordinator/tests/third_party_signer.rs` on the protocol branch.

[try-it.md](try-it.md) tells you how to try a signer with the Frostsnap app.
