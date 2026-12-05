# Docs

This page lists every OpenFROST doc, grouped by the reader it serves.

## Users

These docs are for people who use or test a signer.

- [try-it.md](try-it.md) shows how to try the signers, with no hardware and then with the
  Frostsnap app.
- [glossary.md](glossary.md) defines the words the docs use, such as share, signer and device
  password.
- [threat-model.md](threat-model.md) explains what FROST protects you from, and why the
  manufacturers of your signers matter.
- [pi-setup.md](pi-setup.md) explains how to turn a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT
  Bonnet into a signer.
- [The laptop signer's README](../crates/signer-laptop/README.md) explains how to run the laptop
  signer, wire its cable and take the laptop offline.

## Manufacturers

These docs are for manufacturers who build their own signer.

- [manufacturers.md](manufacturers.md) explains how to build a signer, on `signer-core` or with
  code of your own, and the rules it must keep.
- [protocol.md](protocol.md) is a copy of the Signer Protocol v1, proposed upstream in
  frostsnap#696.
- [The signer-core README](../crates/signer-core/README.md) shows the crate's API and its security
  rules.

## Wallets

These docs are for wallet developers who want to coordinate FROST signers.

- [design/adoption.md](design/adoption.md) is the gap report for wallets such as Electrum and
  Sparrow that want to coordinate Frostsnap-compatible signers. It covers byte-level gaps in the
  spec, BIP 445 and ChillDKG, PSBT fields, bindings and links.
- [protocol.md](protocol.md) is the protocol such a wallet would speak.
- [design/wallet.md](design/wallet.md) is the design of OpenFROST Wallet, the reference desktop
  wallet that coordinates signers from any manufacturer.
- [protocol/nostr-coordination.md](protocol/nostr-coordination.md) is Draft 0.1 of the Nostr
  Coordination Protocol. Coordinators in different places use it to run keygen, signing and
  recovery for one wallet over Nostr relays, and it stays wire-compatible with Frostsnap's
  implementation. [protocol/vectors/](protocol/vectors/README.md) holds its wire vectors.

## Design

These notes record the design work beyond protocol v1.

- [design/protocol-goals.md](design/protocol-goals.md) sets out the protocol's goals beyond v1.
  They are nonce top-ups the user never sees, protection against exfiltration, offline links, and
  adoption by other wallets.
- [design/nonces.md](design/nonces.md) compares ways to top up nonces, and records the choice.
- [design/laptop-signer.md](design/laptop-signer.md) is the design of the offline laptop signer,
  with its envelope, QR codes, files, cable and phases.
- [design/adoption.md](design/adoption.md) is the gap report on adoption by other wallets.
- [design/wallet.md](design/wallet.md) is the design of OpenFROST Wallet, with its dependency
  policy, its own GUI toolkit, its look and its phases.
- [design/wallet-accessibility.md](design/wallet-accessibility.md) is the wallet's accessibility
  design, with requirements, the accessibility tree API, the macOS and Linux bridges, signer
  prompts and testing.

## Contributors

These docs are for anyone who sends a change or a report.

- [CONTRIBUTING.md](../CONTRIBUTING.md) explains how to build and test, the commit style, the
  writing rules, and what every change needs.
- [SECURITY.md](../SECURITY.md) explains how to report a vulnerability, and what is in scope.

## Developers

These docs are for developers who work on this repository's code.

- [setup.md](setup.md) explains how to build and test the workspace, and how to build the Pi
  signer.
- [architecture.md](architecture.md) maps the crates and how a message moves from the app to
  `frostsnap_core`.
- [roadmap.md](roadmap.md) says what is done, what comes next, and the known limitations.
- [decisions.md](decisions.md) records the reasons behind the code's design.
- The READMEs of [signer-core](../crates/signer-core/README.md),
  [signer-desktop](../crates/signer-desktop/README.md),
  [signer-pi](../crates/signer-pi/README.md) and
  [signer-laptop](../crates/signer-laptop/README.md) introduce each crate.
- [wallet/README.md](../wallet/README.md) explains how to build and check the wallet's
  workspace, and how a crate gets into its `vendor/` directory.
- [wallet-tools/fuzz/README.md](../wallet-tools/fuzz/README.md) explains how to run the wallet's
  fuzz targets.
- [pi/README.md](../pi/README.md) describes each file that turns a Pi into a signer, and
  [scripts/README.md](../scripts/README.md) describes each script.
- `cargo doc --workspace --no-deps --open` builds the API docs for every signer crate. Run the
  same command in `wallet/` for the wallet's crates.
- [modules/signer-core.md](modules/signer-core.md),
  [modules/signer-desktop.md](modules/signer-desktop.md),
  [modules/signer-pi.md](modules/signer-pi.md) and
  [modules/signer-laptop.md](modules/signer-laptop.md) describe each crate's internals.
- [modules/ofw-font.md](modules/ofw-font.md) describes how the wallet reads its font, draws
  glyphs and lays out text, and gives the bundled font's source.
- [modules/ofw-ui.md](modules/ofw-ui.md) describes the wallet's headless widget core, layout,
  events, focus, theme and accessibility tree.
