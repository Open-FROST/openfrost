# ofw-fido

This page covers the security key crate in `wallet/crates/ofw-fido`. The crate is a CTAP 2.1
client that makes a security key a keyslot factor, kind `0x04` in `ofw-keyslot`'s format 1. It
speaks only FIDO 2.1 with PIN/UV auth protocol 2, and the factor output comes from the
`hmac-secret` extension. The wallet, Mac signer and phone signer can share the client.
`KeyslotClient` implements `ofw_keyslot::SecurityKey` for enrollment and unlock.

The caller supplies all I/O. The crate builds each request for the transport and parses
each answer that the transport returns. NFC carries a request in `NFCCTAP_MSG`, and USB HID
carries it in `CTAPHID_CBOR`. The caller handles framing (see [Later](#later)). The crate
forbids unsafe code outside one test hook, like `ofw-keyslot`.

## Connecting a keyslot

Construct `KeyslotClient` with an `Authenticator`, a separate `PinPrompt` and a
fallible `Entropy` source. Supply it in `ofw_keyslot::HardwareKeystore::security_key`.
The caller selects a device for each creation or assertion. The transport keeps
that connection for the whole exchange and bounds the reply before copying into
the client's fixed 7,609-byte buffer. A selection with no supported transport
in common with the entry fails before any command.

The client chooses `openfrost:wallet` for the desktop wallet and `openfrost:signer` for both
signers. The `mac-signer` feature, off by default, passes the same feature on to `ofw-keyslot`, so
the client can serve the Mac signer's keyrings. It reads the PIN retry counter before it prompts, so
a blocked key never costs the user a prompt, and it asks for explicit confirmation before the last
attempt. Only a PIN entry's PIN comes first, because the app asks for it before the user reaches for
the key. The user can swap the key while a prompt waits. After each prompt the client selects the
key again, checks `getInfo` and the retry counter again, and only then starts the key agreement. It
never retries a PIN. It wipes the PIN as soon as the key has answered the token request, before it
builds any other request. After a wrong PIN it reads the counter again and reports
`FidoError::WrongPin` with the tries left. After a failed built-in verification it reads
`getUVRetries` and reports `FidoError::FailedUv`. If the counter is out of reach, the key's own
status stays as the error. If built-in verification locks during unlock and the key can verify a
PIN, the client prompts for it and starts a new exchange. Each exchange has its own token path,
permission, RP id and fresh key agreement. `last_error()` preserves the protocol reason for a
`KeyError::Unavailable`. Transport and prompt errors pass through directly.

The keyslot round trip calls `create` once and `assertion` twice. Each assertion
uses `Salt1::derive` with the full store id, slot id and factor salt. The fake
authenticator test reproduces the security key output in the combined
[`hardware.txt`](../../wallet/crates/ofw-keyslot/tests/vectors/hardware.txt)
fixture and checks that the three key agreements differ. A store test creates
the keyring on disk, parses it again and opens the slot through the client.

## Unlock

1. Send `Info::request`, check the answer with `Info::parse`, and check the entry against it with
   `info.check_entry(&entry, rp)`.
2. On the PIN path, send `Info::pin_retries_request` and read the answer with `PinRetries::parse`.
   The counter must be between zero and eight inclusive. Stop at zero or if the key needs
   a power cycle. When one try is left, ask the user before sending the PIN. If the key omits
   `powerCycleState`, `power_cycle` is `None` and tells the caller nothing either way.
3. On the PIN path, check the typed PIN with `FidoPin::validate`. A PIN that fails inside
   `Exchange::pin_token_request` ends the exchange and costs a tap.
4. Send `Info::key_agreement_request`, and start the exchange with `Exchange::begin`.
5. With UV on, send `Exchange::pin_token_request` or `Exchange::uv_token_request` with the
   permission `ga`, and take the token with `Exchange::accept_token`.
6. Send the request from `Exchange::assertion`, and get the factor output from
   `Assertion::finish`.

`Salt1::derive` makes the `hmac-secret` input from the store id, the slot id and the factor's salt.
`Assertion::finish` returns an `ofw_keyslot::FactorOutput`, and `Creation::finish` returns an
`ofw_keyslot::SecurityKeyParams`. So the crate's results go straight into the keyring's types.

## Enrollment

After `getInfo`, call `info.check_enrollment(setting, rp)` before requesting a token.
It selects the PIN path first, then built-in UV, and checks the user's UV choice.
If an assertion with even a one-byte id would exceed `maxMsgSize`, enrollment stops
with `RequestTooLarge`. The key chooses the actual id when it creates the credential.

- **With a path.** An exchange gets a token with the permission `mc` alone, and
  `Exchange::credential` builds `makeCredential`. The user's `UvSetting` picks UV on or off.
  Creation verifies the user on both settings.
- **Without a path.** `Creation::tokenless` builds `makeCredential` with no token, and the factor
  has UV off. `Info::creation_path` allows this only for a key with no verification set up at all,
  or for a key with `makeCredUvNotRqd` true. `alwaysUv` rules out tokenless creation.

`Creation::finish` returns the UV state, transports, AAGUID, credential public key and credential
id. To complete enrollment, the caller must run two unlocks in separate exchanges. The first
must report the chosen UV state.

## Profile (`info/`)

`Info::parse` refuses a key outside design 24's profile, each with its own error.

- `versions` must list `FIDO_2_1` (`NotFido21`).
- `pinUvAuthProtocols` must list 2 (`NoProtocolTwo`).
- `extensions` must list `hmac-secret` (`NoHmacSecret`) and `credProtect` (`NoCredProtect`).
- `aaguid` must hold 16 bytes. Each option needs a text key, and each option that the crate reads
  must be a boolean. The parser skips any other option, whatever its value.

The PIN path needs `pinUvAuthToken` and `clientPin` true and
`noMcGaPermissionsWithClientPin` absent or false. If any of these checks fails, a PIN
entry or PIN token request returns `NoUvPath`. The usual enrollment rules still apply.

The optional `forcePINChange` field must be boolean and defaults to false. When a PIN
change is the only obstacle to the PIN path, a PIN entry or PIN token request returns
`PinChangeRequired`. Enrollment uses built-in UV if available and otherwise returns
the same error. Status `0x37` maps to `Status::PinPolicyViolation`.

The built-in path needs `pinUvAuthToken` and `uv` true. The request limit is `maxMsgSize` or
1,024 bytes when the key gives none. The reported value must fit the platform's `usize`.
Every request counts its command byte toward that limit. The optional
`maxCredentialIdLength` must be a positive unsigned integer (CTAP 2.1 section 6.4).

Before an unlock, `Info::check_entry` checks the entry against the key. A UV-off entry fails on a
key with `alwaysUv` true (`AlwaysUv`). A PIN entry needs a usable PIN path, because the app asks
for the PIN before it reaches the key (`NoUvPath`). A built-in entry may take the PIN path after a
UV lockout, as CTAP 2.1 allows, so it needs either path (`NoUvPath`). The token itself may come
from either path, because both paths set UV. The credential id must be 1 to 1,023 bytes
and fit the key's `maxCredentialIdLength` if given (`BadCredentialId`). The stored credential
key must be on P-256 (`BadCredentialKey`). The client checks
that the assertion for this RP id and UV setting fits `maxMsgSize` (`RequestTooLarge`). The
caller runs this check before any token request. The client checks the final request again
after encoding it.

## Exchange (`exchange.rs`)

An `Exchange` is one key agreement and the one command it serves.

- **Key agreement.** `Exchange::begin` reads the key's COSE_Key. The key needs kty 2, alg -25,
  crv 1 and coordinates of 32 bytes. `p256` checks that the point lies on P-256. A bad point
  refuses the exchange before any draw.
- **Platform key.** The exchange draws its platform scalar under `Draw::FidoKeyAgreement` and
  refuses a scalar outside 1 to n-1. After four failed draws in total it returns
  `FidoError::Entropy`. One guarded scalar makes both the shared secret and the platform's public
  key, and the exchange drops the private key as soon as both exist. `SecretKey`'s `public_key`,
  `to_nonzero_scalar`, `to_bytes` and `as_scalar_primitive` copy or lend the scalar out of any
  guard, so the crate's `clippy.toml` forbids all four. The guarded call in `SharedSecret::agree` is
  the one shipping call that lifts a ban. That call and each test call carry `#[expect]`, so Clippy
  fails if a ban stops firing.
- **Key privacy.** Clippy can't ban one `From` impl. Five impls copy the scalar out of a
  `SecretKey`: `NonZeroScalar` from `&SecretKey` and from `SecretKey`, `p256::Scalar` from
  `&SecretKey`, a `Copy` scalar that never wipes, and `ecdsa::SigningKey` from `&SecretKey` and
  from `SecretKey`. So the platform key lives in `PlatformKey`, whose field is private to
  `proto`, and only `proto` can reach these impls. A test reads the source and fails if the field
  gets a visibility or a shipping module outside `proto` names `SecretKey`.
- **Token.** An exchange asks for at most one token. A second request gives `ExchangeUsed`. A
  token carries the path that verified the user, its one permission and its RP id. A command
  with another permission or RP id refuses the token (`WrongToken`) before any draw.
- **End.** Each step takes the exchange by value: the two token requests, `accept_token`,
  `assertion` and `credential`. A token request gives the exchange back with its request. Any
  error drops the exchange, and the drop wipes its secrets. A retry, such as after a wrong PIN,
  needs a new exchange with a new key pair.

The token request carries `pinUvAuthProtocol` 2, its subcommand, the platform's COSE_Key, the
permission and the RP id. The PIN path adds `pinHashEnc = encrypt(LEFT(SHA-256(PIN), 16))`. The
PIN's hash is wiped once it is encrypted. The caller keeps the `FidoPin` until the token arrives,
so a lost tag can retry in a new exchange without new typing. The app drops the PIN then.

## Protocol 2 (`proto/`)

- **Shared secret.** Z is the x-coordinate of the ECDH result. The shared secret is
  `HKDF-SHA-256(salt = 32 zero bytes, IKM = Z, info = "CTAP2 HMAC key", 32)` followed by the same
  with `"CTAP2 AES key"`. Both expands share one extract, which gives the same bytes as two calls.
- **encrypt.** A 16-byte IV drawn under `Draw::FidoIv`, then AES-256-CBC under the AES key with no
  padding. The plaintext turns into ciphertext inside a `Secret`.
- **decrypt.** It refuses a ciphertext whose length isn't the IV plus the expected plaintext.
- **authenticate.** HMAC-SHA-256 under the HMAC key, or under the token, with all 32 bytes.

## Unlock (`assertion.rs`)

`Exchange::assertion` sends the RP id, a `clientDataHash` drawn under `Draw::FidoClientDataHash`,
an `allowList` of the one credential id, and the option `up` true. The `hmac-secret` input holds
the exchange's platform key, `saltEnc`, `saltAuth` and protocol 2. With UV on, the request adds
`pinUvAuthParam` and protocol 2, and the exchange must hold a `ga` token. With UV off, it must hold
no token. The crate never sets the `uv` option. Before any draw, `Exchange::assertion` runs
`Info::check_entry` again and checks the token against the entry and the RP id.

`Assertion::finish` checks the answer in the order below. Design 24's checks keep the design's
order. The credential's type in step 1, and steps 2 and 4, go past the design's list.

1. The answer names its credential, as [CTAP 2.1 section
   6.2.2](https://fidoalliance.org/specs/fido-v2.1-ps-20210615/fido-client-to-authenticator-protocol-v2.1-ps-errata-20220621.html#authenticatorGetAssertion)
   requires. The descriptor must have type `public-key` and a byte-string id (`Malformed`), and the
   id must equal the entry's (`CredentialMismatch`). CTAP 2.0 let a key omit the descriptor, but the
   profile check refuses such keys, so the crate has no path that accepts the omission.
2. The authenticator data has no attested credential data (`AttestedData`).
3. The RP id hash matches (`RpIdMismatch`), UP is set (`NoUserPresence`), and UV equals the
   entry's state (`UvMismatch`).
4. BE and BS are clear (`BackupEligible`).
5. ED is set (`NoExtensions`), and the `hmac-secret` output holds 48 bytes (`HmacSecret`).
6. The ES256 signature over `authData || clientDataHash` verifies under the stored key, in strict
   DER (`BadSignature`).

Only then does it decrypt the output into a `FactorOutput`.

Design 24's unlock steps don't list BE and BS. Unlock checks them as enrollment does, because a
credential enrolled as bound to one key must stay bound to that key. A key that later reports
either flag says that the credential can leave the key.

## Enrollment (`credential.rs`)

`makeCredential` carries a drawn `clientDataHash`, `rp` with the RP id and the name `OpenFROST`,
`user` with the slot id and the name `keyslot`, and ES256 alone. Its extensions are `credProtect`,
3 with UV on or 2 with UV off, and `hmac-secret` true. The option `rk` false goes only to a key
that lists the `rk` option ID. CTAP 2.1 makes any other key answer `CTAP2_ERR_UNSUPPORTED_OPTION`
to `rk`, and an absent `rk` means false.

`Creation::finish` checks the RP id hash, UP, ED, clear BE and BS flags, attested credential data,
`hmac-secret` true, the same `credProtect`, and an ES256 key on P-256. It doesn't check the
attestation statement, because the app has no roots. It checks the returned id against
the keyring and key length limits. The unlock assertion with that id must fit `maxMsgSize`.
A key that returns an unusable id may already have created the credential. In that case
the caller gets an error and stores no slot.

## CBOR (`cbor/`)

The decoder accepts only CTAP 2.1's canonical form, with design 24's bounds.

- Integers and lengths are in their shortest form, and lengths are definite.
- Map keys are integers, byte strings or text strings, sorted by major type, then encoded
  length, then bytes. So 24 (`18 18`) sorts before -1 (`20`). A repeated key fails the same
  order check.
- Tags, floats and simple values other than false, true, null and undefined are refused.
- Maps and arrays nest at most four levels.
- A length past the rest of the input fails before any allocation.
- A response is at most 7,609 bytes, and nothing may follow its one item.

The parsers skip unknown map keys. The CBOR inside authenticator data, the credential key and the
extensions, goes through the same decoder with its own depth bound. Errors name the field, never a
value.

The encoder writes each head in its shortest form. Each request writes its map keys in canonical
order, and every request in the tests passes through the strict decoder.

## Randomness

The caller supplies randomness through `ofw_fido::Entropy`. Its `fill` method takes an
`ofw_fido::Draw` and a buffer. The same source can implement `ofw_keyslot::Entropy` for
keyring operations. A test checks that the two registries share no labels.

| Draw | Label | Bytes | Use |
| --- | --- | --- | --- |
| `FidoKeyAgreement` | `openfrost/fido/v1/draw/key-agreement` | 32 | the platform scalar of one exchange |
| `FidoIv` | `openfrost/fido/v1/draw/iv` | 16 | the IV of one `encrypt` |
| `FidoClientDataHash` | `openfrost/fido/v1/draw/client-data-hash` | 32 | one command's `clientDataHash` |

Constant assertions tie each length in the table to the protocol's size, so a change to either fails
the build. An `ofw_keyslot::EntropyError` stops the operation. The key makes its own credential
keys, `CredRandom` values, key-agreement key, token and IVs, which design 24 accepts under
"Randomness".

## Audit

| Type | Backing storage | Wipe point | Proof |
| --- | --- | --- | --- |
| `FidoPin` | fixed 63-byte `Secret` | `clear` and `Drop` | `pin::tests` via `drop-hook` |
| PIN hash | 16-byte `Secret` | `Drop`, once encrypted | the `Secret`'s own drop, in `pin::tests` |
| SHA-256 state of the PIN | `Wiped<Sha256>` | `Drop` via `zeroize` | `pin::tests` |
| `SharedSecret` | 64-byte `Secret` | `Drop` with its exchange | `proto::tests` via `drop-hook` |
| Token | 32-byte `Secret` | `Drop`, once `pinUvAuthParam` is made | `tests_flows`, for unlock, enrollment and a refusal |
| `Salt1` | 32-byte `Secret` | `Drop` | `tests_parts` via `drop-hook` |
| SHA-256 state of `salt1` | `Wiped<Sha256>`, finished in place | `Drop` via `zeroize` | `tests_parts` |
| Factor output | `ofw_keyslot::FactorOutput` | `Drop` | `ofw-keyslot`'s `keys::tests` |
| Platform private key | `p256::SecretKey` | `Drop`, once the shared secret exists | upstream `ZeroizeOnDrop` |
| Platform scalar for ECDH and the public key | `Wiped<NonZeroScalar>` | `Drop` via `zeroize` | `proto::tests` |
| ECDH result | `p256::ecdh::SharedSecret` | `Drop` | upstream `ZeroizeOnDrop` |
| PRK and HKDF state | one `Wiped` of extract's `(PRK, Hkdf<Sha256>)` | `Drop` via `zeroize` | `proto::tests` |
| HMAC state | `Wiped<Hmac<Sha256>>`, finished in place | `Drop` via `zeroize` | `proto::tests` |
| AES key schedule and CBC IV | `aes` and `cbc` with `zeroize` | `Drop` | upstream `ZeroizeOnDrop` |

Library copies that the crate can't reach stay as residuals.

- `SecretKey::to_nonzero_scalar` returns the `NonZeroScalar` by value, and `Wiped::put` then
  moves it into the guard. `NonZeroScalar` is `Copy`, so the compiler may leave the returned
  value in a stack temporary beside the guard. The crate can't build the scalar inside the guard,
  because `elliptic-curve` offers no in-place constructor.
- `p256`'s `ecdh::diffie_hellman` copies the `NonZeroScalar` into a projective multiplication.
  It leaves the shared point on the stack as projective and affine temporaries, and only the
  returned `SharedSecret` wipes. `PublicKey::from_secret_scalar` multiplies by the scalar with
  the same kind of temporaries. `SecretKey::from_bytes` decodes the draw through an unwiped
  `Uint`.
- `sha2`'s and `hmac`'s compression functions keep state words on the stack.
- `aes`'s key expansion keeps round-key temporaries on the stack, and its block functions keep
  round state there. `cbc` copies each block into a stack temporary `t`, which holds a plaintext
  block before encryption and after decryption.
- `Hkdf::extract` runs an HMAC over Z inside its own `HkdfExtract`, and Z waits in that HMAC's
  block buffer. The extract state drops unwiped. The PRK and the keyed `Hkdf` come back by value,
  so the crate's guard wipes only the crate's own copy of the pair.
- `Hkdf::expand` makes each 32-byte half of the shared secret in an HMAC output block on the
  stack, then copies the half out. It also keys a new HMAC on the stack for each block.
- `Hmac::new_from_slice` pads the token or the HMAC key into a 64-byte stack block. It XORs that
  block with ipad and then with opad, and leaves it unwiped. Each finish leaves the 32-byte
  inner digest on the stack. With the `reset` feature, each finish also copies the keyed outer
  state on the stack, and each reset copies the keyed inner state.
- `block-buffer`'s reset moves only the cursor and keeps the buffered bytes. The crate's guards
  wipe every buffer they hold, so only the library copies in this list keep such bytes.

Requests and answers carry only public data and ciphertext. The canary tests record every byte in
both directions and find no PIN, PIN hash, token, shared secret, `salt1`, output or platform key,
in whole or in any 16-byte window, nor the SHA-256 of any such secret.

## Tests

- Unit tests cover each CBOR rule, COSE keys, authenticator data, protocol 2, the PIN, `salt1`,
  the profile and each path rule.
- A fake key in `src/testkey/` runs the key's side of protocol 2, `hmac-secret` and ES256 straight
  on RustCrypto's crates. Flow tests run unlocks and enrollments on every path, and each check has
  a test that bends one answer and expects that check's error.
- A relay test swaps in its own key agreement. It learns the PIN's hash and the factor's output,
  which is design 24's documented residual for an active attacker on the link.
- [`fido.py`](../../wallet-tools/vectors/fido.py) makes the vectors in `tests/vectors/`.
  The [vector guide](../../wallet-tools/vectors/README.md#security-keys) lists its local inputs
  and independent checks. `flows.txt` pins each request byte for byte and each answer's result.
  `protocol2.txt`, `salt1.txt` and `cbor.txt` pin the parts. `examples.txt` holds
  CTAP 2.1's sample `hmac-secret` request and
  CTAP 2.0's sample `getAssertion` answer. `wycheproof_ecdh.txt` runs Wycheproof's ECDH P-256
  cases through `Exchange::begin`, and `wycheproof_ecdsa.txt` runs its ECDSA P-256 SHA-256 cases
  through the assertion's signature check.
- The [`fido_responses` target](../../wallet-tools/fuzz/fuzz_targets/fido_responses.rs)
  covers the six answer parsers, including CBOR, COSE keys and authenticator data.

## Later

- **Framing.** NFC APDUs, extended and chained, with `61 XX` and busy polling, and CTAPHID's init
  and continuation packets, `KEEPALIVE`, `CANCEL` and the init nonce. The init nonce needs its own
  draw site. The framing vectors and their fuzz targets come with that code.
- **Platform adapters.** Connect `Authenticator` to the phone's `IsoDep` or to USB HID
  through IOKit on macOS. Supply secure PIN prompts in each app.
- **Hardware.** Recorded `getInfo`, `makeCredential` and `getAssertion` exchanges from YubiKey 5
  keys and another manufacturer's key, with and without UV, become vectors. Phase 3 also confirms
  that each tested key accepts the RP ids `openfrost:signer` and `openfrost:wallet`.
- **Timeouts.** The 30-second and 5-second waits and `CTAPHID_CANCEL` belong to the transport.
