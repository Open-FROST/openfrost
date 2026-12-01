# Architecture

OpenFROST's reference signer is a FROST signer that speaks the Frostsnap Signer Protocol v1. All
FROST, nonce and key-derivation logic comes from `frostsnap_core`. This repository adds the parts a
signer needs around it.

## Crates

| Crate            | Kind    | Purpose                                                        |
| ---------------- | ------- | -------------------------------------------------------------- |
| `signer-core`    | library | The signer: protocol, flows, encrypted storage                 |
| `signer-desktop` | binary  | Development signer on a computer, over a pseudo-terminal       |
| `signer-pi`      | binary  | Planned (2b): the Raspberry Pi signer                          |

## Data flow

```text
Frostsnap app ── bytes ──▶ Transport ──▶ Session ──▶ Flows ──▶ Signer ──▶ FrostSigner (frostsnap_core)
     ▲                        (pty,       framing,    prompts,   state dir:  keygen, signing,
     └──────── frames ─────── USB)        handshake   answers    sealed log, nonce streams
                                                         │       nonce slots
                                                         ▼
                                                     SignerUi (screen + input)
```

1. `Session` reads bytes, finds the app's magic bytes, announces, waits for the ack, and decodes
   frames. It holds everything the signer says until the ack.
2. `Flows` maps each message to a `frostsnap_core` call, mirroring Frostsnap firmware's main loop
   (`device/src/esp32_run.rs`). Anything that needs the user becomes a prompt that holds the core's
   phase until the user answers.
3. `Signer` owns the `FrostSigner` and its `StateDir`. Every mutation the core stages is sealed and
   on disk before anything that depends on it is sent.
4. `SignerUi` shows prompts and reports answers through `poll`, so the session never stops
   listening to the app.

## Key abstractions

- `Transport` is a byte stream with read timeouts.
- `SignerUi` has one method per screen, and its answers come back through `poll`.
- `StateDir` is the sealed state directory (`header`, `secret`, `log`, `nonce-<n>`).
- `DeviceSecret` is the random secret behind the device's PRF, its keypair and its id.

See [modules/signer-core.md](modules/signer-core.md) and
[modules/signer-desktop.md](modules/signer-desktop.md).
