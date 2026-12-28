# Roadmap

OpenFROST works toward multi-vendor FROST, with open protocols and reference implementations. On
2026-12-05 the reference signers changed to offline phone apps for Android and iPhone, on one
shared Rust core. Phone phases and wallet phases are separate series. Earlier phase numbers stay
in place.

## Merged

- **2a, the core signer.** `signer-core` speaks Signer Protocol v1, with the handshake and every
  v1 flow. It keeps an encrypted state directory and a device PRF. Its tests run it against
  `frostsnap_coordinator`'s `UsbSerialManager` and `frostsnap_core`'s coordinator.
  `signer-desktop` runs it as a development signer over a pseudo-terminal.
- **8a, the laptop signer.** `signer-laptop` runs the signer in an egui window, over a serial
  cable at the app's 19200 8N1. It has setup and unlock with the device password, and the user
  confirms every prompt on the laptop. It shows app text inert, remembers its port, and locks on a
  button or when idle. Its tests run it against the app's `UsbSerialManager` over an in-memory line,
  and screen by screen with `egui_kittest`.
- **The Nostr coordination spec.** [protocol/nostr-coordination.md](protocol/nostr-coordination.md)
  is Draft 0.1 of the open spec for wallet apps that share a wallet over Nostr
  ([decision 24](decisions.md#24-openfrost-hosts-the-open-nostr-coordination-spec)). OpenFROST
  wrote it from Frostsnap's implementation, and [protocol/vectors/](protocol/vectors/README.md)
  holds wire vectors from Frostsnap's tests.

## Next

1. **Wallet phase 1, the toolkit.** The side-rail demo covers transactions, coins, payment
   requests, address lookup, signer status, simulated sending and settings on fake data.
   VoiceOver can scroll to individual transaction outputs. Dan still
   needs to walk through signing with VoiceOver. The macOS bridge still needs
   to track text size and reduced motion preferences, expose the current rail selection
   and expand control tokens for speech. Phase 2 brings real signet data.
2. **Phone and tablet signers.** Build the Android signer first, then one app for iPhone and iPad,
   on one Rust core. Android uses StrongBox for Strong assurance, or TrustZone alone for Standard
   assurance. Warn against a second Standard signer in one wallet. iPhone and iPad use the Secure
   Enclave. Review Secrets in memory before any code. Land the offline envelope (phase 8b) before
   the phone integration. The QR codec (phase 8c) now lives in `ofw-qr`, which the apps share with
   the wallet. The wallet and signers will share `ofw-keyslot` for keyrings and `ofw-fido`
   for security keys.
3. **PSBT-style signing.** Give every offline signer one round trip for each signature, by
   animated UR `psbt` QR codes or by `.psbt` files, like Coldcard with Sparrow. Nonces come
   from pre-committed nonce streams. A signature needs no separate nonce exchange when one
   unreserved live stream already holds enough usable nonces. After a restart, signing needs an
   extra hello scan or nonce sync. When one signer must sign 31 to 90 inputs, the wallet first
   syncs a wide window. The FROST data
   travels in OpenFROST PSBT fields, modelled on BIP 373's MuSig2 fields. The fields use proprietary
   type `0xFC` with the prefix `openfrost` until a FROST PSBT standard exists.
   [protocol/frost-psbt.md](protocol/frost-psbt.md) is Draft 0.6 of the open spec. Implement it
   in the signer core and the wallet, and publish its vectors. Pairing, keygen, backups, restore and nonce
   top-ups stay in the offline envelope.
4. **The phone setup program.** Set up each phone for one role, as a signer or as a wallet. Make
   stock Android the main path, with GrapheneOS as an option. Never create a share on the computer.
5. **The Mac signer.** Build an offline signer app for Macs with a Secure Enclave: Apple silicon,
   or Intel Macs with a T2 chip. It runs the shared Rust signer core and the wallet's own toolkit,
   `ofw-ui`. It reads the wallet's QR codes with the webcam, and the Secure Enclave seals its share.
   [Platform 3](modules/ofw-keyslot.md#mac-signer-platform-3) is available behind the
   `mac-signer` feature, off by default pending signed hardware tests.
6. **OpenFROST Signer OS.** Bring the laptop signer back as a small, reproducible Linux image that
   turns a PC laptop into a dedicated signer from a USB stick. The [Signer OS plan](#signer-os)
   gives the boot, storage and signature requirements.
7. **A mobile wallet.** Build a mobile wallet app later, for the user's everyday phone, Android
   first. It holds no share. It reaches separate signers by QR, by opt-in NFC from Android signers,
   or by USB-C to Frostsnap devices on Android.
8. **Share maintenance.** Add two protocol features that keep a wallet and its addresses.
   - **Repair** rebuilds a lost share on a new signer. A threshold of the other signers helps, and
     no signer reveals its own share.
   - **Refresh** gives every signer a new share of the same key, so an old copy of a share stops
     counting. Refresh protects the wallet only when enough signers delete their old shares.

   Neither Frostsnap nor OpenFROST supports these features yet. An open spec with test vectors
   will let any manufacturer implement them. Until then, a copied share, or a share lost together
   with its backup words, needs a new wallet.

[The phone design](design/phone-signer.md#phases) gives the scope and checks of each phone phase.
Its [signing exchange](design/phone-signer.md#signing-exchange) defines the PSBT plan.

## Signer OS

OpenFROST Signer OS is the planned return of the laptop signer. It runs the shared Rust signer core
and the wallet's own toolkit, `ofw-ui`, in a dedicated Linux image.

- The kernel has no network drivers, including Wi-Fi, Bluetooth, Ethernet and USB networking.
- The image boots straight into the signer, full-screen on DRM/KMS with no window system.
- The laptop's TPM 2.0 seals the share to the measured boot of the exact image, through PCRs. It
  also binds the share to a PIN, with TPM lockout. A laptop without a TPM gets Standard
  assurance.
- The sealed state lives on the USB stick. The signer doesn't touch the internal disk, unless the
  user installs the signer on that disk.
- Signatures use the same PSBT exchange, by webcam QR or by files.
- A writer app verifies the signed image before it writes the image to the USB stick.
- Signer OS doesn't support Apple Silicon Macs, because Linux can't reach their Secure Enclave.
  The Mac signer covers those Macs.
- The user may need to turn off Secure Boot or enroll the OpenFROST key. Measured-boot sealing
  protects the share either way, on a laptop with a TPM.

The parked egui app isn't Signer OS. Its [design](design/laptop-signer.md) stays as a record of the
earlier implementation.

## Wallet

OpenFROST Wallet is the reference desktop wallet app, and
[design/wallet.md](design/wallet.md#phases) describes its phases.
[design/wallet-accessibility.md](design/wallet-accessibility.md) sets out the accessibility design
and the tree schema. [design/focus.md](design/focus.md) sets out the ordered focus rules for
`ofw-ui` ([decision 50](decisions.md#50-focus-moves-by-one-ordered-rule-set)).

- **0, the foundation.** The wallet's design and its locked workspace in `wallet/`, with
  `wallet/allowed-crates.txt` and `ofw-lockcheck`, merged in
  [#17](https://github.com/Open-FROST/openfrost/pull/17). Strict hex and base64 (`ofw-codec`)
  merged in [#19](https://github.com/Open-FROST/openfrost/pull/19), and JSON with depth and size
  limits (`ofw-json`) in [#20](https://github.com/Open-FROST/openfrost/pull/20). The WebSocket
  client and OS randomness merged in [#23](https://github.com/Open-FROST/openfrost/pull/23), the
  HTTP/1.1 client in [#24](https://github.com/Open-FROST/openfrost/pull/24), and the fuzz targets
  in [#26](https://github.com/Open-FROST/openfrost/pull/26).
- **1, the toolkit.** The rasterizer merged in
  [#25](https://github.com/Open-FROST/openfrost/pull/25), and the fonts in
  [#27](https://github.com/Open-FROST/openfrost/pull/27). The toolkit includes the accessibility
  tree, the macOS bridge and paired PNG and accessibility snapshots. The bridge follows
  Reduce Motion and offers text size controls in the View menu.
  [`ofw-app`](modules/ofw-app.md) runs the side-rail demo on fake data.
  It shows Transactions, Coins with local freeze controls,
  Receive with one address per request, and Addresses with read-only inspection and a
  warning before copying a used address. The demo retains disputed indexes across refreshes.
  The Signers page shows each device, its next step, manufacturer check and backup status.
  It distinguishes a missing report from a possible backup rollback.
  The status bar uses the same slots and opens the full backend and signer names.
  Send uses fixture coins for payment review and simulated threshold signing.
  Send updates warnings as you edit, keeps button focus and requires a new press after composition.
  Focus follows one rule, and buttons follow their recipient, draft or coin.
  Broadcast updates the fixture only. Settings previews backend and unlock options,
  wallet exports and BIP-329 labels. It shows display preferences and bundled licenses.
  Dan's VoiceOver walkthrough still gates phase 1.
  A later phone-signer setting will let a widget withhold its nodes. Phone-signer design 21,
  "Accessible secret screens", describes it. The toolkit now places every widget's nodes itself,
  so the idea needs only a small addition.
  `ofw-ui` now resolves traversal, dialog and popup entry and overlay returns in one publish.
  Dialogs and popups recover when a stop disappears or a cover lifts.
  [Focus entry](design/focus.md#scroll-reveal) reveals active menu items, rail destinations,
  table headers and rows through nested scroll containers.
- **2, watch-only.** Phase 2 shows real signet data from Bitcoin Core or Electrum, with the
  wallet's storage key in the keychain. The [sync protocol](modules/ofw-wallet-sync-protocol.md)
  starts with one 16 MiB snapshot. Later work will move raw transaction bytes out of the snapshot
  so confirmed history can grow past that limit. Until then, hostile server data can still fill the
  snapshot and stop sync. A Merkle proof does not cover the witness, so padded witness bytes of
  confirmed, broadcast or labeled transactions count in full.
  [`ofw-sync`](modules/ofw-sync.md) checks Bitcoin Core history, reconciles verified forks and
  saves watch-only wallet updates. It warns when pruning cuts a rescan short and scans
  older blocks when they return. Each Core history list must fit in one bounded reply. The wallet
  engine proves a confirmation from a Merkle branch and commits an explicit rescan from an earlier
  checkpoint. [`ofw-storage`](modules/ofw-storage.md) implements `WalletStore` to seal canonical
  snapshots in the desktop wallet folder, checking wallet identity and refusing locked or poisoned
  sessions. The Electrum adapter that uses both, with push notifications, remains open.
- **3, signers.** Phase 3 connects Frostsnap devices over USB and phone signers by QR, with
  keygen, live signer checks and a restore from devices. [`ofw-serial`](modules/ofw-serial.md)
  finds USB serial ports, filters candidates by Frostsnap's USB ids and carries bytes on macOS
  and Linux. The wallet still needs Frostsnap framing and the signer protocol.
  [`ofw-camera`](modules/ofw-camera.md) captures frames on macOS and scans animated UR replies
  with `ofw-qr`. The wallet still needs to connect the scanner to the phone flows. Linux camera
  capture comes later.
- **4, send.** Phase 4 builds, signs and broadcasts transactions, with coin control, PSBTs,
  labels, RBF and CPFP. [`ofw-select`](modules/ofw-select.md) handles manual and automatic coin
  selection, send max and change for Taproot key-path spends. It accounts for signature
  operations in replacement fees. It checks package sizes and enforces the child
  version and size limits for version 3 parents. The demo uses `ofw-select` on
  fixture coins. [`ofw-psbt`](modules/ofw-psbt.md) builds and reviews version 0 PSBTs,
  checks address reuse, reserves fresh change on import and restores draft reservations.
  It verifies wallet signatures and exports files, base64 and animated QR codes.
  Finalized transactions with other inputs need a mempool acceptance test before
  broadcast. The wallet engine still needs to connect both crates to real payments.
  BIP-21 requests now use [the payment script rules](modules/ofw-script-policy.md).
  `check_payable` still needs to refuse Taproot outputs with invalid x-only keys.
  PSBT review, the send screen, broadcast, Nostr signing requests and signer approval
  still need to apply the same rules.
  The OpenFROST signing fields remain in draft.
- **5, remote.** Phase 5 finishes the animated QR codes and wallet-side files for offline
  signers, if phase 3 leaves any of that work. Signatures use PSBTs, and setup and recovery use the
  offline envelope. [`ofw-nostr`](modules/ofw-nostr.md) implements the Draft 0.1 wire format for
  remote wallets. Stage 2a adds relay sessions, history reads, replay timing, creation lookups
  and publication tracking. [Stage 2b](modules/ofw-nostr-net.md) adds verified WSS connections,
  bounded relay workers and a pool that reconnects with jitter. It checks stalled history
  pages with COUNT, keeps creation candidates across retries and recovers from lost batches.
  Storage, keygen, signing, recovery and live Frostsnap interoperability tests remain.
- **6, Linux.** Phase 6 brings the wallet to Linux.
- **7, sign-off.** Phase 7 signs off accessibility with VoiceOver and Orca, and adds dark mode,
  search and CSV export. Windows support comes after phase 7.
- **Storage follow-ups.** `ofw-keyslot` supports design 24's native keychain factor (`0x06`).
  The desktop wallet still needs OS adapters, recovery and erase for native items, and a switch
  from password slots to the native factor. Probe can then distinguish a fallback password again
  (ADR 49). [`ofw-keyslot`](modules/ofw-keyslot.md) enrolls and opens security keys
  (`0x04`) through [`ofw-fido`](modules/ofw-fido.md) and Touch ID (`0x05`) through a
  Secure Enclave adapter. Real devices still need NFC, IOKit USB HID, a signed
  Security.framework adapter and hardware tests.

## Limitations

- **Restored or copied state can reuse a nonce.** The wallet app names `frostsnap_core`'s nonce
  streams and keeps every stream that it cached. A signer started from older or copied state
  answers the app's nonce top-up with nonces that it already used. The app then signs with those
  nonces. The signer can't move to fresh streams alone, because empty slots leave the app with
  stale public nonces, and signatures break. Design 23 closes this limitation once `signer-core`
  and OpenFROST Wallet adopt [Signer Protocol v2](protocol.md#signer-protocol-v2)
  ([decision 51](decisions.md#51-the-signer-names-its-nonce-streams-in-generations)). Closure also
  requires the restored-state and copied-state tests to pass without `#[ignore]`, including their
  offline-envelope tests once phase 8b lands. OpenFROST's Frostsnap fork carries the first stages
  of v2, replacing the upstream wait that
  [frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694) tracks
  ([frostsnap#697](https://github.com/frostsnap/frostsnap/pull/697) closed unmerged). Frostsnap
  devices stay on v1 and keep this limitation. Two ignored tests in
  `crates/signer-core/tests/nonce_safety.rs` still show the problem until `signer-core` and the
  wallet adopt v2 and pass those tests. Never restore or copy a state directory until that
  adoption lands.
- **The desktop signer can't reach the Frostsnap app.**
  [modules/signer-desktop.md](modules/signer-desktop.md) gives the reason.
- **The signer executables run on Unix only.** The state directory fsyncs directories, and the
  development signer uses a pseudo-terminal. OpenFROST plans phone support separately.
- **One erase costs every copy its keychain unlock.** Plain erase deletes the store's keychain
  items. Another copy then opens only with a fallback password, and the app warns first (ADR 49).
- **Create takes only an empty folder.** Any entry in a found folder refuses create, except a
  regular `erase.tmp` from a crashed record write. A failed create that rolls back keeps a found
  folder empty, at `0700` and out of backups. A crashed create can't resume. A crash before the
  record's `rename` leaves no record. A crash between the record's `rename` and its `unlink` leaves
  the record, and the next erase removes the new wallet. After `CreateNotDurable` or a crash after
  the `unlink`, the folder can hold the whole wallet.
- **Storage needs a umask that keeps the owner's bits.** A umask that clears an owner bit of a new
  entry refuses the entry with `RestrictiveUmask`. Create and a password replacement make a
  folder, so they need every owner bit. An add and a state write make only `0600` files, so they
  succeed under `0177`. The app asks for a umask such as `077`.
- **Repair only clears bits of the folder.** `repair_wallet_permissions` clears a wallet folder's
  group, other and special bits. A folder without an owner bit, or a wallet file whose mode
  changed, still fails to open. The user runs `chmod` by hand, and the error names `chmod 700`.
- **Old development state doesn't open.** The state directory format went to version 2 for the
  board check. Make development state from phase 2a again.

## Parked

OpenFROST parked the egui laptop app. Its code stays in the repository and still builds and tests, but
it isn't for real funds. OpenFROST plans no more work on the app. The laptop signer returns as
[OpenFROST Signer OS](#signer-os). The egui library copies secrets that the signer can't wipe.
Phones already have security chips, screens and cameras, and many people already own a phone.

OpenFROST no longer plans the laptop adapter test. OpenFROST dropped phase 8d, upstream Frostsnap
app support, phase 8e, the hands-on test, and phase 8f, Windows for the laptop signer. The offline
envelope (phase 8b) and the shared QR codec (phase 8c) continue for the phones and Signer OS.
[The laptop design](design/laptop-signer.md#phases) records the old scope and its outcome.

### Laptop

- The laptop signer doesn't lock its memory, so the system may swap the device password, keys or
  backup words to disk. macOS encrypts its swap. On Linux, encrypted swap or full-disk encryption
  keeps them off the disk in plain text.
- If the Frostsnap app stops reading for 10 seconds in a session, the signer starts over. It then
  waits for the app's magic bytes, while the app waits for a reply. The connection
  stalls until the app reconnects, after a replug or a restart of the app. The fix is a timeout in
  the app. Meanwhile, the signer never adds a frame to a half-written frame.
- The laptop signer builds and passes its tests on macOS and Linux. OpenFROST dropped Windows
  support.
- The laptop signer doesn't check for a network (decision 15). The user takes the laptop offline,
  and the signer's README gives the steps.
- On Linux, the laptop signer can't keep its state out of backups by itself. Its README asks the
  user to exclude the state directory.

## Fork

The workspace pins OpenFROST's fork of Frostsnap at `ebb5996`. Fixes to `frostsnap_core` and
`frost_backup`, such as secret wipes in memory, go openly into the fork, with review. OpenFROST
plans no upstream changes to Frostsnap.
