# Vectors

This folder holds the scripts that make test vectors for the wallet's crates in `wallet/crates/`.
Each script uses an implementation apart from the Rust code under test, so a vector never comes
from the code it checks. No script runs during a build, and no script links into the wallet.

## Keyslots

`keyslot.py` makes the vectors of `ofw-keyslot` (design 24) in
`wallet/crates/ofw-keyslot/tests/vectors/`. It uses Python's `cryptography` package, version 44 or
later, for P-256, HMAC, ChaCha20-Poly1305 and Argon2id. Design 24 isn't in this repository yet.
[doc/modules/ofw-keyslot.md](../../doc/modules/ofw-keyslot.md) states its format and rules.

| File | Contents |
| --- | --- |
| `hpke_rfc9180.py` | HKDF, HPKE (RFC 9180) written out from its spec, and Argon2id |
| `keyslot_format.py` | Design 24's labels, messages, keyring format and derivations |
| `keyslot_stores.py` | The fixed stores, slots and factor outputs the vectors use |
| `hash_to_curve.py` | The hash to P-256 of RFC 9380 (`P256_XMD:SHA-256_SSWU_RO_`), written out from the RFC in plain Python for vectors only |
| `keyslot_hardware.py` | The stores with a security key and a Touch ID key, a store whose writer chose the Touch ID peer point, and the pending Enclave key records |
| `keyslot_negative.py` | Design 24's negative cases, keyrings the crate must refuse, each with its error |
| `keyslot.py` | The vector files, and the checks that run before the script writes any file |

Before it writes any file, `keyslot.py` checks its HPKE against the HPKE test-vector set, its
Argon2id against RFC 9106's vector and its hash to P-256 against every vector of RFC 9380
appendix J.1.1.

Run the script from the repository root.

```sh
python3 wallet-tools/vectors/keyslot.py wallet/patches/hpke-0.13.0/test-vectors-5f503c5.json \
  wallet/crates/ofw-keyslot/tests/vectors
```

Inputs use fixed names or explicit byte sequences, so a second run writes the same files. A change to the vectors comes with a change to the scripts.

## Security keys

`fido.py` makes the vectors of `ofw-fido` (design 24) in `wallet/crates/ofw-fido/tests/vectors/`.
It uses Python's `cryptography` package, version 44 or later, for P-256, AES-256-CBC and
deterministic ECDSA. It also needs Yubico's `fido2` package, version 2 or later, for its
checks. [doc/modules/ofw-fido.md](../../doc/modules/ofw-fido.md) states the crate's rules.

| File | Contents |
| --- | --- |
| `fido_ctap.py` | CTAP 2.1's canonical CBOR, PIN/UV auth protocol 2 and the messages the crate sends and reads, written from the CTAP 2.1 spec |
| `fido_cases.py` | The CBOR cases, the published examples, and Wycheproof's cases in the vectors' text form |
| `fido.py` | The vector files, and the checks that run before the script writes any file |

Before writing files, `fido.py` checks protocol 2 and every valid CBOR map against
`python-fido2`. Each map must decode and both encoders must reproduce its exact bytes.
The decoder rejection cases deliberately contain invalid inputs and are checked in Rust.
The generator checks each Wycheproof case it copies with `cryptography`. Each ECDH point
must fall on or off the curve as its result says, and each ECDH shared secret must match. Each
valid ECDSA signature must verify, and every other ECDSA signature must fail.

The generator needs no network access. Run it from the repository root with `wycheproof` set
to the path of a local C2SP/Wycheproof checkout at commit
`c0cfeee0654850a5f407628a00381e6e685227cd`. It reads the two JSON files below. It keeps
the ECDH cases with a 65-byte uncompressed point, splits each point into its x and y
coordinates and writes valid private scalars as 32 bytes. It keeps all ECDSA cases with
their DER signatures. Both files retain the upstream test ids and verdicts.

```sh
python3 wallet-tools/vectors/fido.py "$wycheproof/testvectors_v1/ecdh_secp256r1_ecpoint_test.json" \
  "$wycheproof/testvectors_v1/ecdsa_secp256r1_sha256_test.json" wallet/crates/ofw-fido/tests/vectors
```
