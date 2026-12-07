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
- [protocol.md](protocol.md) is a copy of Signer Protocol v1, which OpenFROST wrote for Frostsnap in
  frostsnap#696. Frostsnap hasn't merged the PR.
- [The signer-core README](../crates/signer-core/README.md) shows the crate's API and its security
  rules.

## Wallets

These docs are for developers of wallet apps that coordinate FROST signers.

- [design/adoption.md](design/adoption.md) is the gap report for wallet apps, such as Electrum and
  Sparrow, that want to coordinate Frostsnap-compatible signers. It covers byte-level gaps in the
  spec, BIP 445 and ChillDKG, PSBT fields, bindings and links.
- [protocol.md](protocol.md) is the protocol that such a wallet app speaks to USB signers.
- [design/wallet.md](design/wallet.md) is the design of OpenFROST Wallet, the reference desktop
  wallet app, which coordinates signers from any manufacturer.
- [protocol/nostr-coordination.md](protocol/nostr-coordination.md) is Draft 0.1 of the Nostr
  Coordination Protocol. Wallet apps at different sites use it for keygen, signatures and recovery
  over Nostr relays. [protocol/vectors/](protocol/vectors/README.md) holds its wire vectors.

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
- `cargo doc --workspace --no-deps --open` builds the API docs for every signer crate. Run the same
  command in `wallet/` for the wallet's crates.
- [modules/signer-core.md](modules/signer-core.md),
  [modules/signer-desktop.md](modules/signer-desktop.md) and
  [modules/signer-laptop.md](modules/signer-laptop.md) describe each crate's internals.
- [modules/ofw-font.md](modules/ofw-font.md) describes how the wallet reads its font, draws glyphs
  and lays out text, and gives the bundled font's source.
- [modules/ofw-http.md](modules/ofw-http.md) describes the HTTP client and how it keeps Basic auth
  credentials out of plain strings.
- [modules/ofw-qr.md](modules/ofw-qr.md) describes the shared UR codec, QR encoder and camera-frame
  QR reader with their limits and fuzz targets.
- [modules/ofw-secret.md](modules/ofw-secret.md) describes the wallet's buffer for secrets and its
  limits.
- [modules/ofw-ui.md](modules/ofw-ui.md) describes the wallet's headless widget core, layout,
  events, focus, theme, widgets and accessibility tree.
- [modules/ofw-mac.md](modules/ofw-mac.md) describes the macOS AppKit window layer, input
  translation, text input, menu bar and clipboard.

## Repository

- [README.md](../README.md) gives the purpose, the parts and Frostsnap compatibility.
- [doc/README.md](README.md) is this index.

## Dependencies

The vendored crates keep their upstream docs.

- The `block-buffer` crate has [CHANGELOG.md](../wallet/vendor/block-buffer/CHANGELOG.md) and [README.md](../wallet/vendor/block-buffer/README.md).
- The `cfg-if` crate has [CHANGELOG.md](../wallet/vendor/cfg-if/CHANGELOG.md) and [README.md](../wallet/vendor/cfg-if/README.md).
- The `cpufeatures` crate has [CHANGELOG.md](../wallet/vendor/cpufeatures/CHANGELOG.md) and [README.md](../wallet/vendor/cpufeatures/README.md).
- The `crypto-common` crate has [CHANGELOG.md](../wallet/vendor/crypto-common/CHANGELOG.md) and [README.md](../wallet/vendor/crypto-common/README.md).
- The `digest` crate has [CHANGELOG.md](../wallet/vendor/digest/CHANGELOG.md) and [README.md](../wallet/vendor/digest/README.md).
- The `generic-array` crate has [CHANGELOG.md](../wallet/vendor/generic-array/CHANGELOG.md) and [README.md](../wallet/vendor/generic-array/README.md).
- The `libc` crate has [CHANGELOG.md](../wallet/vendor/libc/CHANGELOG.md) and [README.md](../wallet/vendor/libc/README.md).
- The `sha1` crate has [CHANGELOG.md](../wallet/vendor/sha1/CHANGELOG.md) and [README.md](../wallet/vendor/sha1/README.md).
- The `sha2` crate has [CHANGELOG.md](../wallet/vendor/sha2/CHANGELOG.md) and [README.md](../wallet/vendor/sha2/README.md).
- The `typenum` crate has [CHANGELOG.md](../wallet/vendor/typenum/CHANGELOG.md) and [README.md](../wallet/vendor/typenum/README.md).
- The `version_check` crate has [README.md](../wallet/vendor/version_check/README.md).
