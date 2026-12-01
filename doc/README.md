# Docs

This page lists every OpenFROST doc, grouped by who it is for.

## Users

- [try-it.md](try-it.md) shows how to try the signers, with no hardware and then with the
  Frostsnap app.
- [glossary.md](glossary.md) defines the words the docs use, such as share, signer and device
  password.
- [threat-model.md](threat-model.md) explains what FROST protects you from, and why the makers of
  your signers matter.
- [pi-setup.md](pi-setup.md) turns a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet into a
  signer.
- [The laptop signer's README](../crates/signer-laptop/README.md) explains how to run the laptop
  signer, wire its cable and take the laptop offline.

## Makers

- [makers.md](makers.md) explains how to build a signer, on `signer-core` or with code of your own,
  and the rules it must keep.
- [protocol.md](protocol.md) is a copy of the Signer Protocol v1, proposed upstream in
  frostsnap#696.
- [The signer-core README](../crates/signer-core/README.md) shows the crate's API and its security
  rules.

## Developers

- [setup.md](setup.md) explains how to build and test the workspace, and how to build the Pi
  signer.
- [architecture.md](architecture.md) maps the crates and how a message moves from the app to
  `frostsnap_core`.
- [roadmap.md](roadmap.md) says what is done, what comes next, and the known limitations.
- [decisions.md](decisions.md) records why the code is built the way it is.
- [modules/signer-core.md](modules/signer-core.md),
  [modules/signer-desktop.md](modules/signer-desktop.md),
  [modules/signer-pi.md](modules/signer-pi.md) and
  [modules/signer-laptop.md](modules/signer-laptop.md) describe each crate's internals.
