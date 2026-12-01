<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" width="440" alt="OpenFROST">
  </picture>
</p>

<p align="center">OpenFROST signers for Bitcoin. Multi-vendor FROST.</p>

---

FROST lets a Bitcoin wallet split one Taproot key across several signers, so that any *t* of *n* can sign. Today, a [Frostsnap](https://github.com/frostsnap/frostsnap) wallet works only with Frostsnap hardware. OpenFROST works toward an open ecosystem, where signers from many makers (hardware and software) hold the shares of one wallet. People mix brands in multisig today, and they should be able to do the same with FROST.

OpenFROST builds on the pioneering work of Frostsnap's MIT-licensed code, with the goal of an open-standard, multi-vendor FROST ecosystem.

If every signer in a wallet comes from one maker, one compromised firmware release reaches all of them at once. That's why several makers matter. See the [threat model](doc/threat-model.md).

## Contents

- **The Signer Protocol.** A written, versioned protocol that any FROST signer can speak to join a Frostsnap wallet. v1 is being proposed upstream. A signer announces itself honestly, with its maker, model and protocol version. The app finds it on USB by the product string `FROST Signer`.
- **The reference signer** (in progress). A software signer built on `frostsnap_core` and `frostsnap_comms`. It is the first non-Frostsnap signer, and a worked example for other makers. You can include it when you create a wallet, or move an existing share into it from that share's backup words.

## Reference signer

| | |
|---|---|
| Runs on | Raspberry Pi Zero 2 W in USB gadget mode, with [Adafruit's 1.3" 240×240 TFT Bonnet](https://www.adafruit.com/product/4506) (joystick + buttons) |
| Talks to | The Frostsnap app over USB, like any signer |
| Shows you | Keygen check codes, every output and fee before signing, addresses to verify, backup words |
| Protects | Shares encrypted at rest under a **device password** (not a BIP39 passphrase, because it changes no keys and is not part of any backup). Nonce state on disk before any signature share leaves. Wi-Fi and Bluetooth are off by default, and you decide how offline it should be. A fresh nonce stream on every start, once [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694) makes that possible |
| Dev mode | A desktop build for development and tests. **Not for real funds.** |

## Status

OpenFROST is at an early stage. The Signer Protocol is proposed upstream in [frostsnap#695](https://github.com/frostsnap/frostsnap/issues/695), with the work in draft PR [frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696) (branch `ostermayer/frostsnap:third-party-signers`, at `ebb5996`).

The reference signer's core is written. [`signer-core`](crates/signer-core) speaks the Signer Protocol and holds a FROST share, and `signer-desktop` runs it on a computer for development. Both are tested end to end against Frostsnap's own coordinator code, with no hardware.

The Raspberry Pi signer, `signer-pi`, is written and tested on a computer, with its screens, buttons, joystick pickers and USB serial link. [doc/pi-setup.md](doc/pi-setup.md) sets up a Pi. It hasn't run on the board yet.

The offline laptop signer, [`signer-laptop`](crates/signer-laptop), runs `signer-core` in a window on a laptop kept offline, and talks to the Frostsnap app over a serial cable. It is tested against the app's own serial code and screen by screen. Trying it with real adapters is next, and QR codes and files come after.

These come next.

- The Raspberry Pi signer on the board itself.
- Trying it with the Frostsnap app, in a 2-of-3 wallet with Frostsnap devices.
- A fresh nonce stream on every start, which needs a change upstream first ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)). Until then, never restore or copy a signer's state.
- Joining wallets remotely, once Frostsnap's Nostr-based remote protocol settles ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)).

The workspace depends on that branch, pinned at `ebb5996`, until it lands upstream.

## License

MIT. See [LICENSE](LICENSE).
