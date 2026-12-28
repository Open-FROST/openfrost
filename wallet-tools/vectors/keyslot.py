#!/usr/bin/env python3
"""Makes the test vectors of ofw-keyslot (design 24) apart from the Rust code under test.

The vectors come from Python's `cryptography` package (version 44 or later, for Argon2id). HPKE
(RFC 9180) is written out here from its spec, over `cryptography`'s P-256, HMAC and
ChaCha20-Poly1305, and checked against the HPKE test-vector set before it makes any vector. The
hash to P-256 (RFC 9380) is written out too, and checked against every vector of appendix J.1.1.

Usage: keyslot.py <hpke test-vectors.json> <output directory>

The JSON is the test-vector set that the `hpke` crate ships, in
wallet/patches/hpke-0.13.0/test-vectors-5f503c5.json. Other inputs use fixed names or explicit byte
sequences, so a rerun writes the same files.
"""

import json
import sys
from pathlib import Path

from hash_to_curve import RFC_DST, check_rfc_vectors
from hpke_rfc9180 import (
    KEM_P256, MODE_AUTH, MODE_AUTH_PSK, RFC9106_TAG, argon2id, check_hpke_vectors,
    derive_key_pair,
)
from keyslot_format import (
    ARGON2_SET, FINGERPRINT, PASSWORD, PHONE, PIN, binding_message, build_keyring, description,
    factor_message, fixed, header_bytes, keychain_names, psk_id, slot_outputs, slot_seed, slot_set_key, state_key,
    transcript, wrap,
)
from keyslot_hardware import hardware_cases, pending_cases
from keyslot_negative import format_cases, open_cases
from keyslot_stores import (
    add_slot, desktop_store, make_store, native_store, phone_keys_store, phone_store, rekeyed,
)


class Writer:
    def __init__(self, path, comment):
        self.path = path
        self.lines = [f"# {line}".rstrip() for line in comment.strip().splitlines()]

    def case(self, name, fields):
        self.lines += ["", f"[{name}]"]
        for key, value in fields:
            text = value.hex() if isinstance(value, bytes) else str(value)
            self.lines.append(f"{key} = {text}")

    def save(self):
        self.path.write_text("\n".join(self.lines) + "\n")


def keyring_fields(store):
    keyring, *_ = build_keyring(store)
    fields = [
        ("platform", store["platform"]), ("keyring", keyring),
        ("master_key", store["master_key"]),
        ("state_key", state_key(store["store_id"], store["master_key"])),
    ]
    for i, slot in enumerate(store["slots"]):
        fields.append((f"slot{i}_outputs", b"".join(slot_outputs(slot))))
        if store["platform"] == PHONE:
            fields.append((f"slot{i}_binding", slot["binding"]))
    return fields


def write_messages(out):
    w = Writer(out / "messages.txt", "The factor message m, the binding message m_bind and psk_id.")
    for i, kind in enumerate((PIN, FINGERPRINT, PASSWORD)):
        ids = [fixed(f"messages/{i}/{part}", 16) for part in ("store", "slot", "binding")]
        salt = fixed(f"messages/{i}/salt", 32)
        w.case(f"kind-{kind}", [
            ("store_id", ids[0]), ("slot_id", ids[1]), ("binding_id", ids[2]), ("kind", kind),
            ("salt", salt), ("m", factor_message(ids[0], ids[1], kind, salt)),
            ("m_bind", binding_message(ids[0], ids[2], ids[1])), ("psk_id", psk_id(ids[2], ids[1])),
        ])
    w.save()


def write_argon2id(out):
    w = Writer(out / "argon2id.txt", "Argon2id v0x13 with 32 bytes of output, from Python's cryptography.\n"
               "The last case is RFC 9106's Argon2id vector, section 5.3.")
    for name, password in (("shortest", b"8 chars!"), ("longest", b"x" * 63 + b"~")):
        salt = fixed("argon2/" + name, 32)
        w.case(name, [("password", password), ("salt", salt), ("memory_kib", ARGON2_SET[0]),
                      ("passes", ARGON2_SET[1]), ("lanes", ARGON2_SET[2]), ("secret", b""),
                      ("ad", b""), ("output", argon2id(password, salt, *ARGON2_SET))])
    rfc = (bytes([1]) * 32, bytes([2]) * 16, 32, 3, 4, bytes([3]) * 8, bytes([4]) * 12)
    tag = argon2id(*rfc)
    assert tag == RFC9106_TAG, "Argon2id differs from RFC 9106"
    w.case("rfc9106", [("password", rfc[0]), ("salt", rfc[1]), ("memory_kib", rfc[2]),
                       ("passes", rfc[3]), ("lanes", rfc[4]), ("secret", rfc[5]), ("ad", rfc[6]),
                       ("output", tag)])
    w.save()


def write_hpke(out, passed):
    w = Writer(out / "hpke.txt", "The HPKE test-vector set's entries for DHKEM(P-256, HKDF-SHA256),\n"
               "HKDF-SHA256 and ChaCha20-Poly1305 in modes 2 and 3, first encryption only.")
    for n, (entry, h, aad, pt, ct) in enumerate(passed):
        w.case(f"mode-{entry['mode']}-{n}", [
            ("mode", entry["mode"]), ("ikm_e", h["ikmE"]), ("sk_r", h["skRm"]), ("pk_r", h["pkRm"]),
            ("sk_s", h["skSm"]), ("pk_s", h["pkSm"]), ("psk", h.get("psk", b"")),
            ("psk_id", h.get("psk_id", b"")), ("info", h["info"]), ("aad", aad), ("pt", pt),
            ("enc", h["enc"]), ("ct", ct),
        ])
    w.save()


def write_derive_keypair(out, entries):
    w = Writer(out / "derive_keypair.txt", "RFC 9180 DeriveKeyPair for DHKEM(P-256, HKDF-SHA256),\n"
               "from the HPKE test-vector set.")
    seen = set()
    for entry in entries:
        if entry["kem_id"] != KEM_P256:
            continue
        for ikm, sk, pk in (("ikmE", "skEm", "pkEm"), ("ikmR", "skRm", "pkRm"), ("ikmS", "skSm", "pkSm")):
            if ikm not in entry or entry[ikm] in seen:
                continue
            seen.add(entry[ikm])
            values = [bytes.fromhex(entry[k]) for k in (ikm, sk, pk)]
            assert derive_key_pair(values[0]) == (values[1], values[2])
            w.case(f"case-{len(seen)}", [("ikm", values[0]), ("sk", values[1]), ("pk", values[2])])
    w.save()


def derivation_fields(store, slot):
    static_header = header_bytes(store)[:87]
    desc = description(slot)
    t_i = transcript(static_header, desc)
    outputs = slot_outputs(slot)
    seed = slot_seed(t_i, outputs)
    sk, pk = derive_key_pair(seed)
    return [
        ("static_header", static_header), ("description", desc), ("outputs", b"".join(outputs)),
        ("transcript", t_i), ("seed", seed), ("sk", sk), ("pk", pk),
    ]


def native_fields(store):
    slot = store["slots"][0]
    password, keychain = slot["factors"]
    account, tag = keychain_names(store["store_id"], slot["id"], keychain["salt"])
    header, *rest = derivation_fields(store, slot)
    return [
        ("store_id", store["store_id"]), ("slot_id", slot["id"]), ("sender_ikm", store["sender_ikm"]),
        ("password_salt", password["salt"]), ("keychain_salt", keychain["salt"]),
        ("keychain_secret", keychain["output"]), ("password", password["password"]),
        header, ("account", account), ("application_tag", tag), *rest,
    ]


def write_derive(out):
    w = Writer(out / "derive.txt", "The slot transcript T_i, the seed and the slot key pair.")
    for store in (phone_store(), desktop_store(), phone_keys_store()):
        for slot in sorted(store["slots"], key=lambda s: s["id"]):
            w.case(f"{store['name']}-{slot['id'].hex()[:8]}", derivation_fields(store, slot))
    native = native_store()
    w.case(native["name"], native_fields(native))
    w.save()


def write_wrap(out):
    w = Writer(out / "wrap.txt", "Keyslot wraps with a fixed ephemeral key. Mode 2 is the desktop's\n"
               "auth mode, and mode 3 the phone's auth-PSK mode with the binding answer as the PSK.")
    for store in (phone_store(), desktop_store()):
        header = header_bytes(store)
        slot = sorted(store["slots"], key=lambda s: s["id"])[0]
        t_i = transcript(header[:87], description(slot))
        seed = slot_seed(t_i, slot_outputs(slot))
        _, pk_i = derive_key_pair(seed)
        enc, ct = wrap(store, slot, header, t_i, pk_i)
        phone = store["platform"] == PHONE
        w.case(store["name"], [
            ("mode", MODE_AUTH_PSK if phone else MODE_AUTH), ("seed", seed),
            ("sender_sk", store["sender_sk"]), ("sender_pk", store["sender_pk"]),
            ("ikm_e", slot["ikm_e"]), ("header", header), ("transcript", t_i),
            ("psk", slot["binding"] if phone else b""),
            ("psk_id", psk_id(store["binding_id"], slot["id"]) if phone else b""),
            ("master_key", store["master_key"]), ("enc", enc), ("ct", ct),
        ])
    w.save()


def write_slot_set(out):
    w = Writer(out / "slot_set.txt", "The sealed slot set with a fixed r, and the state key.")
    for store in (phone_store(), desktop_store()):
        _, header, plaintext, sealed = build_keyring(store)
        w.case(store["name"], [
            ("master_key", store["master_key"]), ("store_id", store["store_id"]), ("r", store["r"]),
            ("header", header), ("plaintext", plaintext),
            ("slot_set_key", slot_set_key(store["r"], store["master_key"], store["store_id"])),
            ("sealed", sealed), ("state_key", state_key(store["store_id"], store["master_key"])),
        ])
    w.save()


def write_keyrings(out):
    w = Writer(out / "keyrings.txt", "Whole keyrings with fixed factor outputs and binding answers.\n"
               "Each slot's outputs are in canonical order, and slots are in keyring order.")
    for store in (phone_store(), desktop_store(), phone_keys_store()):
        w.case(store["name"], keyring_fields(store))
    native = native_store()
    draws = [("ikm_e", native["slots"][0]["ikm_e"]), ("r", native["r"])]
    w.case(native["name"], keyring_fields(native) + draws)
    w.save()


def write_rekey(out):
    w = Writer(out / "rekey.txt", "A phone keyring before and after a re-key. The slot key pairs stay,\n"
               "the binding changes, and the answers from before the re-key open nothing after it.")
    before = make_store("rekey", PHONE, 3, 2, "rekey/binding/3")
    add_slot(before, "pin", [(PIN, {})])
    add_slot(before, "finger", [(FINGERPRINT, {})])
    w.case("before", keyring_fields(before))
    after = rekeyed(before, "rekey/binding/4")
    fields = keyring_fields(after)
    for i, slot in enumerate(after["slots"]):
        fields.append((f"stale_slot{i}_binding", slot["stale_binding"]))
    w.case("after", fields)
    w.save()


def write_negative(out):
    w = Writer(out / "negative.txt", "Keyrings the crate must refuse, design 24 \"Negative keyslot cases\".\n"
               "A case with no slot key names the error Keyring::parse returns. A case with a slot\n"
               "parses, and names the error opening that slot with its outputs and binding returns.")
    for name, keyring, expect in format_cases():
        w.case(name, [("platform", PHONE), ("keyring", keyring), ("expect", expect)])
    for name, fields in open_cases():
        w.case(name, fields)
    w.save()


def write_hash_to_curve(out, passed):
    w = Writer(out / "hash_to_curve.txt", "RFC 9380 appendix J.1.1, P256_XMD:SHA-256_SSWU_RO_.")
    for n, (msg, point) in enumerate(passed):
        w.case(f"rfc9380-{n}", [("dst", RFC_DST), ("msg", msg), ("point", point)])
    w.save()


def write_hardware(out):
    w = Writer(out / "hardware.txt", "Stores with a security key and a Touch ID key. The peer points come from\n"
               "hash_to_curve.py. In chosen-peer a writer who knows the Touch ID public key\n"
               "sealed the slot for its own peer point, so the store must not open.")
    for name, fields in hardware_cases():
        w.case(name, fields)
    w.save()


def write_pending(out):
    w = Writer(out / "pending.txt", "Fixed-byte OFWPEND1 pending Enclave key records (platforms 2 and 3).")
    for name, fields in pending_cases():
        w.case(name, fields)
    w.save()


def main():
    entries = json.loads(Path(sys.argv[1]).read_text())
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    passed = check_hpke_vectors(entries)
    curve_points = check_rfc_vectors()
    write_messages(out)
    write_argon2id(out)
    write_hpke(out, passed)
    write_derive_keypair(out, entries)
    write_derive(out)
    write_wrap(out)
    write_slot_set(out)
    write_keyrings(out)
    write_rekey(out)
    write_negative(out)
    write_hash_to_curve(out, curve_points)
    write_hardware(out)
    write_pending(out)


if __name__ == "__main__":
    main()
