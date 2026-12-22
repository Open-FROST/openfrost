# Technical description

This document describes OpenFROST for engineers. [architecture.md](architecture.md) maps the crates
and modules, and [glossary.md](glossary.md) defines the terms.

## Purpose

OpenFROST exists for multi-vendor FROST. One FROST wallet should keep its shares on signers from
several manufacturers, and any wallet app should coordinate those signers. OpenFROST publishes
open protocols for the links between signers and wallet apps. OpenFROST builds reference
implementations of a wallet app and of signers, which show how to build on the protocols.

## Parts

- **Signers.** A signer holds one share of the wallet's key. It shows each request on its own
  screen and acts only after its user confirms on the signer. A signer has no network.
- **Wallet apps.** A wallet app runs keygen with signers, builds transactions, collects signature
  shares and combines the shares into one signature. It holds no share. Frostsnap's code and the
  Nostr spec call a wallet app a coordinator.
- **Relays.** Nostr relays carry encrypted messages between wallet apps at different sites.

```mermaid
flowchart LR
  subgraph offline["No network, one share each"]
    direction TB
    phone["Android or iPhone signer (reference)"]
    signeros["Signer OS laptop (reference)"]
    other["Signer from any manufacturer"]
    frostsnap["Frostsnap device"]
  end
  subgraph online["Online, no shares"]
    direction TB
    wallet["OpenFROST Wallet (reference), or any wallet app"]
    chain[("Electrum server or Bitcoin Core")]
  end
  relays[("Nostr relays")]
  remote["Wallet app at another site"]
  phone ---|offline envelope and PSBT, by QR| wallet
  signeros ---|offline envelope and PSBT, by QR or files| wallet
  other ---|any open protocol| wallet
  frostsnap ---|Frostsnap protocol, USB| wallet
  wallet --- chain
  wallet ---|Nostr Coordination Protocol| relays
  relays --- remote
```

## Code

The FROST code is Frostsnap's, from the fork that the workspace pins at `ebb5996`.

- `frostsnap_core` holds every FROST, nonce and wallet-key step, for signers and for wallet apps.
- `frostsnap_comms` holds the USB messages, with Signer Protocol v1.
- `frost_backup` holds the backup words format.
- `signer-core` holds the protocol session, the flows, the device PRF and the sealed state around
  `frostsnap_core`.

Frostsnap's keygen differs from ChillDKG, and its signature hashes differ from BIP 445. Another
FROST library therefore can't take part in a wallet yet. [design/adoption.md](design/adoption.md)
lists the gaps.

## Protocols

| Protocol | Link | Content | Status |
| --- | --- | --- | --- |
| [Signer Protocol v1](protocol.md) | USB serial | The handshake and every v1 core message | Not merged by Frostsnap |
| [Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`) | USB serial, offline envelopes and FROST PSBTs | Signer-owned nonce generations on top of v1 | Planned (first stages in fork) |
| Offline envelope | Animated QR codes or `.frost` files | Pairing, keygen, backups, restore and nonce top-ups | Planned |
| [FROST PSBT fields](protocol/frost-psbt.md) | Animated QR codes or `.psbt` files | One signature round trip on live streams | Draft 0.6 |
| [Nostr Coordination Protocol](protocol/nostr-coordination.md) | Nostr relays | Keygen, signatures and recovery between wallet apps | Draft 0.1 |

### Signer

Frostsnap hasn't merged OpenFROST's Signer Protocol, so the Frostsnap app doesn't open signers from
other manufacturers. OpenFROST's fork of the app has the code, and `signer-core`'s Rust tests pass
against that code. Nobody has run the app built from the fork with real hardware.

A Signer Protocol v1 signer is a USB CDC-ACM serial device with the product string `FROST Signer`.
The wallet app sends its magic bytes. The signer replies with `AnnounceSigner`, which names its
manufacturer, model, protocol version and software version. After the ack, both sides exchange
`frostsnap_core` messages in frames. The Rust types are the authority, so a signer in another
language must match their bincode bytes. The same document names
[Signer Protocol v2](protocol.md#signer-protocol-v2) (`0x4f02`), which replaces wallet-named
streams with signer-owned nonce generations, and records its adoption status.

### Envelope

The offline envelope wraps the protocol's own requests and replies in a versioned format. An
animated `ur:frost-envelope` QR code and a `.frost` file carry the same bytes. Envelope checks bind
each reply to its request and its signer. Backup words never travel in an envelope.
[design/laptop-signer.md](design/laptop-signer.md) holds the envelope's design.

### PSBT

An offline signer gets a PSBT and returns the same PSBT with its signature shares. Global fields
carry the session, the request for one signer and the signer's nonce replies. Each signed input
carries its aggregate nonce, and under the signer's share index, its nonce reference and its
signature share, as BIP 373's MuSig2 fields sit under a participant's key. The fields use
proprietary type `0xFC` with the identifier `openfrost`, because no FROST PSBT standard exists
yet. The signer refuses unknown fields. [protocol/frost-psbt.md](protocol/frost-psbt.md) is Draft
0.6 of the spec, and its vectors come before any signing code.

### Nostr

Wallet apps at different sites run keygen, signatures and recovery for one wallet over Nostr
relays. They talk in channels, and NIP-44 encrypts each message. A signer never speaks Nostr.
OpenFROST wrote Draft 0.1 from Frostsnap's code, with wire vectors from Frostsnap's tests. A
wallet app that follows the spec aims to share a wallet with a Frostsnap app. No such wallet app
exists yet.

## Flows

### Keygen

1. The user picks *n* signers and the threshold *t* in the wallet app.
2. The wallet app and every signer add randomness.
3. Each signer gets one share, encrypted to its device id.
4. The wallet app and every signer show the keygen check, a short code from the session's hash.
5. The user compares the code and confirms on each signer.
6. Each signer shows its backup words, and the user writes them down.

The keygen check stops a bad wallet app from setting up a wallet that the app controls.

### Signatures

A signer makes nonces ahead of time in nonce streams, and the wallet app keeps their public halves.
A signature therefore needs only one request and one reply.

```mermaid
sequenceDiagram
  participant W as Wallet app
  participant S as Offline signer
  W->>W: Build the transaction and pick each signer's next nonce
  W->>S: PSBT by animated QR or file
  S->>S: Check the PSBT and show the outputs, change and fee
  Note over S: The user confirms on the signer
  S->>S: Save the nonce state to storage
  S->>W: PSBT with a signature share
  W->>W: Combine a share from every chosen signer and broadcast
```

A USB signer takes the same steps live, in Signer Protocol v1 or in Frostsnap's own protocol. The
wallet app adds a fresh random point to every signing session. A bad signer then can't leak its
share through the nonces in published signatures. This step stops the Dark Skippy attack when the
wallet app is honest.

### Remote

For a remote signature, a wallet app posts a request in the wallet's Nostr channel. Each wallet
app then offers nonces for its own signers. Offers that reach the threshold end that round. Each
selected wallet app then gets signature shares from its signers and posts the shares. Any member that holds
signature shares for every selected signer can combine the shares. The
[README](../README.md#system) shows the flow.

### Restore

A wallet app restores a wallet with `frostsnap_core`'s restoration flow. The user enters a share's
backup words on a new signer. The wallet comes back from *t* shares, held by signers or entered from
backups.

## Trust

- **Screens.** The signer's screen is the trust anchor, because the wallet app can't see that
  screen. The signer shows keygen checks, outputs, fees, addresses, backups and erases. It acts
  only on its user's answer.
- **Apps.** A signer never relies on the wallet app for its own safety. It checks each request
  and refuses a request that it can't show truthfully. It shows app text inert, so a name or a
  note can't move the cursor or hide text.
- **Network.** Only wallet apps use a network. OpenFROST Wallet contacts only the servers that the
  user chose. These are one Electrum server or Bitcoin Core node, and the relays of a remote wallet.
- **Manufacturers.** Signers from one manufacturer share firmware, update keys and a supply chain,
  so one bad release reaches every signer from that manufacturer. Keep every manufacturer on fewer
  than *t* signers.
- **Code.** Signers on the same FROST code share its bugs. A mix of manufacturers doesn't protect
  against a bug in `frostsnap_core`.

[threat-model.md](threat-model.md) gives the full threat model.

## Keys

### Shares

Shares live only on signers. A wallet app holds no share, and no setting changes this rule. A
signer shows backup words only on its own screen, and the user keeps them on paper. OpenFROST
Wallet keeps its own storage key in the OS keychain, for wallet data such as labels.

### State

`signer-core` keeps each signer's state in a state directory.

| File | Content | Sealed |
| --- | --- | --- |
| `header` | The format version, Argon2id cost, salt, password check and board check | No |
| `secret` | The device secret | Yes |
| `log` | The shares, the name and other saved changes | Yes |
| `nonce-<n>` | One nonce slot, with a stream's seed and index | Yes |

```mermaid
flowchart LR
  password["Device password"] --> argon["Argon2id, 64 MiB, 3 passes"]
  salt["Salt from the header"] --> argon
  argon --> root["Root key"]
  argon --> pcheck["Password check, in the header"]
  root --> hmac["HMAC-SHA256"]
  binding["Binding, such as a board serial"] --> hmac
  hmac --> sealing["Sealing key"]
  hmac --> bcheck["Board check, in the header"]
  sealing --> files["ChaCha20-Poly1305 for each sealed file"]
```

Each sealed file holds a random 12-byte nonce and the ciphertext. The signer binds the format
version and the file name to each file as associated data, so a renamed or changed file fails to
open. A write goes to a temporary
file, which the signer fsyncs and renames, and then the signer fsyncs the directory. The signer
locks the directory with `flock`, so only one signer runs on the directory.

### Phones

The phone signers seal the share with the phone's security hardware.

- **Strong.** A separate security chip holds the keys. This chip is StrongBox on Android, or the
  Secure Enclave on iPhone, iPad and Mac.
- **Standard.** Only TrustZone, the trusted execution environment, holds the keys. Most Android
  phones without StrongBox are Standard.

The signer shows its level on its home screen and in its pairing reply. OpenFROST Wallet shows the
level of every signer. At keygen, the wallet warns when two or more signers are Standard, and the
user must confirm to continue. A skilled attacker with a lab has a realistic chance against
TrustZone, and attackers exploited TEE software bugs on real phones. OpenFROST therefore
recommends Strong phones, and at most one Standard phone in each wallet.

Both levels describe protection at rest. An exploited phone OS can still read an unsealed share in
memory. [design/phone-signer.md](design/phone-signer.md) holds the phone design.

The planned phone signers unlock through keyslots. A keyslot is a set of unlock factors, such as
the phone PIN, a fingerprint or an app password. Any one keyslot opens the signer, and the chip
seal still applies.

### Randomness

- **Device secret.** A signer makes a random 32-byte device secret from the OS's RNG once. An
  erase makes a new secret, and so a new device id.
- **PRF.** The device PRF derives the device keypair, share encryption keys and nonce seeds from
  the device secret, through `frostsnap_core`'s `DevicePrf`.
- **Keygen.** The signers and the wallet app each add OS randomness to keygen.
- **Files.** Each sealed file gets a fresh random nonce from the OS's RNG.
- **Wallet.** OpenFROST Wallet reads randomness from `getentropy(2)` and never seeds a PRNG for a
  security use.

### Nonces

A nonce used in two signatures gives away the share. A signer keeps eight nonce slots, each with a
stream's seed and next index. It saves the slot before a signature share leaves the signer. A
failed save stops the signer. The signer never goes back to an earlier index.

Under v1, a signer started from old or copied state can reuse a nonce, because the wallet app
keeps every stream that it cached. [Signer Protocol v2](protocol.md#signer-protocol-v2) solves
this in the fork with signer-owned nonce generations, replacing the upstream wait in
[frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694). Never restore or copy a state
directory until `signer-core` and OpenFROST Wallet adopt v2.
