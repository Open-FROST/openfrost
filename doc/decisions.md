# Decisions

Earlier entries record past decisions. Decision 28 supersedes the Pi, laptop and upstream plans.

## 1. Prompts answer through `poll`, not a return value

A blocking prompt can't see a `Cancel` from the app, which the protocol says must dismiss the
prompt. Each `SignerUi` method shows a screen and returns. Answers come back through `poll`, and the
session keeps reading the app meanwhile. Frostsnap firmware has the same shape: it calls
`set_workflow`, then `ui.poll`.

## 2. One sealed log file, rewritten whole

A log of separately sealed records, cut short between two records, would load part of the
signer's state without noticing. Rewriting one sealed file atomically on each append costs a few
KB per write and makes any truncation fail to open.

## 3. A password check in the header

Argon2id's output is 64 bytes: 32 for a root key, which the sealing key comes from (decision 11),
and 32 kept in the header as a check. A wrong
device password then reads as "wrong password", and a damaged `secret` file as "damaged". Anyone
with the header could test passwords against the sealed secret anyway, so the check gives away
no extra information.

## 4. The device keypair from the device PRF

Frostsnap firmware derives its keypair from an eFuse HMAC key and a random seed in its header.
Here one random `DeviceSecret` replaces both eFuse keys, and the keypair is
`prf_domain("openfrost-device-keypair", [])`. A new secret on every erase means a new device id.

## 5. Fresh nonce streams wait for upstream (frostsnap#694)

The design called for a fresh nonce stream at every start. `frostsnap_core` gives a signer no way
to start one, because the app names streams and never drops one it has cached. Rather than change the
protocol here, 2a keeps nonce slots on disk like the firmware, documents the rollback risk, and
pins it with ignored tests.

## 6. Dependencies optimised in dev builds

Frostsnap's own workspace builds its whole dev profile at `opt-level = "s"`. This workspace
uses that level for dependencies only. Unoptimised, keygen's fingerprint grinding and Argon2id at
64 MiB make the tests take minutes.

## 7. The development signer's smoke test opens the pty as a file

`serialport` can't open a pseudo-terminal on macOS. The smoke test keeps the pty, the session and
the app's `UsbSerialManager` real, and opens the pty's path as a plain file on the app's side.

## 8. One signer per state directory

Two processes on one state directory would each cache the nonce slots and sign from the same
nonces. `StateDir` holds an exclusive `flock` on the directory itself for as long as anything
can write to it, from the moment it is made, and refuses a second opener. The lock was on the
`header` until 2b, but a lock on a file can't protect a directory whose file is missing.

## 9. Nonces a slice at a time

Like the firmware, the signer makes a few nonces per `poll`, between messages, so a large request can't
stop the session hearing the app, and `Cancel` drops the work.

## 10. A Nostr request shows the hash that is signed

`frostsnap_core` signs a Nostr event's `hash_bytes`. The fields it is hashed from are private, so
the signer can't check the content against the hash. The signer refuses a request whose `id` isn't
that hash, shows the id, and labels the content as the app's description.

## 11. State bound to the board, with its own check

On a Pi the sealing key mixes in the board's serial number (`Binding`), so a card copied into
another board won't open. The header keeps a board check beside the password check, so that case
reads as "this card belongs to another board" (put it back) and not as a wrong password or a
damaged file. The serial isn't secret, because it is also the USB serial number. The binding
stops a card that is moved or cloned by mistake, not someone who controls the other board's
kernel. The header format went to version 2, so development state from 2a must be made again.

## 12. The Pi's hardware behind two small traits

`Display` shows a whole frame, and `Buttons` reports what is down now. Everything above them
(debounce, holds, pickers, every screen) runs on a host in tests with a fake hand and clock.
Screens are drawn into a framebuffer, so the tests can compare a screen with a PNG, and the display
driver sends only the band of rows from the first changed row to the last. The screen is driven
with `mipidsi`, the same driver Frostsnap firmware uses, over spidev. The buttons are read through
the GPIO character device. Both go through `linux-embedded-hal`, so they use the kernel's standard
interfaces, with no root and no register access.

## 13. Hold A to confirm, and read to the end first

The signer takes Frostsnap's hold-to-confirm onto a button. The user holds A for 2 seconds, or
6 to erase. A prompt longer than the screen counts a hold only once it has been scrolled to its
end, so no output or fee goes unseen. A button already down when a screen appears is ignored
until it is let go.

## 14. Start again after an erase

After an erase the process exits and systemd starts it again as a new signer, the way Frostsnap
devices restart. The same restart follows an error, once the user has seen the error. No state
carries over in memory.

## 15. The network is the user's call

Users judge their own threat and turn network access off themselves, so the signer runs
with or without a network connection. Setup still turns Wi-Fi and Bluetooth off by
default, and the signer's own process is sandboxed with no network sockets. The laptop signer
follows the same rule, and its README explains how to take a laptop offline.

## 16. A frame that doesn't get through starts the session over

A link that can't deliver a frame whole (no host, a hang-up, or a host that stops reading for 2
seconds on the Pi or 10 seconds on the laptop's cable) returns `TimedOut`. The session goes back to
waiting for the app's magic bytes and sends nothing meanwhile, the same step it takes when an
incoming frame loses its framing. Carrying on would write the next frame onto the end of half a
frame.

## 17. The Pi signer's memory is locked

On a Pi the SD card is the attacker's prize, and swap or a core dump would put the device
password, keys or a backup on it unencrypted. The signer locks all its memory (`mlockall`) and
turns off core dumps, and its systemd unit allows the lock. If the lock fails, the signer refuses
to start.

## 18. The laptop signer runs its session on a thread of its own

The design had the egui loop step the session every frame. But a hidden window gets no frames,
and a session that stops reading lets the app's unread writes accumulate. Unlocking (Argon2id) and
fsyncs would also stall the window. So the session runs on its own thread, and the window and the
session share only the screen (`Prompts`), the signer's status and the cable's socket.

## 19. An answer names its screen, and a prompt arms after 0.6 s

The window answers prompt number *n*. The answer counts only while *n* is up and unanswered, and
only if *n* takes that kind of answer. A click on one prompt can't answer the next, even when the
session replaces the prompt in the same frame. Buttons stay disabled for 0.6 s after a prompt first
shows, so a click or key meant for the screen before is dropped. A button the user moved to with Tab
still takes Enter or Space, because keyboard users rely on those keys. Focus is dropped whenever a
new prompt appears.

## 20. The cable sends the reset signal on every port change

A USB signer that restarts disappears from the bus, and the app reconnects. A serial adapter
stays, so after a lock, a crash or a change of port the app would wait on the old session for
good. The protocol's reset signal (`0x03`, "about to restart") makes the app drop the port and
start again with its magic bytes. The cable sends it whenever it takes up or lets go of a port.
With no port, or a port that fails, the cable can't deliver a frame, and it returns `TimedOut`,
so the session starts over as decision 16 describes.

## 21. The laptop's port is remembered beside the state directory

The port lives in `<state dir>.port`, not inside the state directory, because everything in a
state directory is sealed and the port names no secret. The file survives an erase, so the signer
that replaces an erased one uses the same cable without asking.

## 22. Time Machine exclusion by extended attribute

`tmutil addexclusion` can take 10 s waiting on the backup daemon. The signer writes the same
sticky extended attribute itself (`com.apple.metadata:com_apple_backup_excludeItem`), which
`tmutil isexcluded` and Time Machine honour.

## 23. The laptop window uses glow, has no clipboard, and marks hidden characters with a lozenge

glow (OpenGL) runs on old laptops and needs less than wgpu. eframe's clipboard feature is off, so
nothing on screen reaches the system clipboard. egui's default fonts have no U+FFFD, so app text
shows hidden and control characters as `◊`, which has a glyph in every family. Inert text keeps
only one combining mark per character, because egui draws a pile of them far outside the text's
box, over the lines around the text.

## 24. OpenFROST hosts the open Nostr coordination spec

Separated signers coordinate through their coordinator apps, and the apps carry messages over
Nostr relays. OpenFROST hosts the open spec for that link, the
[Nostr Coordination Protocol](protocol/nostr-coordination.md), as a draft standard for many
manufacturers. The spec stays wire-compatible with Frostsnap's implementation, so a Frostsnap app
at one site and another manufacturer's coordinator at another site can share one wallet.
Frostsnap designed the protocol, and its code is MIT like OpenFROST's. Signers don't change,
because each signer still talks to its own coordinator over USB and only the coordinator speaks
Nostr.

**History.** The decision first read "Remote signing uses frostsnap's Nostr coordination
protocol". OpenFROST adopted frostsnap's protocol instead of writing a new one, because
frostsnap#715 documents the wire format and frostsnap#707 pins the format with test vectors, so a
second coordinator can implement the protocol from the spec. FROSTR's Bifrost protocol was the
other candidate. It splits keys with a trusted dealer and reuses nonces on a retry, and it's still
alpha software. Adoption was to wait for frostsnap's Nostr hardening to land upstream, including a
wire change that lets joiners authenticate the host. That hardening is now in frostsnap#719, with
host-bound lobby links and pinned wallet links. The decision changed so that coordinators from
other manufacturers have a written, versioned spec of their own to follow, with Frostsnap's
implementation as the target for compatibility. Draft 0.1 of the spec matches frostsnap#719, as
the spec's compatibility section explains.

## 25. The wallet has no third-party code beyond three named exceptions

A wallet's code shows the user every receive address and builds every transaction the user signs.
Malicious code in any one dependency, or in a dependency's build script or proc macro, could show
a wrong address or leak the wallet's history. A normal Rust wallet stack, with egui, BDK, an
Electrum client and a Core RPC client, comes to about 250 crates. So OpenFROST Wallet allows
three exceptions only. These are widely used crypto libraries (decision 27), the OS's own TLS
through handwritten FFI, and Frostsnap's protocol core, `frostsnap_core` and `frostsnap_comms`,
pinned to a release. The allowed set is the transitive closure of those three. Each crate in the
set must be vendored at an exact version, reviewed with cargo-vet and listed in
`wallet/allowed-crates.txt` with its source and a reason. The wallet's checks fail when
`wallet/Cargo.lock` holds any other crate, a listed crate from another source, or a crate from a
path outside the workspace. Everything else is written in this repository, including JSON, HTTP,
WebSocket, the chain clients and the GUI toolkit, each with limits on its input and a fuzz target.
The cost is months of work and bugs that mature libraries have already fixed, so the parsers stay
small. Test tools such as cargo-fuzz live in a separate workspace and never link into the app.

## 26. The wallet draws its own interface on the OS's window APIs

Rust's GUI toolkits, such as egui, iced and Slint, each bring dozens of crates, and none of them
falls under the three exceptions of decision 25. The wallet draws its interface itself. Windows
and events come through handwritten FFI, to AppKit through the Objective-C runtime on macOS, to
X11 through Xlib on Linux, and to Win32 later. A CPU rasterizer draws into a pixel buffer that the
OS copies to the window, and a TrueType rasterizer written here draws one bundled OFL font. With
no GPU in the way, every screen renders headlessly in tests and is compared with a reviewed PNG.
Accessibility comes through the OS too, with NSAccessibility on macOS and then AT-SPI on Linux.
The laptop signer gets its accessibility tree from egui's AccessKit, but the wallet's toolkit has
to build its own tree, and the tree must land before 1.0. The toolkit is the wallet's largest
part. IME and complex scripts start small, with Latin and the common European scripts first.

## 27. Never our own crypto

Small mistakes in crypto code lose funds, and a widely used library has had far more review than
new code here could get. The wallet never implements a hash, cipher, MAC, KDF or curve arithmetic.
It uses libsecp256k1 and the FROST crates Frostsnap uses (`secp256k1-sys`, `secp256kfun`,
`schnorr_fun`, `sigma_fun` and `vrf_fun`), and anything already in their closure, such as `sha2`
and ChaCha20-Poly1305. Where the closure lacks a primitive, the wallet takes RustCrypto's
standalone crate by name, with default features off. These are `argon2` with `blake2` for the
password key, `hmac` and `hkdf` for Nostr's NIP-44, and `sha1` for the WebSocket handshake. Each
crate is vendored and audited like the rest of the allowed set. TLS comes from the OS for the same
reason. Randomness comes from the OS through `getentropy`, and the wallet never seeds a PRNG for a
security use. Each new primitive widens the allowed set by a reviewed change to
`wallet/allowed-crates.txt`.

## 28. Phones replace the Pi and the laptop as the reference signers

This entry records the initial phone plan. Decisions [29](#29-offline-signers-sign-psbt-style)
and [30](#30-the-laptop-signer-returns-as-a-signer-os) revise the signing exchange and bring the
laptop back as Signer OS. QR remains the initial phone transport, with opt-in NFC from Android
signers planned for the later mobile wallet.

On 2026-12-05, OpenFROST chose Android and iPhone apps as its reference signers. Both share the
Rust `signer-core` and talk to OpenFROST Wallet only through animated QR codes. Android protects
the share with StrongBox or TrustZone, and iPhone uses the Secure Enclave. The apps show Strong
for dedicated security hardware, including StrongBox and iPhone, or Standard for TrustZone only.
A Pixel with GrapheneOS is the recommended maximum-security setup. A planned setup program
installs GrapheneOS and the app on supported Pixels.

A Pi has no security chip, so a stolen SD card can be attacked offline. Adding a chip required
custom hardware. The laptop signer's GUI library copies secrets it can't wipe. Phones already
have security chips, screens and cameras, and many people already own a phone. The Pi and laptop
signers are parked. Their code stays in the repository and still builds and tests, but no more
work is planned and neither is recommended for real funds.

Phase 8b's offline envelope remains the protocol between the wallet and phone signers. Phase
8c's QR codec moves into a shared crate for the phones. Phase 8d, upstream Frostsnap app support,
phase 8e, the hands-on Pi and laptop test, and phase 8f, Windows for the laptop signer, are dropped.

OpenFROST no longer plans upstream Frostsnap changes. Fixes to `frostsnap_core` and `frost_backup`,
including wiping secrets from memory, go openly into the fork OpenFROST already pins. Signer
Protocol v1 and the Nostr spec stay unchanged.

Wallet phase 3 adds Frostsnap devices over USB and phone signers by QR, with keygen and the
Signers view. Phase 5 completes animated QR and wallet-side files for phone exchanges if phase 3
leaves that work unfinished, and adds remote wallets over Nostr. Phones still exchange only QR
codes. Phase 6 adds Linux without a Pi build.

Any component that touches key material must have a reviewed Secrets in memory section in its
design before code. [The phone design](design/phone-signer.md) records the planned memory,
hardware and platform boundaries. The chip protects storage, while signing unseals the share
into Rust memory. Assurance levels must not hide that limitation.

## 29. Offline signers sign PSBT style

Offline signers will receive a PSBT and return the same PSBT with a signature share in one round
trip, like Coldcard with Sparrow. PSBT is a standard container that existing PSBT readers can
inspect. FROST signing still needs support for the OpenFROST fields. Nonces are pre-committed in
nonce streams, so the signer needs no separate nonce exchange during signing. The core refuses
used nonce indices and saves nonce state before a signature share leaves.

Animated QR uses UR `crypto-psbt`, and files use `.psbt`. The FROST fields follow the shape of
BIP 373's MuSig2 fields, using proprietary type `0xFC` with the `openfrost` prefix until a FROST
PSBT standard exists. The planned open spec, `doc/protocol/frost-psbt.md`, will include vectors
and give other manufacturers a path to a shared FROST PSBT standard. Unknown PSBT fields are
refused, never ignored. The signer shows the decoded transaction checked by the core before
confirmation, including amounts, addresses, change and the fee.

Pairing, keygen, backups, restore and nonce top-ups stay in the offline envelope. Signer
Protocol v1 and the Nostr spec stay unchanged. [The signing exchange](design/phone-signer.md#signing-exchange)
records the plan and the remaining nonce rollback limitation.

## 30. The laptop signer returns as a signer OS

OpenFROST Signer OS will turn old PC laptops into dedicated signers from a USB stick. A small
reproducible Linux image has no network drivers at all, including Wi-Fi, Bluetooth, Ethernet and
USB networking. It boots directly into `ofw-ui` on DRM/KMS with no window system. A dedicated
image keeps a general-purpose desktop OS and its GUI libraries away from secrets.

A TPM 2.0 seals the share to the measured boot of the exact image through PCRs and to a PIN with
TPM lockout. Standard assurance applies without a TPM. Sealed state stays on the USB stick, and
the internal disk is untouched unless the user chooses to install there. Signing uses PSBTs by
webcam QR or files. A writer app verifies and writes the signed image.

Apple Silicon Macs aren't supported because Linux can't reach their Secure Enclave. Secure
Boot may need turning off, or the OpenFROST key may need enrollment. Measured-boot sealing
protects the share either way when a TPM is present. The egui app stays parked as a historical
implementation. [The roadmap](roadmap.md#signer-os) places Signer OS after phone signers,
PSBT-style signing and GrapheneOS setup, and before the mobile wallet.
