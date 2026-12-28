# Docs

OpenFROST works toward multi-vendor FROST, where signers from many manufacturers hold the shares of
one Bitcoin wallet. Its open protocols let any manufacturer's signer and any wallet app work
together. OpenFROST Wallet and the Android and iPhone signers are reference implementations of
those protocols. This page lists every doc by the reader it serves.

## Users

These docs are for people who use or test a signer.

- [try-it.md](try-it.md) tells you what works and how to try the code.
- [compatibility.md](compatibility.md) lists what works with Frostsnap devices and the Frostsnap
  app, and the reason for each case.
- [glossary.md](glossary.md) defines the terms, such as share, signer and device password.
- [threat-model.md](threat-model.md) explains what FROST protects you from, and why the
  manufacturers of your signers matter.
- [The laptop signer's README](../crates/signer-laptop/README.md) tells you how to run the parked
  laptop signer, wire its cable and take the laptop offline. Never use the laptop signer for real
  funds.

## Engineers

- [technical.md](technical.md) describes the system, the protocols, the trust boundaries and the
  key handling.
- [architecture.md](architecture.md) maps the crates and modules.

## Manufacturers

These docs are for manufacturers who build a signer.

- [manufacturers.md](manufacturers.md) tells you how to build a signer, on `signer-core` or with
  your own code, and the rules it must keep.
- [protocol.md](protocol.md) holds a copy of Signer Protocol v1, which OpenFROST wrote for
  Frostsnap in frostsnap#696, and gives the status of OpenFROST's Signer Protocol v2 extension. Frostsnap
  hasn't merged the v1 PR.
- [The signer-core README](../crates/signer-core/README.md) shows the crate's API and its security
  rules.

## Wallets

These docs are for developers of wallet apps that coordinate FROST signers.

- [design/adoption.md](design/adoption.md) is the gap report for wallet apps, such as Electrum and
  Sparrow, that want to coordinate Frostsnap-compatible signers. It covers byte-level gaps in the
  spec, BIP 445 and ChillDKG, PSBT fields, bindings and links.
- [protocol.md](protocol.md) specifies Signer Protocol v1 for USB signers and gives the status of
  OpenFROST's Signer Protocol v2 extension for signer-owned nonce generations.
- [design/wallet.md](design/wallet.md) is the design of OpenFROST Wallet, the reference desktop
  wallet app, which coordinates signers from any manufacturer.
- [protocol/nostr-coordination.md](protocol/nostr-coordination.md) is Draft 0.1 of the Nostr
  Coordination Protocol. Wallet apps at different sites use it for keygen, signatures and recovery
  over Nostr relays. [protocol/vectors/](protocol/vectors/README.md) holds its wire vectors.
- [protocol/frost-psbt.md](protocol/frost-psbt.md) is Draft 0.6 of the FROST PSBT fields. An
  offline signer uses them to sign every input of a spend in one PSBT round trip.

## Design

These notes record the design work beyond Signer Protocol v1.

- [design/protocol-goals.md](design/protocol-goals.md) sets out four goals beyond v1. They are
  nonce top-ups that the user never sees, protection against exfiltration, offline links, and
  adoption by other wallet apps.
- [design/nonces.md](design/nonces.md) compares ways to top up nonces, and records the choice.
- [design/phone-signer.md](design/phone-signer.md) is the design of the Android and iPhone
  signers, with hardware assurance, PSBT signatures and the phone setup program.
- [design/laptop-signer.md](design/laptop-signer.md) is the design of the parked laptop signer. Its
  offline envelope (phase 8b) and QR codec (phase 8c) continue for every offline signer.
- [design/wallet.md](design/wallet.md) is the design of OpenFROST Wallet, with its dependency
  policy, its own GUI toolkit, its look and its phases.
- [design/wallet-accessibility.md](design/wallet-accessibility.md) is the wallet's accessibility
  design, with requirements, the accessibility tree API, the macOS and Linux bridges, signer
  prompts and tests.
- [design/focus.md](design/focus.md) is the `ofw-ui` focus design, with the ordered overlay focus
  rules, publish order, popup settlement, modal isolation, tests and build plan.

## Contributors

These docs are for anyone who sends a change or a report.

- [CONTRIBUTING.md](../CONTRIBUTING.md) explains how to build and test, the commit style, the
  writing rules, and what every change needs.
- [SECURITY.md](../SECURITY.md) explains how to report a vulnerability, and what is in scope.

## Developers

These docs are for developers who work on this repository's code.

- [setup.md](setup.md) tells you how to build and test the workspace.
- [roadmap.md](roadmap.md) gives the merged work, the planned work and the known limits.
- [decisions.md](decisions.md) records the reasons behind the design.
- The READMEs of [signer-core](../crates/signer-core/README.md),
  [signer-desktop](../crates/signer-desktop/README.md) and
  [signer-laptop](../crates/signer-laptop/README.md) introduce each crate.
- [wallet/README.md](../wallet/README.md) tells you how to build and check the wallet's workspace,
  and how a crate gets into its `vendor/` directory.
- [wallet-tools/fuzz/README.md](../wallet-tools/fuzz/README.md) tells you how to run the wallet's
  fuzz targets.
- [wallet-tools/vectors/README.md](../wallet-tools/vectors/README.md) tells you how to make the
  keyslot and security key test vectors independently of the Rust code.
- `cargo doc --workspace --no-deps --open` builds the API docs for every signer crate. Run the same
  command in `wallet/` for the wallet's crates.
- [modules/signer-core.md](modules/signer-core.md),
  [modules/signer-desktop.md](modules/signer-desktop.md) and
  [modules/signer-laptop.md](modules/signer-laptop.md) describe each crate's internals.
- [modules/ofw-camera.md](modules/ofw-camera.md) describes camera access on macOS, frame wiping
  and animated QR scans.
- [modules/ofw-codec.md](modules/ofw-codec.md) covers strict hex and Base64 and the buffers
  for secret input and output.
- [modules/ofw-core-rpc.md](modules/ofw-core-rpc.md) describes the Bitcoin Core JSON-RPC client,
  wiped cookie auth, fixed-point parsing, and watch-only wallet calls.
- [modules/ofw-electrum.md](modules/ofw-electrum.md) describes the Electrum client and its
  TLS deadline tests.
- [modules/ofw-fido.md](modules/ofw-fido.md) describes the CTAP 2.1 client, PIN and built-in
  verification, and security key enrollment and unlock.
- [modules/ofw-font.md](modules/ofw-font.md) describes how the wallet reads its font, draws glyphs
  and lays out text, and gives the bundled font's source.
- [modules/ofw-http.md](modules/ofw-http.md) describes the HTTP client and how it keeps Basic auth
  credentials out of plain strings.
- [modules/ofw-merkle.md](modules/ofw-merkle.md) describes the Merkle walk that the Electrum client and
  the wallet share.
- [modules/ofw-json.md](modules/ofw-json.md) describes bounded JSON parsing and the lifetime of
  extracted string fragments.
- [modules/ofw-keyslot.md](modules/ofw-keyslot.md) describes the keyring format, the HPKE wraps,
  each slot change and its cleanup, and the audit of every secret copy.
- [modules/ofw-nostr.md](modules/ofw-nostr.md) covers coordination links, encrypted events,
  message encoding and the checks a wallet must make during replay.
- [modules/ofw-nostr-net.md](modules/ofw-nostr-net.md) describes verified relay connections and their deadlines.
- [modules/ofw-psbt.md](modules/ofw-psbt.md) covers Taproot PSBT building, wallet review,
  signature verification, finalization and export.
- [modules/ofw-qr.md](modules/ofw-qr.md) describes the shared UR codec, QR encoder and camera-frame
  QR reader with their limits and fuzz targets.
- [modules/ofw-script-policy.md](modules/ofw-script-policy.md) lists the payment outputs and
  disclosed spending scripts the wallet accepts and explains each refusal.
- [modules/ofw-secret.md](modules/ofw-secret.md) describes the wallet's buffer for secrets and its
  limits.
- [modules/ofw-select.md](modules/ofw-select.md) describes manual and automatic coin selection,
  send max, Taproot weights and fee warnings.
- [modules/ofw-serial.md](modules/ofw-serial.md) describes USB serial discovery, candidate signer
  ids, exclusive raw ports and deadlines on macOS and Linux.
- [modules/ofw-storage.md](modules/ofw-storage.md) describes the desktop wallet's sealed storage,
  its Keychain and password unlock, and its resumable erase.
- [modules/ofw-storage-protocol.md](modules/ofw-storage-protocol.md) lists each step of the
  desktop wallet's create, create rollback and erase, with the state after a crash at each step.
- [modules/ofw-app.md](modules/ofw-app.md) describes the wallet window, its demo data and
  the keyboard commands for Transactions and Coins.
- [modules/ofw-tls.md](modules/ofw-tls.md) describes the TLS streams, certificate trust, pins and
  deadlines.
- [modules/ofw-ui.md](modules/ofw-ui.md) describes the wallet's headless widget core, layout,
  events, focus, theme, widgets and accessibility tree.
- [modules/ofw-mac.md](modules/ofw-mac.md) describes the macOS AppKit window layer, input
  translation, text input, menu bar and clipboard.
- [modules/ofw-wallet.md](modules/ofw-wallet.md) describes the watch-only wallet engine's
  descriptors, address derivation, transaction and header verification, history and snapshots.
- [modules/ofw-wallet-sync-protocol.md](modules/ofw-wallet-sync-protocol.md) defines how
  sync verifies updates, resolves conflicts, limits storage and recovers from failures.

## Repository

- [README.md](../README.md) gives the purpose, the parts and Frostsnap compatibility.
- [doc/README.md](README.md) is this index.

## Dependencies

The vendored crates keep their upstream docs.

- The `aead` crate has [CHANGELOG.md](../wallet/vendor/aead/CHANGELOG.md) and [README.md](../wallet/vendor/aead/README.md).
- The `aes` crate has [CHANGELOG.md](../wallet/vendor/aes/CHANGELOG.md) and [README.md](../wallet/vendor/aes/README.md).
- The `aes-gcm` crate has [CHANGELOG.md](../wallet/vendor/aes-gcm/CHANGELOG.md) and [README.md](../wallet/vendor/aes-gcm/README.md).
- The `argon2` crate has [CHANGELOG.md](../wallet/vendor/argon2/CHANGELOG.md) and [README.md](../wallet/vendor/argon2/README.md).
- The `arrayvec` crate has [CHANGELOG.md](../wallet/vendor/arrayvec/CHANGELOG.md) and [README.md](../wallet/vendor/arrayvec/README.md).
- The `base16ct` crate has [CHANGELOG.md](../wallet/vendor/base16ct/CHANGELOG.md) and [README.md](../wallet/vendor/base16ct/README.md).
- The `base58ck` crate has [CHANGELOG.md](../wallet/vendor/base58ck/CHANGELOG.md) and [README.md](../wallet/vendor/base58ck/README.md).
- The `base64ct` crate has [CHANGELOG.md](../wallet/vendor/base64ct/CHANGELOG.md) and [README.md](../wallet/vendor/base64ct/README.md).
- The `bech32` crate has [CHANGELOG.md](../wallet/vendor/bech32/CHANGELOG.md) and [README.md](../wallet/vendor/bech32/README.md).
- The `bitcoin` crate has [CHANGELOG.md](../wallet/vendor/bitcoin/CHANGELOG.md) and [README.md](../wallet/vendor/bitcoin/README.md).
- The `bitcoin-internals` crate has [CHANGELOG.md](../wallet/vendor/bitcoin-internals/CHANGELOG.md) and [README.md](../wallet/vendor/bitcoin-internals/README.md).
- The `bitcoin-io` crate has [CHANGELOG.md](../wallet/vendor/bitcoin-io/CHANGELOG.md) and [README.md](../wallet/vendor/bitcoin-io/README.md).
- The `bitcoin-units` crate has [CHANGELOG.md](../wallet/vendor/bitcoin-units/CHANGELOG.md) and [README.md](../wallet/vendor/bitcoin-units/README.md).
- The `bitcoin_hashes` crate has [CHANGELOG.md](../wallet/vendor/bitcoin_hashes/CHANGELOG.md) and [README.md](../wallet/vendor/bitcoin_hashes/README.md).
- The `blake2` crate has [CHANGELOG.md](../wallet/vendor/blake2/CHANGELOG.md) and [README.md](../wallet/vendor/blake2/README.md).
- The `block-buffer` crate has [CHANGELOG.md](../wallet/vendor/block-buffer/CHANGELOG.md) and [README.md](../wallet/vendor/block-buffer/README.md).
- The `cbc` crate has [CHANGELOG.md](../wallet/vendor/cbc/CHANGELOG.md) and [README.md](../wallet/vendor/cbc/README.md).
- The `cc` crate has [CHANGELOG.md](../wallet/vendor/cc/CHANGELOG.md) and [README.md](../wallet/vendor/cc/README.md).
- The `cfg-if` crate has [CHANGELOG.md](../wallet/vendor/cfg-if/CHANGELOG.md) and [README.md](../wallet/vendor/cfg-if/README.md).
- The `chacha20` crate has [CHANGELOG.md](../wallet/vendor/chacha20/CHANGELOG.md) and [README.md](../wallet/vendor/chacha20/README.md).
- The `chacha20poly1305` crate has [CHANGELOG.md](../wallet/vendor/chacha20poly1305/CHANGELOG.md) and [README.md](../wallet/vendor/chacha20poly1305/README.md).
- The `cipher` crate has [CHANGELOG.md](../wallet/vendor/cipher/CHANGELOG.md) and [README.md](../wallet/vendor/cipher/README.md).
- The `const-oid` crate has [CHANGELOG.md](../wallet/vendor/const-oid/CHANGELOG.md) and [README.md](../wallet/vendor/const-oid/README.md).
- The `cpufeatures` crate has [CHANGELOG.md](../wallet/vendor/cpufeatures/CHANGELOG.md) and [README.md](../wallet/vendor/cpufeatures/README.md).
- The `crypto-bigint` crate has [CHANGELOG.md](../wallet/vendor/crypto-bigint/CHANGELOG.md), [README.md](../wallet/vendor/crypto-bigint/README.md) and [SECURITY.md](../wallet/vendor/crypto-bigint/SECURITY.md).
- The `crypto-common` crate has [CHANGELOG.md](../wallet/vendor/crypto-common/CHANGELOG.md) and [README.md](../wallet/vendor/crypto-common/README.md).
- The `ctr` crate has [CHANGELOG.md](../wallet/vendor/ctr/CHANGELOG.md) and [README.md](../wallet/vendor/ctr/README.md).
- The `der` crate has [CHANGELOG.md](../wallet/vendor/der/CHANGELOG.md) and [README.md](../wallet/vendor/der/README.md).
- The `digest` crate has [CHANGELOG.md](../wallet/vendor/digest/CHANGELOG.md) and [README.md](../wallet/vendor/digest/README.md).
- The `ecdsa` crate has [CHANGELOG.md](../wallet/vendor/ecdsa/CHANGELOG.md) and [README.md](../wallet/vendor/ecdsa/README.md).
- The `elliptic-curve` crate has [CHANGELOG.md](../wallet/vendor/elliptic-curve/CHANGELOG.md) and [README.md](../wallet/vendor/elliptic-curve/README.md).
- The `ff` crate has [CHANGELOG.md](../wallet/vendor/ff/CHANGELOG.md) and [README.md](../wallet/vendor/ff/README.md).
- The `find-msvc-tools` crate has [CHANGELOG.md](../wallet/vendor/find-msvc-tools/CHANGELOG.md) and [README.md](../wallet/vendor/find-msvc-tools/README.md).
- The `generic-array` crate has [CHANGELOG.md](../wallet/vendor/generic-array/CHANGELOG.md) and [README.md](../wallet/vendor/generic-array/README.md).
- The `ghash` crate has [CHANGELOG.md](../wallet/vendor/ghash/CHANGELOG.md) and [README.md](../wallet/vendor/ghash/README.md).
- The `group` crate has [CHANGELOG.md](../wallet/vendor/group/CHANGELOG.md) and [README.md](../wallet/vendor/group/README.md).
- The `hex-conservative` crate has [CHANGELOG.md](../wallet/vendor/hex-conservative/CHANGELOG.md) and [README.md](../wallet/vendor/hex-conservative/README.md).
- The `hex_lit` crate has [README.md](../wallet/vendor/hex_lit/README.md).
- The `hkdf` crate has [CHANGELOG.md](../wallet/vendor/hkdf/CHANGELOG.md) and [README.md](../wallet/vendor/hkdf/README.md).
- The `hmac` crate has [CHANGELOG.md](../wallet/vendor/hmac/CHANGELOG.md) and [README.md](../wallet/vendor/hmac/README.md).
- The `inout` crate has [CHANGELOG.md](../wallet/vendor/inout/CHANGELOG.md).
- The `libc` crate has [CHANGELOG.md](../wallet/vendor/libc/CHANGELOG.md) and [README.md](../wallet/vendor/libc/README.md).
- The `opaque-debug` crate has [CHANGELOG.md](../wallet/vendor/opaque-debug/CHANGELOG.md) and [README.md](../wallet/vendor/opaque-debug/README.md).
- The `p256` crate has [CHANGELOG.md](../wallet/vendor/p256/CHANGELOG.md) and [README.md](../wallet/vendor/p256/README.md).
- The `poly1305` crate has [CHANGELOG.md](../wallet/vendor/poly1305/CHANGELOG.md) and [README.md](../wallet/vendor/poly1305/README.md).
- The `polyval` crate has [CHANGELOG.md](../wallet/vendor/polyval/CHANGELOG.md) and [README.md](../wallet/vendor/polyval/README.md).
- The `primeorder` crate has [CHANGELOG.md](../wallet/vendor/primeorder/CHANGELOG.md) and [README.md](../wallet/vendor/primeorder/README.md).
- The `proc-macro2` crate has [README.md](../wallet/vendor/proc-macro2/README.md).
- The `quote` crate has [README.md](../wallet/vendor/quote/README.md).
- The `rand_core` 0.6.4 crate has [CHANGELOG.md](../wallet/vendor/rand_core-0.6.4/CHANGELOG.md) and [README.md](../wallet/vendor/rand_core-0.6.4/README.md).
- The `rand_core` 0.9.5 crate has [CHANGELOG.md](../wallet/vendor/rand_core/CHANGELOG.md) and [README.md](../wallet/vendor/rand_core/README.md).
- The `rfc6979` crate has [CHANGELOG.md](../wallet/vendor/rfc6979/CHANGELOG.md) and [README.md](../wallet/vendor/rfc6979/README.md).
- The `sec1` crate has [CHANGELOG.md](../wallet/vendor/sec1/CHANGELOG.md) and [README.md](../wallet/vendor/sec1/README.md).
- The `secp256k1` crate has [CHANGELOG.md](../wallet/vendor/secp256k1/CHANGELOG.md) and [README.md](../wallet/vendor/secp256k1/README.md).
- The `secp256k1-sys` crate has [CHANGELOG.md](../wallet/vendor/secp256k1-sys/CHANGELOG.md) and [README.md](../wallet/vendor/secp256k1-sys/README.md).
- The `sha1` crate has [CHANGELOG.md](../wallet/vendor/sha1/CHANGELOG.md) and [README.md](../wallet/vendor/sha1/README.md).
- The `sha2` crate has [CHANGELOG.md](../wallet/vendor/sha2/CHANGELOG.md) and [README.md](../wallet/vendor/sha2/README.md).
- The `shlex` crate has [CHANGELOG.md](../wallet/vendor/shlex/CHANGELOG.md) and [README.md](../wallet/vendor/shlex/README.md).
- The `signature` crate has [CHANGELOG.md](../wallet/vendor/signature/CHANGELOG.md) and [README.md](../wallet/vendor/signature/README.md).
- The `subtle` crate has [CHANGELOG.md](../wallet/vendor/subtle/CHANGELOG.md), [CONTRIBUTING.md](../wallet/vendor/subtle/CONTRIBUTING.md) and [README.md](../wallet/vendor/subtle/README.md).
- The `syn` crate has [README.md](../wallet/vendor/syn/README.md).
- The `typenum` crate has [CHANGELOG.md](../wallet/vendor/typenum/CHANGELOG.md) and [README.md](../wallet/vendor/typenum/README.md).
- The `unicode-ident` crate has [README.md](../wallet/vendor/unicode-ident/README.md).
- The `universal-hash` crate has [CHANGELOG.md](../wallet/vendor/universal-hash/CHANGELOG.md) and [README.md](../wallet/vendor/universal-hash/README.md).
- The `version_check` crate has [README.md](../wallet/vendor/version_check/README.md).
- The `zeroize` crate has [CHANGELOG.md](../wallet/vendor/zeroize/CHANGELOG.md) and [README.md](../wallet/vendor/zeroize/README.md).
- The `zeroize_derive` crate has [CHANGELOG.md](../wallet/vendor/zeroize_derive/CHANGELOG.md) and [README.md](../wallet/vendor/zeroize_derive/README.md).
- The patched `hpke` crate has [CHANGELOG.md](../wallet/patches/hpke-0.13.0/CHANGELOG.md) and [README.md](../wallet/patches/hpke-0.13.0/README.md).
