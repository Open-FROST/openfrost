# Protocol goals

OpenFROST exists so that one FROST wallet can hold its shares on signers from many manufacturers.
Signer Protocol v1 defines how a signer from another manufacturer joins a wallet in the Frostsnap
app built from OpenFROST's fork. This note sets out four goals beyond v1, and each goal matters more once one
wallet mixes manufacturers. Users should mix signers without trust in every manufacturer's nonce
generation. Wallet apps other than the Frostsnap app should speak the protocols too.

Goals 1 and 2 are candidates for protocol v2, which `SignerProtocolVersion` would number. Each goal
gets a design note with its options before any code. OpenFROST plans no upstream changes to
Frostsnap. Fixes go openly into the pinned fork, and wallet work goes into OpenFROST Wallet.

## Nonces

The first goal is nonce top-ups that the user never sees, for a transaction of any size.

Today a signing session takes one pre-shared nonce per input, from one nonce stream per device.
The wallet app tops up streams in explicit steps, such as the "Preparing devices" step of wallet
creation. A device sends the next batch of nonces with every set of signature shares. A
transaction with more inputs than a stream holds can't get a signature
([frostsnap#244](https://github.com/frostsnap/frostsnap/issues/244) and
[frostsnap#526](https://github.com/frostsnap/frostsnap/issues/526)). Upstream PR
[frostsnap#684](https://github.com/frostsnap/frostsnap/pull/684), which is still open, proposes a
cap on coin selection at what the devices can sign. The cap would stop impossible transactions, but
the limit itself would stay.

The goal has four parts.

- The user never sees a nonce step.
- A transaction of any size can get a signature.
- Top-ups happen in the background whenever a signer connects.
- When a session needs more nonces than a signer has stored, the signer and the wallet app agree on
  more nonces inside that session. The user doesn't start the session again.

These directions are open.

- A signing session could add a round that extends a stream when its stored nonces fall short.
- Background top-ups could keep a reserve sized to the wallet's largest likely transaction.
- One session could draw on several streams per device, or a stream could hold more nonces.

Any new way to top up must keep the rule from
[frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694). A signer never issues a nonce
again and never moves a stream backwards. [nonces.md](nonces.md) compares the options. Fixes go into
the pinned fork and OpenFROST Wallet.

## Exfiltration

The second goal is that no signer can leak its share through its signatures, whatever its
manufacturer.

Frostsnap already defends against [Dark Skippy](https://darkskippy.com/). The wallet app starts
every signing session with `schnorr_fun`'s `randomized_coordinator_sign_session`
(`frostsnap_core/src/coordinator.rs`). It adds a fresh random point to the aggregate binonce, and
the matching scalar to the final signature. The nonce in a published signature is then uniformly
random, whatever nonces the signers chose. `schnorr_fun` documents that this step prevents Dark
Skippy when the coordinator is honest.

The protocol needs three more things for many manufacturers.

1. **Rule.** Other wallet apps may coordinate signers too, so the protocol must require every
   wallet app to randomize every signing session. Section 7 of the protocol states that rule
   ([protocol.md](../protocol.md#7-randomization)).
2. **Threats.** Randomization closes the channel to the blockchain. It doesn't close a channel
   from a bad signer to a bad wallet app. Nonce commitments, `Debug` text and other free-form
   fields still reach the wallet app. That channel matters only when an attacker also controls
   the wallet app's computer. Section 7 of the protocol states this limit.
3. **Proof.** Signers could also prove that their nonces are well formed, for example with a
   sign-to-contract tweak that the wallet app adds when a stream opens. That proof would protect a
   user whose wallet app is itself compromised. The threshold already limits what one bad signer
   can leak, so the gain probably doesn't justify the extra complexity. The question stays open as
   research.

## Offline

The third goal is offline signers from any manufacturer. OpenFROST's reference offline signers are
Android and iPhone apps on the shared Rust `signer-core`. The phones stay offline and exchange only
animated QR codes with their wallet app. Phase 8b's versioned envelope carries pairing, keygen,
backups, restore and nonce top-ups. Phase 8c's QR codec moves into a shared crate for both apps.
[phone-signer.md](phone-signer.md) describes the hardware protection, the assurance levels and the
setup program.

Signatures use PSBTs with OpenFROST's FROST fields. OpenFROST will publish an open spec with test
vectors, so other manufacturers' offline signers and wallet apps can implement the same exchange.
The [laptop design](laptop-signer.md) keeps the envelope's technical details.

## Adoption

The fourth goal is a set of protocols that Electrum, Sparrow or any other wallet app can adopt to
speak FROST.

- **A language-neutral spec.** The spec should define the bytes of every message, beyond a pointer
  to the Rust type. It should publish JSON test vectors of bytes and meaning, so other
  implementations can check their encoders.
- **Shared code for any language.** Bindings of the shared core would let wallet apps embed the
  same code, with no new FROST implementation. Examples are Python for Electrum, Kotlin and Java
  for Sparrow, and Swift, perhaps with uniffi.
- **Existing standards first.** The protocols should line up with BIP 445 for signatures and
  ChillDKG for keygen. They should propose FROST PSBT fields, as BIP 373 proposed fields for MuSig2.
  The wallet itself is a plain Taproot descriptor, which Sparrow can already watch.
- **Links that wallet apps already use.** These links are BC-UR for animated QR codes, which
  Sparrow reads, PSBT-style files, and Nostr between wallet apps
  ([frostsnap#509](https://github.com/frostsnap/frostsnap/pull/509)).

[adoption.md](adoption.md) is the gap report on the protocol as it stands. It lists the messages
without a byte-level definition, the mismatches with BIP 445 and ChillDKG, and the PSBT fields that
FROST needs.
