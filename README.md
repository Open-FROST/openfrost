<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" width="440" alt="Open Frost">
  </picture>
</p>

<p align="center">Open FROST signers for Bitcoin. Many makers, one shared language.</p>

---

FROST lets a Bitcoin wallet split one Taproot key across several signers, so that any *t* of *n* can sign. Today, a [Frostsnap](https://github.com/frostsnap/frostsnap) wallet works only with Frostsnap hardware. Open Frost works toward an open ecosystem, where signers from many makers (hardware and software) hold the shares of one wallet. People mix brands in multisig today, and they should be able to do the same with FROST.

Open Frost is not a company and won't become one. It doesn't compete with Frostsnap. It builds on Frostsnap's MIT-licensed code, sends improvements upstream, and keeps everything open.

## What's here

- **The Signer Protocol.** A written, versioned protocol that any FROST signer can speak to join a Frostsnap wallet. v1 is being proposed upstream: a signer announces itself honestly, with its maker, model and protocol version. The app finds it on USB by the product string `FROST Signer`.
- **The reference signer** (in progress). A software signer built on `frostsnap_core` and `frostsnap_comms`. It is the first non-Frostsnap signer, and a worked example for other makers. You can include it when you create a wallet, or move an existing share into it from that share's backup words.

## Reference signer at a glance

| | |
|---|---|
| Runs on | Raspberry Pi Zero 2 W in USB gadget mode, with [Adafruit's 1.3" 240×240 TFT Bonnet](https://www.adafruit.com/product/4506) (joystick + buttons) |
| Talks to | The Frostsnap app over USB, like any signer |
| Shows you | Keygen check codes, every output and fee before signing, addresses to verify, backup words |
| Protects | Shares encrypted at rest under a **device password** (not a BIP39 passphrase: it changes no keys and is not part of any backup). No network: Wi-Fi and Bluetooth are off, and it refuses to run if a network is up. A fresh nonce stream on every start (see [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)) |
| Dev mode | A desktop build for development and tests. **Not for real funds.** |

## Status

Early. The protocol work is going upstream first. The reference signer is next, then joining wallets remotely once Frostsnap's Nostr-based remote protocol settles ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)).

## License

MIT. See [LICENSE](LICENSE).
