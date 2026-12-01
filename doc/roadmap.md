# Roadmap

## Done (2a)

- `signer-core`: Signer Protocol v1 (handshake, every v1 flow), encrypted state directory, device
  PRF. Tested end to end against `frostsnap_coordinator`'s `UsbSerialManager` and
  `frostsnap_core`'s coordinator.
- `signer-desktop`: development signer over a pseudo-terminal.

## Next

- **2b:** `signer-pi` on a Raspberry Pi Zero 2 W with Adafruit's 1.3" TFT Bonnet: USB gadget
  (CDC-ACM, product string `FROST Signer`), screen and joystick UI, no network, state bound to the
  board.
- **2c:** hands-on with the Frostsnap app: a 2-of-3 wallet with Frostsnap devices, signing on signet.
- Switch the frostsnap path dependencies to a pinned git revision of the protocol work
  ([frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696), `ebb5996`).

## Known limitations

- **Restored or copied state can reuse a nonce.** `frostsnap_core`'s nonce streams are named by
  the app, which keeps every stream it has cached. A signer started from an older or copied state
  directory answers the app's nonce top-up with nonces it has already used, and the app signs
  with them next. The signer can't move to fresh streams alone: emptied slots leave the app with
  stale public nonces and signing breaks. Needs
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694), and the ignored tests in
  `crates/signer-core/tests/nonce_safety.rs` pin it. Until then, never restore or copy a state
  directory.
- The desktop signer can't be used with the real app yet (see modules/signer-desktop.md).
- Unix only (fsync of directories, pseudo-terminals).

## Tech debt

- The workspace depends on frostsnap crates by absolute local path.
