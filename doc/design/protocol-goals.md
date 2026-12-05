# Protocol goals

Signer Protocol v1 lets a signer from another manufacturer join a Frostsnap wallet. This note sets
out four goals for the protocol beyond v1. Each goal matters more once one wallet mixes
manufacturers. Users should be able to mix signers without the protocol getting in their way, and
without having to trust every manufacturer's nonce generation. Wallets other than the Frostsnap app
should be able to speak the protocol too.

Goals 1 and 2 are candidates for protocol v2, which `SignerProtocolVersion` would number. Each
goal gets a design note with its options before any code. Signer Protocol v1 and the Nostr spec
stay unchanged. OpenFROST no longer plans upstream Frostsnap changes. Implementation fixes go
openly into the pinned fork, and wallet work belongs in OpenFROST Wallet.

## Nonces

The first goal is nonce top-ups that the user never sees, for a transaction of any size.

Today a signing session takes one pre-shared nonce per input, from one nonce stream per device.
The app tops streams up in explicit steps, such as the "Preparing devices" step of wallet
creation, and a device sends the next batch of nonces with every set of signature shares. A
transaction with more inputs than a stream holds can't be signed
([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244) and
[frostsnap#526](https://github.com/frostsnap/frostsnap/issues/526)). Upstream PR
[frostsnap#684](https://github.com/frostsnap/frostsnap/pull/684), which is still open, proposes a
cap on coin selection at what the devices can sign. The cap would stop the app from building a
transaction it can't sign, but the limit itself would stay.

The goal has four parts.

- The user never sees a nonce step.
- A transaction of any size can be signed.
- Top-ups happen in the background whenever a signer is connected.
- When a session needs more nonces than a signer has stored, the signer and the app agree on more
  inside that session, and the user doesn't start the session again.

These directions are open.

- A signing session could add a round that extends a stream when its stored nonces fall short.
- Background top-ups could keep a reserve sized to the wallet's largest likely transaction.
- One session could draw on several streams per device, or a stream could hold more nonces.

Any new way to top up must keep the rule from
[frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694). A signer never issues a nonce
again and never moves a stream backwards. [nonces.md](nonces.md) compares the options. Fixes
belong in the pinned fork and OpenFROST Wallet.

## Exfiltration

The second goal is that no signer can leak its share through its signatures, whoever made the
signer.

Frostsnap already defends against [Dark Skippy](https://darkskippy.com/). The app starts every
signing session with `schnorr_fun`'s `randomized_coordinator_sign_session`
(`frostsnap_core/src/coordinator.rs`). It adds a fresh random point to the aggregate binonce, and
the matching scalar to the final signature. The nonce in a published signature is then uniformly
random, whatever nonces the signers chose. `schnorr_fun` documents that this prevents Dark Skippy
when the coordinator is honest.

The protocol needs three more things for many manufacturers.

1. **The rule.** Other apps may coordinate signing too, so the protocol must require every
   coordinator to randomize every signing session. Section 7 of the protocol now states that rule
   ([protocol.md](../protocol.md#7-randomization)).
2. **The threat model.** Randomization closes the channel to the blockchain. It doesn't close a
   channel from a bad signer to a bad app, because nonce commitments, `Debug` text and other
   free-form fields reach the app. That channel only matters when the app's computer is
   compromised too. Section 7 of the protocol states this limit.
3. **Proof of good nonces.** Signers could also prove that their nonces are well formed, for example
   with a sign-to-contract tweak that the app adds when a stream opens. That would protect a user
   whose app is itself compromised. The threshold already limits what one bad signer can leak, so
   the gain probably doesn't justify the extra complexity. The question stays open as research.

## Offline

The third goal is reference Android and iPhone apps on the shared Rust `signer-core`. The phones
stay offline and exchange only animated QR codes with OpenFROST Wallet. Phase 8b's versioned
envelope remains the protocol, and phase 8c's QR codec moves into a shared crate for both apps.
[phone-signer.md](phone-signer.md) describes hardware protection, assurance and the setup program.

The Pi and laptop signers are parked, with their code retained and tested. Neither is recommended
for real funds. The [laptop design](laptop-signer.md) keeps the envelope's technical details and
the old serial and file proposals. Its upstream app support, hands-on test and Windows phases
are dropped. Wallet-side files can retain envelopes, but phones still exchange only QR codes.

## Adoption

The fourth goal is a protocol that Electrum, Sparrow or any other wallet can adopt if it wants to
speak FROST.

- **A language-neutral spec.** The spec should define the bytes of every message, beyond a pointer
  to the Rust type, and publish JSON test vectors of bytes and meaning, so other implementations
  can check their encoders.
- **Shared code from any language.** Bindings of the shared core for Python (Electrum),
  Kotlin and Java (Sparrow), and Swift, for example with uniffi, would let wallets embed the same
  code in place of a new FROST implementation.
- **Existing standards first.** The protocol should line up with BIP 445 for signing and ChillDKG
  for keygen, and propose FROST PSBT fields, as BIP 373 proposed fields for MuSig2. The wallet
  itself is a plain Taproot descriptor, which Sparrow can already watch.
- **Links wallets already use.** These are BC-UR for animated QR codes (Sparrow reads it),
  PSBT-style files, and Nostr for remote signing
  ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)).

[adoption.md](adoption.md) is the gap report on the protocol as it stands. It lists the messages
without a byte-level definition, the mismatches with BIP 445 and ChillDKG, and the PSBT fields
FROST needs.
