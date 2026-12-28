# Architecture

This page maps the crates and modules. [technical.md](technical.md) describes the system, the
protocols, the trust boundaries and the key handling.

## Signers

The root workspace holds the signer crates.

| Crate | Kind | Purpose |
| --- | --- | --- |
| `signer-core` | library | It holds the signer's protocol session, flows and sealed state. |
| `signer-desktop` | library and binary | It is a development signer in a terminal, over a pseudo-terminal. |
| `signer-laptop` | library and binary | It is the parked laptop signer, in a window, over a serial cable. |

Each signer's binary is a thin `main.rs` over its library, so the tests can reach every part. The
phone apps will add `signer-mobile`, their shared Rust core, and bridges for Android and iOS.
Those phone crates don't exist yet. They will take `ofw-qr`, `ofw-keyslot` and `ofw-fido` by
path from the wallet workspace.

## Flow

This is the serial path of `signer-core`, which the development signer and the laptop signer use.

```text
Wallet app ── bytes ──▶ Transport ──▶ Session ──▶ Flows ──▶ Signer ──▶ FrostSigner (frostsnap_core)
     ▲                    (pty or     framing,    prompts,   state dir:  keygen, signing,
     └──────── frames ─── cable)      handshake   answers    sealed log, nonce streams
                                                     │       nonce slots
                                                     ▼
                                                 SignerUi (screen + input)
```

1. `Session` reads bytes and finds the wallet app's magic bytes. It announces the signer, waits for
   the ack and decodes frames. It holds every reply until the ack.
2. `Flows` maps each message to a `frostsnap_core` call, like the main loop of Frostsnap firmware
   (`device/src/esp32_run.rs`). A message that needs the user becomes a prompt. The prompt holds
   the core's phase until the user answers.
3. `Signer` owns the `FrostSigner` and its `StateDir`. The signer seals and saves every change
   that the core stages before it sends anything that depends on the change.
4. `SignerUi` shows prompts and reports answers through `poll`, so the session always reads the
   wallet app.

## Abstractions

- `Transport` is a byte stream with read timeouts.
- `SignerUi` has one method per screen, and its answers come back through `poll`.
- `StateDir` is the sealed state directory, with `header`, `secret`, `log` and `nonce-<n>`.
- `DeviceSecret` is the random secret behind the device PRF, the device keypair and the device id.
- `Binding` is a second input to the seal besides the device password, such as a board's serial
  number. No current signer uses a binding.

The parked `signer-laptop` runs the same `Session` on its own thread, over a `Cable`. The cable is
the laptop's end of two cross-wired USB-serial adapters, and the user can change its port while the
session runs. The laptop's `SignerUi` puts each prompt in shared `Prompts`, and the egui window
draws and answers the prompt.

[modules/signer-core.md](modules/signer-core.md),
[modules/signer-desktop.md](modules/signer-desktop.md) and
[modules/signer-laptop.md](modules/signer-laptop.md) describe each crate's internals.

## Wallet

OpenFROST Wallet is a separate workspace in `wallet/`, which the signers' workspace excludes. It
has its own `Cargo.lock`, which holds only the wallet's crates. Every crate from outside the
repository goes into `wallet/vendor/`. [design/wallet.md](design/wallet.md) has the design.

| Crate | Purpose |
| --- | --- |
| `ofw-lockcheck` | It fails the checks when `wallet/Cargo.lock` holds a crate that `wallet/allowed-crates.txt` doesn't list. |
| `ofw-codec` | It encodes and decodes hex and base64 strictly. |
| `ofw-json` | It parses and prints JSON within limits on size, values and depth. |
| `ofw-merkle` | It computes the Merkle root that a Bitcoin inclusion proof leads to, for `ofw-electrum` and `ofw-wallet`. |
| `ofw-http` | It speaks HTTP/1.1 over any stream, one request per connection. |
| [`ofw-tls`](modules/ofw-tls.md) | It wraps operating-system TLS streams and checks certificates or first-use pins. |
| [`ofw-electrum`](modules/ofw-electrum.md) | It talks to Electrum servers and queues subscription updates. |
| `ofw-core-rpc` | It speaks Bitcoin Core JSON-RPC over HTTP with wiped credentials, fixed-point amounts and watch-only checks. |
| `ofw-os` | It holds the wallet's calls into the OS, declared by hand, and the volatile memory wipe. |
| [`ofw-serial`](modules/ofw-serial.md) | It finds USB serial ports and transfers bytes with deadlines on macOS and Linux. |
| `ofw-secret` | It holds secrets in fixed-capacity buffers that wipe memory on clear and drop. |
| `ofw-ws` | It is a WebSocket client (RFC 6455) over any stream. |
| [`ofw-nostr`](modules/ofw-nostr.md) | It derives channels, checks links and reads and writes signed, encrypted coordination events. |
| `ofw-raster` | It draws rectangles, paths and coverage masks into a pixel buffer on the CPU. |
| `ofw-font` | It reads the bundled TrueType font, draws glyphs and lays out text. |
| `ofw-ui` | It is the headless retained-mode core of the GUI toolkit, above `ofw-raster` and `ofw-font`. |
| [`ofw-app`](modules/ofw-app.md) | It presents wallet snapshots in the side-rail window, with transaction history, local coin controls, payment requests, address lookup, signer details, simulated threshold signing on fixture coins and offline settings previews. |
| `ofw-qr` | It encodes and decodes UR codes with fountain parts, encodes QR codes and reads QR codes from grayscale camera frames. |
| `ofw-camera` | It captures grayscale frames on macOS and scans animated QR replies from offline signers. |
| `ofw-mac` | It runs `ofw-ui` inside a native macOS AppKit window with CoreGraphics blitting, IME, menus and clipboard. |
| `ofw-keyslot` | It implements format 1 keyrings, HPKE wraps, slot changes, cleanup and the monthly re-key timer. |
| [`ofw-fido`](modules/ofw-fido.md) | It builds and checks CTAP 2.1 messages for security key enrollment and unlock. |
| [`ofw-storage`](modules/ofw-storage.md) | It seals the desktop wallet's state under a keyring, unlocks it through the macOS Keychain or a password, and implements `WalletStore` and `PinStore`. |
| [`ofw-select`](modules/ofw-select.md) | It selects Taproot inputs, calculates fees and change, and reports payment warnings. |
| [`ofw-psbt`](modules/ofw-psbt.md) | It builds and reviews version 0 PSBTs, verifies wallet signatures and extracts transactions. |
| [`ofw-script-policy`](modules/ofw-script-policy.md) | It checks payment outputs and disclosed scripts against a closed list of byte patterns. |
| [`ofw-sync`](modules/ofw-sync.md) | It checks Bitcoin Core wallet history and saves each complete update through the wallet store. |
| [`ofw-wallet`](modules/ofw-wallet.md) | It holds the watch-only wallet state and checks and commits each sync batch. It parses descriptors, derives addresses and verifies raw transactions, Merkle proofs and Proof-of-Work header chains. It also reads and writes BIP-21 URIs, BIP-329 labels and public wallet cards. |

- **Codec.** The base64 decoder refuses whitespace, wrong padding and spare bits that aren't zero,
  so each byte string has one text. `encode_into` writes base64 into a caller's writer and passes
  each group of symbols through a `Secret`. No buffer of the encoder keeps a secret's base64.
- **JSON.** `ofw-json` checks the input's length before it parses, and counts values as it reads
  them, so a long array of small values can't grow memory past its limit. Parsing never
  recurses: it keeps open arrays and objects on its own stack, and input nested too deep fails
  with an error. A parsed value is at most 256 levels deep, whatever the depth limit, because
  printing, comparing, cloning and dropping a value recurse once per level. It refuses duplicate
  keys, lone surrogates and invalid UTF-8. It keeps each number's text, so amounts keep every
  digit. A caller can stream a named top-level string into its own buffer with `parse_extract`.
  The parser returns an empty string in that position. The Nostr reader uses this for event
  content so that a later syntax error still wipes the plaintext.
- **HTTP.** `ofw-http` refuses a response whose framing two parsers could read in two ways, such
  as a response with both `Content-Length` and `Transfer-Encoding`. It limits the header section
  and the body, chunk framing included. It keeps Basic auth credentials in a `Secret` apart from
  plain headers and puts those credentials last in the request head. It builds the head in a
  fixed-capacity `Secret` and wipes that buffer before writing the body or reading the response.
- **TLS.** `ofw-tls` drives the macOS TLS engine through FFI, over TCP or a caller's stream. It
  checks the certificate against system roots, given roots, an exact pin or a pin from the first
  connection. It has no backend for other systems yet.
- **Electrum.** `ofw-electrum` speaks Electrum protocol 1.4 over TCP or `ofw-tls`. It bounds each
  reply and request time and queues notifications. It returns headers, histories and Merkle
  branches as claims. `ofw-wallet` proves them. No sync adapter uses the client yet.
- **Core RPC.** `ofw-core-rpc` speaks Bitcoin Core JSON-RPC over `ofw-http` with wiped cookie
  credentials and integer satoshi parsing. It drives watch-only descriptor wallets, checks
  confirmation and descriptor invariants, and redacts credentials, labels and descriptors in
  `Debug`.
- **OS.** `ofw-os`, `ofw-mac`, `ofw-camera`, `ofw-storage`, `ofw-serial` and `ofw-tls` may use
  `unsafe` code. `ofw-os`
  reads random bytes through `getentropy(2)` on macOS and Linux, and provides the volatile wipe on
  every target with the standard library. On other targets it provides only `wipe`, so an app's
  own entropy path stays its one source of randomness.
- **Serial.** `ofw-serial` uses `unsafe` for IOKit and CoreFoundation on macOS and for
  `openat` and file descriptor ownership in Linux sysfs discovery. Both platforms use
  termios, ioctl and poll. Tests use `openpty` to exercise the transport.
- **Secrets.** `ofw-secret` builds on `ofw-os::wipe` with no unsafe code. Its `Secret` is a
  fixed-capacity byte buffer that never reallocates, prints `Secret(..)` under `Debug` and wipes its
  memory on clear and drop.
- **WebSocket.** `ofw-ws` limits every frame and message, and the frames one read takes. It takes
  SHA-1 from RustCrypto's `sha1` and base64 from `ofw-codec`.
- **Raster.** `ofw-raster` is the bottom of the wallet's GUI toolkit. It writes the pixel buffer
  as a PNG for the snapshot tests. Every drawing call takes a `Target`. A `Canvas` owns its
  pixels. A `Surface` borrows a caller's pixels, such as a locked Android bitmap, in RGBA or BGRA
  order. Its stride holds at least four bytes per pixel of a row. A fill keeps its coverage buffer
  in a `Secret`, which wipes the buffer when the fill ends.
- **Font.** `ofw-font` parses the bundled TrueType faces and draws glyph masks through
  `ofw-raster`. It lays out text left to right with kerning and makes untrusted labels safe to
  display. It lays out secret text from a `Secret` with a glyph cache that it fills once from
  printable ASCII.
- **UI.** `ofw-ui` lays out `Row` and `Column` widget trees in logical points. It routes keyboard
  and pointer events, tracks focus and draws focus rings. It holds the accessible light theme and a
  virtualized, sortable `Table` widget. It publishes an immutable snapshot of the accessibility tree
  for screen readers and golden JSON tests.
- **QR.** `ofw-qr` encodes and decodes single-part and fountain-coded UR codes for
  `ur:frost-envelope`, `ur:psbt` and `ur:crypto-psbt`. It encodes QR Code Model 2 symbols for
  `ofw-raster` to draw and reads QR codes from borrowed grayscale camera frames within fixed caps.
  It uses RustCrypto's `sha2` for fountain part selection and reply fingerprints. It wipes frame
  copies with `zeroize` and forbids unsafe code.
- **Camera.** `ofw-camera` uses unsafe Rust at the AVFoundation boundary for device discovery,
  permission checks and capture. A serial callback checks the luma plane bounds and copies only
  visible pixels into one reusable `Secret`. The scanner feeds the newest frame to `ofw-qr` and
  wipes it after reading. Shutdown drains the queue before releasing the callback context.
- **macOS.** `ofw-mac` declares the Objective-C runtime and macOS frameworks by hand. It blits the
  `Canvas` through CoreGraphics, translates pointer and keyboard events, implements
  `NSTextInputClient` for IME, builds `NSMenu` menus and reaches `NSPasteboard`.
- **Keyslot.** `ofw-keyslot` parses format 1 keyrings as hostile input, derives slot key pairs and
  seals master keys through HPKE auth and auth-PSK wraps. It enforces enrollment round trips,
  seven-step atomic writes, post-unlock cleanup and the 30-day re-key timer. Every secret sits in a
  wiping buffer without unsafe code outside one test hook.
- **Security keys.** `ofw-fido` uses PIN/UV protocol 2 and the `hmac-secret` extension for
  keyslot factor `0x04`. It checks the assertion and its ES256 signature before it decrypts the
  factor output. The caller supplies randomness and carries the messages over NFC or USB HID.
  The wallet vendors RustCrypto's `cbc` for PIN encryption. The `ecdsa` feature of `p256` brings
  `ecdsa`, `signature` and `rfc6979`. Only the simulated key in tests uses `rfc6979` to sign.
- **Coin selection.** `ofw-select` supports manual picks, automatic selection and send max.
  It checks frozen coins, dust limits and transaction weight. Automatic selection tries
  branch-and-bound before choosing the largest coins first. Send max compares net payments
  at each input count that fits the weight limit.
- **PSBTs.** `ofw-psbt` builds key-path Taproot spends from selected coins. It checks imported
  packets against the wallet snapshot and shows payments, change, fees and warnings. It verifies
  wallet signatures, finalizes inputs and exports files, base64 and animated QR codes.
- **Wallet engine.** `ofw-wallet` parses watch-only Taproot and P2WPKH descriptors and derives
  bounded BIP-32 addresses. It verifies raw transactions against CVE-2017-12842 and validates
  Proof-of-Work header chains. It reads and writes BIP-21 URIs, BIP-329 labels and public wallet
  cards. BIP-21 requests must pass `ofw-script-policy`. Address lookup, labels and transaction
  history can still read destinations the wallet refuses to pay. It owns wallet state, checks sync batches and rebuilds balances from canonical
  snapshots. It proves a confirmation from a Merkle branch and commits an explicit rescan from
  an earlier checkpoint. It makes no network calls. The Bitcoin Core adapter lives in `ofw-sync`.
- **Storage.** `ofw-storage` keeps the desktop wallet in one locked `0700` directory under an
  `ofw-keyslot` keyring. Its `unsafe` code stays in `fs_unix.rs`, for `openat`, `unlinkat`,
  `fchmod` and extended attributes, and in `mac_cf.rs` and `mac_keychain.rs`, for
  `Security.framework`. Erase follows design 24's resumable record rule, and ADR 49 sets the
  rules for erase, ownership and recovery.

`wallet/supply-chain/` records an audit, a trusted publisher or an exemption for each vendored
crate. An exemption records a gap in review. [modules/ofw-font.md](modules/ofw-font.md) and
[modules/ofw-ui.md](modules/ofw-ui.md) describe the font crate and the UI core.
[modules/ofw-http.md](modules/ofw-http.md) and [modules/ofw-core-rpc.md](modules/ofw-core-rpc.md)
describe the HTTP client and the Bitcoin Core RPC client. [modules/ofw-tls.md](modules/ofw-tls.md)
and [modules/ofw-electrum.md](modules/ofw-electrum.md) describe the TLS streams and the Electrum
client. [modules/ofw-qr.md](modules/ofw-qr.md),
[modules/ofw-secret.md](modules/ofw-secret.md) and [modules/ofw-keyslot.md](modules/ofw-keyslot.md)
describe the QR and UR crate, the secret buffer and the keyslot crate.
[modules/ofw-serial.md](modules/ofw-serial.md) describes USB discovery and the serial port.
[modules/ofw-camera.md](modules/ofw-camera.md) describes the camera and scanner.
[modules/ofw-nostr.md](modules/ofw-nostr.md) describes the Nostr coordination wire format.
[modules/ofw-wallet.md](modules/ofw-wallet.md) describes the watch-only wallet engine.
[modules/ofw-psbt.md](modules/ofw-psbt.md) describes PSBT review, signing and export.
[modules/ofw-mac.md](modules/ofw-mac.md) describes the macOS platform layer, and
[modules/ofw-storage.md](modules/ofw-storage.md) describes the storage crate.

The wallet's fuzz targets live in a separate workspace in `wallet-tools/fuzz/`. That workspace
keeps `libfuzzer-sys` in its own `Cargo.lock`, so fuzz dependencies never enter
`wallet/Cargo.lock`. Its targets use the wallet's parser crates as path dependencies.
