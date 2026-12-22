# Compatibility

OpenFROST wants signers and wallet apps from many manufacturers to work together on one FROST
wallet. OpenFROST builds on Frostsnap's code, so Frostsnap is the first test of that goal.

## Summary

| Case | Status | Reason |
| --- | --- | --- |
| Frostsnap devices in OpenFROST Wallet | Planned | Wallet phase 3 connects Frostsnap devices over USB. The wallet is in phase 1. |
| OpenFROST signers in the Frostsnap app | Not supported | Frostsnap hasn't merged v1 ([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)), and OpenFROST signers will adopt [Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`). The Frostsnap app speaks v1 only, so merging v1 will not support v2 signers. |
| Phone signers in the Frostsnap app | Not supported | The Frostsnap app doesn't speak the offline envelope or PSBT-style signing. |
| Nostr coordination with a Frostsnap app | Planned | OpenFROST wrote the spec from Frostsnap's code and vectors. OpenFROST Wallet adds Nostr in phase 5. |
| Backup words from a Frostsnap device to an OpenFROST signer | Untried | Both use the `frost_backup` format. `signer-core`'s tests restore such words, but not words from a real device. |
| Backup words from an OpenFROST signer to a Frostsnap device | Untested | Both use the `frost_backup` format, but no test covers this direction. |
| Wallet card in the Frostsnap app | Not supported | The wallet card is an OpenFROST format. The Frostsnap app doesn't read the card. |
| A wallet moved between the two apps | Planned | OpenFROST Wallet will use the same `frostsnap_core` restore as the Frostsnap app. |
| The `frostsnap_core` fork | Works today | The workspace pins `ostermayer/frostsnap` at `ebb5996`. |

## Statuses

- **Works today.** The code is in this repository, and its tests pass.
- **Untried.** The code exists and its tests pass, but nobody has run the case with real apps
  and signers.
- **Not merged.** OpenFROST wrote the code for Frostsnap, but Frostsnap hasn't merged the code.
- **Planned.** OpenFROST plans the work, but the code doesn't exist yet.
- **Untested.** The design allows the case, but no test or trial shows the result.
- **Not supported.** Nobody plans the work.

## Devices

OpenFROST Wallet will connect Frostsnap devices over USB, in Frostsnap's own protocol. Wallet
phase 3 adds the devices, keygen with check codes, the Signers view and a restore from devices.
The wallet will name, back up, check and erase devices, and run Frostsnap's genuine-device check.

The wallet's [serial layer](modules/ofw-serial.md) lists USB serial ports on macOS and Linux.
Its `list_signer_ports()` filter selects Frostsnap's `303a:1001` id pair. A third-party signer
with its own ids and the product name `FROST Signer` falls outside this filter. The product
name rule below describes the Frostsnap app on the fork.

Firmware upgrades stay in the Frostsnap app, so OpenFROST Wallet never ships Frostsnap's firmware
files. The wallet will tell the user when a device's firmware is too old for the pinned protocol.
[design/wallet.md](design/wallet.md#scope) describes the device support.

## Signers

Frostsnap hasn't merged OpenFROST's Signer Protocol, so the Frostsnap app doesn't open signers
from other manufacturers. OpenFROST wrote the protocol for Frostsnap in
[frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696), with the code on branch
`third-party-signers` of `ostermayer/frostsnap`. OpenFROST plans no more upstream changes to
Frostsnap. [Signer Protocol v1](protocol.md) defines how a USB signer from any manufacturer joins
a wallet in the Frostsnap app.

The code on the fork's branch opens any USB serial device whose product string is
`FROST Signer`. The app shows the signer's manufacturer and model, with the badge **Unverified**.
Only Frostsnap hardware passes Frostsnap's genuine check. [try-it.md](try-it.md#app) tells you how
to build the app from the fork.

`signer-core`'s Rust tests run the OpenFROST signer against the fork's code, with no hardware.
Nobody has built the app from the fork and run it with an OpenFROST signer. The parked laptop
signer has code for a serial cable to that app. The development signer uses a pseudo-terminal,
which the app can't open.

OpenFROST's own signers will adopt [Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`)
in a coming release and refuse v1 requests. Because the Frostsnap app speaks v1 only, OpenFROST
signers will not work with the Frostsnap app even if upstream merges `frostsnap#696`. OpenFROST
plans no v2 support in the Frostsnap app.

## Phones

A phone signer is always offline and talks to its wallet app only by animated QR codes. It uses
the offline envelope for pairing, keygen, backups, restore and nonce top-ups, and PSBTs for
signatures. The Frostsnap app speaks neither format, and OpenFROST plans no upstream changes to
add the formats. A wallet with phone signers needs OpenFROST Wallet, or another wallet app that
implements the open formats.

## Nostr

The [Nostr Coordination Protocol](protocol/nostr-coordination.md) lets wallet apps at different
sites share one wallet over Nostr relays. OpenFROST wrote Draft 0.1 from Frostsnap's code in
[frostsnap#719](https://github.com/frostsnap/frostsnap/pull/719) at commit `6d2173fd`. The wire
vectors come from Frostsnap's tests in frostsnap#707. Each signer stays with its own wallet app
and never speaks Nostr.

OpenFROST Wallet adds Nostr in wallet phase 5, with tests against the Frostsnap app and the spec's
vectors. A Frostsnap app at one site and OpenFROST Wallet at another site can then share a wallet.
No wallet app other than Frostsnap's implements the spec yet. An optional extension names the manufacturer of a signer that isn't a Frostsnap device.
A Frostsnap app that doesn't know the extension skips the extension and sees a Frostsnap device.

## Backups

Frostsnap and OpenFROST use the same backup format, from the `frost_backup` crate. A share's
backup words are its share number and 25 words from the BIP39 word list. A wallet app moves a
share to another signer when it runs a restore with the backup words.

- **To OpenFROST.** `crates/signer-core/tests/restore.rs` makes a wallet on stand-ins for
  Frostsnap devices, takes one stand-in's backup words, and restores the share on the OpenFROST
  signer. The stand-ins run `frostsnap_core`'s signer, the code that Frostsnap firmware runs. These
  Rust tests pass, but nobody has moved words from a real Frostsnap device to an OpenFROST signer.
  With phone signers, OpenFROST Wallet will run the restore.
- **To Frostsnap.** An OpenFROST signer shows backup words in the same `frost_backup` format. A
  Frostsnap device should accept the words in a restore, but no test or trial shows the result.

Never copy a signer's state directory to move a share. Old state can reuse a nonce, and a reused
nonce gives away the share.

## Wallets

The wallet card is a public file with no secrets. It holds the descriptor, the threshold, the
signer list, the birthday height and optional BIP-329 labels. OpenFROST specifies the card as an
open format, with no upstream PR, so the Frostsnap app doesn't read the card.

Without the card, the two apps will share a wallet by restore or by descriptor.

- **Restore.** The Frostsnap app restores a wallet from Frostsnap devices with `frostsnap_core`'s
  restoration flow. OpenFROST Wallet will use that same flow for both v1 and v2 signers. A wallet
  on Frostsnap devices can move between the apps. OpenFROST v2 and phone signers cannot join a
  Frostsnap app restore. Moving a mixed wallet into the Frostsnap app needs enough compatible
  signers to reach the threshold.
- **Descriptor.** The Frostsnap app's code exports a Taproot descriptor. OpenFROST Wallet phase 2
  loads a descriptor as a watch-only wallet.

Use a wallet in one app at a time, because each app keeps its own record of the signers' nonce
streams. OpenFROST Wallet will warn you to stop the other app when you import a wallet.
[design/wallet.md](design/wallet.md#interop) describes the interop design.

## Fork

The root workspace pins four crates from branch `third-party-signers` of `ostermayer/frostsnap`
at commit `ebb5996`.

- `frostsnap_core` holds every FROST, nonce and wallet-key step.
- `frostsnap_comms` holds the messages between a wallet app and its devices, with Signer Protocol
  v1.
- `frost_backup` holds the backup format.
- `frostsnap_coordinator` is a test dependency, so the tests can run the Frostsnap app's code.

OpenFROST plans no upstream changes to Frostsnap. Fixes to `frostsnap_core` and `frost_backup`,
such as secret wipes in memory, go openly into this fork. Each new pin gets a protocol
compatibility check. [manufacturers.md](manufacturers.md#building) shows how a manufacturer's
signer pins the same revision.
