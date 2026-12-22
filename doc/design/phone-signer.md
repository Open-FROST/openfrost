# Phone signers

OpenFROST plans its reference signers as apps for Android and iPhone that share the Rust
`signer-core`. This design records the direction that the project chose on 2026-12-05. This
checkout doesn't contain the apps yet. Android comes first, and iOS follows. The shared PSBT
signing exchange precedes the phone setup program.

## Intent

Each phone holds one FROST key share and stays offline. At first, the phone communicates with
OpenFROST Wallet through animated QR codes. Each device shows codes on its screen and scans codes
with its camera. The phone's security hardware protects the share at rest. A stolen phone alone
cannot spend from a wallet whose threshold requires another independently held share.

Phones already have security chips, screens and cameras, and many people already own a phone. The
project parked the egui laptop app, because its GUI library copies secrets that the app can't wipe.
Its code still builds and tests, but the app isn't for real funds.

## Assurance

The app shows its assurance level at setup and on its home screen, with an explanation of the
phone's available protection. It never treats software-only key storage as hardware protection.

| Level | Hardware | Meaning |
| --- | --- | --- |
| Strong | Android uses StrongBox. | A dedicated security chip protects the storage key. |
| Strong | iPhone uses the Secure Enclave. | Dedicated security hardware protects the storage key. |
| Standard | Android uses TrustZone only. | A trusted execution environment protects the storage key, with less hardware isolation than StrongBox. |

Android with TrustZone is a supported Standard path. It isn't a developer-only exception. Setup
explains the difference before the user creates or restores a share. A phone without usable
hardware protection refuses to create or restore a share. The app checks the selected key's actual
security level and doesn't infer protection from the phone's model.

A wallet should hold at most one Standard signer. At setup on a Standard phone, the signer shows a
plain warning that the user must acknowledge. The phone has no separate security chip, and a
wallet should never hold two such phones. The signer shows its level on its home screen and in its
pairing reply. OpenFROST Wallet warns at keygen when two or more signers are Standard, and the
user must confirm to continue
([decision 31](../decisions.md#31-warn-against-two-standard-signers-in-one-wallet)).

A Pixel with GrapheneOS is the recommended maximum-security setup. The app also supports stock
Android with StrongBox. The first test phone is a Pixel 7 with Titan M2. The supported-model list
must track current GrapheneOS support, and setup must refuse unsupported images.

Strong and Standard describe storage protection. Neither rating means that an exploited phone OS
cannot read an unsealed share. Phones with the same app still share risks in that app, and several
shares on one phone do not provide independent protection.

## Architecture

- `signer-core` owns the FROST flows, nonces, identity and sealed state for both platforms. FROST
  logic stays in `frostsnap_core`. Fixes to `frostsnap_core` and `frost_backup`, including secret
  wiping, go openly into the pinned OpenFROST fork. The project plans no upstream Frostsnap
  changes.
- A planned `signer-android` crate provides a narrow JNI bridge. Kotlin and Jetpack Compose draw
  ordinary screens. Custom views handle secret entry and display. CameraX passes grayscale camera
  planes into Rust.
- A planned iOS bridge exposes the same core through a narrow C interface. Swift draws native
  screens, while custom input and drawing keep secrets out of ordinary text fields and strings.
  The system camera API supplies frames to the shared decoder.
- `ofw-qr` in the wallet workspace holds the UR codec, QR encoder and QR reader. OpenFROST wrote
  the crate from scratch under the wallet's dependency rule, using phase 8c's limits and tests as
  the model. Both apps and the wallet share the crate, its fuzz targets and its test vectors.

Pairing, keygen, backups, restore and nonce top-ups use phase 8b's offline envelope, carried by
animated `ur:frost-envelope` QR codes. Pairing uses the envelope's Hello, which carries `SetName`
(when named) or `NeedName` (when unnamed), followed by `GenerationNonces`. For a nonce top-up, the
wallet sends `SyncNonceStreams`, and the signer answers with `GenerationNonces` ([Signer Protocol v2](../protocol.md#signer-protocol-v2)).
Envelope validation binds replies to the right request and signer. It caps messages and decoded
envelopes before it allocates large buffers. The signer checks UR parts before the fountain decoder
runs. Backup words never travel by QR.

Phone signers speak [Signer Protocol v2](../protocol.md#signer-protocol-v2) and refuse v1
requests. Frostsnap devices and other v1 signers keep v1 ([protocol.md](../protocol.md)), and
remote wallets keep the Nostr Coordination Protocol. At first, phones have no file or USB
transport for wallet messages. The wallet must show requests as QR codes and scan QR replies to
use a phone signer. Remote wallets use Nostr on their coordinators, never on the phone signer.

## Signing exchange

Every offline signer will sign PSBT style in one round trip, like Coldcard with Sparrow. The
wallet sends a PSBT with OpenFROST fields, and the signer returns the same PSBT with its signature
share added. The wallet combines the shares, then finalizes and broadcasts the transaction.

The container follows BIP 174, or BIP 370 if needed. OpenFROST's FROST fields follow the model of
BIP 373's MuSig2 fields. Under each signer id, the request carries one
`(input, generation, stream, index)` nonce tuple per signed input
([Signer Protocol v2](../protocol.md#signer-protocol-v2)). It also carries aggregate nonce data
and the session binding. One request signs at most 90 inputs per signer on one live stream, with
consecutive indexes in sign-item order. The reply PSBT carries the mandatory 30-binonce
replenishment segment after signing, or `GenerationNonces` with `refused` set and no partial
signature on refusal. The fields
use proprietary type `0xFC` with the `openfrost` prefix until a FROST PSBT standard exists. The
project plans an open spec at `doc/protocol/frost-psbt.md`, with test vectors, so other
manufacturers can implement the exchange. Neither the spec nor the fields are in a release yet.

One round trip signs a transaction when the wallet holds enough usable precommitted nonces on one
unreserved live stream. An ordinary 30-binonce window covers up to 30 inputs, while 31 to 90
inputs need a wide-window sync first. After a restart, the signer opens a new generation. Signing
then needs one extra hello scan, or one extra refusal exchange when the user skips the hello.
Under [Signer Protocol v2](../protocol.md#signer-protocol-v2), the core opens a fresh generation at every start, restore and import. It refuses obsolete generations and non-replay used
indexes, and commits nonce state before any signature share leaves.
[The roadmap](../roadmap.md#limitations) tracks this nonce-generation fix until v2 adoption and
its tests land.

Animated QR uses UR `psbt`, and the signer also reads the deprecated `crypto-psbt`. Its reply uses
the type that it read. File exchanges use `.psbt` files on a USB stick or SD card.
Phone signers use QR at first, while Signer OS supports both QR and files. Pairing, keygen,
backups, restore and nonce top-ups stay in the offline envelope, because PSBT has no key-creation
flow. OpenFROST offline signers speak [Signer Protocol v2](../protocol.md#signer-protocol-v2) in
both the offline envelope and PSBT fields. Frostsnap devices and other v1 signers keep v1
([protocol.md](../protocol.md)).

The signer refuses unknown PSBT fields and never ignores an unknown field. The core validates the
PSBT's unsigned transaction, input data and per-input nonce tuples before showing the transaction.
It refuses tuples that miss or repeat an input, mix streams or generations, break consecutive
order or exceed the signing bounds. It also refuses any tuple for an input this key doesn't sign.
One approval binds the request digest ([Signer Protocol v2](../protocol.md#signer-protocol-v2))
and covers every signed input or none. An exact replay within the live generation still shows the
confirmation and requires the user's hold. When the user confirms, the core checks the refusal
rules again. It commits all consumed nonces and all shares in one atomic write, and never returns
a partial set. The screen shows amounts, full addresses with change marked, and the fee before the
user confirms.

## Separation from the wallet

The wallet and a signer are never the same device. The wallet is online, and the user trusts the
signer's screen. Every connection of the wallet's phone would expose a share on that phone, and
malware there could show one transaction and sign another.

- The wallet never holds a share, and no setting changes this rule.
- The signer app refuses to hold a share on a phone that has OpenFROST Wallet installed. On
  Android, it checks with a manifest `<queries>` entry for the wallet's package. On iPhone, it
  checks with `canOpenURL` against the wallet's URL scheme.
- The app blocks signing while Wi-Fi or mobile data is active. The app tells the user plainly how
  to turn on airplane mode.

Signers never talk to each other. Each signer talks only to the wallet, and one wallet can mix
signers for one transaction. Frostsnap devices connect over USB, phone signers connect by QR, and
remote coordinators connect over Nostr. A later mobile wallet starts on Android and runs on the
user's everyday phone. Its signers are always other devices. It reaches them by QR, by an opt-in
NFC tap from Android signers, or by USB-C to Frostsnap devices on Android.

### Signer OS

[OpenFROST Signer OS](../roadmap.md#signer-os) makes PC laptops dedicated signers again, with
`ofw-ui`, TPM sealing to measured boot and no network drivers. It shares the Rust core and the PSBT
exchange over webcam QR or files. A Signer OS laptop can join the same wallet as phone and
Frostsnap signers.

## Secrets in memory

The project must review this section before any code touches key material. Implementation reviews
must trace every secret across Rust, platform bridges, rendering, authentication and storage. The
project must settle each unresolved platform detail below in this section before anyone implements
that detail.

### Ownership

Rust owns each of these secrets in wiping types, such as `zeroize` buffers.

- the key share and its backup words
- FROST nonce seeds and ratchet state
- the device identity key
- the sealing key
- an optional device password

The phone PIN stays in the operating system's authentication screen, and the system never passes
the PIN to the app.

Kotlin and Swift must not hold secrets in immutable strings, ordinary text fields or clipboard
contents. An in-app keypad sends tap indices to Rust for backup entry and the optional device
password. No keyboard app or autofill service receives a secret. JNI and C calls lend bounded
buffers and never return a secret string.

Android shows backup words in three steps.

1. Rust fills a short-lived `CharArray`.
2. The custom view draws the words with `Canvas.drawText(char[], ...)`.
3. The app wipes the array immediately.

Review must account for runtime and renderer copies. A wipe of the original array alone doesn't
prove that every copy disappeared. The iOS drawing path needs the same review for Swift, framework
and glyph buffers before implementation. Neither platform may claim that the app can always wipe
managed memory.

### Sealing

The security chip protects a non-exportable key that unlocks sealed state. The signer unseals the
FROST share itself into Rust for signing. FROST doesn't run inside StrongBox or the Secure Enclave.
A storage copy must remain useless without the original phone's hardware key and its required user
authentication.

On Android, the proposed construction creates a non-exportable HMAC-SHA256 key in Android Keystore,
requesting StrongBox where available and explicitly selecting TrustZone otherwise. HKDF combines
the key's HMAC over the state's salt with Argon2id of the optional device password. The key
requires device authentication and an unlocked phone. The project must validate the exact
authentication policy and supported hardware operations on each supported Android version before
any code. The design has no silent fallback to a software key or weaker authentication.
[Android Keystore](https://developer.android.com/privacy-and-security/keystore) describes the
hardware levels and authentication controls.

Android setup verifies available key attestation, including the trust chain, security level and
verified boot state. It requires a locked bootloader and an approved verified-boot key, with
Google and GrapheneOS keys pinned with their sources for supported Pixels. Other supported Android
models need an explicit reviewed boot-key policy.

HMAC keys do not themselves provide an asymmetric key attestation certificate. The design review
must specify the attested key and how its evidence relates to the actual sealing key. It must not
treat a separate certificate as proof of that HMAC key's properties.
[Android's attestation format](https://source.android.com/docs/security/features/keystore/attestation)
defines the available evidence. Validation happens offline with bundled trust data and must
explain any limits on freshness or provisioning before setup can continue.

On iPhone, a non-exportable Secure Enclave key gates unsealing, with device authentication and
keychain access restricted to this device while unlocked. The planned construction uses the
platform's P-256 key agreement support to protect the sealing key. It does not import a FROST
share into the enclave. The wrapping format, authentication policy, optional device password and
buffer ownership need review before any iOS code.
[Apple's Secure Enclave guidance](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave)
describes the key restrictions. iOS does not promise Android's boot-key attestation flow.

State uses ChaCha20-Poly1305 through the shared core's sealed log in app-private storage. Android
sets `android:allowBackup="false"` and excludes app data through data-extraction rules. iOS
excludes sealed state from backups and uses device-only keychain protection.

Hardware binding blocks state copies on another phone, while it provides no rollback protection on
the same phone. Same-phone rollback needs root or a flash rewrite with the phone in hand. A flash
rewrite needs no key, because verified boot doesn't cover user data.
[Signer Protocol v2](../protocol.md#signer-protocol-v2) will stop nonce reuse after rollback by
opening a fresh generation at every start, restore and import. Generations protect nonces only and
require v2 adoption in `signer-core` and the wallet before release. Never restore or copy old
state. Restore a share from its backup words onto a new signer.

### Lifetime

A lock, a move to the background or an idle timeout has three effects.

- The app wipes all app-owned secret buffers in Rust and the bridges.
- It cancels pending approvals.
- It returns to the authentication screen.

Error paths and partial setup must wipe the same buffers. The signer persists nonce state before a
signature share leaves the phone. An erase deletes the hardware key and removes sealed state. Flash
storage cannot promise physical overwrite of every old block, so the destruction of the hardware
key is essential.

Android sets `FLAG_SECURE` on every window to block screenshots, screen recordings and recent-app
previews. iOS hides sensitive content when the app moves to the background and when the system
detects screen capture. The iOS design must state that capture detection may not stop every
screenshot. Neither phone can prevent another camera from photographing its screen.

Release builds have no app-data logs, crash uploads or analytics. Camera frames contain requests
and replies and never contain backup words. TalkBack or VoiceOver speaks a backup word only when
the user explicitly asks. The review must document that this action exposes the word to the
accessibility service and nearby listeners.

### Limits

An exploited OS can read app memory while the share is unsealed and can interfere with the screen.
The signer requires on-screen confirmation, but confirmation can't repair an already compromised
OS. Independent signers and the wallet threshold limit the damage from one stolen or compromised
phone. A security chip does not make an unsupported or compromised OS safe.

## Network

The Android manifest has no `INTERNET` permission. The iOS app contains no network path or network
dependency, and release checks must verify that property. iOS does not provide the same manifest
denial as Android. Both apps guide the user to airplane mode with radios off and show the available
state honestly. Updates and initial installation happen before the phone returns to offline use.
The Frostsnap app does not speak the offline envelope, and phone support in that app is outside
this plan.

## Flows

1. Setup checks hardware protection, shows Strong or Standard and requires a phone PIN. It offers
   an optional device password through the app keypad, checks offline setup and pairs by QR.
2. Keygen starts in the wallet. Each phone scans requests, shows the wallet name, threshold and
   check code, and returns the earlier keygen QR replies. After finalizing the share, the phone
   shows the backup words. User confirmation or an explicit skip then commits a reply-ready mark.
   The phone returns the final exchange-4 QR reply carrying `GenerationNonces` only after that
   committed decision. If the phone restarts before the first-address check, it rebuilds that
   reply from the current live generation.
3. Signing shows amounts, full addresses, change and the fee from Rust's validated transaction
   view. The user confirms with a hold and authenticates before the phone shows its reply QR.
4. Restore accepts backup words through the app keypad, with completion from `frost_backup`'s
   word list. The phone checks the backup and consolidates the share with the wallet.
5. Erase requires a hold confirmation, deletes the hardware key and removes stored state. A later
   setup creates a new identity.

## Builds

The Android app's minimum version is Android 11, API 30, subject to validation of the chosen
Keystore policy. `cargo-ndk` builds `arm64-v8a` and `x86_64`. The only Android dependencies are
AndroidX core, Compose and CameraX around the Rust bridge. The app has no Play Services or
analytics dependencies. Pinned Rust and Gradle builds must reproduce the published APK. F-Droid
metadata and direct APK releases are part of the Android release work.

The iPhone app shares the same pinned Rust core and QR implementation. The iOS phase settles the
iPhone app's minimum iOS version, distribution and signing process. Build verification must
distinguish reproducible app contents from Apple's signing and distribution steps.

## Phases

Phase 8b's offline envelope lands before phone integration. These phases are for the phones and
are separate from the wallet phases. [The roadmap](../roadmap.md#next) orders the wider plan. In
that plan, the shared PSBT exchange comes after the phone apps and before GrapheneOS setup. None of
these apps is in a release yet.

1. **Android foundation.** Review Secrets in memory first. Then build the Rust bridge, the app
   shell, the hardware checks and the Strong and Standard paths. Add sealing, the secure keypad and
   lifecycle wiping. Rust tests and bridge tests run on the host. Emulator tests cover refusal and
   emulated paths, and physical phones verify hardware authentication and assurance.
2. **QR.** Link `ofw-qr` from the wallet workspace. OpenFROST wrote `ofw-qr` from scratch under
   the wallet's dependency rule, using phase 8c's limits and tests as the model. Add CameraX input
   and animated display. Test against the core's coordinator. Tests cover oversized input, dropped
   and reordered frames, wrong requests, stale replies and allocation limits. Fuzz the envelope and
   QR decoders.
3. **Android flows.** Complete keygen, signing, backup and restore against a scripted coordinator.
   Then complete the flows against OpenFROST Wallet as the wallet's envelope and PSBT support
   lands. Test TalkBack, large text, background and lock events, erase, crash recovery and nonce
   persistence. Publish user docs and reproducible APK checks.
4. **iOS.** Review the Secure Enclave and memory design. Build the native bridge and screens. Reuse
   the core and QR tests. Test all flows on physical iPhones. Verify VoiceOver, capture handling,
   storage exclusion, authentication and app lifecycle before release.
5. **Setup.** Build `openfrost-phone-setup` for supported Pixels after the shared PSBT exchange.
   Make it a command-line program first and a wallet wizard later. The setup flow below is part of
   the program's release checks.

## Setup

The planned setup program installs GrapheneOS and the Android signer app in these steps.

1. It checks the phone model, downloads official GrapheneOS factory images and verifies their
   signatures.
2. Before it unlocks or flashes the phone, it explains that the process will wipe the phone. It
   then requires the user's confirmation.
3. It guides the user through OEM unlocking, the phone's unlock and lock confirmations, and the
   first-boot wizard.
4. It flashes the verified images and re-locks the bootloader.
5. It checks the signer APK's hash against the verified reproducible release, then installs the
   APK.
6. It turns off USB debugging and passes control to the app's setup screens.

The program verifies the final bootloader and installation state and stops on a failed check. It
never creates, restores or handles a share on the computer. Keygen still happens between the phone
and wallet by QR after installation. The program is not an iPhone installer.
