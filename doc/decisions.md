# Decisions

Earlier entries record past decisions. Decision 28 replaces the earlier signer and upstream plans.

## 1. Prompts answer through `poll`, not a return value

The protocol says that a `Cancel` from the app must dismiss the prompt, but a blocking prompt
can't see a `Cancel`. Each `SignerUi` method shows a screen and returns. `poll` returns each
answer, and the session keeps reading from the app in the meantime. Frostsnap firmware has the
same shape, because it calls `set_workflow` and then `ui.poll`.

## 2. One sealed log file, rewritten whole

A log of separately sealed records can lose its end between two records. The signer would then
load part of its state and not detect the loss. The signer rewrites one sealed file atomically on
each append. This costs a few KB per write, and any truncated file then fails to open.

## 3. A password check in the header

Argon2id gives 64 bytes of output. Of these, 32 bytes become a root key, and the signer derives the sealing
key from that root key (decision 11). The header keeps the other 32 bytes as a check. With the
check, the signer reports a wrong device password as "wrong password" and a damaged `secret` file
as "damaged". Anyone with the header could already test passwords against the sealed secret, so
the check gives away no extra information.

## 4. The device keypair from the device PRF

Frostsnap firmware derives its keypair from an eFuse HMAC key and a random seed in its header.
This signer replaces both eFuse keys with one random `DeviceSecret`, and derives the keypair as
`prf_domain("openfrost-device-keypair", [])`. Each erase creates a new secret and so a new device
id.

## 5. Fresh nonce streams wait for upstream (frostsnap#694)

The design required a fresh nonce stream at every start. `frostsnap_core` gives a signer no way to
start a fresh stream, because the app names the streams and never drops a cached stream. Instead of
a protocol change, 2a keeps nonce slots on disk like the firmware. It documents the rollback risk
and pins the risk with ignored tests.

## 6. Dependencies optimised in dev builds

Frostsnap's workspace builds its whole dev profile at `opt-level = "s"`. This workspace uses that
level for dependencies only. Without optimisation, keygen's fingerprint grinding and Argon2id at
64 MiB make the tests take minutes.

## 7. The development signer's smoke test opens the pty as a file

`serialport` can't open a pseudo-terminal on macOS. The smoke test keeps the pty, the session and
the app's `UsbSerialManager` real. On the app's side, the test opens the pty's path as a plain
file.

## 8. One signer per state directory

Two processes on one state directory would each cache the nonce slots and sign from the same
nonces. `StateDir` holds an exclusive `flock` on the directory itself from the directory's
creation. It keeps the lock while anything can write to the directory, and it refuses a second
opener. Before 2b, `StateDir` locked the `header` file. A lock on a file can't protect a
directory whose file is missing.

## 9. Nonces a slice at a time

Like the firmware, the signer makes a few nonces per `poll`, between messages. A large request
then can't stop the session from hearing the app, and a `Cancel` drops the work.

## 10. A Nostr request shows the hash that is signed

`frostsnap_core` signs a Nostr event's `hash_bytes`. The hash comes from private fields, so the
signer can't check the content against the hash. The signer refuses a request whose `id` isn't
that hash. The signer shows the id and labels the content as the app's description.

## 11. State bound to the board, with its own check

On a board with a serial number, the sealing key can mix in that serial (`Binding`). A state
directory copied onto another board then won't open. The header keeps a board check beside the
password check. The signer then reports that case as "this state directory belongs to another
board", and not as a wrong password or a damaged file.

A serial number isn't secret. The binding stops a directory that someone moved or cloned by
mistake, but it doesn't stop someone who controls the other board's kernel. The header format
went to version 2, so make development state from 2a again.

## 12. Retired

This decision covered a signer that OpenFROST removed.

## 13. Retired

This decision covered a signer that OpenFROST removed.

## 14. Retired

This decision covered a signer that OpenFROST removed.

## 15. The network is the user's call

Users judge their own threat and disable network access themselves, so the laptop signer runs
with or without a network connection. The signer's README explains how to disconnect a laptop from
the network.

## 16. A frame that doesn't get through starts the session over

A link returns `TimedOut` when it can't deliver a whole frame, for example after a hang-up or with
no host. On the laptop's cable, a host that stops reading for 10 seconds also causes `TimedOut`.
The session then waits again for the app's magic bytes and sends nothing meanwhile. The session
takes the same step when an incoming frame loses its framing. A session that continued would write
the next frame onto the end of half a frame.

## 17. Retired

This decision covered a signer that OpenFROST removed.

## 18. The laptop signer runs its session on a thread of its own

The design had the egui loop step the session every frame. A hidden window gets no frames, and a
session that stops reading lets the app's unread writes accumulate. The unlock (Argon2id) and the
fsyncs would also stall the window. The session therefore runs on its own thread. The window and
the session share only the screen (`Prompts`), the signer's status and the cable's socket.

## 19. An answer names its screen, and a prompt arms after 0.6 s

Each answer from the window names its prompt number *n*. The answer counts only while *n* is on
screen and unanswered, and only when *n* takes that kind of answer. A click on one prompt can't
answer the next prompt, even when the session replaces the prompt in the same frame. Buttons stay
disabled for 0.6 s after a prompt first shows, so the window drops a click or key meant for the
earlier screen. A button that the user reached with Tab still takes Enter or Space, because
keyboard users rely on those keys. The window drops focus whenever a new prompt appears.

## 20. The cable sends the reset signal on every port change

A USB signer that restarts disappears from the bus, and the app reconnects. A serial adapter stays
on the bus. After a lock, a crash or a change of port, the app would then wait on the old session
forever.

The protocol's reset signal (`0x03`, "about to restart") makes the app drop the port and start
again with its magic bytes. The cable sends the reset signal whenever it acquires or releases a
port. With no port, or with a port that fails, the cable can't deliver a frame and returns
`TimedOut`. The session then restarts as decision 16 describes.

## 21. The laptop's port is remembered beside the state directory

The port lives in `<state dir>.port`, outside the state directory, because the port names no
secret and the signer seals everything inside a state directory. The file survives an erase, so
the signer that replaces an erased signer uses the same cable without asking.

## 22. Time Machine exclusion by extended attribute

`tmutil addexclusion` can wait 10 s for the backup daemon. The signer writes the same sticky
extended attribute itself (`com.apple.metadata:com_apple_backup_excludeItem`). `tmutil isexcluded`
and Time Machine both honour that attribute.

## 23. The laptop window uses glow, has no clipboard, and marks hidden characters with a lozenge

The glow backend (OpenGL) runs on old laptops and needs less than wgpu. The laptop signer disables
eframe's clipboard feature, so nothing on screen reaches the system clipboard. The default egui
fonts have no glyph for U+FFFD. App text therefore shows hidden and control characters as `◊`,
which has a glyph in every font family. Inert text keeps only one combining mark per character,
because egui draws a pile of marks far outside the text's box. The pile then covers the lines
around the text.

## 24. OpenFROST hosts the open Nostr coordination spec

Separated signers coordinate through their wallet apps, and the wallet apps carry messages over
Nostr relays. OpenFROST hosts the open spec for that link, the
[Nostr Coordination Protocol](protocol/nostr-coordination.md), as a draft standard for many
manufacturers. The spec stays wire-compatible with Frostsnap's implementation. A Frostsnap app at
one site and another manufacturer's wallet app at another site can then share one wallet.
Frostsnap designed the protocol, and Frostsnap's code uses the MIT license like OpenFROST's code.
Signers don't change, because each signer still talks to its own wallet app over USB, and only
the wallet app speaks Nostr.

**History.** The decision first read "Remote signing uses frostsnap's Nostr coordination
protocol". OpenFROST adopted frostsnap's protocol and didn't write a new one, because a second
wallet app can implement the protocol from its spec. The spec in frostsnap#715 documents the wire
format, and the test vectors in frostsnap#707 pin the format. FROSTR's Bifrost protocol was the
other candidate. Bifrost splits keys with a trusted dealer, reuses nonces on a retry, and is still
alpha software.

OpenFROST would adopt the protocol only after frostsnap's Nostr hardening landed upstream. That
hardening included a wire change that lets joiners authenticate the host. The hardening is now in
frostsnap#719, with host-bound lobby links and pinned wallet links. OpenFROST then changed the
decision to give wallet apps from other manufacturers a written, versioned spec of their own.
Frostsnap's implementation is the target for compatibility. Draft 0.1 of the spec matches
frostsnap#719, as the spec's compatibility section explains.

## 25. The wallet has no third-party code beyond three named exceptions

A wallet's code shows the user every receive address and builds every transaction that the user
signs. Malicious code in any one dependency could show a wrong address or leak the wallet's
history. A dependency's build script or proc macro carries the same risk. A normal Rust wallet
stack with egui, BDK, an Electrum client and a Core RPC client comes to about 250 crates.

OpenFROST Wallet therefore allows only three exceptions.

1. Widely used crypto libraries stay (decision 27).
2. The OS's own TLS comes through handwritten FFI.
3. OpenFROST pins Frostsnap's protocol core, `frostsnap_core` and `frostsnap_comms`, to a release.

The allowed set is the transitive closure of those three exceptions. OpenFROST must vendor each
crate in the set at an exact version and review the crate with cargo-vet.
`wallet/allowed-crates.txt` must list each crate with its source and a reason. The wallet's checks
fail when `wallet/Cargo.lock` holds any of these crates.

- a crate that `wallet/allowed-crates.txt` doesn't list
- a listed crate from another source
- a crate from a path outside the workspace, except the patched `hpke` that decision 27's
  amendment describes

OpenFROST writes everything else in this repository, including JSON, HTTP, WebSocket, the chain
clients and the GUI toolkit. Each of these parts has limits on its input and a fuzz target. The
cost is months of work, plus bugs that mature libraries already fixed. The parsers therefore stay
small. Test tools such as cargo-fuzz live in a separate workspace and never link into the app.

## 26. The wallet draws its own interface on the OS's window APIs

Each Rust GUI toolkit, such as egui, iced or Slint, brings dozens of crates. None of these toolkits
falls under the three exceptions of decision 25. The wallet therefore draws its interface itself.
Windows and events come through handwritten FFI.

- On macOS, the wallet reaches AppKit through the Objective-C runtime.
- On Linux, the wallet reaches X11 through Xlib.
- Win32 support comes later.

A CPU rasterizer draws into a pixel buffer, and the OS copies the buffer to the window. A TrueType
rasterizer from this repository draws one bundled OFL font. No GPU is in the way, so every screen
renders headlessly in tests. Each test compares the screen with a reviewed PNG.

Accessibility comes through the OS, with NSAccessibility on macOS and then AT-SPI on Linux. The
laptop signer gets its accessibility tree from egui's AccessKit. The wallet's toolkit must build
its own tree, and the tree must land before 1.0.

The toolkit is the wallet's largest part. IME and complex scripts start small, and Latin and the
common European scripts come first.

## 27. Never our own crypto

Small mistakes in crypto code lose funds. A widely used library gets far more review than new code
here could get. The wallet never implements a hash, cipher, MAC, KDF or curve arithmetic.

The wallet uses libsecp256k1 and the FROST crates that Frostsnap uses (`secp256k1-sys`,
`secp256kfun`, `schnorr_fun`, `sigma_fun` and `vrf_fun`). The wallet also uses anything already in
their closure, such as `sha2` and ChaCha20-Poly1305. For a primitive outside the closure, the
wallet takes RustCrypto's standalone crate by name, with default features off.

- `argon2` with `blake2` derives the password key.
- `hmac` and `hkdf` serve Nostr's NIP-44.
- `sha1` serves the WebSocket handshake.

OpenFROST vendors and audits each of these crates like the rest of the allowed set. TLS comes from
the OS for the same reason. Randomness comes from the OS through `getentropy`, and the wallet never
seeds a PRNG for a security use. Each new primitive widens the allowed set through a reviewed
change to `wallet/allowed-crates.txt`.

### Amendment: `hpke` for keyslots

`ofw-keyslot` seals the master key to each keyslot with HPKE (RFC 9180). The phone signer will use
the same crate. RustCrypto has no HPKE crate, and an HPKE built here from `hkdf`, `p256` and
`chacha20poly1305` would be crypto of our own. So the wallet takes the `hpke` crate by name, and
this amendment names it because it isn't a RustCrypto crate.

- **Source.** The crate is `hpke` 0.13.0 from crates.io, published from
  `github.com/rozbb/rust-hpke`, at the exact version in `wallet/allowed-crates.txt`.
- **Use.** Keyslots use one suite, DHKEM(P-256, HKDF-SHA256) with HKDF-SHA256 and
  ChaCha20-Poly1305, in the auth and auth-PSK modes. `ofw-keyslot` turns off the crate's default
  features and turns on only its `p256` feature.
- **Closure.** `hpke` builds on RustCrypto's `p256`, `hkdf`, `hmac`, `sha2`, `chacha20poly1305`
  and `aes-gcm`. It always builds `aes-gcm`, which keyslot code never calls. Every random value a
  keyslot uses comes from the caller's entropy path, and `hpke` gets its ephemeral key from bytes
  that path drew.
- **Patch.** The published manifest turns on the default features of `aead`, `aes-gcm` and
  `chacha20poly1305`. The defaults of `aes-gcm` and `chacha20poly1305` link `getrandom`, an OS
  generator, through `rand_core` 0.6. The phone signer will take every random byte from one
  entropy path, and its build may link no other generator. Every workspace that links
  `ofw-keyslot` therefore builds `hpke` from `wallet/patches/hpke-0.13.0` through
  `[patch.crates-io]`. The copy has the same version and changes only `Cargo.toml`. It turns off
  those default features and turns on only `aes-gcm`'s `aes` feature, which `hpke`'s AES-GCM
  suites need. A change to rust-hpke upstream can remove the
  patch. The whole diff against the published `Cargo.toml` follows.

  ```diff
  @@ -71,12 +71,16 @@
   
   [dependencies.aead]
   version = "0.5"
  +default-features = false
   
   [dependencies.aes-gcm]
   version = "0.10"
  +features = ["aes"]
  +default-features = false
   
   [dependencies.chacha20poly1305]
   version = "0.10"
  +default-features = false
   
   [dependencies.digest]
   version = "0.10"
  ```

- **Patch checks.** This patch is the one exception to decision 25's rule against a crate from a
  path outside the workspace. `wallet/check.sh` accepts a crate from a path only at
  `wallet/patches/<name>-<version>`, and only when `allowed-crates.txt` names that folder as its
  source. Every workspace member's name starts with `ofw-`, so no member can take the patch's
  package name. Cargo checks no checksum for a crate from a path, so `check.sh` checks the copy. Every
  file but `Cargo.toml` must match the published `.cargo-checksum.json`, whose `package` hash
  `f65d16b6…` is the crates.io checksum of `hpke` 0.13.0. The copy may hold no other file, apart
  from `SHA256SUMS`, which pins every file, `Cargo.toml` included. A change to the source
  therefore changes the published hashes too. `check.sh` also fails when cargo-vet's report
  doesn't vet the copy, which happens without the policy below. `wallet/README.md` ("Patches")
  lists the other rules, such as no manifest path outside the copy.
- **Audit.** `wallet/supply-chain/` records `hpke` as an exemption until a maintainer reviews the
  crate and records the review. Its `audit-as-crates-io` policy makes cargo-vet treat the patched
  copy as the published crate, and the policy's notes hold the diff. The allocation audit in
  `doc/modules/ofw-keyslot.md` lists each copy of a secret that `hpke` makes and leaves unwiped.
- **Tests.** The keyslot tests run the HPKE test-vector set's entries for this suite in both
  modes, and vectors from an independent script.

## 28. Phones become the reference signers

This entry records the initial phone plan. Decisions [29](#29-offline-signers-sign-psbt-style)
and [30](#30-the-laptop-signer-returns-as-a-signer-os) revise the signing exchange and return the
laptop as Signer OS. QR stays the initial phone transport. OpenFROST plans opt-in NFC from Android
signers for the later mobile wallet.

On 2026-12-05, OpenFROST chose Android and iPhone apps as its reference signers. Both apps share
the Rust `signer-core` and talk to OpenFROST Wallet only through animated QR codes. Android
protects the share with StrongBox or TrustZone, and iPhone protects the share with the Secure
Enclave. The apps show Strong for dedicated security hardware, including StrongBox and iPhone, and
Standard for TrustZone only. OpenFROST recommends a Pixel with GrapheneOS as the maximum-security
setup. OpenFROST plans a setup program that installs GrapheneOS and the app on supported Pixels.

The laptop signer's GUI library copies secrets that it can't wipe. Phones already have security
chips, screens and cameras, and many people already own a phone. OpenFROST parked the laptop
signer. The signer's code stays in the repository and still builds and runs its tests. OpenFROST
plans no more work on the laptop signer, and the laptop signer isn't for real funds.

Phase 8b's offline envelope stays the protocol between the wallet and phone signers. Phase 8c's QR
codec moves into a shared crate for the phones. OpenFROST dropped three phases.

- Phase 8d, upstream Frostsnap app support
- Phase 8e, the hands-on signer test
- Phase 8f, Windows for the laptop signer

OpenFROST no longer plans upstream Frostsnap changes. Fixes to `frostsnap_core` and `frost_backup`,
including fixes that wipe secrets from memory, go openly into the fork that OpenFROST already pins.
This decision doesn't change Signer Protocol v1 or the Nostr spec.

Wallet phase 3 adds Frostsnap devices over USB and phone signers by QR, with keygen and the
Signers view. Phase 5 completes any animated QR and wallet-side file work for phone exchanges that
phase 3 leaves unfinished. Phase 5 also adds remote wallets over Nostr. Phones still exchange only
QR codes. Phase 6 adds Linux.

Any component that touches key material must have a reviewed Secrets in memory section in its
design before code. [The phone design](design/phone-signer.md) records the planned memory,
hardware and platform boundaries. The chip protects storage, but signing unseals the share into
Rust memory. Assurance levels must not hide that limitation.

## 29. Offline signers sign PSBT style

Offline signers will receive a PSBT and return the same PSBT with a signature share in one round
trip, like Coldcard with Sparrow. PSBT is a standard container that existing PSBT readers can
inspect. FROST signing still needs support for the OpenFROST fields. The signer pre-commits its
nonces in nonce streams, so signing needs no separate nonce exchange. The core refuses used nonce
indices and saves nonce state before a signature share leaves.

Animated QR uses UR `psbt`, and readers also accept the deprecated `crypto-psbt` that the
Frostsnap app writes (amended 2026-12-18 by FROST PSBT Draft 0.3). Files use `.psbt`. The FROST fields follow the shape of
BIP 373's MuSig2 fields. They use proprietary type `0xFC` with the `openfrost` prefix while no
FROST PSBT standard exists. The planned open spec, `doc/protocol/frost-psbt.md`, will include
vectors. The spec will give other manufacturers a path to a shared FROST PSBT standard. Signers
refuse, and never ignore, unknown PSBT fields.

Before confirmation, the signer shows the decoded transaction that the core checked, including
amounts, addresses, change and the fee. Pairing, keygen, backups, restore and nonce top-ups stay in
the offline envelope. This decision doesn't change Signer Protocol v1 or the Nostr spec.
[The signing exchange](design/phone-signer.md#signing-exchange) records the plan and the remaining
nonce rollback limitation.

## 30. The laptop signer returns as a signer OS

OpenFROST Signer OS will boot old PC laptops from a USB stick and turn them into dedicated
signers. Its small reproducible Linux image has no network drivers. The image leaves out drivers
for Wi-Fi, Bluetooth, Ethernet and USB networking. The image boots directly into `ofw-ui` on
DRM/KMS, with no window system. A dedicated image keeps a general-purpose desktop OS and its GUI
libraries away from secrets.

A TPM 2.0 seals the share to the measured boot of the exact image through PCRs. The TPM also seals
the share to a PIN with TPM lockout. Standard assurance applies on a laptop without a TPM.

Sealed state stays on the USB stick. Signer OS doesn't touch the internal disk unless the user
chooses to install Signer OS on that disk. Signing uses PSBTs by webcam QR or files. A writer app
verifies and writes the signed image.

Signer OS doesn't support Apple Silicon Macs, because Linux can't reach their Secure Enclave. The
user may need to disable Secure Boot or to enroll the OpenFROST key. On a laptop with a TPM,
measured-boot sealing protects the share in both cases. The egui app stays parked as a historical
implementation. [The roadmap](roadmap.md#signer-os) places Signer OS after phone signers,
PSBT-style signing and GrapheneOS setup, and before the mobile wallet.

## 31. Warn against two Standard signers in one wallet

Android signers have two assurance levels. Strong means that StrongBox, a separate security chip,
holds the keys. Standard means that only TrustZone, the trusted execution environment, holds the
keys. Most Android phones without StrongBox are Standard. A skilled attacker with a lab has a
realistic chance against TrustZone. Attackers exploited TEE software bugs on real phones.

OpenFROST can't stop a user from putting two Standard phones in one wallet, so OpenFROST warns the
user instead. At setup on a Standard phone, the signer shows a plain warning that the user must
acknowledge. The phone has no separate security chip, and a wallet should never hold two phones of
that kind.

The signer shows its level on its home screen and in its pairing reply. OpenFROST Wallet shows
every signer's level. At keygen, the wallet warns when two or more signers are Standard, and the
user must confirm to continue. The docs recommend Strong phones, with at most one Standard phone in
each wallet.

## 47. The toolkit places every widget and routes input by publisher

The `ofw-ui` toolkit used to match a node to a widget by the widget's live id and its focus stops.
A widget id that named another widget's node took that node's focus, keys, actions and place in a
modal. A container that called a child's `build_a11y` itself published the child's nodes as its
own. Nine review rounds found trees that broke that match, so the guess went.

The toolkit now builds every widget's nodes itself. A container places a child with
`A11yBuilder::build_child`, and the toolkit places every child the container left out. A child
built twice, or a widget placed from outside `children()`, locks the window. So does a widget that
publishes a modal node and leaves a child to the toolkit, which would place that child inside the
modal. Each widget therefore publishes only its own nodes, and the builder knows the publisher of
every node.

A container that calls a child's `build_a11y` itself builds that child twice, and the duplicate
ids lock the window. That lock catches a child listed in `children()` that keeps its ids between
builds. It misses a child left out of `children()`, which the toolkit never builds again, and a
child that takes fresh ids each build. The nodes of such a call count as the container's own. Input
for them goes to the container and never to the child, and the container is secure when they are.
The miss therefore fails safe. Closing it would need every add call to name its widget.

Each publish keeps a record of each widget: its own nodes and its anchor, the node it was placed
under. Every site that maps a node to a widget, or a widget to a node, reads those records. Keys for
a focused node go to the widget that declares the node as a focus stop. Targeted events and focus
checks follow the same owner. Actions go to the node's publisher. A pointer capture belongs to the
widget that took it. A focus stop must name a node that its widget, or a widget below it,
published. A stop on any other node locks the window.

A widget's place against an open modal follows the same records. Its region is that of the nodes
it published. A widget without nodes takes the region of its anchor. A widget with nodes both
inside and outside the modal routes pointer events but takes no keys. A widget is secure when it
published a secure or sealed node, or has a sealed anchor. A widget that declares a stop on a
secure or sealed node is also secure. A widget in the tree whose build never completed also counts
as secure, so a caught build panic hides no secret. A caught `build_child` panic also rolls back
every node, publication and record emitted inside the unwound child subtree.

An id that retires without a key gets a toolkit key for it, so it follows the rule of keys. An id
retired twice keeps one live id, and every earlier id resolves there.

The cancel of a discarded composition is the one input that passes a modal and the lock. A field
must not keep stale marked text. The cancel carries no text, so it hands its owner nothing to
keep. Its effects still pass the clipboard guard. Collided node ids clear ownership under the lock,
and `cancel_composition` resolves the pre-lock owner by slot path, concrete type and widget id.

Every `Widget` implements `std::any::Any`. The toolkit identifies a widget instance by its address,
concrete `TypeId` and raw id. `build_child`, `dispatch_child` and `paint_child` match child slots
with all three fields, so an offset-zero field never matches its wrapper. Every `EventCx` effect
and focus/capture query takes `caller: &dyn Widget` and checks `EventCx::runs_for(caller)`. A
container that calls a child's `event` directly never enters that child, so those effects and
queries fail closed. `Table::handle_event` checks `runs_for(self)` on entry so direct calls leave
table state and callbacks unchanged. `EventCx` unwind guards restore the entered stack and origin
on panic. `PaintCx` unwind guards restore the painting stack, origin and canvas clips, and block
extra clip pops.

Widget ids stay. They name widgets for the id map, menu openers and the emitter chain of the
clipboard guard. They never decide who owns a node. Two widgets whose ids resolve to one live id
lock the window. That check walks the whole tree through `children()`, built or not, so a widget
below a caught build panic still counts. The same whole-tree walk locks the window if any unplaced
widget declares a focus stop on a published node. A menu opener names the widget that opened the
menu rather than a published node. Event-time and queued menus drop when the opening widget never
completed its build. `App::deliver_to_opener` finds that widget among the build's records, so a
context menu command reaches the opening widget alone. The threat model is an honest widget with a
bug. A widget that answers its accessors differently within one frame stays out of scope.

## 48. Bundle Inter in place of IBM Plex Sans

On 2026-12-05, OpenFROST switched its bundled font from IBM Plex Sans to Inter 4.1. The project's
maintainer chose an open font in the style of SF, Apple's system font, for OpenFROST's wallet and
planned signers. Apple's license allows SF only as the system font on Apple platforms and forbids
bundling SF. Inter follows SF's style, and its SIL Open Font License 1.1 lets the MIT-licensed
wallet and signers bundle Inter. This switch also replaced an earlier phone-signer plan to read
SF outlines from Core Text.

OpenFROST uses Inter in two weights, Regular and SemiBold, for the desktop wallet, the planned
Android signer's screens and the planned Mac signer's interface. That scope includes Rust's secret
and confirmation views on the planned phone, tablet and Mac signers. Native SwiftUI controls on
iPhone and iPad keep Apple's system font through Apple's own APIs, so no OpenFROST code draws SF.
The parked laptop signer keeps its own fonts. The Frostsnap app uses Noto Sans, so
OpenFROST and the Frostsnap app keep separate typefaces.

`wallet/assets/fonts/` holds `Inter-Regular.ttf`, `Inter-SemiBold.ttf` and `OFL.txt`. The two
static TrueType faces come unchanged from `extras/ttf/` in the `rsms/inter` GitHub release `v4.1`.
Inter's SIL Open Font License 1.1 names no Reserved Font Name. `OFL.txt` copies Inter's
`LICENSE.txt` byte for byte, and each release ships `OFL.txt` with the app. [The `ofw-font`
module doc](modules/ofw-font.md#font) records the SHA-256 digests of the archive, both font files
and `OFL.txt`.

Inter covers Latin-1 and Latin Extended-A except the soft hyphen (U+00AD) and the deprecated U+0149.
Inter also includes the bitcoin sign (U+20BF), the lozenge (U+25CA) and the ellipsis (U+2026).
`display_safe` replaces U+00AD and U+0149 with `◊`, and the wallet's own strings avoid those
characters. Inter carries no `kern` table, and its GPOS `kern` features name three pair-kerning
lookups. `ofw-font` reads those three lookups and draws no contextual alternates. `display_safe`
replaces unsafe combining marks with `◊`, and `ofw-font` centres each mapped zero-advance mark with
ink over a preceding base glyph. The `ofw-font` outline, metrics and GPOS tests now audit the
bundled Inter faces.

## 49. Storage erase, ownership and recovery rules

Dan answered eleven questions about desktop wallet storage on 2026-12-14, and he accepted every
recommendation. [modules/ofw-storage-protocol.md](modules/ofw-storage-protocol.md) states the
resulting rules step by step.

Review rounds 5 to 7 then found 14, 14 and 9 Important issues, so the fix loop didn't converge.
Most issues concerned the folder registry, create on a found folder and mode repairs. On
2026-12-14 Dan accepted the smaller rules of decision section 10, option 1. Erase
became plain, create takes only an absent or empty folder, create refuses a narrowing umask, and
storage no longer repairs owner bits. Each smaller rule removes a class of findings with its code.

A desktop open reads the keyring under the lock. It skips the shared startup cleanup.
A missing keyring beside generation folders or `keyring.tmp` can mean an incomplete restore.
Probe and open report `NeedsRecovery` and preserve those entries. Only a recorded rollback or
erase may wipe such a folder. Ordinary open also preserves other generations when a slot opens.
A valid slot alone says nothing about whether the matching state survived.

Create takes only an absent or empty folder. A regular `erase.tmp` from a crashed record write
passes too. Create checks the entries, fixes the mode and sets the Time Machine exclusion. It then
writes the erase record and deletes it last. Before rename, a crash can leave `erase.tmp`.
Until the directory sync after rename, power loss can leave either name. No enrollment starts
until that sync succeeds. Once create publishes the record, failures attempt rollback under it.
If both the record write and follow-up read fail, create leaves the folder for probe and returns
`ErasePending`. Cleanup attempts to remove a newly made directory. A failed removal can leave
the directory behind. Create hands out the wallet only after the record's removal is durable.
Otherwise a power loss could bring the record
back over a wallet that the user had filled. A failed sync after the removal returns
`CreateNotDurable` and writes nothing more. The folder then holds the record or the whole wallet,
and the probe tells the two apart. An earlier fix wrote the record back, and each failure order of
that extra I/O left another state. The earlier rules adopted a found folder's leftovers and restored
its mode. Those rules caused most findings about found folders, and five `CreatedIncomplete`
outcomes that the app had to tell apart. A failed create that rolls back now keeps a found folder
empty, at `0700` and, once the exclusion succeeded, out of backups. Of the reported failures, only
`CreateNotDurable` leaves the whole wallet.

The protocol assumes atomic renames. Writes can tear before a file sync. Directory syncs
persist entries, modes and extended attributes. Changes to different objects need ordering
barriers. A failed sync leaves persistence unknown. Create verifies the live
secret on promotion and again just before removing the record. These reads establish visibility.
Power-loss safety still depends on the backend persisting writes and deletions on return.
The macOS adapter cannot verify that assumption. Under these rules, the keyring
wipe zeroes and syncs its four-byte magic before overwriting the rest. Under an erase record,
a torn wipe must have at least one zero and each other byte must match its position in `OFKR`.
An intact magic still requires a parseable keyring. `adopt_state` always syncs the descriptor that
supplied the active `state` file and then the active state directory so opening a restored folder
or reopening after a poisoned live write makes both the state bytes and the renamed entry durable
before handing out the wallet.
`repair_wallet_permissions` syncs the wallet directory after `fchmod`. The crash harness
checks the device and inode of each synced descriptor against expected paths. It derives the
baseline wipe targets from the starting fixture. It checks the trace through each fault and
checks later syncs against the operations that ran during cleanup. The sweeps include ordinary
open, repair and live writes.

Create, slot changes and state writes refuse a umask that clears an owner bit of a new entry,
with `RestrictiveUmask`. An owner guard's error, such as `BelowFloor`, wins over that report. New
folders and files get their exact modes from `mkdir` and `open`, and storage never adds an owner
bit. The earlier
mode fixes ran after each new entry, so a crash before a fix left an entry that the next call
couldn't read. Two crash sweeps under a restrictive umask tested those fixes, and both sweeps
are gone.

Erase deletes the store's `pwslot` items once a live item opens the keyring at or
above the floor. The macOS delete query requests every exact match across the search list.
Erase syncs the descriptor that supplied the `keyring` bytes before it writes or syncs its record.
A resumed erase does this for a half-wiped keyring too. Without that barrier, a power loss on a
copied or restored folder could persist a torn keyring. It could be a damaged body under an intact
`OFKR` magic, or fewer than four bytes of a half-wiped file. If it no longer parses, it blocks every
retry. If it still parses, erase finishes but leaves the store's keychain items. A fresh erase then writes the record and syncs the directory after publishing it. Until then,
power loss can leave a locked wallet without a record. A resumed erase instead syncs the validated
record file and then the directory, because a copied record can still have unsynced bytes. All of
these syncs come before ownership proof, keychain deletions and file wipes.
Erase and rollback check each deletion by name
before the final file wipe. They retain the record if a match remains or the check fails. Erase
deletes only its own folder's staging item.
Erase and rollback sync the folder after wiping wallet entries. The last sync after record
removal is best effort. Power loss can restore the record in an otherwise empty folder.

Every copy shares the store's items. Erasing one copy can cost every other copy its keychain
unlock. A copy without a fallback password can become inaccessible. The app shows
`WalletProbe::erase_warning` before asking for consent. Every pending record gets the warning.
A snapshot taken after promotion can revoke the original wallet's only credential on resume.

Current readers never promote a leftover staging item. Create verifies the live item under
the record and probe ignores staging. An older reader that promotes staging can recreate
a deleted live item from the original folder. Revocation depends on all readers following
the current rule. The earlier folder registry had two races and lost track of moved folders.

Erase keeps `floor.<store>`, so a restored archive of an erased store can't open below its last
generation. A rolled-back create keeps its floor item too, and the item holds no secret. Each
floor raise reads the floor back and raises the floor again while the stored value is
lower. Another copy can change the floor during an open or a change, so both read the floor once
more at the end. A higher floor refuses the stale copy and locks a changed session. A missing floor
on open needs the user's consent again.

Open, probe and erase refuse a wallet folder whose permission and special bits aren't exactly
`0700`, with `PermissionsChanged`. The error names the user's fix, `chmod 700`. Storage never
adds an owner bit. After the user's consent, `repair_wallet_permissions` clears only group, other
and special bits, through the locked descriptor. It only takes bits away, so it needs no proof of
a wallet. The earlier repair also added owner bits, so it needed `O_SEARCH`, a proof of a wallet
and a way to put the old mode back. Those parts caused most findings about modes.

Desktop storage re-keys only on an explicit change, such as a password replacement. The automatic
monthly re-key stays on the phone.

Probe checks each item by name and reads no secret. It reports the fallback password as unknown
unless every password slot has its keychain item. `ofw-keyslot` now supports a native keychain
factor. Probe can distinguish the two kinds once the wallet switches to that factor. Every
listing of a keychain service returns at most 4,096 accounts. Above that cap, open's sweep
reports the failure, and erase stops with its record kept.

Storage names each random draw in a registry, `StorageDraw`, like the registry in `ofw-keyslot`.
Tests trace the draws, so a new draw can't appear without a name.

Design 24 still describes the older keychain schema. A proposed amendment brings design 24's names,
cleanup and erase rules to this schema. Dan reviews the amendment and commits the amendment in the
studio repository, because the phone-signer machine shares that design.

A moved folder can leave a staging item at the old path. It still contains a slot password.
Treat it as a secret even though current readers ignore it during unlock.

## 50. Focus moves by one ordered rule set

`App` in `ofw-ui` owns keyboard focus and resolves every focus change through one ordered rule set
once per publish. Focus runs after layout, overlay settlement, snapshot build, secure sealing, modal
isolation, fallback headings and focus-order collection. `doc/design/focus.md` records the focus
rules and build steps. The full-label reveal view gets its own design later, building on the paged
sanitized-name inspector already in `ofw-app`.

The chrome review of PR #56 found eight focus defects across separate code paths. Closing a
no-opener overlay queued `Some(None)` as a primary request, suppressing new dialogs and defocusing
open modals. A covered dialog burned `needs_initial_focus` while hidden and snapped the active
upper dialog's wheel scroll. Pre-layout popup settlement missed a `MenuLayer` revealed during
layout, and one held opener slot resurrected an older stop across an A, B, A switch. Losing a
dialog's focused stop left the modal unfocused, and `Tab` left scrolled composite items out of view.

The ordered rule set assigns each intent a distinct kind and strict priority order. A window lock
clears focus, drops locked-build intents, keeps `prev_modals` and `needs_initial_focus`, and clears
`prev_modal`. Explicit requests from `App::set_focus`, `A11yAction::Focus`,
`EventCx::request_focus`, queued `Tab` traversal and authorized `Widget::take_focus_request` calls
run before overlay rules. Overlays track live node id and opening generation, anchor close restores
to the last published opening and verify widget ownership for plain popup restores. Only a
participating active modal (`DialogSheet` or `MenuLayer`) runs automatic initial focus or
continuity recovery. Custom `States::MODAL` hosts keep universal modal isolation without automatic
child focus. `MenuLayer` replays a FIFO transition log before drains, before layout and after
layout. Composite focus entry reveals active items and rebuilds geometry before dialog and pane
reveal, while live pointer capture defers reveal until release.

This decision replaces `apply_focus_pair`, dispatch-time `Tab` mutation in `app_keyboard.rs` and
unconditional `DialogSheet::resolve_initial_focus`. It also replaces `MenuLayer::layout` initial
focus, the single-slot `Held` field in `LayerState` and silent focus loss inside open modals during
`FocusManager::reconcile`.

## 51. The signer names its nonce streams in generations

The signer chooses its own nonce streams in random generations. The wallet never creates a stream id
or asks a v2 signer to open a wallet-chosen stream. At every start, restore and import, the signer
draws an independent random 16-byte `GenerationId`. `NONCE_SLOTS` in `signer-core` drops from 8 to
4. For each of its four slots, the signer draws a random 16-byte stream id and 32 bytes of seed material. No id or
seed comes from another value, the device secret alone or disk state. The signer starts each new
stream at index `0`, wipes old seeds and saved shares and drops queued nonce jobs. It commits the
new state in one atomic write before answering any nonce or signing request. Until that commit
succeeds, the signer shows "This signer can't save its state." For a restore, the restored share and
the new generation go in that same atomic commit. Each seal draws a fresh random AEAD nonce. A
running process keeps its live generation across unlocks only when one file read passes both
checks. Those exact bytes must match the retained SHA-256 hash and decrypt to the retained live
`GenerationId`.

Each FROST signature share uses a one-time secret binonce `(d, e)`, and reusing a binonce can
reveal the signer's share. Two shares on one binonce leave three unknowns, and a third share
solves for the share, so every binonce must be used at most once. Under Signer Protocol v1, the
wallet names stream ids through `OpenNonceStreams` and keeps every cached stream across
connections. The signer opens or evicts slots to match the wallet's list. A signer started from
restored or rolled-back state holds older slot indexes than the wallet. On a top-up, that signer
produces used nonces from its older index. The wallet then moves its stream view back over those
used indexes ([frostsnap#694](https://github.com/frostsnap/frostsnap/issues/694)). Two signers
started from copied state hold the same slots and sign different sessions at the same index.
Emptying slots alone breaks signing, because a v1 wallet keeps stale public nonces for the same
stream ids.

Opening a fresh generation at every start also defeats silent rollback without trusting the
wallet. Without a hardware counter, an older state partition put back whole looks clean to
software checks. On a phone, per-session security-chip entropy gives each start fresh randomness
even after a rollback. The laptop signer has no separate hardware entropy source for generation
opening and relies on OS randomness. Its docs therefore forbid running a signer in a snapshotted
or cloned virtual machine.

A v2 signer commits updated nonce state to disk before any byte of a signature share leaves the
signer. On any commit failure, the signer wipes the shares and releases nothing. It refuses
`OpenNonceStreams`. On every signing
request, both before prompting and again when the user confirms, the signer checks four
unconditional refusal rules in order. First, it refuses any generation or stream outside the live
generation. Second, it refuses any request that breaks signing bounds, including 0 or over 90
sign items. Third, if a live slot holds the request's `session_id`, it refuses another stream or
a different request digest. Fourth, for any request that is not an exact replay under rule 3, it
refuses any starting index below the stream's next unused index. Within the live generation, an
exact replay matches a live slot's `session_id` and request digest. That replay still shows the
confirmation prompt and requires the user's hold before returning the saved shares without using
a nonce. After a restart, the new generation wipes saved shares and unconditionally refuses every
earlier replay. A crash during a signature then costs a new signing round with every co-signer
and never causes nonce reuse.

The wire change is [Signer Protocol v2](protocol.md#signer-protocol-v2), named "Signer Protocol,
OpenFROST generations". It uses wire version `0x4f02` and reserves `0x4fxx` for OpenFROST so a
future upstream v2 cannot collide with this protocol. It adds the `nonce_generations` feature flag
and appends `SyncNonceStreams` and `GenerationNonces` without changing any v1 encoding.
OpenFROST's Frostsnap fork holds the first stages of v2. OpenFROST's signers (`signer-core`) and
OpenFROST Wallet will adopt v2 in a coming release. Frostsnap devices stay on v1, and OpenFROST
Wallet will talk v1 to Frostsnap devices without change.

This decision replaces [decision 5](#5-fresh-nonce-streams-wait-for-upstream-frostsnap694), which
kept v1's wallet-named streams on disk and waited for upstream `frostsnap#694`. Upstream closed
[frostsnap#697](https://github.com/frostsnap/frostsnap/pull/697) unmerged, and that proposal
covered only an honest wallet. For v2 signers, this decision replaces `OpenNonceStreams`,
`NonceResponse`, wallet-driven slot eviction and v1's cross-restart replay rule. It also drops
design 21's earlier restore gate, which trusted the wallet to confirm retirement of old streams.
Once `signer-core` signers adopt v2, they refuse v1 requests and will not work with v1-only
wallet builds, such as the draft-PR Frostsnap app build.

## 52. Ordinary text fields validate the whole proposed edit

The wallet refuses private key formats in ordinary text. An edit can complete
a key started in an earlier edit. A payment link or a label file can also
introduce a key when its escapes are decoded. A check in a view cannot see
every edit path, and a check on the latest piece can miss the assembled value.

The toolkit’s `TextField` owns the edit. It knows the selection, marked range
and character limit. It checks the proposed text and each registered decoding
before changing the buffer, notifying the form or publishing the result.
When the limit would shorten an insertion, it checks both the full proposal
and the value that fits. A refusal preserves accepted text, cancels composition,
wipes owned copies and reports the error on the field.

The application supplies the policy. Every new ordinary wallet field uses
the shared constructor, including fields inside dialogs. A wrapper that
builds its own field must forward the validator and decoders. A new input
format that decodes text must register its decoding and test split edits.
Public wallet operations still check arguments that can arrive without a view.

A native input method asks the focused field to preview the same edit before
buffering text or dispatching a replacement. On refusal it discards the mark
and pending input, preserving the offsets of the committed text. The field
also checks the delivered edit because focus or text can change between
preview and delivery.

## 53. Save the watch-only wallet in one bounded snapshot

The tip, headers, transaction history, derivation cursors and labels describe one wallet at
one point in time. Saving them separately could leave a new tip paired with old history after
a crash. The wallet encodes them together in one canonical snapshot. `WalletStore` replaces
the previous snapshot in one atomic commit. A failed save keeps the previous snapshot or
reports an uncertain commit. A reopen then returns the new snapshot, or the old one if a
power loss came first. After an uncertain commit, the caller reopens and reloads before saving
again, because its live state can be older. Balances and spendable outputs are rebuilt on restore.

Rewriting the whole snapshot costs more as history grows. The wallet caps the encoded bytes
at 16 MiB before sealing. Sync measures the complete candidate before publishing it.
A server can send enough untrusted unconfirmed transactions to fill that space. Sync therefore
limits their eligible raw bytes to 2 MiB by default. A server can supply both a receipt and its
spend or attach foreign funding to a wallet spend. It can also invent large spends of trusted
wallet outputs, so those spends are preferred but not protected. Confirmations, local trust,
broadcasts, transaction and input or output labels, and output flags protect records and their
wallet funding. An unverified foreign parent still counts. A value exclusion gives its support
no special protection. Anyone can send to a labeled address, so an address label only affects
order.

Sync counts raw and encoded bytes once. It visits eligible value exclusions first, then
ordinary roots, then payments to labeled addresses, then spends funded only by trusted wallet
outputs. The last group starts with the largest. The others use ascending txid order.
It removes each root with its eligible descendants and subtracts each removed record once
using the snapshot encoder. Removal stops at a protected child.
The record count has fixed width. Decision 55 explains how the survivors determine the
new balance. The wallet reports the total number of records removed.

If protected history alone exceeds the cap, sync returns `SnapshotFull` and keeps the last
committed wallet. The [sync protocol](modules/ofw-wallet-sync-protocol.md) specifies which
records survive eviction. The [roadmap](roadmap.md) tracks separate storage for raw transactions
so larger wallets can keep their history.

## 54. Input methods read the field's real text

An ordinary field can display a hidden character as a lozenge. Both occupy
one scalar position, but the original character can take two UTF-16 units.
A separate record of those widths can go stale when a field accepts only
part of a keystroke, materializes a mark or replaces text of the same length.
A later replacement can then change the wrong character.

The input method reads the ordinary field's actual text, including any
provisional mark. Substrings, selection, hit testing and replacements use
UTF-16 offsets in that document. Painting and accessibility keep their safe
display text. This means the input method can read hidden characters in an
ordinary field. Secure fields stay outside this channel.

A marked replacement is one provisional edit. The field keeps its committed
text and selection until the edit succeeds. Refusal ends composition and
wipes the provisional text. A form waiting for a commit cannot act on a
temporary deletion.

## 55. Wallet conflicts use a greedy canonical order

A child can outrank a transaction competing with its parent. Sorting by both parent order and
spend priority can then create a cycle. Breaking that cycle can change the winner on another
input. The wallet uses a model close to BDK's canonicalization. It visits transactions in
rank order and settles the stored ancestors each one still needs before it. Each pass decides
each record once. No priority edges can form cycles.

A transaction can lose because its own ancestry spends an input twice. An earlier version then
left the ancestors undecided. Many such children made the wallet read the inputs of a wide
parent again and again, and a limit of 128 transactions per package did not bound that. Now the
visit still settles every ancestor that it can reach without passing a lost record, so the wallet reads each record's inputs a fixed number of
times and needs no limit. The cost is that an impossible child still lends its rank to
those ancestors. No honest backend reports such a child, and a hostile one could report a possible
child with the same effect.

A confirmed child implies confirmation of its stored parents. The wallet derives the latest
height each could have used. Every confirmed coinbase needs its own block at position zero.
Anchors reserve their blocks first, and genesis can hold no wallet reward. The wallet checks
that the remaining rewards fit by their maturity deadlines without recording any inferred
positions.

A confirmation overrides a conflicting server report for as long as the proof survives.
The wallet keeps the report so it can apply again on a fork.
Only impossible input indices or amounts give lasting disproof. The wallet checks pending
spends of coinbase outputs against the current tip on every rebuild.

If pending receipts push the balance over the money limit, the wallet excludes the
largest untrusted net gains first. It subtracts whole branches, including any debits,
then repeats selection once to let rivals compete for released inputs. A server could
supply a long sequence of oversized rivals. If the new winners still exceed the limit,
the wallet reserves room for positive pending gains in ascending order and makes one
final selection. This conservative fallback can exclude a payment that would fit if
another claim lost. It bounds work even on restore. All exclusions stay out of the
snapshot.

Eviction removes evidence. If a kept transaction was not canonical and loses an ancestor, the
wallet marks it as conflicted until a new report arrives. Without the mark, the loss could make
it canonical and hide a confirmed coin. Every other surviving report stays intact. The wallet
runs selection again on the remaining records, exactly as on restore. A rival can win when a
strong child disappears. A receipt can fit once another receipt leaves. Neither decision should
persist as a server conflict.

## 56. Give the Mac signer a separate, chip-bound keyring profile

The Mac signer must bind even a password-only slot to the device. A desktop
wallet uses platform 2 and has no binding key. Format 1 therefore reserves
platform 3 for the Mac signer. The `mac-signer` feature in `ofw-keyslot`
is off by default until signed hardware tests confirm the binding lifecycle.
A default build refuses this platform.

Each generation of the binding key uses a fresh nonzero binding id and a
non-biometric Secure Enclave P-256 key. Each wrap uses HPKE AuthPSK with
the same PSK id encoding as the phone. The PSK is the raw ECDH x-coordinate
for a peer derived from `store_id || binding_id || slot_id` with RFC 9380
`P256_XMD:SHA-256_SSWU_RO_`. The exact domain tag is
`openfrost/keyslot/v1/bind-peer` with no trailing zero. Touch ID uses its
own key and domain tag. A change to enrolled fingerprints should invalidate
only the Touch ID factor.

The signer accepts passwords, security keys and Touch ID. The role selects
the CTAP RP id. Both signers use `openfrost:signer`. The wallet keeps
`openfrost:wallet`. The Mac signer uses the version floor and the monthly
re-key schedule. Verified retirement of the old binding key cuts off file-only
copies. A captured binding answer can still open its old wrap with the factors.

Pending Enclave keys live in a small record in the store root, on the Mac signer and on the
desktop. The crate never lists Enclave tags. Copies of a wallet share a tag prefix, and a Mac
signer can start from a wrong or empty root, so a sweep by prefix could delete a live key. The
record names each key before the crate creates or retires it. Only an authenticated keyring, a
create that never committed or the caller's erase permits a deletion. A missing keyring doesn't.

See [the keyslot profile](modules/ofw-keyslot.md#mac-signer-platform-3).

## 57. Sync adapters live in ofw-sync, outside the wallet engine

Each network client has its own view of confirmations and missing transactions.
An adapter in [`ofw-sync`](modules/ofw-sync.md) checks those claims and converts client
types to wallet types. It keeps unfinished network work in memory, bound to one wallet.
This keeps credentials and retry policy out of snapshots.

The engine in `ofw-wallet` checks every batch against the same transaction graph and
snapshot limits. The adapter applies a batch to a private wallet and asks `WalletStore`
to save it atomically. Only a successful save publishes the wallet and its caches.
This order lets a caller retry a failed save with the same live state.

## 58. The top modal bounds traversal and return focus

The last modal node in the published stack traps Tab and cuts off returns from covered
overlays. A disabled modal can still have an enabled child. Treating the screen as plain
would let a covered popup clear that child's focus. Only an enabled, accessible top modal
can choose automatic entry or recover focus. Custom hosts keep their own entry policy.

A Tab or clear queued before a different modal takes over cannot skip that modal's entry
policy. A return can land in the top modal only if it is bound to that exact opening.
Otherwise the modal chooses its own entry. Reusing an approval button's id on a new
review cannot carry focus past the heading.

A dialog or popup return stays unbound until the first unlocked publish with a modal
beneath the overlay. Record every opening beneath it then, using the last unlocked
generation where known. If the previous focus order identifies the stop's modal, only
that opening qualifies. Only a close and reopen or a different target starts a new binding.
A plain screen can accept a return without a binding.

For an implicit popup return, accept the stop's owner or its publisher. A container may
declare a button's stop while the button itself opened the menu.

This refines [decision 50](#50-focus-moves-by-one-ordered-rule-set). See the
[focus rules](design/focus.md#rules).

## 59. Pay only to recognized scripts

A valid address can encode a witness program with no signature check. The wallet accepts
payments only to P2PKH, P2SH, SegWit v0 key and script hashes, and native Taproot.
Disclosed scripts have their own closed lists. An unrecognized form stops the payment
with a reason the caller can show. There is no override.

Use [one policy](modules/ofw-script-policy.md) for the wallet, Nostr and signers. It
reads byte slices and has no dependencies, so the wire decoder can stay independent of
the Bitcoin library and signers can stay independent of the wallet. Callers verify
the commitment to any disclosed script before applying the policy. Callers of
`check_tapleaf` must also validate each 32-byte key as an x-only secp256k1 public key.
`check_payable` does not yet refuse a Taproot output whose 32 bytes fail to encode
a valid x-only key.

Keep permission to pay separate from decoding. History, address ownership checks and
labels must still work for destinations we refuse to fund. A BIP-21 request names a
payment destination, so both constructors check it after checking the network.

## 60. The Send form computes its warnings and remembers no command

An input method can commit text just before a paste. A waiting command
could review the earlier amount and lose the paste. Send refuses the press
while any field has marked text. Only **Cancel draft** can proceed.
The user must press again after editing. A mouse press moves focus to the
button, and the host then cancels the mark and restores the old text before
the release. Send therefore refuses the whole press on the way down. The
mark, its text and the focus stay.

A button keeps its ID while it means the same action on the same item. Every
recipient and saved draft has its own identity, and a press looks up the
position. A removed item takes its button IDs with it. **Pick** and
**Unfreeze and pick** are two actions. A refresh that freezes or unfreezes a
coin renews the IDs of the buttons that unfreeze it, so an old press can never
unfreeze a coin that froze again. One review keeps one ID for its heading and one for its diagram.
A press that empties the form starts new button IDs, except for saved drafts.

One rule moves focus. After a press, focus goes to the warned field, else to
the stop that the command names, else to the heading if a general warning
shows, else it stays on a stop that is still there, else to the heading. A
render without a press leaves focus alone. If the focused stop has gone, focus
goes to the heading and never to a command. Every page of the form starts with
a heading that can take focus.

Rules that clear a stored warning on a coin change can hide a real shortfall.
Send checks the committed draft, fee rate, picks, coins and signers again.
A new form stays quiet until a failed check sets `asked`.
Successful validation, reset, save or resume clears the flag.
An answer takes priority. `Finish` lasts until all marks end.
An expired review gives `Changed`. A failure outside the draft checks gives
`Refused`. Both last until the next press or committed text change. They
survive leaving Send. `Finish` goes with the fields of the page.

A valid field can handle an edit with only a redraw. Its focus owner forwards
the event and requests layout on a committed change. `Workspace::event` also
checks edits after child dispatch. The effect drain cannot request layout.
`sync_send` checks during layout because accessibility edits bypass event dispatch.
`adopt_send` checks each wallet refresh and announces a new or changed warning once.
