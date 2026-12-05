# Phone signers

OpenFROST's reference signers are planned apps for Android and iPhone, sharing the Rust
`signer-core`. This design records the direction chosen on 2026-12-05. The apps are not built
in this checkout. Android comes first, then iOS. The shared PSBT signing exchange precedes the
phone setup program.

## Intent

Each phone holds one FROST key share and stays offline. It communicates with OpenFROST Wallet
initially through animated QR codes, shown and scanned through the screens and cameras. The phone's
security hardware protects the share at rest. A stolen phone alone cannot spend from a wallet
whose threshold requires another independently held share.

Phones already have security chips, screens and cameras, and many people already own a phone.
The egui laptop app is parked, because its GUI library copies secrets that it can't wipe. Its
code still builds and tests, but it isn't for real funds.

## Assurance

The app shows its assurance level at setup and on its home screen, with an explanation of the
protection actually available. It never treats software-only key storage as hardware protection.

| Level | Hardware | Meaning |
| --- | --- | --- |
| Strong | Android uses StrongBox. | A dedicated security chip protects the storage key. |
| Strong | iPhone uses the Secure Enclave. | Dedicated security hardware protects the storage key. |
| Standard | Android uses TrustZone only. | A trusted execution environment protects the storage key, with less hardware isolation than StrongBox. |

Android with TrustZone is a supported Standard path, not a developer-only exception. Setup
explains the difference before a share is created or restored. A phone without usable hardware
protection refuses to create or restore a share. The app checks the selected key's actual
security level, rather than inferring protection from the phone's model.

A wallet should hold at most one Standard signer. At setup on a Standard phone, the signer shows a
plain warning that the user must acknowledge. The phone has no separate security chip, and a
wallet should never hold two phones like it. The signer shows its level on its home screen and in
its pairing reply. OpenFROST Wallet warns at keygen when two or more signers are Standard, and the
user must confirm to continue
([decision 31](../decisions.md#31-warn-against-two-standard-signers-in-one-wallet)).

A Pixel with GrapheneOS is the recommended maximum-security setup. Stock Android with StrongBox
is also supported. The first test phone is a Pixel 7 with Titan M2. The supported-model list must
track current GrapheneOS support, and setup must refuse unsupported images.

Strong and Standard describe storage protection. Neither rating means that an exploited phone
OS cannot read an unsealed share. Phones with the same app still share risks in that app, and
several shares on one phone do not provide independent protection.

## Architecture

- `signer-core` owns the FROST flows, nonces, identity and sealed state for both platforms.
  FROST logic stays in `frostsnap_core`. Fixes to `frostsnap_core` and `frost_backup`, including
  secret wiping, go openly into the pinned OpenFROST fork. No upstream Frostsnap changes are planned.
- A planned `signer-android` crate provides a narrow JNI bridge. Kotlin and Jetpack Compose
  draw ordinary screens. Custom views handle secret entry and display. CameraX passes grayscale
  camera planes into Rust.
- A planned iOS bridge exposes the same core through a narrow C interface. Swift draws native
  screens, while custom input and drawing keep secrets out of ordinary text fields and strings.
  The system camera API supplies frames to the shared decoder.
- A planned `signer-qr` crate takes phase 8c's UR codec and QR decoder out of `signer-laptop`,
  including size limits and fuzz targets. Both apps use the same codec and test vectors.

Pairing, keygen, backups, restore and nonce top-ups use phase 8b's offline envelope, carried by
animated `ur:frost-envelope` QR codes. Pairing uses the envelope's Hello and signer name.
Envelope validation binds replies to the right request and signer. It caps messages and decoded
envelopes before allocating large buffers. UR parts are checked before fountain decoding.
Backup words never travel by QR.

Signer Protocol v1 and the Nostr Coordination Protocol stay unchanged. Phones initially have no
file or USB transport for wallet messages. Wallet-side files must be displayed as QR before a
phone can read a request. Remote wallets use Nostr on their coordinators, never on the phone signer.

## Signing exchange

Every offline signer will sign PSBT style in one round trip, like Coldcard with Sparrow. The
wallet sends a PSBT with OpenFROST fields and the signer returns the same PSBT with its signature
share added. The wallet combines the shares, finalizes the transaction and broadcasts.

The container follows BIP 174, or BIP 370 if needed. OpenFROST's FROST fields are modelled on
BIP 373's MuSig2 fields and carry the signer id, the chosen nonce-stream index, aggregate nonce
data and the session binding. They use proprietary type `0xFC` with the `openfrost` prefix until
a FROST PSBT standard exists. An open spec at `doc/protocol/frost-psbt.md`, with test vectors, is
planned so other manufacturers can implement the exchange. The spec and fields are not yet shipped.

One round trip is enough because nonces are pre-committed in nonce streams. The core must refuse
any nonce index it has already used, and persist nonce state before returning a signature share.
The known rollback problem still needs the fix described in [the roadmap](../roadmap.md#limitations).

Animated QR uses UR `crypto-psbt`. File exchanges use `.psbt` files on a USB stick or SD card.
Phone signers use QR initially, while Signer OS supports both QR and files. Pairing, keygen,
backups, restore and nonce top-ups stay in the offline envelope because PSBT has no key-creation
flow. This plan changes the signing container without changing Signer Protocol v1.

Unknown PSBT fields are refused, never ignored. The signer shows the decoded transaction
from the PSBT's unsigned transaction and input data, checked by the core. The screen shows
amounts, full addresses with change marked, and the fee before the user confirms.

## Separation from the wallet

The wallet and a signer are never the same device. The wallet is online, and the signer's screen
is the one the user trusts. A share on the wallet's phone would be exposed to everything that
phone connects to, and malware there could show one transaction and sign another.

- The wallet never holds a share, and no setting changes that.
- The signer app refuses to hold a share on a phone that has OpenFROST Wallet installed. On
  Android it checks with a manifest `<queries>` entry for the wallet's package. On iPhone it checks
  with `canOpenURL` against the wallet's URL scheme.
- Signing is blocked while Wi-Fi or mobile data is on. The app says plainly how to turn on
  airplane mode.

Signers never talk to each other. Each one talks only to the wallet, and one wallet can mix
signers for one transaction. Frostsnap devices connect over USB, phone signers by QR, and remote
coordinators over Nostr. A later mobile wallet starts on Android and runs on the user's everyday
phone. Its signers are always other devices, reached by QR, by an opt-in NFC tap from Android
signers, or by USB-C to Frostsnap devices on Android.

### Signer OS

[OpenFROST Signer OS](../roadmap.md#signer-os) brings PC laptops back as dedicated signers with
`ofw-ui`, TPM sealing to measured boot and no network drivers. It shares the Rust core and PSBT
exchange, using webcam QR or files, and can join the same wallet as phone and Frostsnap signers.

## Secrets in memory

This section must be reviewed before code touches key material. Implementation reviews must
trace every secret across Rust, platform bridges, rendering, authentication and storage.
Unresolved platform details below must be settled in this section before their implementation.

### Ownership

The secrets are the key share, its backup words, FROST nonce seeds and ratchet state, the device
identity key, the sealing key and an optional device password. Rust owns these values in wiping
types such as `zeroize` buffers. The phone PIN stays in the operating system's authentication
screen and is never passed to the app.

Kotlin and Swift must not hold secrets in immutable strings, ordinary text fields or clipboard
contents. An in-app keypad sends tap indices to Rust for backup entry and the optional device
password. No keyboard app or autofill service receives a secret. JNI and C calls lend bounded
buffers and never return a secret string.

For Android backup display, Rust fills a short-lived `CharArray`, the custom view draws with
`Canvas.drawText(char[], ...)`, and the array is wiped immediately. Review must account for
runtime and renderer copies, because wiping the original array alone is not proof that every
copy disappeared. The iOS drawing path needs the same review for Swift, framework and glyph
buffers before implementation. Neither platform may claim that managed memory can always be wiped.

### Sealing

The security chip protects a non-exportable key used to unlock sealed state. The FROST share
itself is unsealed into Rust for signing, and FROST does not run inside StrongBox or the Secure
Enclave. A storage copy must remain useless without the original phone's hardware key and its
required user authentication.

On Android, the proposed construction creates a non-exportable HMAC-SHA256 key in Android
Keystore, requesting StrongBox where available and explicitly selecting TrustZone otherwise.
Its HMAC over the state's salt is combined through HKDF with Argon2id of the optional device
password. The key requires device authentication and an unlocked phone. The exact authentication
policy and supported hardware operations must be validated on each supported Android version
before code. There is no silent fallback to a software key or weaker authentication.
[Android Keystore](https://developer.android.com/privacy-and-security/keystore) describes the
hardware levels and authentication controls.

Android setup verifies available key attestation, including the trust chain, security level and
verified boot state. It requires a locked bootloader and an approved verified-boot key, with
Google and GrapheneOS keys pinned with their sources for supported Pixels. Other supported
Android models need an explicit reviewed boot-key policy. HMAC keys do not themselves provide an
asymmetric key attestation certificate. The design review must specify the attested key and how
its evidence relates to the actual sealing key, rather than treating a separate certificate as
proof of that HMAC key's properties.
[Android's attestation format](https://source.android.com/docs/security/features/keystore/attestation)
defines the evidence available. Validation happens offline with bundled trust data and must
explain any limits on freshness or provisioning before setup can continue.

On iPhone, a non-exportable Secure Enclave key gates unsealing, with device authentication and
keychain access restricted to this device while unlocked. The planned construction uses the
platform's P-256 key agreement support to protect the sealing key. It does not import a FROST
share into the enclave. The wrapping format, authentication policy, optional device password
and buffer ownership need review before iOS code.
[Apple's Secure Enclave guidance](https://developer.apple.com/documentation/security/protecting-keys-with-the-secure-enclave)
describes the key restrictions. iOS does not promise Android's boot-key attestation flow.

State uses ChaCha20-Poly1305 through the shared core's sealed log in app-private storage. Android
sets `android:allowBackup="false"` and excludes app data through data-extraction rules. iOS
excludes sealed state from backups and uses device-only keychain protection. Hardware binding
is not rollback protection. Never restore or copy old state. Restore a share from its backup
words onto a new signer, and resolve the known nonce rollback problem in the pinned fork before
claiming protection against state rollback.

### Lifetime

Locking, backgrounding or an idle timeout wipes all app-owned secret buffers in Rust and the
bridges, cancels pending approvals and returns to the authentication screen. Error paths and
partial setup must wipe the same buffers. Nonce state is persisted before a signature share
leaves the phone. Erasing deletes the hardware key and removes sealed state. Flash storage cannot
promise physical overwrite of every old block, so destroying the hardware key is essential.

Android sets `FLAG_SECURE` on every window to block screenshots, recording and recent-app previews.
iOS hides sensitive content when backgrounded and when capture is detected. The iOS design must
state that capture detection does not guarantee prevention of every screenshot. Neither phone
can prevent another camera from photographing its screen.

Release builds have no app-data logging, crash uploads or analytics. Camera frames contain
requests and replies, not backup words. TalkBack or VoiceOver speaks a backup word only when the
user explicitly asks. The review must document that this action exposes the word to the
accessibility service and nearby listeners.

### Limits

An exploited OS can read app memory while the share is unsealed and can interfere with the
screen. On-screen confirmation is required but cannot repair an already compromised OS.
Independent signers and the wallet threshold limit the damage from one stolen or compromised
phone. A security chip does not make an unsupported or compromised OS safe.

## Network

The Android manifest has no `INTERNET` permission. The iOS app contains no network path or
network dependency, and release checks must verify that property. iOS does not provide the same
manifest denial as Android. Both apps guide the user to airplane mode with radios off and show
the available state honestly. Updates and initial installation happen before the phone returns
to offline use. The Frostsnap app does not speak the offline envelope, and phone support in that
app is outside this plan.

## Flows

1. Setup checks hardware protection, shows Strong or Standard, requires a phone PIN, offers an
   optional device password through the app keypad, checks offline setup and pairs by QR.
2. Keygen starts in the wallet. Each phone scans requests, shows the wallet name, threshold and
   check code, and returns QR replies. It then shows the backup words and requires confirmation.
3. Signing shows amounts, full addresses, change and the fee from Rust's validated transaction
   view. The user holds to confirm and authenticates before the phone shows its reply QR.
4. Restore accepts backup words through the app keypad, with completion from `frost_backup`'s
   word list. The phone checks the backup and consolidates the share with the wallet.
5. Erase requires a hold confirmation, deletes the hardware key and removes stored state. A
   later setup creates a new identity.

## Builds

Android starts at Android 11, API 30, subject to validation of the chosen Keystore policy.
`cargo-ndk` builds `arm64-v8a` and `x86_64`. Android dependencies are limited to AndroidX core,
Compose and CameraX around the Rust bridge. There are no Play Services or analytics dependencies.
Pinned Rust and Gradle builds must reproduce the published APK. F-Droid metadata and direct APK
releases are part of the Android release work.

The iPhone app shares the same pinned Rust core and QR implementation. Its minimum iOS version,
distribution and signing process are settled during the iOS phase. Build verification must
distinguish reproducible app contents from Apple's signing and distribution steps.

## Phases

Phase 8b's offline envelope lands before phone integration. These are phone phases, separate
from wallet phases. [The roadmap](../roadmap.md#next) orders the wider plan, including the shared
PSBT exchange after the phone apps and before GrapheneOS setup. None of these apps is shipped.

1. **Android foundation.** Review Secrets in memory, then build the Rust bridge, app shell,
   hardware checks, Strong and Standard paths, sealing, secure keypad and lifecycle wiping.
   Rust tests and bridge tests run on the host. Emulator tests cover refusal and emulated paths,
   and physical phones verify hardware authentication and assurance.
2. **QR.** Extract phase 8c into `signer-qr`, add CameraX input and animated display, and test
   against the core's coordinator. Tests cover oversized input, dropped and reordered frames,
   wrong requests, stale replies and allocation limits. Fuzz the envelope and QR decoders.
3. **Android flows.** Complete keygen, signing, backup and restore against a scripted coordinator,
   then OpenFROST Wallet as its envelope and PSBT support lands. Test TalkBack, large text,
   backgrounding, locking, erase, crash recovery and nonce persistence. Publish user docs and reproducible APK checks.
4. **iOS.** Review the Secure Enclave and memory design, build the native bridge and screens,
   reuse the core and QR tests, and test all flows on physical iPhones. Verify VoiceOver, capture
   handling, storage exclusion, authentication and app lifecycle before release.
5. **Setup.** Build `openfrost-phone-setup` for supported Pixels, first as a command-line program
   and later as a wallet wizard, after the shared PSBT exchange. The setup flow below is part
   of its release checks.

## Setup

The planned setup program installs GrapheneOS and the Android signer app. It checks the phone
model, downloads official GrapheneOS factory images and verifies their signatures. Before
unlocking or flashing, it explains that the phone will be wiped and requires confirmation.
It guides OEM unlocking, the phone's unlock and lock confirmations, and the first-boot wizard.
It flashes the verified images and re-locks the bootloader, then installs the signer APK after
checking its hash against the verified reproducible release. It turns USB debugging off and
hands over to the app's setup screens.

The program verifies the final bootloader and installation state and stops on a failed check.
It never creates, restores or handles a share on the computer. Keygen still happens between the
phone and wallet by QR after installation. It is not an iPhone installer.
