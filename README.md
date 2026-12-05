<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" width="440" alt="OpenFROST">
  </picture>
</p>

<p align="center">OpenFROST brings phone signers and open protocols to a Bitcoin wallet.</p>

---

OpenFROST is building a desktop Bitcoin wallet and reference signer apps for Android and iPhone,
with open protocols for signers and remote wallets. FROST splits one Taproot key across several
signers, so any *t* of *n* can sign. The wallet coordinates the signers, and each signer confirms
on its own screen.

The phone apps share one Rust core, `signer-core`, and exchange requests and replies with
OpenFROST Wallet only through animated QR codes. Android uses StrongBox or TrustZone to protect
the key share at rest. iPhone uses the Secure Enclave. Each app shows its assurance level.
**Strong** means a dedicated security chip, with StrongBox or an iPhone. **Standard** means
TrustZone on Android. A Pixel with GrapheneOS is the recommended maximum-security setup.
The planned setup program installs GrapheneOS and the signer app on supported Pixels.
[The phone design](doc/design/phone-signer.md) explains the protection and its limits.

These apps are planned, and OpenFROST Wallet is still in development. Never put real funds on
an OpenFROST signer at this stage. [The trial guide](doc/try-it.md) covers what works today.

## Protocols

- [Signer Protocol v1](doc/protocol.md) describes USB discovery, the handshake and signer
  messages. It remains unchanged. Phone signers use the offline envelope from phase 8b, with
  phase 8c's QR codec moving into a shared crate.
- [The Nostr Coordination Protocol](doc/protocol/nostr-coordination.md) remains an open draft
  for coordinators that share a wallet over Nostr relays. It stays wire-compatible with
  Frostsnap's implementation.

OpenFROST builds on Frostsnap's MIT-licensed code. OpenFROST no longer plans upstream changes to
Frostsnap. Fixes to `frostsnap_core` and `frost_backup`, including wiping secrets from memory,
go openly into the fork OpenFROST already pins. The current root workspace pin is `ebb5996` on
`ostermayer/frostsnap`'s `third-party-signers` branch. This direction does not change that pin.

Signers from different manufacturers can reduce the damage from a compromised release. Several
phones running the same signer app still share that app's risks.
[The threat model](doc/threat-model.md) explains why independence matters, and
[the manufacturers guide](doc/manufacturers.md) describes how other signers can join.

## Signers

| Signer | Link | Status |
| --- | --- | --- |
| [Android and iPhone apps](doc/design/phone-signer.md) | They exchange animated QR codes with OpenFROST Wallet. | They are the planned reference signers, with Android followed by iOS. |
| [`signer-pi`](crates/signer-pi) | It uses a USB serial gadget. | It is parked and is not recommended for real funds. |
| [`signer-laptop`](crates/signer-laptop) | It uses a serial cable. | It is parked and is not recommended for real funds. |
| [`signer-desktop`](crates/signer-desktop) | It uses a pseudo-terminal. | It remains a development signer, never for real funds. |

The Pi and laptop code stays in the repository and still builds and tests. No more work is
planned on either signer. A Pi has no security chip, so a stolen SD card can be attacked offline.
Adding a chip required custom hardware. The laptop's GUI library copies secrets it can't wipe.
Phones already have security chips, screens and cameras, and many people already own a phone.

## Roadmap

- Finish phase 8b's offline envelope for OpenFROST Wallet and the phone signers.
- Build the Android app, extract the shared QR codec, and test keygen, signing, backup and restore.
- Build the iPhone app on the same Rust core, with Secure Enclave protection.
- Build the GrapheneOS setup program for supported Pixels.
- Bring Frostsnap devices over USB and phone signers over QR into the wallet, then add remote
  wallets over Nostr and Linux support without a Pi build.

[The roadmap](doc/roadmap.md) records the phases, merged work and known limitations.

## Docs

[doc/README.md](doc/README.md) lists every doc. [doc/glossary.md](doc/glossary.md) defines the
terms. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to contribute, and
[SECURITY.md](SECURITY.md) explains how to report a vulnerability.

## License

OpenFROST is released under the MIT license. See [LICENSE](LICENSE).

## Support

OpenFROST is free and open source. Donations help keep the work going. You can send bitcoin to
the address below.

```
bc1qj6fvnpcpjvzt0eekn8l77kan2gc6dh9e8vuplx
```
