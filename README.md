<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/wordmark-dark.svg">
    <img src="assets/wordmark.svg" width="440" alt="OpenFROST">
  </picture>
</p>

<p align="center">Multi-vendor FROST signers for Bitcoin</p>

---

FROST lets a Bitcoin wallet split one Taproot key across several signers, so that any *t* of *n*
can sign. Today, a [Frostsnap](https://github.com/frostsnap/frostsnap) wallet works only with
Frostsnap hardware. OpenFROST works toward an open ecosystem, where signers from many
manufacturers (hardware and software) hold the shares of one wallet. People mix brands in multisig
wallets today, and they should be able to mix brands in a FROST wallet too.

OpenFROST builds on the pioneering work of Frostsnap's MIT-licensed code, with the goal of an
open-standard, multi-vendor FROST ecosystem. OpenFROST's wallet and signers are reference
implementations of open protocols, which any manufacturer's signer or wallet app can implement.

In a wallet whose signers all come from one manufacturer, one compromised firmware release reaches
all of them at once. That's why several manufacturers matter. Keep every manufacturer on fewer
than *t* of your signers, as the [threat model](doc/threat-model.md) explains.

OpenFROST is at an early stage, so never put real funds on an OpenFROST signer.

## System

Each signer holds one share and has no network. A wallet app is online, coordinates its signers
and holds no share. Boxes marked "reference" are OpenFROST's reference implementations.

```mermaid
flowchart LR
  subgraph signers["Signers, offline, one share each"]
    direction TB
    subgraph mobilesigners["Mobile signers"]
      android["Android signer (reference)"]:::ref
      iphone["iPhone and iPad signer (reference)"]:::ref
    end
    subgraph desktopsigners["Desktop signers"]
      mac["Mac signer (reference)"]:::ref
      signeros["Signer OS laptop (reference)"]:::ref
    end
    subgraph othersigners["Signers from other manufacturers"]
      frostsnap["Frostsnap device"]:::peer
      other["Signer from any manufacturer"]:::peer
    end
  end
  subgraph apps["Wallet apps, online, no shares"]
    direction TB
    wallet["Desktop wallet: OpenFROST Wallet (reference)"]:::ref
    mobilewallet["Mobile wallet (reference)"]:::ref
    otherapp["Wallet app from any manufacturer"]:::peer
  end
  relays[("Nostr relays")]
  remote["Wallet app at another site, with its own signers"]:::peer
  mobilesigners ---|animated QR| apps
  desktopsigners ---|webcam QR or files| apps
  frostsnap ---|USB| apps
  other ---|QR, files or USB| apps
  apps ---|Nostr Coordination Protocol| relays
  relays ---|Nostr Coordination Protocol| remote
  classDef ref fill:#8DD4DA,stroke:#102F3B,color:#102F3B
  classDef peer fill:#FFFFFF,stroke:#102F3B,color:#102F3B
```

Signers in different places can sign one transaction together. Each signer stays offline and talks
only to its owner's wallet app, by QR code. The wallet apps send the request and the signature
shares to each other through Nostr relays.

```mermaid
sequenceDiagram
  participant A as Wallet app A
  participant N as Nostr relays
  participant B as Wallet app B
  participant S as Signer B (offline)
  A->>N: Signing request
  N->>B: Signing request
  B->>S: PSBT by animated QR
  Note over S: The user checks the outputs and the fee, then confirms
  S->>B: PSBT with a signature share, by animated QR
  B->>N: Signature share
  N->>A: Signature share
  Note over A: Wallet app A combines the shares and broadcasts the transaction
```

## Protocols

- **The Signer Protocol.** Frostsnap hasn't merged OpenFROST's Signer Protocol
  ([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)), so the Frostsnap app doesn't
  open signers from other manufacturers. The [Signer Protocol](doc/protocol.md) is a written,
  versioned protocol that any FROST signer can speak to join a wallet over USB. A signer names its
  manufacturer, model and protocol version in its announcement. The wallet app finds the signer by
  the USB product string `FROST Signer`. OpenFROST's
  [v2 extension](doc/protocol.md#signer-protocol-v2) (`0x4f02`) adds signer-owned nonce
  generations over USB, offline envelopes and FROST PSBTs.
- **The offline envelope.** The offline envelope carries pairing, keygen, backups, restore and
  nonce top-ups between an offline signer and its wallet app, by animated QR codes or files.
  OpenFROST plans the envelope for the phone signers and Signer OS.
- **The FROST PSBT fields.** The planned FROST PSBT fields let an offline signer sign a PSBT in one
  round trip, like Coldcard with Sparrow. An open spec with test vectors will let any manufacturer
  implement the fields.
- **The Nostr Coordination Protocol.** The
  [Nostr Coordination Protocol](doc/protocol/nostr-coordination.md) is an open draft spec for
  wallet apps in different places that share one wallet over Nostr relays. OpenFROST wrote it from
  Frostsnap's implementation, and its wire vectors come from Frostsnap's tests.

## Signers

### Mobile signers

| Signer | Hardware | Link | Status |
|---|---|---|---|
| [Android signer](doc/design/phone-signer.md) | An Android phone, ideally a Pixel with a StrongBox chip | Animated QR codes, with no network | OpenFROST is building it, in phase 1, the foundation. |
| [iPhone and iPad signer](doc/design/phone-signer.md) | An iPhone or iPad, with the Secure Enclave | Animated QR codes, kept offline | OpenFROST plans it after the Android signer. |

### Desktop signers

| Signer | Hardware | Link | Status |
|---|---|---|---|
| [Mac signer](doc/roadmap.md#next) | A Mac with a Secure Enclave: Apple silicon, or an Intel Mac with a T2 chip | Webcam QR codes, kept offline | OpenFROST plans it after the iPhone and iPad signer. |
| [OpenFROST Signer OS](doc/roadmap.md#signer-os) | A PC laptop that boots from a USB stick, ideally with a TPM 2.0 | Webcam QR codes or files, with no network drivers | OpenFROST plans it after the phone signers. |
| [`signer-laptop`](crates/signer-laptop) | A laptop kept offline | A serial cable of two cross-wired USB-serial adapters | OpenFROST parked it, and it isn't for real funds. |
| [`signer-desktop`](crates/signer-desktop) | A Mac or Linux computer | A pseudo-terminal | It is for development and tests, never for real funds. |

### Signers from other manufacturers

| Signer | Hardware | Link | Status |
|---|---|---|---|
| Frostsnap device | Frostsnap's own hardware | USB | It works in the Frostsnap app. OpenFROST Wallet adds Frostsnap devices in wallet phase 3. |
| Any manufacturer's signer | Any hardware | USB in the Signer Protocol, or the open offline formats | Any manufacturer can implement the open protocols. |

Every OpenFROST signer shows the keygen check code, every output and fee before it signs,
addresses to verify, and backup words. It seals its shares at rest. A signer saves its nonce state
before it sends any signature share. A signer's **device password** helps unlock its sealed state.
The device password isn't a BIP39 passphrase, because it changes no keys and isn't part of any
backup.

## Wallets

| Wallet | Hardware | Link | Status |
|---|---|---|---|
| [Desktop wallet: OpenFROST Wallet](doc/design/wallet.md) | All platforms | USB to Frostsnap devices, QR codes or files to offline signers, and Nostr to other sites | It is in progress, in phase 1, the toolkit. |
| [Mobile wallet](doc/roadmap.md#next) | The user's everyday phone, Android first | QR codes, opt-in NFC from Android signers, or USB-C to Frostsnap devices | OpenFROST plans it after Signer OS. |
| Wallet apps from other manufacturers, such as the Frostsnap app | Any computer or phone | The open protocols, such as the Nostr Coordination Protocol between sites | Frostsnap hasn't merged OpenFROST's Signer Protocol, so the Frostsnap app doesn't open OpenFROST signers. |

A wallet app never holds a share. The planned `openfrost-phone-setup` program sets up each phone for
one role, as a signer or as a wallet, never both. Stock Android is the main path, and GrapheneOS is
an option.

## Compatibility

Frostsnap compatibility is OpenFROST's first test of multi-vendor interop.
[doc/compatibility.md](doc/compatibility.md) gives each reason in full.

| Case | Status | Reason |
|---|---|---|
| Frostsnap devices in OpenFROST Wallet | Planned | Wallet phase 3 connects Frostsnap devices over USB. The wallet is in phase 1. |
| OpenFROST signers in the Frostsnap app | Not supported | Frostsnap hasn't merged v1 ([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696)), and OpenFROST signers will adopt [Signer Protocol v2](doc/protocol.md#signer-protocol-v2) (`0x4f02`). The Frostsnap app speaks v1 only, so merging v1 will not support v2 signers. |
| Phone signers in the Frostsnap app | Not supported | The Frostsnap app doesn't speak the offline envelope or PSBT-style signing. |
| Nostr coordination with a Frostsnap app | Planned | OpenFROST wrote the spec from Frostsnap's code and vectors. OpenFROST Wallet adds Nostr in phase 5. |
| Backup words from a Frostsnap device to an OpenFROST signer | Untried | Both use the `frost_backup` format. `signer-core`'s tests restore such words, but not words from a real device. |
| Backup words from an OpenFROST signer to a Frostsnap device | Untested | Both use the `frost_backup` format, but no test covers this direction. |
| Wallet card in the Frostsnap app | Not supported | The wallet card is an OpenFROST format. The Frostsnap app doesn't read the card. |
| A wallet moved between the two apps | Planned | OpenFROST Wallet will use the same `frostsnap_core` restore as the Frostsnap app. |
| The `frostsnap_core` fork | Works today | The workspace pins `ostermayer/frostsnap` at `ebb5996`. |

OpenFROST plans no upstream changes to Frostsnap. Fixes to `frostsnap_core` and `frost_backup` go
openly into the fork that OpenFROST pins.

## Docs

- [doc/technical.md](doc/technical.md) describes the system for engineers.
- [doc/manufacturers.md](doc/manufacturers.md) tells a manufacturer how to build a signer.
- [doc/threat-model.md](doc/threat-model.md) explains what FROST protects and why manufacturers
  matter.
- [doc/try-it.md](doc/try-it.md) tells you how to try the code.
- [doc/roadmap.md](doc/roadmap.md) gives the phases and the known limits.
- [doc/README.md](doc/README.md) lists every doc, and [doc/glossary.md](doc/glossary.md) defines
  the terms.
- [CONTRIBUTING.md](CONTRIBUTING.md) explains how to contribute, and [SECURITY.md](SECURITY.md)
  explains how to report a vulnerability.

## License

OpenFROST uses the MIT license. See [LICENSE](LICENSE).

## Support

OpenFROST is free and open source. Donations pay for the work. You can send bitcoin to the address
below.

```
bc1qj6fvnpcpjvzt0eekn8l77kan2gc6dh9e8vuplx
```
