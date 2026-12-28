# ofw-keyslot

This page covers the keyslot crate in `wallet/crates/ofw-keyslot`. The crate implements the
format 1 keyring, derivation, HPKE wraps and sealed slot sets from design 24. It also implements
enrollment, atomic changes, cleanup and the monthly re-key timer from designs 24 and 21. Designs
21 and 24 are OpenFROST design notes that this repository doesn't hold yet, so this page states
each rule that the code uses.

The crate builds with `#![cfg_attr(not(test), forbid(unsafe_code))]`, so shipped builds contain no
unsafe code. Tests allow one unsafe read inside the drop hook of `Wiped<T>` to prove that dropping
a guarded value zeroes every byte.

## Format (`format/`)

The keyring stores public metadata, one HPKE wrap per slot and one sealed slot set. Every integer
uses little-endian byte order, and every P-256 point uses 65-byte SEC1 uncompressed encoding
starting with `0x04`.

- **Header.** The 120-byte header `H` starts with magic `OFKR`, format byte `1`, platform byte
  (`1` phone, `2` desktop wallet, `3` optional Mac signer), 16-byte `store_id` and
  65-byte `sender_pk`. The first 87 bytes form the static header `H_s`. The tail holds
  `generation` (`u64`), `state_gen` (`u64`), 16-byte `binding_id` and `slot_count` (`1..=16`).
- **Records.** Each slot record carries a 16-byte `slot_id`, a `factor_count` (`1..=7`), factor
  entries in canonical order, a 65-byte HPKE `enc` point and a 48-byte `ct` ciphertext. Slot
  records strictly increase by `slot_id`. The slot description `D_i` holds `slot_id`,
  `factor_count` and the encoded factor entries.
- **Factors.** Format 1 defines kinds `0x01` (phone PIN), `0x02` (fingerprint), `0x03` (password),
  `0x04` (security key), `0x05` (Touch ID) and `0x06` (keychain). Entries strictly increase by kind
  and then by 32-byte salt. A slot holds at most one entry per kind, except security keys, which
  allow up to four entries.
- **Params.** Kinds `0x01`, `0x02` and `0x06` take zero parameter bytes. Kind `0x03` takes 13
  bytes carrying algorithm `1` (Argon2id v0x13) and the pinned parameter set (65,536 KiB, 3 passes,
  4 lanes). Kind `0x04` carries UV mode, transports, AAGUID, credential public key and a credential
  identifier of 1 to 1,023 bytes. Kind `0x05` carries a 65-byte Enclave public key.
- **Validation.** `Keyring::parse` treats every byte as hostile. Callers must pass this build's own
  `Platform` in `expected_platform` (and in the `platform` argument of `start` and `Store::create`).
  `Keyring::parse` refuses files above 192 KiB, trailing bytes, non-zero `binding_id` on desktop
  and invalid P-256 points. It also refuses `generation == 0`, `state_gen == 0`,
  `state_gen > generation` and platform-disallowed kinds. `FormatError` names the failing field and
  never prints input bytes. On the phone the parser accepts an all-zero `binding_id`, although
  every phone change that makes a `binding_id` draws the value from the entropy path. A later
  version may refuse an all-zero `binding_id` on the phone.

## Derivation (`derive/`)

Every domain label consists of ASCII bytes without NUL. Every formula appends one `0x00` separator
after the label, except the domain tags for RFC 9380, which have no separator.

- **Messages.** `factor_message` builds the 91-byte message `L_hmac || 0x00 || store_id || slot_id
  || kind || salt`. `bind_message` builds the 74-byte message `L_bind || 0x00 || store_id ||
  binding_id || slot_id`. `psk_id` builds the 60-byte `L_psk || 0x00 || binding_id || slot_id`.
- **Slot keys.** `slot_transcript` hashes `L_slot || 0x00 || H_s || D_i` with SHA-256 to get `T_i`.
  `slot_seed` runs HKDF-SHA256 with salt `T_i`, the concatenated factor outputs in canonical order
  and info `L_seed || 0x00` to produce a 32-byte `SlotSeed`. `derive_slot_keypair` passes the seed
  to RFC 9180 `DeriveKeyPair` for DHKEM(P-256, HKDF-SHA256), while enrollment calls
  `derive_slot_public_key` to drop the slot private key inside the helper and return only
  `RecipientPk`.
- **Store keys.** `derive_state_key` runs HKDF-SHA256 with salt `store_id`, IKM `master_key` and
  info `L_state || 0x00`. `derive_slot_set_key` runs HKDF-SHA256 with salt `r`, IKM `master_key`
  and info `L_set || 0x00 || store_id`. Every `Hkdf<Sha256>` instance sits in `Wiped`, and the
  crate zeroizes every extracted PRK at once.

## Wraps (`wrap/`)

Wraps use HPKE (RFC 9180) with DHKEM(P-256, HKDF-SHA256) (`0x0010`), HKDF-SHA256 (`0x0001`) and
ChaCha20-Poly1305 (`0x0003`). Signer wraps use `mode_auth_psk` (`0x03`) with the 32-byte binding
answer as PSK and `psk_id`. Desktop wraps use `mode_auth` (`0x02`).

- **Transcript binding.** Every wrap passes `info = L_wrap || 0x00` and `aad = H || T_i`. Changing
  the header, generation, factor list, salt or parameters breaks decryption.
- **Ephemeral keys.** `seal_wrap` draws 32 fresh bytes under `Draw::WrapEphemeral` into a `Secret`
  wrapped by `EphemeralRng`. `EphemeralRng` hands those bytes to `hpke` once, wipes the buffer and
  panics with a fixed message on any unexpected call. `hpke` 0.13.0's `Kem::gen_keypair`
  (`hpke/src/kem.rs`) makes one 32-byte `fill_bytes` call and then runs deterministic
  `derive_keypair`. Any `hpke` upgrade must re-check that behavior, because a second call or a
  different length panics.

## Slot set (`slot_set/`)

The sealed slot set starts with a 32-byte random `r`. ChaCha20-Poly1305 seals the plaintext with
`slot_set_key`, a 12-byte zero nonce and `aad = H`. Each seal draws a new `r`, so no key and nonce
pair repeats.

- **Plaintext.** The plaintext holds format byte `1`, `generation`, `state_gen`, `binding_id`, the
  32-byte big-endian `sender_sk`, `slot_count` and `(slot_id, T_i, recipient_pk)` for each slot in
  keyring order. The plaintext lives in a fixed 1,874-byte `Secret`.
- **Checks.** `open_slot_set` decrypts the slot set and immediately drops the `ChaCha20Poly1305`
  cipher and `SlotSetKey` before parsing or checking the plaintext. `parse_and_verify` then checks
  that header fields match and that `sender_sk` reproduces `sender_pk`. It confirms every slot
  matches keyring order and `T_i`, and decodes every `recipient_pk` on P-256. Finally, it compares
  the opening slot's derived `pk_i` against `recipient_pk` in constant time.

## Password (`password/`)

`Password` holds 8 to 64 printable ASCII bytes (`0x20..=0x7E`) inside a fixed 64-byte `Secret`.
`derive_password_output` runs Argon2id v0x13 with the pinned parameter set into a preallocated
`FactorOutput`. Working memory lives in `GuardedBlocks`, which allocates `params.block_count()`
blocks once and zeroizes every block on drop.

## Security keys and Touch ID (`hardware/`)

Pass a `HardwareKeystore` in `Env::keystore`. Its base handles the phone keystore or
the desktop keychain. Use `NoKeystore` as the base when neither is needed. The two
optional adapters serve all the slots in the store. Before any key,
credential, prompt, draw or password derivation, create, add, replace and open check
that every adapter the slot needs is present, and that the Mac signer has an Enclave.
A missing one gives `KeyError::Unavailable`. Enrollment makes the platform keys before
the credentials, so a root that can't keep the pending record refuses before the user
touches a security key. The public `FactorId` contains the checked platform,
store id, slot id and full salt. Everything read from a keyring is untrusted until
the wrap and slot set open.

### Security key (0x04)

Supply [`ofw_fido::KeyslotClient`](ofw-fido.md#connecting-a-keyslot) as the security key adapter.
Use `NewFactor::SecurityKey { require_uv: true }` unless the user opts out of verification.
Each slot can hold up to four keys. The crate rejects equal salts,
creates the credentials in the caller's order, each with its own verification setting, and then
sorts the complete entries by salt. `SecurityKey::create` returns the actual verification path
(off, FIDO PIN or built-in), transport bits (NFC and USB), AAGUID, uncompressed P-256
public key and credential id. The id must have 1 to 1,023 bytes. The adapter checks
its length before copying. The crate checks all fields with restrictions before the
first assertion or serialization. Parsing checks the exact remaining length before
copying the id.

Each `SecurityKey::assertion` must run a new CTAP 2.1 exchange. The input to
`hmac-secret` is SHA-256 of `openfrost/keyslot/v1/fido-salt`, one zero byte, store id,
slot id and salt, in that order. The verified 32-byte result goes straight into
`FactorOutput`. Enrollment makes two independent assertions. The second opens
the serialized candidate. Failed enrollment can leave an unused non-discoverable
credential on the device.

### Touch ID (0x05)

Use `NewFactor::TouchId` and a `SecureEnclave` adapter. The wallet names the key with
`FactorId::touch_id_tag()`, the same application tag as `keychain_names` uses for
those ids and salt. Create a fresh device-only P-256 key with private key usage and
`biometryCurrentSet`. Reject collisions. Fingerprint edits invalidate this factor.

The slot stores only the 65-byte uncompressed public key as parameters. Before each
agreement the crate checks the public key under the tag. The adapter must check
the actual handle again. RustCrypto's vendored `p256` 0.13.2 with `hash2curve`
computes the peer from `store_id || slot_id || salt` using RFC 9380
`P256_XMD:SHA-256_SSWU_RO_`. The exact domain tag is
`openfrost/keyslot/v1/touch-id-peer` with no trailing zero. The adapter prompts
for each agreement and writes the raw ECDH x-coordinate into the 32-byte wiped
output. A short, long or all-zero answer fails. Both enrollment passes and later
opens compute the peer again.

Rollback tracks successful inserts, including a malformed public key returned after
insertion. A removal or replacement requires the adapter before staging. After
commit and state adoption, step 7 uses the old authenticated tag and public key
to delete only that key and verify absence. Every copy using the key loses access
through that slot. A failed retirement locks the session. A rollback that cannot
verify deletion reports `EnclaveRollback`. If keychain rollback also fails,
`KeychainRollback` takes precedence, and `ChangeError::has_pending_enclave()` says that
Enclave keys are pending too. The [pending record](#pending-enclave-keys-pending) keeps
the name of every key whose deletion isn't verified, also after a crash, a guard refusal
or an uncertain rename. The crate never sweeps other wallet keys by prefix.

## Mac signer (platform 3)

The `mac-signer` Cargo feature is **off by default**. It enables `Platform::MacSigner`
and the binding role for the Enclave adapter. Without it the parser returns
`UnknownPlatform` for code 3. The profile is conditional on signed hardware tests
([decision 56](../decisions.md#56-give-the-mac-signer-a-separate-chip-bound-keyring-profile)).

- A slot holds one to six factors. It allows one password, up to four security keys
  and one Touch ID key. The signer uses the RP id `openfrost:signer` and the Touch ID
  tag `org.openfrost.signer.ks.<store>.<slot>.<salt8>`. Ids use lowercase hex.
- Each create or re-key draws a fresh nonzero 16-byte `binding_id`. Adds retain it.
  The adapter inserts a non-biometric device-only key under
  `org.openfrost.signer.bind.<binding_id>`. It must support private key usage
  without prompting while the device is unlocked.
- For each slot, hash `store_id || binding_id || slot_id` to P-256 under
  `P256_XMD:SHA-256_SSWU_RO_` with domain tag `openfrost/keyslot/v1/bind-peer`
  and no trailing zero. Use the raw ECDH x-coordinate as the 32-byte binding
  answer. Every wrap requires AuthPSK. Its PSK id uses
  `openfrost/keyslot/v1/psk-id || 0x00 || binding_id || slot_id`.
- The Mac uses the same version floor checks as the desktop wallet, but its floor backend is
  mandatory. Without `env.floor`, create, open, every change and cleanup refuse with
  `FloorError::Unavailable` and change nothing. The signer uses `RekeyClock` for monthly re-keys.
  Re-keying uses the stored recipient keys. It needs no new Touch ID or CTAP assertion for unchanged
  slots.
- The store pins the public key of its binding key when it creates or opens the keyring, and a
  re-key replaces the pin. Every later binding answer reads the public key once and refuses another
  one with `KeyError::Voided`, so a key swapped during a change commits nothing. An open has no pin
  yet. It takes the public key under the tag, and only the right key gives the PSK that opens the
  wrap. A re-key retires the pinned identity, so it works even when the old key is already gone.
- Step 7 deletes the previous binding key by tag and public key and checks absence. An uncertain
  rename preserves both keys, and the [pending record](#pending-enclave-keys-pending) lists them
  until an unlock proves which one is retired. Verified deletion protects file-only copies. Anyone
  who captured a binding answer still has that input.
- Before enabling this profile, test noninteractive raw ECDH, reboot and update
  persistence, lock behavior, biometric invalidation, access groups and verified
  deletion on signed hardware. Confirm the RP id and USB HID flow on real keys.

## Pending Enclave keys (`pending/`)

A change can create or retire an Enclave key and then stop before the deletion is verified.
The file `enclave-pending` in the store root remembers these keys on the desktop and on the Mac
signer. The `SecureEnclave` trait has no listing method. Copies of a desktop wallet share one tag
prefix, so a sweep by prefix could delete a key that another copy needs. A sweep from a wrong or
empty Mac signer root could delete the only binding key.

### Bytes (`OFWPEND1`)

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 8 | magic, ASCII `OFWPEND1` |
| 8 | 1 | platform: `0x02` desktop, `0x03` Mac signer |
| 9 | 16 | store id |
| 25 | 1 | origin: `0x01` written by `Store::create`, `0x02` written by a later change |
| 26 | 1 | number of entries, 1 to 64 |
| 27 | | entries in ascending order of their tag bytes, no tag twice |
| end | 32 | SHA-256 of every byte before it |

Each entry is kind (1 byte), tag length (1 byte, 1 to 128), tag and public key (65 bytes).

- **Created, `0x01`.** This root asked the Enclave for a new key under the tag. The public key is
  65 zero bytes.
- **Retiring, `0x02`.** A keyring of this store named this tag and this uncompressed P-256 public
  key.

A tag must have one of its platform's exact forms, and a `ks` tag must carry the record's store id.
The parser refuses a file over `MAX_PENDING_LEN` (12,539 bytes) before it reads anything else. It
refuses every other deviation, and a record is never written without an entry.

### When the record is written

A re-key records the keys it will retire before it stages anything. `EnclaveKey::create` records a
new tag before it calls the Enclave. If the write fails, the change stops and makes no key. So at
every instant, each key that exists is named by the keyring or by the record. A change that would
pass 64 entries returns `ChangeCause::PendingBacklog` before it creates anything. An invalid record
stops only a change that writes the record, with `ChangeCause::PendingRecord` and before the commit.
On the desktop, a change that neither creates nor retires a Touch ID key writes no record. A monthly
re-key and a password-only add are examples. Such a change commits first. Step 7 then reports
`ChangeError::Cleanup(CleanupIssue::PendingRecord)` and the session is locked, but the new keyring
opens as usual. After an unlock with fresh factors, `Store::forget_pending_record` deletes an
invalid record and refuses a valid one. The app must warn that older keys may remain.

### The settle rule

Settling reads the record and handles each entry, binding keys first.

1. If the live keyring names the tag, drop the entry and leave the key alone.
2. Otherwise delete the key and check that the Enclave no longer finds it. Then drop the entry.
3. Keep an entry whose deletion failed or panicked, and continue with the others.

Settling then writes the smaller record or deletes the file. An invalid record, or one of another
platform or store, deletes nothing and reports `CleanupError::PendingRecord`.

Outside an erase, the live keyring is authenticated by an open slot set, byte for byte on disk and
durable. An erase has its own rule. A `keyring` that parses is enough, nothing opens it, and the
keys that it names go too. Settling runs at these points only.

- **Step 7 of every change**, after the floor and disk checks and before the floor raise.
- **`Store::open` cleanup**, after the same checks. A failure stays in `Store::cleanup_issue()`, and
  the next unlock tries again. After an uncertain rename, the keyring that opens decides.
- **Rollback before the rename**, once the ownership guard passes. The old keyring decides. A
  `create` has no old keyring. It settles only a record that carries the store id it has just drawn,
  after it has confirmed that no keyring was committed.
- **`erase_enclave_keys`**, below.

### A root with a record and no keyring

A missing keyring proves nothing. A moved file or a partial restore can bring it back, and nothing
can restore a deleted Enclave key. So `start` deletes no Enclave key. It returns
`StartError::PendingRecord` so that the app can offer to restore the keyring. `Store::create`
refuses such a root with `ChangeError::PendingRecord` for both origins and for an invalid record.
A record from an interrupted `create` can still name live keys, because the rename may have
succeeded before the record was settled. If the user has no keyring to restore, the app asks for
confirmation and runs its erase before it creates a store. That erase deletes the record but no
Enclave key, as the next section explains.

### Erase

`erase_enclave_keys(env, platform)` deletes an Enclave key only when a readable keyring of this
platform proves which store the caller erases.

- **With a readable keyring**, it deletes and verifies every Enclave key that the keyring names, then
  every key in a valid record with the same platform and store id, and then the record. It acts on
  no entry of any other record and only deletes that file.
- **Without one**, when `keyring` is absent or doesn't parse, it deletes no Enclave key. The record
  isn't authenticated and can come from a copy or from another store, whose keyring may still need
  its keys. It deletes only `enclave-pending` and its temp file, so that `Store::create` can follow.
  It needs no Enclave adapter for that.
- **When reading `keyring` fails**, it returns the error and changes nothing.

Without a readable keyring, the keys of an interrupted `create` or of the lost store can therefore
stay in the Enclave without use, and nothing names them any more. The app must tell the user so
before it erases. `pending_enclave_tags` lists the recorded tags until then.

The caller runs the erase under its own durable erase record, before it removes `keyring`, and
repeats it after an error. On the desktop the caller must first hold the ownership proof that
design 24 demands for `pwslot` items, because copies of a wallet share these keys.

### Security limits

- The record is **not authenticated**. The digest only finds damage. An entry is only a candidate
  for deletion, and no settle deletes a key that the authenticated keyring names. A writer of the
  folder can add an entry for a key of this store that this keyring doesn't name. For the Mac signer
  that writer can also name any signer binding key. Such a writer can remove entries too, so that
  the crate forgets a retirement.
- A folder copied during a change carries the entry for that change's new key. If the original
  commits and the copy is opened before the original raises the version floor, the copy deletes the
  new key. The floor closes the other copy cases.
- The crate can't find an orphan from an older build that kept no record, or one that an erase
  without a readable keyring left behind.

### What `ofw-storage` needs before it offers Touch ID

Its `HardenedRoot` uses the default `Root` methods, which hold no record and refuse to write one.
Its wallets therefore can't create an Enclave key. Before it offers Touch ID, it must implement
`read_pending`, `write_pending` and `delete_pending`, accept `enclave-pending` and
`enclave-pending.tmp` in its entry checks, and call `erase_enclave_keys` in its erase and in the
rollback of a wallet creation, each time before it removes `keyring`.

## Desktop keychain (`keychain/`)

A native keychain factor has kind `0x06`, a fresh 32-byte public salt and zero parameter bytes.
Its output is the 32-byte secret itself. The slot combines it with the other factor outputs in
canonical order. For example, the password output precedes the keychain secret even if the
caller supplied the factors in the other order. A slot can hold one keychain factor. Phone
keyrings reject this kind, and phone enrollment refuses it before any draw or platform call.

- **Names.** Call `keychain_names(store, slot, salt)`. Its `account()` returns
  `ks.<store>.<slot>.<salt8>`. Its `application_tag()` returns
  `org.openfrost.wallet.ks.<store>.<slot>.<salt8>`. Each id uses all 16 bytes. The suffix uses
  the first eight salt bytes. All three fields use lowercase hex. These fixed inputs give an
  85-byte account and a 106-byte tag. The adapter looks up each item by name.
- **Enrollment.** `enroll_keychain` returns the public `FactorEntry` and a separate
  `ofw_secret::Secret`. It draws the salt and secret from the caller's fallible `Entropy`.
  A draw error wipes any partial secret. An all-zero draw also fails with `EntropyError` to
  catch a generator that reported success without writing anything.
- **Slot changes.** Use `NewFactor::Keychain` with `Store::create`, `add` or `replace`. Supply
  `DesktopKeystore(&mut adapter)` in `Env::keystore`. The first pass derives the slot seed and
  passes the names, entry and a borrowed secret to `Keychain::deposit` once. The adapter must insert
  a new item and leave existing items intact on a collision. A failed deposit must leave no new
  item. The crate drops the secret immediately after the call. Before committing, enrollment opens
  the parsed candidate using a fresh `Keychain::read`. A failed read or wrap aborts enrollment. Only
  a successful deposit qualifies for guarded rollback. If staging unwinds, the crate locks the
  interrupted session before guarded rollback. A returned rollback error ends recovery. If rollback
  itself panics, the crate checks ownership again. If that check passes, the crate makes one more
  attempt to delete a pending native item and verify its absence. It never repeats file or alias
  cleanup. A failed or panicking retry leaves recovery to the adapter. The crate resumes the
  original panic even if dropping a secondary panic payload also panics. It drops that destructor's
  panic payload under a separate guard. If this second destructor also panics, recovery leaves its
  payload undropped to end a potentially endless chain. The crate disables rollback before rename.
  Only a failed rename with an unchanged keyring on read-back permits rollback again.
- **Unlock.** The crate lends the adapter a fresh 32-byte `Secret` buffer. The adapter checks
  the binary length before allocating or copying. It fills the buffer only for an exact match.
  It returns the actual length or an error. The crate checks the length before passing the
  buffer to `derive_keychain_output`, which consumes it without copying its bytes. A missing
  adapter gives `OpenError::FactorKey(KeyError::Unavailable)`. A missing item gives
  `KeyError::NotFound` and a wrong length gives `KeyError::InvalidSecretLength`, both inside
  `OpenError::FactorKey`. A wrong 32-byte secret gives `OpenError::WrapFailed`. The wrap tag
  checks all factors together. There is no check value for an individual factor.
- **Removal and replacement.** The change takes the exact item name from the old authenticated
  slot. A missing adapter stops the change before staging with
  `NotCommitted(Keystore(Unavailable))`, even if a password slot authorized it. After commit
  and state adoption, step 7 deletes that one item and calls `Keychain::contains` to check
  that it is gone. Every copy that used the same item loses that unlock.
- **Recovery.** Copies of a store share the service. An item absent from this copy may belong
  to another copy or an enrollment in progress. Open, add and a standalone re-key never
  sweep native accounts. A failed rollback that cannot confirm deletion returns
  `ChangeError::KeychainRollback` with the public store id, slot id, salt and a
  `DeletionIssue`, which names the keychain failure or says that the item remained.
  The cause records the staging or write failure. At the final creation floor check,
  `FloorExists` distinguishes an existing record from `FloorUnreadable`, which keeps the
  original floor error.
  A guard refusal or uncertain commit after deposit returns `ChangeError::KeychainPending`
  with the new item's identity and a `KeychainPendingCause`. Its `Damaged` and `Cleanup`
  cases instead name the old item when adoption failed or step 7 could not verify retirement.
  Both errors expose the account and tag through `ChangeError::keychain_names()`.
  Resolve the commit and check ownership across copies before deleting any item.
  For crashes or panics, the adapter needs its own record. Reopening cannot recover names
  from a keyring that omits the slot.
- **Platform boundary.** The caller implements `Keychain` for the unlock service
  `org.openfrost.wallet.unlock`. Only the new factor secret may cross outward at deposit.
  The adapter releases any platform buffers promptly. The crate makes no OS keychain calls.
  The desktop wallet still stores its keychain secret as a password slot's password.

## Changes (`store.rs`, `start.rs`, `open/`, `change/`, `commit.rs`)

- **Start.** Design 21's erase record and erase state machine will run before `start`, outside this
  crate. Callers pass this build's own `Platform` to `start`. `start` deletes `keyring.tmp`. When
  `keyring` is absent and a [pending record](#pending-enclave-keys-pending) exists, `start` deletes
  nothing else and returns `StartError::PendingRecord`. When both are absent, `start` erases only
  state directories named `state-` and exactly 16 hex digits of either case, and leaves every other
  `state-*` entry alone. It then syncs the root directory so the erasures and temp deletion survive
  power loss, deletes every phone alias under `openfrost.bind.` and `openfrost.ks.` (treating
  `KeyError::NotFound` as already deleted), and returns `Start::Empty`. When `keyring` exists,
  `start` leaves the root unsynced so an uncertain rename is never made durable before
  authentication, parses the file without authentication and returns `Start::Keyring`.
- **Open.** `Store::open` reads the wallet or Mac signer version floor through `VersionFloor::read`
  when `env.floor` is `Some`, refusing unreadable floors with `OpenError::FloorUnreadable`, lower
  generations with `OpenError::BelowFloor` and missing floors with `OpenError::FloorMissing` unless
  the caller passes `MissingFloor::Accept`. Callers must pass `MissingFloor::Accept` only after the
  user confirms opening with no floor. When `env.floor` is `None` on the desktop, or on the phone,
  no floor check runs. The Mac signer refuses to run without a floor backend. `Store::open` locates
  the requested slot, checks that a slot with a password factor has `Inputs::password` and runs
  `Password::validate` before any keystore call. A missing or invalid password gives
  `OpenError::MissingPassword` or `OpenError::Password`. Before prompting any factor or querying the
  binding key, `Store::open` reads `<root>/keyring` and compares the bytes against `keyring`,
  refusing mismatches with `OpenError::KeyringChanged` and read errors with `OpenError::Io`. It then
  collects factor outputs in canonical order and drops those outputs right after it derives
  `seed_i`. It derives `(sk_i, pk_i)`, drops `seed_i`, reads any signer binding answer and opens the
  wrap. It drops `sk_i` and the binding answer before it verifies the slot set. It records a new
  session number with `Root::set_session`, so this handle becomes the only live session on the root.
  Post-unlock cleanup is its last step before it returns `(Store, Fresh)`. Safety, sync, floor and
  keyring read failures in cleanup drop the opened store so every secret wipes and return
  `OpenError::Cleanup` or `OpenError::Io`. The new session stays recorded after such a failure, so
  every older handle on the root stays superseded and the user unlocks again. Cleanup ran on the
  keyring the open proved, and an older handle must never outlive a newer session. Listing or
  deletion failures in cleanup steps 5 and 8 (`Io`, `Keystore`, `StateStillPresent`,
  `AliasStillPresent`) and an invalid or foreign pending record (`PendingRecord`) still let step 9
  raise the desktop floor, and `Store::open` returns the store with that error kept on
  `Store::cleanup_issue()` so the app can warn the user while the next unlock retries cleanup. A
  later re-key whose step 7 sweeps and verifies every leftover clears `Store::cleanup_issue()`. An
  add sweeps no state or phone key and keeps the cleanup issue. After `Store::open` returns, the
  caller opens `state-<state_gen>` with `Store::state_key`, which takes the environment and checks
  the session.
- **Re-authentication.** `Store::reauthenticate` takes `&mut self`, opens one slot of this store's
  own keyring with fresh factors and returns only a `Fresh` proof without keeping a second unlocked
  `Store` handle or beginning a new root session. A locked store refuses immediately with
  `OpenError::Locked`. Before any read, factor or binding call, `Store::reauthenticate` compares
  the handle's session number against `Root::session`, locking the handle and refusing with
  `OpenError::Locked` on a mismatch. It then checks the desktop version floor (when `env.floor` is
  `Some`) and reads `<root>/keyring` through `matches_disk`, locking the store and refusing with
  `OpenError::BelowFloor`, `OpenError::FloorUnreadable`, `OpenError::KeyringChanged` or
  `OpenError::Io` on any refusal or read error. It skips post-unlock cleanup, compares the
  recovered master key against this store's master key in constant time, and drops every secret
  opened before returning. Enrollment's round trip skips the floor, disk check, session update and
  cleanup because the candidate keyring isn't yet on disk.
- **Fresh proof and caller checks.** `Fresh` carries no `Clone` or `Copy`. Each user-initiated
  change (`add`, `remove`, `replace`, `Rekey::Requested`, `Rekey::DateRecovery`) consumes one
  `Fresh` matching the current `store_id` and `generation`. Automatic re-keys (`Rekey::Monthly`,
  `Rekey::BackupConfirmed`) need no `Fresh`, so the caller must run them only right after an unlock
  (under design 21's due rule) or at backup confirmation. `Store::remove`'s `passed_check` must
  list only slots whose hardware keys passed the app's start-up check, because this crate has no
  way to verify the start-up check. Before every user-initiated change, the app shows the weakest
  remaining slot and asks the user to confirm that slot. This crate doesn't enforce that UI check.
- **Enrollment.** Every new slot passes a two-step round trip before commit. For
  `NewFactor::Password`, the caller must obtain `typed` and `retyped` from two separate entries by
  the user, and `validate_new_slot` validates both `typed` and `retyped` before creating any key or
  state directory. The change creates new hardware keys, collects first outputs, builds the
  candidate keyring and parses those bytes back. It then collects fresh second outputs through a
  second hardware call, a keychain read or `retyped`. It opens the new slot from the
  parsed bytes and compares the recovered master key in constant time.
- **Phone keystore answers.** Every phone hardware answer goes through `answer_checked`
  (`keystore_calls.rs`), which fills the buffer before the call and refuses an all-zero answer with
  `KeyError::BlankAnswer`, because HMAC-SHA256 gives one with probability 2^-256. Enrollment's first
  pass and the first binding query fill with `0x00`. The second binding query and every unlock,
  including enrollment's round trip, fill with `0xFF`. An adapter that returns `Ok(())` and writes
  nothing gives an all-zero first answer, which `answer_checked` refuses with
  `KeyError::BlankAnswer`. An adapter that writes only part of the buffer gives two different
  answers, and the change rolls back with `ChangeCause::EnrollmentFailed` or
  `ChangeCause::BindingAnswerMismatch`. The crate raises `KeyError::BlankAnswer` itself, and an
  adapter never returns this error.
- **Write order.** Every change follows seven steps. Step 1 holds the root's lock, which `Root`
  keeps for its whole life. Step 2 makes the new binding key for a signer create or re-key. Step 3
  writes the new state directory for a create or a re-key. It seals the directory under the new
  state key and syncs the directory's files, the directory and the root directory. Steps 4 to 7
  follow the binding checks below. On either signer, the change asks twice for every binding answer
  that seals a wrap, into buffers that start as `0x00` and `0xFF`. It compares the two answers in
  constant time and rolls back with `ChangeCause::BindingAnswerMismatch` if they differ or if an
  adapter leaves bytes unwritten. The double query catches a single wrong answer from the keystore.
  A binding key that returns the same wrong answer twice during a change and returns the right
  answer later leaves the remaining slots unopenable. The design accepts that risk, because a change
  can't open the remaining slots without their factors. The risk is the same for an add, whose round
  trip opens only the new slot. `answer_checked` refuses an all-zero answer, and the two fills catch
  an adapter that leaves bytes unwritten. Re-keys (`remove`, `replace`, `rekey`) create the new
  signer binding key and collect double-checked binding answers for every remaining slot into wiping
  storage before erasing any leftover `state-<g+1>` directory and writing `state-<g+1>` under the
  new state key. Right before erasing a leftover `state-<g+1>` (or `state-0000000000000001` for
  `create`), `write_rekey_state` reads `<root>/keyring` (and, for an open desktop store, reads the
  floor through `check_desktop_floor`) and erases only when disk still holds the session's keyring
  (still absent for `create`) and the floor passes. On a mismatch, read error or floor refusal, it
  deletes nothing, locks the session and returns `StaleStore`, `StoreExists`, `KeyringUnreadable`,
  `BelowFloor` or `FloorUnreadable`. A replacement's new slot, `create`'s first slot and an `add`'s
  new slot obtain their double-checked binding answers during enrollment. Step 4 parses and
  validates the candidate keyring and checks the new state directory. Step 5 re-checks the desktop
  floor and re-reads `keyring` immediately before `write_temp`, then commits via `write_temp`,
  `replace_keyring` and `sync_root`. `Store::create` records a new session right after step 5
  commits. Step 6 calls `States::adopt` for `create` and re-keys, drops `state_key` right after
  `adopt` returns and switches `Store` in memory. Step 7 of a re-key (`remove`, `replace`, `rekey`)
  builds a `CleanupPlan` from fresh listings against the newly committed keyring. It re-reads the
  desktop floor and `<root>/keyring` before the first deletion. On a mismatch, floor refusal or read
  error, it deletes nothing, locks the session, skips the floor raise and returns
  `CleanupIssue::KeyringChanged`, `CleanupIssue::BelowFloor`, `CleanupIssue::Floor` or
  `CleanupIssue::Io`. Otherwise it deletes the plan's obsolete state directories, syncs the root and
  deletes obsolete binding and factor keys, and it treats `KeyError::NotFound` as already deleted.
  It verifies the plan by listing again. It then settles the [pending
  record](#pending-enclave-keys-pending), which retires any previous Mac binding key and removed
  Touch ID key, and retires any keychain item of the removed or replaced slot. A failed state
  listing still permits retirement after the floor and keyring checks, since the old slot identifies
  the item. Step 7 keeps the listing error. Unless the re-read stopped it, step 7 then tries the
  desktop floor raise, even when a listing, erase or key deletion failed, and a floor error takes
  precedence. In step 7, `create` and `add` settle the pending record after the same floor and disk
  checks, and then raise the desktop floor. Following design 21's rule that a failure after the
  rename locks the signer, every step-7 failure locks the store session before returning
  `ChangeError::Cleanup`. If an adapter panics during state adoption or step 7, the crate locks the
  active session before resuming the panic. Rollback stays disabled after commit. The next unlock
  retries state, phone key and floor cleanup. It also settles the pending record. Recovery of a
  keychain item stays with the caller.
- **Session and disk.** Only the newest session on a root stays live. Public `Store::open` (after
  the slot opens and before cleanup) and `Store::create` (after the commit) draw a session number
  from one counter for the whole process, record it with `Root::set_session`, and keep it in
  `Store`. Numbers never repeat in a process, so a caller who drops its `Root` and opens a new one
  for the same directory can't give a new handle the number of an old handle it still holds.
  Enrollment's round trip and `Store::reauthenticate` don't begin a session. Every change (`add`,
  `remove`, `replace`, `rekey`), internal `Store::cleanup`, `Store::reauthenticate` and
  `Store::state_key` compare the handle's session number against `Root::session` first. A
  mismatch locks the handle and returns `ChangeError::StaleStore` (`CleanupError::Locked` from
  cleanup, `OpenError::Locked` from `reauthenticate`, `Locked` from `state_key`) before any read,
  prompt or deletion, so an earlier handle can't re-key a restored older keyring to resurrect a
  removed slot or hand out a state key. A superseded handle can't learn about the newer session
  without the environment, so its secrets stay in memory until its next such call or its drop,
  and `Store::is_locked` returns `false` for it until then. Callers pass this build's own
  `Platform` to `Store::create`. `Store::create` refuses a root that already holds a keyring with
  `ChangeError::StoreExists`, because create rewrites `state-0000000000000001`. On the desktop with
  `env.floor` `Some`, `Store::create` reads the floor for the newly drawn `store_id` before any key
  or state write and again right before `commit_bytes`, proceeding only on `Ok(None)` and refusing
  with `ChangeError::BelowFloor` on `Ok(Some(_))` or `ChangeError::FloorUnreadable` on `Err`. A
  pre-commit floor refusal in `Store::create` rolls back under `verify_owner`'s disk check, so
  created artifacts go when disk still holds no keyring and stay untouched if a keyring appeared.
  On the desktop with `env.floor` `Some`, every existing-store change and cleanup reads the floor
  first (and again before leftover erasure, commit or deletion), locking the session and refusing
  without deleting anything when the floor is unreadable (`ChangeError::FloorUnreadable`,
  `CleanupError::Floor`) or above this session's generation (`ChangeError::BelowFloor`,
  `CleanupError::BelowFloor`). Every existing-store change also reads `keyring` at entry, before
  erasing any leftover `state-<g+1>` and again inside `commit_bytes` immediately before
  `write_temp`, refusing with `ChangeError::StaleStore` (and locking the session while deleting
  nothing) unless the file is byte for byte the keyring this session opened, and with
  `ChangeError::KeyringUnreadable` (also locking) when the read fails. `Store::create` performs the
  same re-checks and deletes nothing if a keyring appeared (`ChangeError::StoreExists`) or can't be
  read. A `create` that fails with `ChangeError::Damaged` or `ChangeError::Cleanup` committed the
  new store although it returns no handle, so the caller opens the store instead of creating again.
- **Errors and locking.** The errors below describe the underlying failures. When a native item
  needs recovery, `KeychainPending` carries the same cause and locking rules. The crate deletes
  state or a platform key by name only when the authenticated keyring this session holds still
  matches `<root>/keyring` byte for byte (still absent for `create`) and, for an open desktop store,
  the floor is readable and not above its generation. One guard, `verify_owner` (`commit.rs`),
  checks both before the leftover erase in `write_rekey_state`, before every `Created::rollback` and
  before the failed-rename rollback. `Created::rollback` runs the guard even when the change made
  nothing yet, so a keyring swap or a floor rise before a failed first draw still locks the session.
  When the guard passes, rollback tries to remove newly created keys, the new keychain item,
  `keyring.tmp` and the staged state directory. It tries to sync the root after erasures. A staging
  or write failure normally returns `ChangeError::NotCommitted`. Failure to confirm native deletion
  gives `ChangeError::EnclaveRollback` or `ChangeError::KeychainRollback`. If the disk keyring
  changed or the floor refuses, the change deletes nothing, locks the session and returns
  `ChangeError::StaleStore` (`StoreExists` for `create`), `ChangeError::BelowFloor` or
  `ChangeError::FloorUnreadable`. A floor above `g` means a newer keyring of this store exists and
  may own `state-<g+1>`. Every read of `keyring` before the commit (at a change's entry, in the
  guard and in `commit_bytes` before `write_temp`) maps a read error to
  `ChangeError::KeyringUnreadable`. The change then deletes nothing, leaves what it made in place
  and locks the session, because it can't tell whether the session still owns the store. The change
  didn't replace `keyring`, so the old keyring still counts, and `Uncertain` would misreport the
  commit state. When `replace_keyring` returns an error, the crate reads `keyring` back. If the disk
  bytes still equal this session's old keyring (or no keyring exists during `create`), the change
  rolls back under the same guard and returns `ChangeError::NotCommitted(ChangeCause::Io(..))` if
  native rollback succeeds. If the read-back fails or shows different bytes, the change returns
  `ChangeError::Uncertain` and deletes nothing. The same rule applies if `sync_root` fails after a
  successful rename. Failures in step 6 return `ChangeError::Damaged` and skip step 7. Every failure
  in step 7 locks the store session after switching `Store` to the new generation and returns
  `ChangeError::Cleanup`. `Store` locks itself immediately on a superseded root session,
  `ChangeError::StaleStore`, `ChangeError::BelowFloor`, `ChangeError::FloorUnreadable`,
  `ChangeError::KeyringUnreadable`, `ChangeError::Uncertain`, `ChangeError::Damaged`, every step-7
  `ChangeError::Cleanup`, `CleanupError::KeyringChanged`, `CleanupError::BelowFloor`,
  `CleanupError::Floor`, cleanup keyring read errors, and `Store::reauthenticate` session, floor or
  disk refusals. Locking drops the master key and opened slot set at once so every secret wipes on
  drop, and every later `Store::state_key` (returning `Locked`), `Store::reauthenticate`
  (`OpenError::Locked`), change (`ChangeError::Locked`) or internal cleanup (`CleanupError::Locked`)
  refuses.
- **Concurrent writer.** The root lock and the keyring re-reads before deletion stop honest sessions
  from racing. A hostile process that can write files under the root while a session runs can still
  swap `keyring` between the final re-read and the deletions that follow, though such a writer could
  already erase or overwrite those same root files directly.

## Cleanup (`cleanup/`)

`Store::cleanup` is crate-private and runs inside public `Store::open` as its final step, once the
slot set has authenticated the header. `CleanupPlan` is crate-private as well, so only authenticated
stores inside this crate compute deletion plans (used by both post-unlock cleanup and re-key
step 7).

1. Refuse with `CleanupError::Locked` if the session is locked. Compare the store's session number
   against `Root::session`, locking the handle and refusing with `CleanupError::Locked` before any
   read or deletion if a newer session opened on this root.
2. On the desktop with `env.floor` `Some`, read the version floor. If the floor is unreadable or
   above this session's generation, lock the session, delete nothing and refuse with
   `CleanupError::Floor` or `CleanupError::BelowFloor`.
3. Read `keyring` and compare the file with the keyring this session opened. Lock the store session,
   stop with `CleanupError::KeyringChanged` (or `OpenError::Io` on a read error) and delete nothing
   if disk differs or can't be read. After an uncertain commit the disk can hold a newer keyring
   that names a new state directory and binding key. A cleanup from the old session would delete
   that state directory and binding key.
4. Call `Root::sync_keyring` and `Root::sync_root`. Stop with `CleanupError::Sync` and delete
   nothing if either sync fails.
5. List `state-*` directories and, on the phone, `openfrost.` keystore aliases. Desktop
   cleanup in this crate never lists keychain accounts. The wallet handles `pwslot` items.
6. Build a pure `CleanupPlan` that erases only state directory names made of `state-` and exactly
   16 hex digits of either case whose value differs from `state_gen`. The plan compares values,
   never names, so every spelling of the live directory stays, while a re-cased old directory goes
   after the next re-key. Wrong-length hex names, names holding a backslash, non-UTF-8 entries and
   names whose `state-` prefix isn't lowercase stay too (this crate never creates them, and a
   writer under the root can leave such names anyway). Keep `openfrost.bind.<binding_id>` and exact
   `openfrost.ks.<slot>.<kind>.<salt8>` entries of live phone PIN and fingerprint factors, and
   leave `openfrost.entropy`, `openfrost.probe` and unrelated aliases untouched.
7. Re-check the desktop floor and read `keyring` again immediately before `apply_plan`. If the
   floor or disk changed or disk can't be read, lock the store session, stop with
   `CleanupError::Floor`, `CleanupError::BelowFloor`, `CleanupError::KeyringChanged` or
   `CleanupError::Io` (surfaced as `OpenError::Io` from `Store::open`), delete nothing and skip
   raising the floor.
8. Erase the plan's obsolete `state-*` directories and sync the root, so a power loss can't bring
   them back. Then delete obsolete binding keys followed by obsolete factor items, treating
   `KeyError::NotFound` as already deleted. Re-list to confirm every deletion.
   Then settle the [pending record](#pending-enclave-keys-pending) against the open keyring.
9. On the desktop with a floor backend, always try raising the version floor even when a listing,
   erase or key deletion failed. A floor error takes precedence, locks the store and makes
   `Store::open` fail with `OpenError::Cleanup(CleanupError::Floor(..))`. If the floor raise
   succeeds after a housekeeping failure in steps 5 and 8 (`Io`, `Keystore`, `StateStillPresent`,
   `AliasStillPresent`, `PendingRecord`), `Store::open` returns the store with
   `Store::cleanup_issue()` holding that failure, and the next unlock tries again.

## Timer (`rekey_timer/`)

`RekeyClock` tracks `rekey_clock` (Unix seconds), `latest_clock` (highest observed Unix seconds on
any sealed state write) and `confirmed_day` (`Option<u32>` UTC days since 1970-01-01). The caller's
sealed state stores `RekeyClock`, writes `RekeyClock::at_rekey` inside the `States::write` of every
re-key and calls `RekeyClock::observe` on every other sealed state write. `RekeyClock::at_rekey`
sets both clocks to `now` and always records a confirmed day, because design 21's confirmed date
always exists. `RekeyClock::observe` raises `latest_clock` when `now` is later. Beyond design 21's
rule (30 days on the device clock, clock earlier than `latest_clock`, or 30 days on the confirmed
date), `RekeyClock::is_due` adds three fail-safe triggers (no record, no recorded confirmed day,
and a confirmed day earlier than the recorded day), each of which costs at most one re-key.
`is_due` uses saturating subtraction so extreme integers never overflow or loop.

## Platform (`platform.rs`, `dir_root/`)

Callers supply four traits bundled in `Env` plus an `Entropy` source.

- **`Keystore`.** `Keystore` wraps Android Keystore for the `openfrost.bind.<binding_id>` and
  `openfrost.ks.<slot>.<01|02>.<salt8>` HMAC-SHA256 keys. Implementations must verify `KeyInfo`
  security level, algorithm, purpose and per-use authentication policy, replace any existing key
  when `create` receives an alias that already exists, copy each 32-byte answer directly into
  `out`, zero temporary platform arrays and return `Ok(())` when `delete` receives an absent alias.
  This crate never creates an alias that a live keyring names. Use `HardwareKeystore` to add
  CTAP and Enclave operations to existing adapters.
- **`Root` and `DirRoot`.** `Root` manages `keyring`, `keyring.tmp`, `enclave-pending`,
  `enclave-pending.tmp`, `state-*` entries and the newest session number in memory (`set_session`
  and `session`). Every `Root` implementation holds the store root's exclusive lock for its whole
  life, and callers keep one `Root` for the whole session from `start` through `Store::open` and the
  final change. `DirRoot::open` implements `Root` with `std::fs`, keeps the newest session number in
  memory starting at zero, checks `symlink_metadata` and the opened handle's metadata to refuse
  symlinks and non-directories, takes `File::try_lock` (reporting contention through
  `IoError::is_in_use`, `op = "lock"`, `ErrorKind::WouldBlock`) and unlocks when dropped.
  `read_keyring` caps reads at `MAX_KEYRING_LEN + 1` and checks `symlink_metadata` in `read_keyring`
  and `sync_keyring`, so `DirRoot` refuses symlinks and FIFOs without following or blocking. A
  writer who swaps a regular `keyring` for a FIFO between the type check and `File::open` can still
  block either `read_keyring` or `sync_keyring`, because `std` offers no `O_NONBLOCK` without
  `libc`. A writer of the root can already swap or erase those files directly. `write_temp` and
  `delete_temp` inspect `keyring.tmp` with `symlink_metadata` and remove any existing entry
  (directories with `remove_dir_all`, every other non-regular entry with `remove_file`, treating
  `NotFound` as `Ok`) before `write_temp` creates a new `create_new(true)` file (mode `0o600` on
  Unix) and syncs. `write_pending` treats `enclave-pending.tmp` the same way, renames it over
  `enclave-pending` and syncs the root. The three record methods have defaults for a `Root` without
  Enclave keys. `read_pending` finds no record, `delete_pending` succeeds and `write_pending` fails,
  so every change that needs an Enclave key refuses. `states` lists every valid-UTF-8
  single-component `state-*` entry matching the exact set `erase_state` accepts, while cleanup, step
  7 and `start` erase only `state-` names with exactly 16 hex digits and leave every other entry
  alone, including names that aren't UTF-8 or hold a backslash.
- **`States`.** `States` seals, checks and adopts `state-<state_gen>` under `StateKey`.
  `States::write` must sync every file, the new state directory and the root directory before
  returning.
- **`VersionFloor`.** `VersionFloor` wraps the desktop keychain to read and raise the generation
  floor of each store. A stored floor secret whose length isn't 8 little-endian bytes reads as
  `Ok(None)`. `VersionFloor::raise` must store `max(stored, generation)` and never lower an existing
  floor. The floor backend's `read` is the trust anchor. An adapter whose `read` lies can equally
  store a low floor, so this crate doesn't defend against a dishonest floor backend.

## Entropy (`entropy/`)

Every random byte comes from the caller's fallible `Entropy::fill(draw, out)` method. The crate
uses no OS RNG, no thread RNG and no `HashMap` or `HashSet`. An `EntropyError` stops the change
before commit and triggers guarded rollback of new platform keys, keychain items and state.
Earlier steps may already have written to the platform or disk.

| Draw | Label | Bytes | Destination | Changes |
| --- | --- | --- | --- | --- |
| `StoreId` | `openfrost/keyslot/v1/draw/store-id` | 16 | plain array | `create` (1) |
| `SenderKey` | `openfrost/keyslot/v1/draw/sender-key` | 32 | `Secret` | `create` (1) |
| `MasterKey` | `openfrost/keyslot/v1/draw/master-key` | 32 | `Secret` | `create`, `remove`, `replace`, `rekey` (1) |
| `BindingId` | `openfrost/keyslot/v1/draw/binding-id` | 16 | plain array | signer `create`, `remove`, `replace`, `rekey` (1) |
| `SlotId` | `openfrost/keyslot/v1/draw/slot-id` | 16 | plain array | `create`, `add`, `replace` (1) |
| `FactorSalt` | `openfrost/keyslot/v1/draw/factor-salt` | 32 | plain array | `create`, `add`, `replace` (1 per new factor) |
| `KeychainSecret` | `openfrost/keyslot/v1/draw/keychain-secret` | 32 | `Secret` | desktop `create`, `add`, `replace` (1 per new keychain factor) |
| `SlotSetR` | `openfrost/keyslot/v1/draw/slot-set-r` | 32 | plain array | every change (1) |
| `WrapEphemeral` | `openfrost/keyslot/v1/draw/wrap-ephemeral` | 32 | `Secret` | every change (1 per slot in new keyring) |

- **Phone mapping.** Design 21 opens one entropy session per operation on Android. The phone adapter
  will implement `Entropy::fill` by forwarding `draw.label()` and `out` directly into that entropy
  session, with one labelled session draw per `fill` call.
- **Desktop mapping.** The desktop wallet will implement `Entropy::fill` through
  `ofw_os::random_bytes`, which reads `getentropy(2)`. The label will name the draw site, and any OS
  error fails the operation closed.

## Dependencies

The direct `p256` dependency enables `hash2curve` with default features off.
It shares the version already used by HPKE. Only public inputs enter the
hash-to-curve implementation. Production ECDH for these keys stays in the
Secure Enclave. The test chip uses RustCrypto ECDH.

This crate builds `hpke` 0.13.0 from `wallet/patches/hpke-0.13.0`, under decision 27's amendment.
The published manifest turns on the default features of `aead`, `aes-gcm` and `chacha20poly1305`.
The defaults of `aes-gcm` and `chacha20poly1305` turn on `rand_core` 0.6's `getrandom` feature,
which links an OS generator that this crate never calls. The phone signer will take every random
byte from one entropy path, and its build may link no other generator. The patched copy changes only
`Cargo.toml` and turns off the default features of all three crates.
`cargo tree -e features --target all` from `wallet/` then shows `rand_core` 0.6.4 without features
and no `getrandom` crate.

- Each workspace that links this crate needs the same `[patch.crates-io]` entry. `wallet/` and
  `wallet-tools/fuzz/` have it, and the signers' workspace needs it once `signer-mobile` depends
  on this crate.
- Linking this crate adds edges to `rand_core` from `crypto-bigint`, `elliptic-curve`, `ff`,
  `group`, `hpke` and `ofw-keyslot`. Each of the six edges uses only the RNG traits.
- A change upstream in rust-hpke can remove the patch later (see "Later").

## Audit

This allocation audit covers `ofw-keyslot` and the exact dependency versions pinned in
`wallet/Cargo.lock`, with `hpke` from its patched copy, whose source matches the published crate.

### Crate types

| Type | Backing storage | Wipe point | Proof |
| --- | --- | --- | --- |
| `MasterKey`, `StateKey`, `FactorOutput`, `BindingAnswer` | 32-byte `ofw_secret::Secret` | `Drop` | `keys::tests` via `drop-hook` |
| `SlotSeed`, `SlotSetKey`, `SenderSk`, `RecipientPk` | 32-byte or 65-byte `Secret` | `Drop` | `keys::tests` via `drop-hook` |
| `Password` | fixed 64-byte `Secret` | `clear` and `Drop` | `password::tests` via `drop-hook` |
| Native keychain secret | `Secret` moved into `FactorOutput` | `Drop` after deposit, derivation or error | `keychain::tests`, `keychain::round_trip` |
| `EphemeralRng` | 32-byte `Secret` | `fill_bytes` and `Drop` | `entropy::tests` via `drop-hook` |
| `SlotKeyPair.sk` | `p256::SecretKey` inside `hpke`'s `PrivateKey` | `Drop` via `zeroize` | upstream `ZeroizeOnDrop`, implements `Clone` upstream and is never cloned here |
| `Wiped<Hkdf<Sha256>>` | `MaybeUninit<Hkdf<Sha256>>` | `Drop` via `zeroize` | `wipe::tests` and `derive::tests` |
| `Wiped<KemPublicKey>` | `MaybeUninit<KemPublicKey>` | `Drop` via `zeroize` | `wipe::tests`, `wrap::tests`, `slot_set::tests` |
| `GuardedBlocks` | fixed `Vec<argon2::Block>` | `Drop` per-block `zeroize` | `password::tests` |
| Slot-set plaintext | fixed 1,874-byte `Secret` | `Drop` | `slot_set::tests` |
| `slot_seed` IKM, `seal_wrap` buffer, `derive_sender_keypair` IKM | fixed `Secret` | `Drop` | `derive::tests`, `wrap::tests` |

Every secret type defined by this crate omits `Copy`, omits `Clone`, omits `Display` and implements
a hand-written `Debug` printing only `TypeName(..)`. `SlotKeyPair.sk` holds `hpke`'s `PrivateKey`
(`p256::SecretKey`), which implements `Clone` upstream and is never cloned in this crate.
Enrollment calls `derive_slot_public_key` so `sk_i` drops inside that helper without moving into
enrollment's stack frame, and `derive_slot_keypair`, `encode_recipient_pk`, `decode_sender_op_mode`,
`build_op_mode_s`, `open_with_keypair` and `open_wrap_dropping_secrets` carry `#[inline(always)]`.
The crate allocates every secret buffer before any fallible step. Every comparison on `MasterKey`,
`RecipientPk` and `BindingAnswer` uses `subtle::ConstantTimeEq`.

### Residuals

These copies live inside vendored crates or Rust by-value moves where `ofw-keyslot` has no safe
handle to wipe stack temporaries.

- **`Wiped::put` and inline moves (`src/wipe/mod.rs`, `src/derive/mod.rs`, `src/wrap/mod.rs`,
  `src/open/mod.rs`).** `derive_slot_keypair`, `derive_slot_public_key`, `hkdf_sha256_into`,
  `hpke_seal_in_place` and `verify_recipient_pk` pass `Hkdf<Sha256>` and `KemPublicKey` by value
  into `Wiped::put`. `Wiped::put` and the small helpers moving `KemPrivateKey` or `OpModeS` carry
  `#[inline(always)]`, though Rust doesn't guarantee copy elision between stack slots.
- **`hpke` 0.13.0.** `Kem::gen_keypair` (`hpke/src/kem.rs`) leaves stack `ikm` unwiped.
  `Kem::gen_keypair` (`hpke/src/kem.rs`), `Kem::derive_keypair` (`hpke/src/kem/dhkem.rs`),
  `DhP256::derive_keypair`, `PrivateKey::from_bytes`, `DhP256::sk_to_pk` and `DhP256::dh`
  (`hpke/src/dhkex/ecdh_nistp.rs`) return `PrivateKey`, `(PrivateKey, PublicKey)` key pairs and
  `KexResult` by value across stack frames. `DhP256::derive_keypair`
  (`hpke/src/dhkex/ecdh_nistp.rs`) leaves `hkdf_ctx` and candidate scalar `buf` unwiped.
  `DhP256::dh` extracts a `Copy` `NonZeroScalar` from `PrivateKey`. `PrivateKey::write_exact`,
  `PublicKey::write_exact` and `Serializable::to_bytes` (`hpke/src/lib.rs`) produce unwiped stack
  encodings. `Kem::encap` (`hpke/src/kem/dhkem.rs`) moves the inline ephemeral private key `sk_eph`
  by value into `encap_with_eph`. `encap_with_eph` and `decap` (`hpke/src/kem/dhkem.rs`) leave
  separate `to_bytes()` arrays for `pk_recip` and both raw DH results (`kex_res_eph` and
  `kex_res_identity`), alongside `kem_context_buf`, `concatted_secrets_buf` and local `pk_recip`,
  unwiped on the stack, and return `SharedSecret` by value into `setup_sender` and
  `setup_receiver` (`hpke/src/setup.rs`), which move `SharedSecret` by value into `derive_enc_ctx`.
  `labeled_extract` and `extract_and_expand` (`hpke/src/kdf.rs`) drop `SimpleHkdfExtract`, PRK
  `DigestArray` and `SimpleHkdf` unwiped. `derive_enc_ctx` (`hpke/src/setup.rs`) drops the
  discarded PRK and `secret_ctx` unwiped, moves `base_nonce` and `exporter_secret` by value into
  `AeadCtx::new` (`hpke/src/aead.rs`), and returns `AeadCtx` (holding the initialized AEAD cipher
  key, `base_nonce` and `exporter_secret`) by value through `setup_sender`, `setup_receiver`
  (`hpke/src/setup.rs`), `single_shot_seal_in_place_detached` and
  `single_shot_open_in_place_detached` (`hpke/src/single_shot.rs`). `mix_nonce`
  (`hpke/src/aead.rs`) constructs `seq_buf` and returns the mixed `AeadNonce` by value on the
  stack.
- **`p256` 0.13.2, `elliptic-curve` 0.13.8, `sec1` 0.7.3 and `primeorder` 0.13.6.**
  `PublicKey::from_sec1_bytes` (`elliptic-curve/src/public_key.rs`) calls
  `EncodedPoint::from_bytes` (`sec1/src/point.rs`) and `PublicKey::from_encoded_point`, leaving an
  unwiped `EncodedPoint` and returned `PublicKey` values on the stack for the recipient key on both
  success and error paths. `SecretKey::from_bytes` (`elliptic-curve/src/secret_key.rs`) calls
  `ScalarPrimitive::from_bytes` (`elliptic-curve/src/scalar/primitive.rs`) and
  `U256::decode_field_bytes` (`p256/src/lib.rs`), leaving unwiped `FieldBytes` and `Copy`
  `ScalarPrimitive` copies of `sender_sk` and `DeriveKeyPair` candidates on both success and error
  paths. `SecretKey::to_nonzero_scalar`, `SecretKey::public_key` and `SecretKey::to_bytes`
  (`elliptic-curve/src/secret_key.rs`) return unwiped `Copy` scalars or `FieldBytes`.
  `PublicKey::from_secret_scalar` (`elliptic-curve/src/public_key.rs`) leaves point temporaries
  unwiped when deriving `pk_i` and `sender_pk`. `ProjectivePoint::mul`
  (`primeorder/src/projective.rs`) converts the scalar into an unwiped byte array `k` and leaves
  point temporaries (`pc`, `q` and `t`) unwiped on the stack. `diffie_hellman`
  (`elliptic-curve/src/ecdh.rs`) leaves intermediate `ProjectivePoint` and `AffinePoint` values on
  the stack while `SharedSecret` wipes its own byte array on drop.
- **`hkdf` 0.12.4, `hmac` 0.12.1, `block-buffer` 0.10.4 and `sha2` 0.10.9.** `HkdfExtract::finalize`
  and `Hkdf::extract` (`hkdf/src/lib.rs`) compute `prk` in a local variable, build `Hkdf` by value
  through `Hkdf::from_prk`, drop the internal `HkdfExtract` state unwiped and return `(prk, hkdf)`
  by value across stack frames, so `ofw-keyslot`'s zeroization of `prk` and `Wiped::put` on `Hkdf`
  wipe only the caller's copies. `Hkdf::expand_multi_info` leaves per-block `prev`, cloned `Hmac`
  and `output` temporaries on the stack. `HmacCore::new_from_slice` (`hmac/src/optim.rs`) and
  `get_der_key` (`hmac/src/lib.rs`) leave the padded-key buffer unwiped on the stack, and
  `HmacCore::finalize_fixed_core` (`hmac/src/optim.rs`) leaves the 32-byte inner digest `hash`
  unwiped on the stack. `SimpleHmac` (`hmac/src/simple.rs`, used by `hpke/src/kdf.rs`) leaves
  `ipad_key`, `opad_key` and its inner digest state and output unwiped in `new_from_slice`,
  `finalize_into` and `finalize_into_reset`. `BlockBuffer::reset` (`block-buffer/src/lib.rs`) only
  sets the cursor position to zero without clearing `buffer`, leaving buffered IKM and key blocks
  inside `Hmac<Sha256>` unwiped. `sha2`'s SHA-256 compression backends (`sha2/src/sha256/soft.rs`
  `compress` and `sha256_digest_block_u32`, `soft_compact.rs` `compress_u32`, `x86.rs`
  `digest_blocks` and `aarch64.rs` `sha256_compress`) leave message-schedule words (`w`, `w0..w4`,
  `s0..s3`) and local state copies unwiped on the stack.
- **`argon2` 0.5.3 and `blake2` 0.10.6.** `hash_password_into_with_memory` (`argon2/src/lib.rs`)
  uses `GuardedBlocks` for all working memory and `finalize` wipes its `blockhash` buffer under the
  `zeroize` feature. `hash_password_into_with_memory` moves `initial_hash` by value into
  `fill_blocks`, which wipes `initial_hash` only after lane initialization finishes, leaving
  `initial_hash` unwiped on any early error return and in any unelided caller copy. The initial
  `Blake2b512` state, `fill_blocks` stack temporaries (`hash`, `address_block`, `input_block`,
  `result`), `Block::compress` (`argon2/src/block.rs`) stack blocks `r` and `q`, and
  `blake2b_long` (`argon2/src/blake2b_long.rs`) internal states and `last_output` array remain
  unwiped on the stack.
- **`chacha20poly1305` 0.10.1, `chacha20` 0.9.1 and `poly1305` 0.8.0.** `ChaCha20Poly1305` wipes
  its key on drop and `Cipher::new` (`chacha20poly1305/src/cipher.rs`) wipes `mac_key`.
  `ChaChaPoly1305::new`, `encrypt_in_place_detached` and `decrypt_in_place_detached`
  (`chacha20poly1305/src/lib.rs`), together with `Cipher::new`, `Cipher::encrypt_in_place_detached`
  and `Cipher::decrypt_in_place_detached` (`chacha20poly1305/src/cipher.rs`), move the
  `ChaChaPoly1305`, stream cipher `C`, `Poly1305` and `Cipher` structs by value across calls.
  `chacha20poly1305` turns on `chacha20`'s `zeroize` feature, so the stream cipher's state wipes
  itself on drop, while `run_rounds` and `gen_ks_block` (`chacha20/src/backends/soft.rs`) and the
  SIMD backends (`chacha20/src/backends/sse2.rs`, `avx2.rs` and `neon.rs`, in `rounds` and
  `gen_par_ks_blocks`) leave copied state and keystream words unwiped. `ofw-keyslot` turns on
  `poly1305`'s optional `zeroize` dependency, so the Poly1305 key and accumulator state wipe on
  drop in both the portable and the AVX2 backends (`poly1305/src/backend/soft.rs`,
  `autodetect.rs`). In the portable backend (`poly1305/src/backend/soft.rs`), `State::compute_block`
  leaves key limbs (`r0..r4`, `s1..s4`), accumulator limbs (`h0..h4`) and products (`d0..d4`)
  unwiped on the stack, and `State::finalize_mut` leaves `h0..h4`, `g0..g4` and the pad carry `f`
  unwiped. In the AVX2 backend (`poly1305/src/backend/avx2.rs`,
  `poly1305/src/backend/avx2/helpers.rs`), `prepare_keys`, `State::new`, `State::process_blocks`
  and `SpacedMultiplier4x130::new` pass `Copy` `__m256i` key multipliers (`AdditionKey`,
  `PrecomputedMultiplier` and `SpacedMultiplier4x130`) by value, and `State::finalize` calls
  `self.initialized.take()`, copying `Initialized { p, m, r4 }` (holding key powers `r^1..r^4`)
  onto the stack and leaving `self.initialized` as `None` before `autodetect::State::drop` zeroes
  `self`.

## Later

Later phases extend this foundation without changing format 1.

- **Security keys (`0x04`).** Connect the CTAP client to NFC and IOKit USB HID and
  test on real security keys.
- **Touch ID (`0x05`).** Implement and test the Security.framework adapter in a
  signed build. Check tags, prompt policy, raw ECDH and verified deletion.
- **Desktop adapters.** Connect native `0x06` to macOS data-protection keychain and Linux
  Secret Service. Add wallet recovery and erase for native items before switching the wallet
  from password slots.
- **Pre-unlock entropy.** Connect the phone's `Entropy` adapter to design 21's pre-unlock entropy
  session once `signer-mobile` wires Android Keystore and NFC.
- **Upstream `hpke`.** Propose to rust-hpke that its manifest turn off the default features of
  `aead`, `aes-gcm` and `chacha20poly1305`. A published release with that change replaces
  `wallet/patches/hpke-0.13.0` (see "Dependencies").

## Tests

- Unit tests across every module cover parsing rules, derivation formulas, wiping hooks, unlock
  ordering and constant-time comparisons. They check the early drop order of secrets. `SlotSetKey`
  drops before `parse_and_verify` checks recipient keys.
- Session tests cover one live session per `Root` and the two-handle removed-slot re-key sequence.
  They cover reopened handles across every change, cleanup and `reauthenticate`. They cover a new
  `Root` instance for the same directory and `Store::state_key` on a superseded handle. They also
  cover `DirRoot`'s session number and stale-session locking.
- Cleanup tests cover the built-in cleanup inside `Store::open` and `Store::cleanup_issue`
  reporting. They cover the clearing of that issue after a full re-key sweep. They cover state
  directory sweeps by value. A sweep keeps every spelling of the live directory and non-hex names. A
  sweep after a re-key removes a re-cased old directory. They cover guarded re-key step-7 sweeps in
  cleanup order and step-7 locking on every `ChangeError::Cleanup` failure. They also cover an open
  whose cleanup fails while an older handle exists.
- Floor and disk tests cover the floor guard on every rollback (failed state check, temp write and
  rename). They cover `Store::reauthenticate` session, floor and disk checks. They cover
  `Store::open` disk-keyring checks before any factor. They cover desktop `Store::create` floor
  reads and monotone floor raising. They cover desktop floor re-checks before changes, leftover
  erasures and step 7. They cover rollback guards that delete nothing when the disk changes before a
  commit, an entropy draw or `States::check`. They also cover a keyring swap or floor rise before a
  failed first draw.
- Factor tests cover blank and partly written factor and binding answers. They cover the phone's
  double binding query, including `0xFF` sentinel detection of adapters that write only part of the
  buffer. They cover the queries for the remaining slots of a re-key, which come before
  `States::write`. They also cover missing and invalid password refusal before any keystore call,
  early `retyped` validation and enrollment mismatches.
- Native keychain tests cover exact names, partial draws, buffer wipes, failed deposits and rereads,
  combined password slots, add, replace and remove. They check that an uncertain rename preserves
  the item. Two roots share an adapter and floor in the pending enrollment test. Other tests check
  deletion by exact name, refusal without an adapter, failed rollback, recovery names for both new
  and retired items, and guarded rollback during unwinding. Tests interrupt rollback during root
  sync and native deletion. They check the new guard and preservation of the first panic. A panic
  during rename or post-rename sync leaves both items intact.
- Platform tests cover root syncs after `start` and rollback, failed renames and absent-alias
  deletion. They also cover `DirRoot` exclusive locking and non-file `keyring.tmp` removal
  (directories with files and Unix sockets).
- Other tests cover single-bit flips across all 8 bits of every byte, using each mutated keyring's
  slot identifier. They cover cross-add wrap replay.
- Entropy tests fail each draw of each change on phone stores and desktop password stores.
  `src/keychain/round_trip/entropy.rs` also fails every draw of native keychain-only create,
  add and replace. The desktop entropy tests run with and without a floor backend.
- Other tests cover `Debug` redaction of secrets, `Inputs`, `NewFactor::Password`,
  `NewSlot` and errors. They also cover error-path refusals and timer boundary extremes.
- The boundary canary tests in `src/change/tests_canary.rs` run on both phone and desktop (with a
  version floor). They check for secrets, their SHA-256 and the uppercase and lowercase hex of
  both at `Root`, `Keystore`, `Keychain` and `VersionFloor`. The mixed desktop test checks one
  deposit per enrollment across create and replace, then reopens the new slot. It scans the
  serialized entries and all names passed to deposit, read, delete and the presence check.
  SHA-256 and HMAC state stay in wiping guards and finalize directly into `Secret` buffers.
  Secrets checked include passwords, master keys, state keys, sender keys and IKM, slot-set
  keys, recipient keys, factor outputs, binding
  answers, slot seeds, slot private keys, wrap ephemeral IKM and derived HPKE ephemeral private
  keys. The state key crosses the `States` trait by design so the state sealer can read and write
  sealed state, so the canary leaves `States` arguments out while still checking that the state key
  never leaks across the other traits. HPKE's internal shared secrets and context keys stay inside
  `hpke`. The canary doesn't recompute them, so those intermediates lie outside its checks.
- `src/pending/tests_sweep.rs` stops create, add, remove, replace, re-key, open's cleanup and an
  erase followed by a create at each numbered call, with a crash, a power loss and a single fault.
  The fake Enclave and the record calls are numbered too. After each stop, every existing key must
  be named by the keyring or by the record. After recovery the Enclave holds only the keys that the
  live keyring names, and those that an erase without a keyring left behind on purpose. The
  sweep erases only without a keyring, so none of its deletions ever hits a key that a keyring on
  disk names.
- `src/pending/tests_erase_proof.rs` checks that `erase_enclave_keys` deletes no key without a
  readable keyring and none of a foreign record, and that `create` can follow.
- Crash sweeps in `src/cleanup/tests_crash.rs`, `src/cleanup/tests_desktop_crash.rs` and
  `src/cleanup/tests_open_crash.rs` crash `create`, `add`, `remove`, `replace`, `rekey` and
  `Store::open`'s built-in cleanup at each numbered platform call on phone stores and desktop
  password stores. They exercise power loss and restart. They check recovery, cleanup,
  removed-slot refusal and the desktop floor where applicable.
- Single-call fault sweeps in `src/cleanup/tests_faults.rs` and
  `src/cleanup/tests_desktop_faults.rs` use phone stores and desktop password stores too.
  The numbered crash and fault sweeps exclude native `Keychain` calls. The fault tests
  verify the `NotCommitted`, `KeyringUnreadable`,
  `Uncertain`, `Damaged` and `Cleanup` error classes, floor raising and session locking, and check
  that no error or secret leaks canary bytes. `src/change/tests_unreadable.rs` fails the keyring
  read at a change's entry and at the rollback guard of an `add`, a re-key and a `create`.
- `hardware.txt` pins the combined security key and Touch ID keyring, peer point,
  both outputs, transcript and seed. The Python
  reference hashes to the curve on its own and computes every value apart from the Rust code. In its
  `chosen-peer` case, a writer who knows the Touch ID public key sealed the slot for a peer of its
  choice. The writer's answers open that keyring, and the real devices never do.
  `hash_to_curve.txt` holds the RFC 9380 appendix J.1.1 vectors, which also run through the
  production peer function. Tests mutate lengths, points and platform
  and exercise enrollment, removal, rollback and an uncertain rename. The Mac case also checks
  the binding peer, PSK id, AuthPSK wrap and binding rotation. Both cases use the fake
  CTAP key's PIN credential (64-byte id from 0 through 63, AAGUID of repeated `ee`,
  USB, credential scalar of repeated `62` and verified credential secret of repeated
  `b0`). The fake Enclave uses 32-byte scalars of repeated `01` for the first key
  and `02` for the second. On the Mac the binding key comes first.
- External vectors in `tests/vectors/` (`messages.txt`, `argon2id.txt`, `derive_keypair.txt`,
  `derive.txt`, `hpke.txt`, `wrap.txt`, `slot_set.txt`, `keyrings.txt`, `rekey.txt`,
  `negative.txt`) verify exact byte-for-byte agreement and negative error rejections against an
  independent Python generator. The mixed desktop case in `derive.txt` and `keyrings.txt`
  checks both names, the complete serialized enrollment, and the master and recipient keys
  after reopening with the password and keychain item.
- For this crate the fuzz workspace defines `keyring_parse` and `pending_parse`. The slot-set
  plaintext parser runs only after ChaCha20-Poly1305 authenticates the plaintext under the master
  key, and every params parser runs inside `keyring_parse`. The crash sweeps above exercise changes
  in place of a change-sequence fuzzer.
