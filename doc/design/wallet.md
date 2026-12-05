# Wallet

This note is the design of OpenFROST Wallet, the reference desktop wallet. The foundation,
rasterizer and fonts have merged in `wallet/`, and phase 1 continues with the toolkit.
[wallet-accessibility.md](wallet-accessibility.md) covers the wallet's accessibility.

## Intent

OpenFROST works toward multi-vendor FROST, with open protocols that signers and wallet apps from
many manufacturers can implement. OpenFROST Wallet is the planned reference coordinator, and it
coordinates signers from any manufacturer. The current checkout has wallet foundations and signer
test harnesses. The Frostsnap app from the pinned fork still serves the parked laptop signer.

- **Feel.** The wallet feels like Sparrow and Electrum. It is a dense, plain and fast desktop app,
  and never a phone app in a window. FROST should feel simple to the user, who picks signers and
  confirms on each signer.
- **Distinct.** The wallet must not look like a copy of the Frostsnap app. It has its own layout,
  colours and components, and it shares only protocol code with the Frostsnap app.
- **Ecosystem.** Compatible devices and remote coordinators can share a wallet across apps.
  Phone signers need OpenFROST Wallet because the Frostsnap app lacks the offline envelope
  (see [Interop](#interop)).
- **Supply chain.** The wallet keeps third-party code as close to zero as possible, so malicious
  code in a dependency can't reach the wallet. Third-party code is limited to three named
  exceptions (see [Dependencies](#dependencies)).

## Programs

1. **OpenFROST Wallet** is the subject of this note. It comes to macOS first, then Linux, and
   Windows later.
2. **OpenFROST phone signers** are planned Android and iPhone apps built on one shared Rust
   `signer-core`. Each holds one key share, confirms on its own screen and initially exchanges
   animated QR codes with the wallet. StrongBox or TrustZone protects Android storage, and the Secure
   Enclave protects iPhone storage. [phone-signer.md](phone-signer.md) defines the assurance levels.
   The wallet shows every signer's level. At keygen it warns when two or more signers are
   Standard, and the user must confirm to continue
   ([decision 31](../decisions.md#31-warn-against-two-standard-signers-in-one-wallet)).
3. The egui laptop app is parked, with its code retained and tested. It isn't for real funds.
   The laptop returns as
   [OpenFROST Signer OS](../roadmap.md#signer-os), using the same PSBT exchange by webcam QR or
   files. `signer-desktop` remains a development signer.

## Goals

- **Wallet.** The wallet has Transactions, Send, Receive, Addresses, Coins, Signers and Settings
  views. It also has labels with BIP-329 import and export, coin control and freezing, several
  recipients per transaction, RBF and CPFP, PSBT import and export (by file and clipboard, and by
  QR code later), descriptor export, search, and CSV export.
- **Signers.** A wallet can be any t-of-n with any mix of signers.
  - Frostsnap devices connect over USB, in Frostsnap's protocol.
  - Phone signers initially connect by animated QR codes, using PSBTs for signing and phase
    8b's offline envelope for pairing, keygen, backups, restore and nonce top-ups. Phase 8c's
    codec is shared by the phone apps. Signer Protocol v1 stays unchanged.
  - Remote wallets connect over Nostr, in frostsnap's Nostr coordination protocol
    ([decision 24](../decisions.md#24-openfrost-hosts-the-open-nostr-coordination-spec)).
    The wallet is wire-compatible with the Frostsnap app, so one wallet can mix sites that run
    either app.
- **Keygen.** Keygen runs across mixed signers, and every signer shows the same check code. Any t
  of the n signers can sign.
- **Backends.** Like Sparrow, the wallet uses either an Electrum server or the user's own Bitcoin
  Core node. Electrum runs over TCP or TLS, with the server's certificate pinned on first use. Core
  runs over RPC, with its cookie or a user and password, and holds a watch-only descriptor wallet.
- **Networks.** A developer mode adds signet, testnet4 and regtest, with a network badge on every
  screen, test servers and a faucet link. Each wallet is tied to one network for life, and the app
  refuses addresses and PSBTs from any other network.

## Non-goals

- This desktop wallet design excludes phones. A later Android-first mobile wallet is on
  [the roadmap](../roadmap.md#next), with signers on separate devices.
- The app holds no keys or seeds, so the app can't spend alone.
- Script multisig without FROST, Lightning and fiat prices are out of scope.
- The app has one window.
- Tor support comes later, as an optional SOCKS5 proxy setting, which is small enough to write in
  this repository.

## Anti-goals

- Nothing makes the app's screen look more authoritative than a signer's screen, because signers
  are the trust anchor.
- The app makes no network call the user didn't choose
  ([decision 15](../decisions.md#15-the-network-is-the-users-call)).
- No third-party code comes in outside the three exceptions.
- The app never looks like the Frostsnap app.

## Scope

- **Pin.** The wallet uses reviewed snapshots of the OpenFROST fork of `frostsnap_core` and
  `frostsnap_comms`. Fixes to `frostsnap_core` and `frost_backup`, including secret wiping, go
  openly into the pinned fork. OpenFROST no longer plans upstream changes to Frostsnap or waits
  for upstream releases to carry these fixes. Protocol compatibility is checked at each pin.
  The vendored copy, its audit and the SQLite feature patch follow the reviewed snapshot.

- **Devices.** The wallet names devices, shows and checks backups, enters a backup for a restore,
  erases devices and runs the genuine-device check. That check keeps `rsa`, `der` and `pkcs8` in
  the allowed set. Firmware upgrades stay in the Frostsnap app, so the wallet never ships
  Frostsnap's firmware files. The wallet tells the user when a device's firmware is too old for
  the pinned protocol.
- **Air gap.** The wallet shows and scans animated UR `crypto-psbt` QR codes for signing and
  `ur:frost-envelope` QR codes for pairing, keygen, backups, restore and nonce top-ups. Signing
  takes one round trip using pre-committed nonces and the planned OpenFROST PSBT fields.
  [The signing exchange](phone-signer.md#signing-exchange) defines the validation requirements.
  File exchanges use `.psbt` for signing and `.frost` for envelopes. Phones initially read and
  return QR codes, while Signer OS also supports files. Phase 3 starts phone support, and
  phase 5 completes remaining QR and file work. The wallet follows its dependency policy and
  shares PSBT, envelope and QR test vectors with the signers.

- **Releases.** Release builds for macOS are signed with a Developer ID certificate and notarized,
  which gives the keychain a stable identity across updates. Development builds are ad-hoc signed
  and may use the password fallback (see [Modules](#modules)).

## Dependencies

### Approaches

1. **A normal Rust stack, vendored and audited.** egui, BDK, an Electrum client and a Core RPC
   client add up to about 250 crates. The stack is the fastest to build on, but it carries the most
   third-party code. This approach was rejected.
2. **Only the crates that are dangerous to rewrite.** The wallet would keep egui, rustls, `bitcoin`
   and the crypto crates, and write the rest. That comes to under 100 crates. This approach was
   rejected, because the goal is zero.
3. **Zero dependencies, with three named exceptions.** This approach was chosen. Writing
   elliptic-curve crypto, TLS or Frostsnap's protocol code here would be riskier than trusting
   existing code, so three exceptions stay.
   1. **Crypto.** Widely used crypto libraries stay, and the wallet never has crypto of its own
      ([decision 27](../decisions.md#27-never-our-own-crypto)). These are libsecp256k1 and the
      FROST maths (`secp256k1-sys`, `secp256kfun`, `schnorr_fun`, `sigma_fun` and `vrf_fun`), the
      crates Frostsnap uses. Where frostsnap's closure lacks a primitive, the wallet takes
      RustCrypto's standalone crate instead of writing the primitive.
      - `argon2`, with its `blake2`, derives the password key. `signer-core` uses the same crate.
      - `hmac` and `hkdf` serve Nostr's NIP-44.
      - `sha1` serves the WebSocket handshake (RFC 6455).

      Each crate is added by name, with default features off, and is vendored and audited like the
      rest.
   2. **TLS.** The operating system's own TLS comes through handwritten FFI, with no crates. The
      wallet uses Security.framework on macOS, SChannel on Windows, and the system's libssl through
      `dlopen` on Linux.
   3. **Protocol.** Frostsnap's protocol core, `frostsnap_core` and `frostsnap_comms`, is pinned
      to a reviewed fork snapshot, with compatibility checked against Frostsnap firmware.

The third approach also rules out egui, iced and Slint for the interface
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
  doesn't list at its exact version and source, or a crate from a path outside the workspace.
- **SQLite.** The wallet needs coordinator logic without SQLite. Feature-gating `rusqlite` in
  `frostsnap_core` belongs in the pinned fork. The vendored copy records the patch and its review.
  No upstream PR is planned.

- **Vendoring.** Every crate is vendored in the repository with `cargo vendor` at an exact version,
  and builds use `--offline --locked`.
  - Each crate is reviewed once and recorded with cargo-vet, which is not a shipped dependency.
    cargo-vet imports the published audits from Mozilla, Google, Bytecode Alliance and
    ZcashFoundation where they exist.
  - Updates arrive only as reviewed diffs.
- **Build time.** Code that runs during the build counts too. The review covers proc macros
  (`syn`, `quote`, `serde_derive` and `bincode_derive`) and build scripts, such as the `cc` build
  of `secp256k1-sys`.
- **Releases.** Releases are reproducible, and each release ships with its dependency list.
- **Tests.** The strict rule covers the shipped binary and every crate that builds the binary.
  Fuzzing (`cargo-fuzz` with `libfuzzer-sys`), property tests and the interop tests against the
  Frostsnap app live in a separate workspace with a lockfile of its own. The interop tests need
  `frostsnap_coordinator`, `tokio` and a Nostr client. Those crates are vendored and reviewed too,
  and never linked into the app. PNG test images come from a small uncompressed PNG writer in this
  repository, so the app's own tests need no image codec.

## Modules

Everything outside the three exceptions is written in this repository. Each part is a small module
with its own tests, and with its own fuzz target when it parses untrusted input.

- **Formats.** The wallet parses and prints JSON, and has its own HTTP/1.1 client, WebSocket client
  (RFC 6455), base64, hex, and URL parsing for `bitcoin:` URIs (BIP-21).
- **Electrum.** The Electrum client speaks JSON-RPC over TCP or TLS, with subscriptions and with
  the server's certificate pinned on first use.
- **Core.** The Bitcoin Core client speaks JSON-RPC over HTTP with cookie auth. It drives a
  watch-only descriptor wallet in Core, through `createwallet` (blank, with descriptors),
  `importdescriptors`, `listtransactions`, `listunspent` and `getrawtransaction`, plus
  `estimatesmartfee` and `sendrawtransaction`.
- **Engine.** The wallet engine covers the descriptor (a one-key `tr()`), address derivation
  through `bitcoin`, coin selection (branch-and-bound, then largest-first), fees, PSBT building,
  RBF and CPFP, labels with BIP-329, CSV, and the wallet card.
- **Storage.** Each wallet is one sealed append-only log, the same design as `signer-core`'s
  ([decision 2](../decisions.md#2-one-sealed-log-file-rewritten-whole)). ChaCha20-Poly1305 comes
  from the closure. The key lives in the OS keychain, through handwritten FFI to
  Security.framework on macOS and a small D-Bus client for the Secret Service on Linux. Without a
  keychain, the user sets a password.
  - **Password.** Argon2id derives the password key, through RustCrypto's `argon2`, at RFC 9106's
    second recommended setting (64 MiB, 3 passes and 4 lanes). The parameters are stored with the
    salt, so they can rise later.
- **Nostr.** The wallet signs NIP-01 events with `schnorr_fun`, encrypts with NIP-44 (ChaCha20
  from the closure, and HMAC and HKDF from RustCrypto), and reaches relays through its own
  WebSocket client. It implements frostsnap's coordination protocol from frostsnap#715's spec and
  frostsnap#707's wire vectors, so the wallet works with a Frostsnap app at another site.
- **Serial.** The wallet talks to USB signers through termios on macOS and Linux, and finds devices
  through IOKit and `/sys`.
- **QR.** Phone support needs an encoder, camera scanning and a bounded QR and fountain decoder.
  Both directions must pass the shared PSBT, envelope and QR vectors before phone flows are complete.
- **Toolkit.** The GUI toolkit is the largest part (see [Toolkit](#toolkit)).

## Toolkit

- **Windows.** Windows and events come through handwritten FFI on each platform.
  - On macOS the toolkit uses AppKit through the Objective-C runtime (`objc_msgSend`), a native
    `NSMenu` menu bar, and `NSTextInputClient` for text input and IME.
  - On Linux the toolkit uses X11 through Xlib, including XWayland on supported desktops.
  - Win32 support for Windows comes later.
- **Rendering.** A CPU rasterizer written here draws anti-aliased paths, rectangles, rounded
  corners and text into a pixel buffer. The OS's own call (`CGImage`, `XPutImage` or
  `StretchDIBits`) copies the buffer to the window. HiDPI scale factors are supported, and the
  toolkit needs no GPU.
- **Text.** One bundled OFL-licensed font family is rasterized by the toolkit's own TrueType
  outline rasterizer.
  - Text is laid out left to right, with kerning.
  - Labels from users, files or Nostr are shown safely. Control and bidi characters are made
    visible, following the retained laptop signer's lozenge
    ([decision 23](../decisions.md#23-the-laptop-window-uses-glow-has-no-clipboard-and-marks-hidden-characters-with-a-lozenge)).
    Complex scripts may render plainly at first.
- **Widgets.** The toolkit has the side rail, header, status bar, tables (sortable, resizable,
  virtualized and driven by the keyboard), text fields, buttons, tiles, the transaction diagram,
  dialogs for signer prompts, menus and context menus, and the QR view.
- **Tests.** Every screen renders headlessly into a pixel buffer and is compared with reviewed
  PNGs. Synthetic events drive the input.

### Accessibility

Accessibility is required, and it must land before 1.0. It comes through the OS, with
NSAccessibility on macOS and then AT-SPI on Linux.

- **Schema.** [wallet-accessibility.md](wallet-accessibility.md) defines the schema of the
  accessibility tree before phase 1 starts, so phase 1 builds against the schema.
- **Tree.** In phase 1 the toolkit exposes the accessibility tree. The tree has roles, names,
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
  - Each tile says how its signer connects and what the user does with the signer ("Plug in",
    "Show QR" or "Asked over Nostr"), and shows the signer's state.
- **Keygen.** Keygen uses the same tiles. The user picks n signers and the threshold, then each
  signer confirms the same check code.
- **Colours.** The app is light first, with dark mode later, in OpenFROST's palette. Navy
  `#102F3B` is ink and the rail, glacier `#8DD4DA` marks selection and progress, a muted green
  means confirmed, and amber means waiting. Tables are compact and corners are square-ish, at
  4 px. The app has no Material components, and nothing of Frostsnap's dark cards, pill buttons or
  cyan.

## Interop

1. **Restore.** Both coordinators use `frostsnap_core`'s restoration flow for compatible signers.
   The Frostsnap app cannot coordinate phone QR exchanges. Moving a wallet that needs phone
   signers therefore requires a separately supported recovery path. This plan does not add
   phone support to the Frostsnap app.
2. **Card.** The wallet card is a public file with no secrets. It holds the descriptor, threshold,
   signer list, birthday height and optional BIP-329 labels. OpenFROST specifies the card openly,
   with no upstream Frostsnap PR planned. The wallet checks each signer before signing.

- **Secrets.** Key shares and the app's sealed root key never move.
- **Exclusive.** A wallet is used from one app at a time. Importing a wallet card warns the user to
  stop using the wallet in the other app, because each app keeps its own nonce streams on the
  devices. A device that has moved past the cached streams is reconciled the way `frostsnap_core`
  reconciles a device after a restore.

## Security

- **Signers.** Signers are the trust anchor. Every signature is confirmed on a signer's own screen,
  and the app never shows a "safe to sign" judgement.
- **Input.** Everything from the network, files, USB and Nostr is parsed by small parsers written
  here, each with a fuzz target, and never in the UI layer.
- **Network.** The app contacts only the servers the user configured, which are one Electrum
  server or a Core node, and the Nostr relays of a remote wallet. The app has no telemetry and no
  update check.
- **Memory.** Secrets in memory, such as the storage key and the root key while a wallet is open,
  are zeroed after use.

## Separation from signers

The wallet never holds a key share, and no setting changes that. Signers are always other
devices: phone signers, Frostsnap devices, or co-signers over Nostr. One signing can mix them, each
over its own link. A later mobile wallet follows the same rule.

## Phases

Each phase ends with something that runs and is tested, and each phase is reviewed before it
merges.

0. **Foundation.** Phase 0 sets up the dependency policy and the check that fails the build,
   vendoring and cargo-vet. It writes the modules that need only `std` (JSON, HTTP, WebSocket,
   base64 and hex), with fuzz targets.
1. **Toolkit.** Phase 1 builds the GUI toolkit on macOS, with the window, events, rasterizer,
   fonts, the widgets above, the menu bar and headless PNG tests. It ends with a demo of the
   side-rail window on fake data.
2. **Watch-only.** Phase 2 adds the descriptor, storage with the keychain, the Bitcoin Core
   backend, and then Electrum over the OS's TLS. Transactions, Receive, Addresses and Coins show
   real signet data, loaded from a wallet card or a descriptor.
3. **Signers.** Phase 3 adds Frostsnap devices over USB and phone signers by QR, keygen with
   check codes, the Signers view and restoring from devices.
4. **Send.** Phase 4 adds coin control, several recipients, fees, the diagram and signer tiles,
   signing over USB and available phone QR flows, broadcasting, PSBT import and export, labels
   with BIP-329, and RBF and CPFP.
5. **Remote.** Phase 5 completes animated QR and wallet-side files for offline signer exchanges
   if phase 3 leaves that work unfinished. Phones initially exchange only QR codes. It adds remote
   wallets over Nostr, tested against the Frostsnap app and the unchanged Nostr spec's vectors.
6. **Linux.** Phase 6 brings the wallet to Linux, with X11, OpenSSL through `dlopen` and the
   Secret Service.
7. **Sign-off.** Phase 7 signs off accessibility with manual VoiceOver and Orca passes, and adds
   dark mode, search and CSV export. Windows support follows phase 7.

## Risks

- **Size.** The wallet is months of work, and the GUI toolkit, the OS's TLS and Nostr are each
  substantial. The wallet comes to macOS first, each phase runs on its own, and the Frostsnap app
  stays the coordinator for compatible USB experiments meanwhile.
- **Quality.** Parsers and a GUI written here will have bugs that mature libraries have already
  fixed. Fuzzing, PNG tests and review catch those bugs, and the parsers of untrusted input stay
  small.
- **Text input.** IME and complex text are hard. Latin and the common European scripts come
  first, and IME comes through `NSTextInputClient` from phase 1.
- **Drift.** Frostsnap's protocol core keeps changing. The wallet pins reviewed fork snapshots, and every bump
  runs the end-to-end test with mixed signers.

## Details

The implementation settles the crate layout inside the workspace, the rasterizer's algorithms, the
font (OFL), the details of coin selection, table virtualization, the layout of test fixtures and
the exact D-Bus subset.
