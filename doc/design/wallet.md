# Wallet

This note describes the design of OpenFROST Wallet, the reference desktop wallet. The foundation,
rasterizer and fonts merged into `wallet/`, and phase 1 continues with the toolkit.
[wallet-accessibility.md](wallet-accessibility.md) covers the wallet's accessibility.

## Intent

OpenFROST works toward multi-vendor FROST, with open protocols that signers and wallet apps from
many manufacturers can implement. OpenFROST Wallet is the planned reference wallet app, and it
coordinates signers from any manufacturer. The current checkout has wallet foundations and signer
test harnesses. The Frostsnap app from the pinned fork still serves the parked laptop signer.

- **Feel.** The wallet feels like Sparrow and Electrum. It's a dense, plain and fast desktop app,
  never a phone app in a window. FROST should feel simple to the user. The user picks signers and
  confirms on each signer.
- **Distinct.** The wallet must not look like a copy of the Frostsnap app. It has its own layout,
  colours and components, and it shares only protocol code with the Frostsnap app.
- **Ecosystem.** Compatible devices and remote wallet apps can share a wallet across apps.
  OpenFROST signers speak [Signer Protocol v2](../protocol.md#signer-protocol-v2), and phone
  signers use QR exchanges. They need OpenFROST Wallet or another v2 wallet, because the Frostsnap
  app does not speak v2 or phone QR exchanges (see [Interop](#interop)).
- **Supply chain.** The wallet keeps third-party code as close to zero as possible, so malicious
  code in a dependency can't reach the wallet. The wallet allows third-party code only in three
  named exceptions (see [Dependencies](#dependencies)).

## Programs

1. **OpenFROST Wallet** is the subject of this note. The wallet comes to macOS first, then to
   Linux, and later to Windows.
2. **OpenFROST phone signers** are Android and iPhone apps that OpenFROST plans to build on one
   shared Rust `signer-core`. Each app holds one key share, confirms on its own screen and
   initially exchanges animated QR codes with the wallet. StrongBox or TrustZone protects Android
   storage, and the Secure Enclave protects iPhone storage. [phone-signer.md](phone-signer.md)
   defines the assurance levels. The wallet shows every signer's level. At keygen, the wallet
   warns when two or more signers are Standard, and the user must confirm to continue
   ([decision 31](../decisions.md#31-warn-against-two-standard-signers-in-one-wallet)).
3. The egui laptop app stays parked. Its code stays in the repository, and its tests still run. The
   app isn't for real funds. The laptop returns as
   [OpenFROST Signer OS](../roadmap.md#signer-os), with the same PSBT exchange by webcam QR or
   files. `signer-desktop` stays a development signer.

## Goals

- **Wallet.** The wallet has Transactions, Send, Receive, Addresses, Coins, Signers and Settings
  views. It also has labels with BIP-329 import and export, coin control and freezing, several
  recipients per transaction, and RBF and CPFP. It imports and exports PSBTs by file, clipboard and
  animated QR code. It also has search, descriptor export and CSV export.
- **Signers.** A wallet can be any t-of-n with any mix of signers.
  - Frostsnap devices connect over USB in Frostsnap's protocol, and other v1 signers connect over
    USB in [Signer Protocol v1](../protocol.md). Both keep v1.
  - OpenFROST's own signers speak [Signer Protocol v2](../protocol.md#signer-protocol-v2),
    including phone signers and later Signer OS. Phone signers initially connect by animated QR
    codes. They use PSBTs for signing, and phase 8b's offline envelope for pairing, keygen, backups,
    restore and `SyncNonceStreams` top-ups. The phone apps share phase 8c's codec.
  - Remote wallets connect over Nostr, in frostsnap's Nostr coordination protocol
    ([decision 24](../decisions.md#24-openfrost-hosts-the-open-nostr-coordination-spec)).
    The wallet is wire-compatible with the Frostsnap app, so one wallet can mix sites that run
    either app.
- **Keygen.** Keygen runs across mixed signers, and every signer shows the same check code. Any t
  of the n signers can sign.
- **Backends.** Like Sparrow, the wallet uses either an Electrum server or the user's own Bitcoin
  Core node. The wallet talks to Electrum over TCP or TLS and pins the server's certificate on
  first use. The wallet talks to Core over RPC, with Core's cookie or a user and password. Core
  holds a watch-only descriptor wallet.
- **Networks.** A developer mode adds signet, testnet4 and regtest. Developer mode also adds a
  network badge on every screen, test servers and a faucet link. Each wallet belongs to one
  network for life, and the app refuses addresses and PSBTs from any other network.

## Non-goals

- This desktop wallet design excludes phones. [The roadmap](../roadmap.md#next) plans a later
  Android-first mobile wallet, with signers on separate devices.
- The app holds no keys or seeds, so the app can't spend alone.
- Script multisig without FROST, Lightning and fiat prices are out of scope.
- The app has one window.
- Tor support comes later, as an optional SOCKS5 proxy setting. The proxy is small enough to write
  in this repository.

## Anti-goals

- Nothing makes the app's screen look more authoritative than a signer's screen, because signers
  are the trust anchor.
- The app makes no network call the user didn't choose
  ([decision 15](../decisions.md#15-the-network-is-the-users-call)).
- The app takes no third-party code outside the three exceptions.
- The app never looks like the Frostsnap app.

## Scope

- **Pin.** The wallet uses reviewed snapshots of the OpenFROST fork of `frostsnap_core` and
  `frostsnap_comms`. The fork changes `frostsnap_core`'s device and coordinator code and
  `frostsnap_comms` for [Signer Protocol v2](../protocol.md#signer-protocol-v2), alongside secret
  wipes in `frostsnap_core` and `frost_backup`. Frostsnap firmware builds from upstream and keeps
  v1 ([protocol.md](../protocol.md)). It never builds from the OpenFROST fork. OpenFROST plans no
  upstream Frostsnap changes and checks v1 compatibility against Frostsnap firmware at each pin.
  The vendored copy, its audit and the SQLite feature patch follow the reviewed snapshot.

- **Devices.** The wallet names devices, shows and checks backups, enters a backup for a restore,
  erases devices and runs the genuine-device check. The genuine-device check keeps `rsa`, `der` and
  `pkcs8` in the allowed set. Firmware upgrades stay in the Frostsnap app, so the wallet never
  ships Frostsnap's firmware files. The wallet tells the user when a device's firmware is too old
  for the pinned protocol.
- **Air gap.** For signing, the wallet shows animated UR `psbt` QR codes and scans both `psbt` and
  the deprecated `crypto-psbt`. For pairing, keygen, backups, restore and `SyncNonceStreams`
  top-ups, it uses `ur:frost-envelope` QR codes. Signing with the OpenFROST PSBT fields takes one
  round trip when one unreserved live stream holds enough usable precommitted nonces
  ([Signer Protocol v2](../protocol.md#signer-protocol-v2)). When one signer must sign 31 to 90
  inputs, the wallet first syncs a wide window. After a restart, signing needs one extra hello scan, or one refusal
  exchange when the user skips the hello.
  [The signing exchange](phone-signer.md#signing-exchange) defines the validation requirements.
  File exchanges use `.psbt` for signing and `.frost` for envelopes.

  Every phone-signer reply is a QR code, so the wallet needs QR input before it can use a phone
  signer. Signer OS also supports files. Phase 3 adds QR input and output for phone support, and
  phase 5 completes wallet-side file work. The wallet follows its dependency policy and shares
  PSBT, envelope and QR test vectors with the signers.

- **Releases.** OpenFROST signs each macOS release build with a Developer ID certificate and
  notarizes the build. Signed and notarized builds give the keychain a stable identity across
  updates. Development builds have ad-hoc signatures and may use the password fallback (see
  [Modules](#modules)).

## Dependencies

### Approaches

1. **A normal Rust stack, vendored and audited.** egui, BDK, an Electrum client and a Core RPC
   client total about 250 crates. The stack is the fastest base to build on, but it carries the
   most third-party code. OpenFROST rejected this approach.
2. **Only the crates that are dangerous to rewrite.** The wallet would keep egui, rustls, `bitcoin`
   and the crypto crates, and write the rest. This approach comes to under 100 crates. OpenFROST
   rejected this approach, because the goal is zero.
3. **Zero dependencies, with three named exceptions.** OpenFROST chose this approach. New
   elliptic-curve crypto, TLS or Frostsnap protocol code from this repository would be riskier
   than the existing code, so three exceptions stay.
   1. **Crypto.** Widely used crypto libraries stay, and the wallet never has crypto of its own
      ([decision 27](../decisions.md#27-never-our-own-crypto)). The libraries are libsecp256k1
      and the FROST maths that Frostsnap uses (`secp256k1-sys`, `secp256kfun`, `schnorr_fun`,
      `sigma_fun` and `vrf_fun`). For a primitive outside frostsnap's closure, the wallet takes
      RustCrypto's standalone crate and doesn't write the primitive.
      - `argon2`, with its `blake2`, derives the password key. `signer-core` uses the same crate.
      - `hmac` and `hkdf` serve Nostr's NIP-44.
      - `sha1` serves the WebSocket handshake (RFC 6455).
      - `hpke` seals the keyslots, on RustCrypto's `p256`, `hkdf`, `sha2` and
        `chacha20poly1305`. `hpke` isn't a RustCrypto crate, so
        [decision 27's amendment](../decisions.md#amendment-hpke-for-keyslots) names the crate.
      - The same vendored `p256` supplies RFC 9380 through its `hash2curve` feature.
        It derives the public peer for each Secure Enclave agreement.

      OpenFROST adds each crate by name, with default features off. OpenFROST vendors and audits
      each crate like the rest.
   2. **TLS.** The operating system's own TLS comes through handwritten FFI, with no crates. The
      wallet uses Security.framework on macOS, SChannel on Windows, and the system's libssl through
      `dlopen` on Linux.
   3. **Protocol.** The wallet pins Frostsnap's protocol core, `frostsnap_core` and
      `frostsnap_comms`, to a reviewed fork snapshot. OpenFROST checks the snapshot's
      compatibility against Frostsnap firmware.

The third approach also excludes egui, iced and Slint for the interface
([decision 26](../decisions.md#26-the-wallet-draws-its-own-interface-on-the-oss-window-apis)).
Rust stays the language.

### Policy

- **Closure.** The allowed set is the transitive closure of the three exceptions, and nothing
  else ([decision 25](../decisions.md#25-the-wallet-has-no-third-party-code-beyond-three-named-exceptions)).
  - On 2026-12-04, `frostsnap_comms` without default features came to 56 crates, including
    `bitcoin`, `sha2`, `chacha20poly1305`, `bech32`, `serde` and `bincode`.
  - The coordinator feature adds `rusqlite` (C SQLite) and `tracing`, and the genuine-device check
    adds `rsa`, `der` and `pkcs8`.
- **Use.** The wallet may use anything already in the closure, such as `bitcoin` for PSBTs and
  BIP-32, and `sha2` and ChaCha20-Poly1305 for storage. It never adds a crate outside the closure.
  The wallet's checks fail when `wallet/Cargo.lock` holds a crate that `wallet/allowed-crates.txt`
  doesn't list at its exact version and source. The checks also fail on a crate from a path
  outside the workspace, except the patched `hpke` that decision 27's amendment describes.
- **SQLite.** The wallet needs coordinator logic without SQLite. The feature gate for `rusqlite` in
  `frostsnap_core` belongs in the pinned fork. The vendored copy records the patch and its review.
  OpenFROST plans no upstream PR.

- **Vendoring.** OpenFROST vendors every crate into the repository with `cargo vendor` at an exact
  version, and builds use `--offline --locked`.
  - OpenFROST reviews each crate once and records the review with cargo-vet. The cargo-vet tool
    isn't a shipped dependency. It imports the published audits from Mozilla, Google, Bytecode
    Alliance and ZcashFoundation where those audits exist.
  - Updates arrive only as reviewed diffs.
- **Build time.** Code that runs during the build counts too. The review covers proc macros
  (`syn`, `quote`, `serde_derive` and `bincode_derive`) and build scripts, such as the `cc` build
  of `secp256k1-sys`.
- **Releases.** Releases are reproducible, and each release ships with its dependency list.
- **Tests.** The strict rule covers the shipped binary and every crate that builds the binary.
  Fuzz tests (`cargo-fuzz` with `libfuzzer-sys`), property tests and the interop tests against the
  Frostsnap app live in a separate workspace. That workspace has a lockfile of its own. The interop
  tests need `frostsnap_coordinator`, `tokio` and a Nostr client. OpenFROST vendors and reviews
  those crates too, and never links them into the app. A small uncompressed PNG writer in this
  repository makes the PNG test images, so the app's own tests need no image codec.

## Modules

OpenFROST writes everything outside the three exceptions in this repository. Each part is a small
module with its own tests. A module that parses untrusted input also has its own fuzz target.

- **Formats.** The wallet parses and prints JSON, and has its own HTTP/1.1 client, WebSocket client
  (RFC 6455), base64, hex, and URL parsing for `bitcoin:` URIs (BIP-21).
- **Electrum.** The Electrum client speaks JSON-RPC over TCP or TLS, with subscriptions. It pins
  the server's certificate on first use.
- **Core.** The Bitcoin Core client speaks JSON-RPC over HTTP with cookie auth. It drives a
  watch-only descriptor wallet in Core through `createwallet`, `importdescriptors`,
  `listdescriptors`, `listtransactions`, `listsinceblock`, `listunspent` and `gettransaction`. It
  also calls `getrawtransaction`, `estimatesmartfee` and `sendrawtransaction`.
- **Engine.** The wallet engine covers the descriptor (a one-key `tr()`), address derivation
  through `bitcoin`, and coin selection (branch-and-bound, then largest-first). It also covers
  fees, PSBT construction, RBF and CPFP, labels with BIP-329, CSV, and the wallet card.
- **Storage.** Each wallet is one sealed append-only log, the same design as `signer-core`'s
  ([decision 2](../decisions.md#2-one-sealed-log-file-rewritten-whole)). ChaCha20-Poly1305 comes
  from the closure. A keychain item can unlock a slot that wraps the master key.
  The wallet reaches the keychain through
  handwritten FFI to Security.framework on macOS and through a small D-Bus client for the Secret
  Service on Linux. Without a keychain, the user sets a password.
  - **Password.** Argon2id derives the password key, through RustCrypto's `argon2`, at RFC 9106's
    second recommended setting (64 MiB, 3 passes and 4 lanes). The wallet stores the parameters
    with the salt, so the parameters can rise later.
  - **Hardware factors.** [Keyslots](../modules/ofw-keyslot.md) can combine CTAP 2.1
    security keys and Touch ID with other factors. The wallet uses platform 2 and
    the `openfrost:wallet` RP id. A signed Security.framework adapter for the Enclave
    and IOKit USB HID for [CTAP](../modules/ofw-fido.md) still need hardware tests
    and app integration. The Mac signer has a separate, disabled-by-default
    [chip-bound profile](../decisions.md#56-give-the-mac-signer-a-separate-chip-bound-keyring-profile).
- **Nostr.** The wallet signs NIP-01 events with `schnorr_fun` and encrypts with NIP-44. For
  NIP-44, ChaCha20 comes from the closure, and HMAC and HKDF come from RustCrypto. The wallet
  reaches relays through its own WebSocket client. It implements frostsnap's coordination protocol
  from frostsnap#715's spec and frostsnap#707's wire vectors, so the wallet works with a Frostsnap
  app at another site.
- **Serial.** The wallet talks to USB signers through termios on macOS and Linux, and finds devices
  through IOKit and `/sys`.
- **QR.** Every phone-signer reply is a QR code, so the wallet needs QR input before it can use a
  phone signer. Phone support needs an encoder, a camera scanner and a bounded QR and fountain
  decoder. Both directions must pass the shared PSBT, envelope and QR vectors before phone flows are
  complete.
- **Toolkit.** The GUI toolkit is the largest part (see [Toolkit](#toolkit)).

## Toolkit

- **Windows.** Windows and events come through handwritten FFI on each platform.
  - On macOS, the toolkit uses AppKit through the Objective-C runtime (`objc_msgSend`), a native
    `NSMenu` menu bar, and `NSTextInputClient` for text input and IME.
  - On Linux, the toolkit uses X11 through Xlib, including XWayland on supported desktops.
  - Win32 support for Windows comes later.
- **Rendering.** A CPU rasterizer from this repository draws anti-aliased paths, rectangles,
  rounded corners and text into a pixel buffer. The OS's own call (`CGImage`, `XPutImage` or
  `StretchDIBits`) copies the buffer to the window. The toolkit supports HiDPI scale factors and
  needs no GPU.
- **Text.** The toolkit's own TrueType outline rasterizer draws one bundled OFL-licensed font
  family.
  - Text runs left to right, with kerning.
  - The toolkit shows labels from users, files or Nostr safely. It makes control and bidi
    characters visible, with the same lozenge as the retained laptop signer
    ([decision 23](../decisions.md#23-the-laptop-window-uses-glow-has-no-clipboard-and-marks-hidden-characters-with-a-lozenge)).
    Complex scripts may render plainly at first.
- **Widgets.** The toolkit has the side rail, header, status bar, text fields, buttons, tiles,
  menus, context menus and the QR view. It also has tables, the transaction diagram and dialogs for
  signer prompts. Tables are sortable, resizable, virtualized and keyboard-driven.
- **Tests.** Every screen renders headlessly into a pixel buffer, and the tests compare the buffer
  with reviewed PNGs. Synthetic events drive the input.

### Accessibility

Accessibility is mandatory and must land before 1.0. Accessibility comes through the OS, with
NSAccessibility on macOS and then AT-SPI on Linux.

- **Schema.** [wallet-accessibility.md](wallet-accessibility.md) defines the schema of the
  accessibility tree before phase 1 starts, so phase 1 builds against the schema.
- **Tree.** In phase 1, the toolkit exposes the accessibility tree. The tree has roles, names,
  values, states, actions, element frames, text ranges and selection for text fields, and live
  announcements. Phase 1 also covers keyboard use, focus and the OS's text scaling.
- **Bridges.** The macOS bridge lands with phase 1, and the Linux bridge lands with phase 6.
- **Work.** Accessibility work runs alongside each step of the toolkit.

## Look

- **Window.** The main window has a side rail.
  - A navy rail on the left holds Transactions, Send, Receive, Addresses, Coins, Signers and
    Settings.
  - A header shows the wallet's name, threshold, network and balance.
  - A status bar shows the backend and the block height, a live dot per signer (here, offline or
    waiting), and any waiting Nostr requests.
  - Tasks open in the content area and never stack. Only signer prompts are modal.
- **Signing.** Signing shows a diagram and signer tiles.
  - A Sparrow-style diagram of coins, transaction and outputs sits on top.
  - Below the diagram, the user picks signers from a tile per signer ("Choose 3 of 5").
  - Each tile shows the signer's state. It also says how the signer connects and what the user
    does with the signer ("Plug in", "Show QR" or "Asked over Nostr").
- **Keygen.** Keygen uses the same tiles. The user picks n signers and the threshold, and then
  each signer confirms the same check code.
- **Colours.** The app is light first, with dark mode later. Tables are compact, and corners are
  square-ish, at 4 px. The app uses no Material components and none of Frostsnap's dark cards,
  pill buttons or cyan. The app uses OpenFROST's palette.
  - Navy `#102F3B` is ink and the rail.
  - Glacier `#8DD4DA` marks selection and progress.
  - A muted green means confirmed.
  - Amber means waiting.

## Interop

1. **Restore.** OpenFROST's own signers speak
   [Signer Protocol v2](../protocol.md#signer-protocol-v2), while Frostsnap devices and other v1
   signers keep v1 ([protocol.md](../protocol.md)). OpenFROST Wallet will use `frostsnap_core`'s
   restoration flow for Frostsnap devices, other v1 USB signers and v2 OpenFROST signers. The
   released Frostsnap app restores Frostsnap devices only, because upstream has not merged draft PR
   [frostsnap#696](https://github.com/frostsnap/frostsnap/pull/696). Only the draft-PR Frostsnap
   app build adds other manufacturers' v1 USB signers. The Frostsnap app does not speak v2 or
   phone QR exchanges, so OpenFROST signers cannot join a Frostsnap app restore. Restoring a mixed
   wallet into the Frostsnap app succeeds only when enough compatible signers meet the threshold.
   A user can also enter backup words onto Frostsnap devices to reach the threshold. OpenFROST
   plans no v2 or phone support in the Frostsnap app.
2. **Card.** The wallet card is a public file with no secrets. It holds the descriptor, threshold,
   signer list, birthday height and optional BIP-329 labels. OpenFROST specifies the card openly
   and plans no upstream Frostsnap PR. The wallet checks each signer before the signer signs.

- **Secrets.** Key shares and the app's sealed root key never move.
- **Exclusive.** Only one app uses a wallet at a time. Each app tracks its own nonce state for the
  signers. The wallet therefore warns the user to stop using the wallet in the other app when the
  user imports a wallet card. For a v2 signer, the wallet syncs to the signer's live generation
  with `SyncNonceStreams` and drops obsolete generations
  ([Signer Protocol v2](../protocol.md#signer-protocol-v2)). Once the wallet records v2 for a
  signer id, the wallet refuses any later v1 announcement from that id. For a v1 signer, the
  wallet keeps v1 nonce-stream handling.

## Security

- **Signers.** Signers are the trust anchor. The user confirms every signature on a signer's own
  screen, and the app never shows a "safe to sign" judgement.
- **Input.** Small parsers from this repository parse everything from the network, files, USB and
  Nostr. Each parser has a fuzz target, and the UI layer never parses input.
- **Network.** The app contacts only the servers that the user configured. These are one Electrum
  server or a Core node, and the Nostr relays of a remote wallet. The app has no telemetry and no
  update check.
- **Memory.** The app zeroes each secret in memory after use. These secrets include the storage
  key, and the root key while a wallet is open.

## Separation from signers

The wallet never holds a key share, and no setting changes the rule. Signers are always other
devices. They are phone signers, Frostsnap devices or co-signers over Nostr. One transaction can
use a mix of these signers, each over its own link. A later mobile wallet follows the same rule.

## Phases

Each phase ends with something that runs and has tests. OpenFROST reviews each phase before the
phase merges.

0. **Foundation.** Phase 0 adds the dependency policy, the check that fails the build,
   vendoring and cargo-vet. It writes the modules that need only `std` (JSON, HTTP, WebSocket,
   base64 and hex), with fuzz targets.
1. **Toolkit.** Phase 1 builds the GUI toolkit on macOS, with the window, events, rasterizer,
   fonts, the widgets above, the menu bar and headless PNG tests. It ends with a demo of the
   side-rail window on fake data.
2. **Watch-only.** Phase 2 adds the descriptor, storage with the keychain, the Bitcoin Core
   backend, and then Electrum over the OS's TLS. Transactions, Receive, Addresses and Coins show
   real signet data from a wallet card or a descriptor.
3. **Signers.** Phase 3 adds Frostsnap devices and other v1 signers over USB, and phone signers by
   QR in [Signer Protocol v2](../protocol.md#signer-protocol-v2). Phone support includes both QR
   output and camera QR input, alongside keygen with check codes, the Signers view and restore from
   devices.
4. **Send.** Phase 4 adds coin control, several recipients, fees, the diagram and signer tiles. It
   adds signing over USB and through the available phone QR flows, and it adds broadcast. It also
   adds PSBT import and export, labels with BIP-329, and RBF and CPFP.
5. **Remote.** Phase 5 completes wallet-side file exchanges for offline signers and adds remote
   wallets over Nostr. Phones initially exchange only QR codes. Tests check the remote wallets
   against the Frostsnap app and against the Nostr spec's vectors.
6. **Linux.** Phase 6 brings the wallet to Linux, with X11, OpenSSL through `dlopen` and the
   Secret Service.
7. **Sign-off.** Phase 7 signs off accessibility with manual VoiceOver and Orca passes. It also
   adds dark mode, search and CSV export. Windows support follows phase 7.

## Risks

- **Size.** The wallet is months of work, and the GUI toolkit, the OS's TLS and Nostr are each
  substantial. The wallet comes to macOS first, and each phase runs on its own. Meanwhile, the
  Frostsnap app stays the wallet app for compatible USB experiments.
- **Quality.** Parsers and a GUI from this repository will have bugs that mature libraries already
  fixed. Fuzz tests, PNG tests and review catch those bugs. The parsers of untrusted input stay
  small.
- **Text input.** IME and complex text are hard. Latin and the common European scripts come
  first, and IME comes through `NSTextInputClient` from phase 1.
- **Drift.** Frostsnap's protocol core continues to change. The wallet pins reviewed fork
  snapshots, and every bump runs the end-to-end test with mixed signers.

## Details

This design leaves some details to the implementation.

- the crate layout inside the workspace
- the rasterizer's algorithms
- the font (OFL)
- the details of coin selection
- table virtualization
- the layout of test fixtures
- the exact D-Bus subset
