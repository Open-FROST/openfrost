# Architecture

OpenFROST is building a desktop wallet and reference phone signers for Android and iPhone. Both
phone apps share the Rust `signer-core` and communicate with OpenFROST Wallet initially through
animated QR codes. Android protects sealed shares with StrongBox or TrustZone, and iPhone uses
the Secure Enclave. [The phone design](design/phone-signer.md) defines Strong and Standard
assurance and the reviewed memory boundary required before implementation.

All FROST, nonce and wallet-key logic stays in `frostsnap_core`. Fixes to that crate and
`frost_backup` go openly into the pinned OpenFROST fork, including secret wiping. No upstream
Frostsnap changes are planned. Signer Protocol v1 and the Nostr spec stay unchanged.

## Phones

The planned signing path carries PSBTs from OpenFROST Wallet through animated UR `crypto-psbt`
QR and the shared decoder into the Rust core for validation and signing. Pairing, keygen,
backups, restore and nonce top-ups keep phase 8b's offline exchange and `ur:frost-envelope` QR.
[The phone design](design/phone-signer.md#signing-exchange) records the fields and checks.
A native Android or iOS screen handles user confirmation through a narrow Rust bridge. The
security chip gates unsealing, and Rust holds the share in memory while signing. Every nonce mutation must reach sealed storage before
a signature share leaves the phone.

Phase 8c's codec moves into the planned `signer-qr` crate for both phone apps. These bridges,
hardware sealing and phone apps are planned work, not crates present in this checkout. The
current crates and serial path below remain available for tests and experiments.

## Crates

| Crate            | Kind                 | Purpose                                                     |
| ---------------- | -------------------- | ----------------------------------------------------------- |
| `signer-core`    | library              | The signer's protocol, flows and encrypted storage          |
| `signer-desktop` | library and binary   | A development signer on a computer, over a pseudo-terminal  |
| `signer-pi`      | library and binary   | The parked Pi signer retains its bonnet and USB gadget support. |
| `signer-laptop`  | library and binary   | The parked laptop signer retains its window and serial cable. |

Each signer's binary is a thin `main.rs` over its library, so the tests can reach every part.

## Flow

This is the existing serial path for the development signer and the parked signers.

```text
Frostsnap app ── bytes ──▶ Transport ──▶ Session ──▶ Flows ──▶ Signer ──▶ FrostSigner (frostsnap_core)
     ▲                        (pty, USB   framing,    prompts,   state dir:  keygen, signing,
     └──────── frames ─────── gadget,     handshake   answers    sealed log, nonce streams
                              cable)                     │       nonce slots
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

## Abstractions

- `Transport` is a byte stream with read timeouts.
- `SignerUi` has one method per screen, and its answers come back through `poll`.
- `StateDir` is the sealed state directory (`header`, `secret`, `log`, `nonce-<n>`).
- `DeviceSecret` is the random secret behind the device's PRF, its keypair and its id.
- `Binding` is what the state is sealed to besides the device password. On a Pi, it is the
  board's serial number.

The Pi and laptop signers remain built and tested, but no more work is planned on either signer,
and neither is recommended for real funds.

On the parked Pi, `signer-pi` adds `PiUi` (the `SignerUi` for the bonnet), `SerialLink` (the USB
gadget's `/dev/ttyGS0` as a `Transport`), and two hardware traits, `Display` and `Buttons`, so
everything else runs on a host in tests. `pi/` turns Raspberry Pi OS Lite into a signer.

On a laptop, the parked `signer-laptop` runs the same `Session` on a thread of its own, over a `Cable`. The
cable is the laptop's end of two cross-wired USB-serial adapters, and the user can change its port
while the session runs. The laptop's `SignerUi` puts each prompt up in shared `Prompts`, which the
egui window draws and answers.

See [modules/signer-core.md](modules/signer-core.md),
[modules/signer-desktop.md](modules/signer-desktop.md),
[modules/signer-pi.md](modules/signer-pi.md), [modules/signer-laptop.md](modules/signer-laptop.md)
and [pi-setup.md](pi-setup.md).

## Wallet

OpenFROST Wallet is a workspace of its own, in `wallet/`, which the signers' workspace excludes.
It has its own `Cargo.lock`, so the lockfile holds only the wallet's crates, and every crate from
outside the repository goes into `wallet/vendor/`. Its crates are named `ofw-*`.
`ofw-lockcheck` fails the wallet's checks when `wallet/Cargo.lock` holds a crate that
`wallet/allowed-crates.txt` doesn't list. [design/wallet.md](design/wallet.md) has the design.

`ofw-codec` encodes and decodes hex and base64 strictly. Its base64 decoder refuses whitespace,
missing or extra padding, and spare bits that aren't zero, so each byte string has one text.

`ofw-json` parses and prints JSON within limits on size and depth. It checks the input's length
before parsing, and keeps open arrays and objects on a stack of its own, so input nested too deep
fails with an error and never overflows the thread's stack. It refuses duplicate keys, lone
surrogates and invalid UTF-8, and keeps each number's text so amounts keep every digit.

`ofw-http` speaks HTTP/1.1 over any stream, one request per connection. It refuses a response
whose framing two parsers could read in two ways, such as one with both `Content-Length` and
`Transfer-Encoding`, and it limits both the header section and the body, chunk framing
included.

`ofw-os` holds the wallet's calls into the operating system, declared by hand, and is the one
wallet crate that may use `unsafe` code. It reads random bytes through `getentropy(2)`. `ofw-ws`
is a WebSocket client (RFC 6455) over any stream, with limits on every frame and message, and
takes SHA-1 for its handshake from RustCrypto's `sha1` and base64 from `ofw-codec`.
`wallet/supply-chain/` records an audit, a trusted publisher or an exemption for each vendored
crate. An exemption records a gap in review.

`ofw-raster` is the bottom of the wallet's GUI toolkit. It draws rectangles, paths and coverage
masks into a buffer of pixels on the CPU, and writes the buffer as a PNG for the snapshot tests.

The wallet's fuzz targets live in a workspace of their own, in `wallet-tools/fuzz/`, excluded from
the signers' workspace and separate from `wallet/`. That workspace holds `libfuzzer-sys` in its
own `Cargo.lock` so fuzzing dependencies never enter `wallet/Cargo.lock`, and its targets pull the
wallet's parser crates as path dependencies.
