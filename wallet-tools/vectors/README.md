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
| `keyslot_negative.py` | Design 24's negative cases, keyrings the crate must refuse, each with its error |
| `keyslot.py` | The vector files, and the checks that run before the script writes any file |

Before it writes any file, `keyslot.py` checks its HPKE against the HPKE test-vector set and its
Argon2id against RFC 9106's vector.

Run the script from the repository root.

```sh
python3 wallet-tools/vectors/keyslot.py wallet/patches/hpke-0.13.0/test-vectors-5f503c5.json \
  wallet/crates/ofw-keyslot/tests/vectors
```

Every input is a fixed value derived from a name in the scripts, so a second run writes the same
files. A change to the vectors comes with a change to the scripts.
