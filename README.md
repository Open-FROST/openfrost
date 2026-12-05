<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" width="440" alt="OpenFROST">
  </picture>
</p>

<p align="center">OpenFROST signers for Bitcoin. Multi-vendor FROST.</p>

---

FROST lets a Bitcoin wallet split one Taproot key across several signers, so that any *t* of *n* can sign. Today, a [Frostsnap](https://github.com/frostsnap/frostsnap) wallet works only with Frostsnap hardware. OpenFROST works toward an open ecosystem, where signers from many manufacturers (hardware and software) hold the shares of one wallet. People mix brands in multisig wallets today, and they should be able to mix brands in a FROST wallet too.

OpenFROST builds on the pioneering work of Frostsnap's MIT-licensed code, with the goal of an open-standard, multi-vendor FROST ecosystem.

If every signer in a wallet comes from one manufacturer, one compromised firmware release reaches all of them at once. That's why several manufacturers matter. See the [threat model](doc/threat-model.md).

## Contents

- **The Signer Protocol.** The [Signer Protocol](doc/protocol.md) is a written, versioned protocol that any FROST signer can speak to join a Frostsnap wallet. Version 1 is proposed upstream. A signer names its manufacturer, model and protocol version in its announcement. The app finds it on USB by the product string `FROST Signer`.
- **The Nostr Coordination Protocol.** The [Nostr Coordination Protocol](doc/protocol/nostr-coordination.md) is an open draft spec for coordinators in different places that share one wallet over Nostr relays. It stays wire-compatible with Frostsnap's implementation.
- **The reference signers.** The reference signers are software signers built on `frostsnap_core` and `frostsnap_comms`. They are the first signers from a manufacturer other than Frostsnap, and other manufacturers can build on the same code, as [doc/manufacturers.md](doc/manufacturers.md) explains. You can include one when you create a wallet, or move an existing share into one from that share's backup words.

## Signers

| Signer | Hardware | Link | Status |
|---|---|---|---|
| [`signer-pi`](crates/signer-pi) | Raspberry Pi Zero 2 W with [Adafruit's 1.3" 240×240 TFT Bonnet](https://www.adafruit.com/product/4506), which has a joystick and two buttons | USB, with the Pi as a serial device named `FROST Signer` | It is tested on a computer and hasn't run on the board yet. |
| [`signer-laptop`](crates/signer-laptop) | A laptop kept offline, in a window | A serial cable of two cross-wired USB-serial adapters | It is tested against the app's serial code and hasn't been tried with real adapters yet. |
| [`signer-desktop`](crates/signer-desktop) | A Mac or Linux computer, in a terminal | A pseudo-terminal | It is for development and tests, never for real funds. |

Every signer shows keygen check codes, every output and fee before it signs, addresses to verify, and backup words. It keeps its shares encrypted at rest under a **device password**. The device password isn't a BIP39 passphrase, because it changes no keys and isn't part of any backup. A signer saves its nonce state to disk before it sends any signature share. The Pi's setup turns Wi-Fi and Bluetooth off by default, and how offline a signer stays is your choice.

## Docs

[doc/README.md](doc/README.md) lists every doc by the reader it serves. To try a signer, start with
[doc/try-it.md](doc/try-it.md). [doc/glossary.md](doc/glossary.md) defines the words the docs
use. To contribute, read [CONTRIBUTING.md](CONTRIBUTING.md), and report a vulnerability as
[SECURITY.md](SECURITY.md) explains.

## Status

OpenFROST is at an early stage. The Signer Protocol is proposed upstream in [frostsnap#695](https://github.com/frostsnap/frostsnap/issues/695), with the work in draft PR [frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696) (branch `ostermayer/frostsnap:third-party-signers`). The workspace depends on that branch, pinned at `ebb5996`, until it lands upstream.

[`signer-core`](crates/signer-core) speaks the Signer Protocol and holds a FROST share. It and `signer-desktop` are tested end to end against Frostsnap's own coordinator code, with no hardware.

The Raspberry Pi signer, `signer-pi`, is written and tested on a computer, with its screens, buttons, joystick pickers and USB serial link. [doc/pi-setup.md](doc/pi-setup.md) sets up a Pi. The Pi signer hasn't run on the board yet.

The offline laptop signer, [`signer-laptop`](crates/signer-laptop), runs `signer-core` in a window on a laptop kept offline, and talks to the Frostsnap app over a serial cable. It is tested against the app's own serial code and screen by screen. The next step is a test with real adapters. QR codes and files come after the adapter test.

## Roadmap

- The Raspberry Pi signer runs on a real board.
- A tester tries the signers with the Frostsnap app, in a 2-of-3 wallet with Frostsnap devices.
- A signer starts a fresh nonce stream every time it starts, once an upstream change makes that possible ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)). Until then, never restore or copy a signer's state.
- Signers join wallets remotely, through coordinators that speak the [Nostr Coordination Protocol](doc/protocol/nostr-coordination.md). OpenFROST hosts that spec as an open draft, wire-compatible with Frostsnap's remote protocol ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)).

## License

OpenFROST is released under the MIT license. See [LICENSE](LICENSE).

## Support

OpenFROST is free and open source. If it's useful to you, donations help keep the work going. You can send bitcoin to this address:

```
bc1qj6fvnpcpjvzt0eekn8l77kan2gc6dh9e8vuplx
```
