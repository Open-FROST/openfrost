"""Keyslot formats and derivations, design 24 "Format" and "Derivation", written from the design."""

import hashlib
import struct

from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305

from hpke_rfc9180 import MODE_AUTH, MODE_AUTH_PSK, derive_key_pair, hkdf, seal_auth, sha256

PHONE = 1
DESKTOP = 2
MAC_SIGNER = 3

PIN, FINGERPRINT, PASSWORD, SECURITY_KEY, TOUCH_ID, KEYCHAIN = 1, 2, 3, 4, 5, 6
ARGON2_SET = (65536, 3, 4)
ARGON2_ALGORITHM = 1


def label(name):
    return b"openfrost/keyslot/v1/" + name


L_HMAC = label(b"hmac")
L_BIND = label(b"bind")
L_PSK = label(b"psk-id")
L_SLOT = label(b"slot")
L_SEED = label(b"seed")
L_WRAP = label(b"wrap")
L_SET = label(b"slot-set")
L_STATE = label(b"state")


def fixed(name, length):
    """Returns `length` bytes derived from `name`, for inputs that a test must repeat."""
    out = b""
    counter = 0
    while len(out) < length:
        out += hashlib.sha256(b"ofw-keyslot vector/" + name.encode() + bytes([counter])).digest()
        counter += 1
    return out[:length]



# Keyslot formats, design 24 "Format" and "Derivation".


def keychain_names(store_id, slot_id, salt):
    account = f"ks.{store_id.hex()}.{slot_id.hex()}.{salt[:8].hex()}"
    return account, "org.openfrost.wallet." + account


def factor_message(store_id, slot_id, kind, salt):
    return L_HMAC + b"\0" + store_id + slot_id + bytes([kind]) + salt


def binding_message(store_id, binding_id, slot_id):
    return L_BIND + b"\0" + store_id + binding_id + slot_id


def psk_id(binding_id, slot_id):
    return L_PSK + b"\0" + binding_id + slot_id


def params_for(factor):
    kind = factor["kind"]
    if kind == PASSWORD:
        return bytes([ARGON2_ALGORITHM]) + struct.pack("<III", *ARGON2_SET)
    if kind == SECURITY_KEY:
        cred_id = factor["credential_id"]
        return (
            bytes([factor["uv"], factor["transports"]]) + factor["aaguid"]
            + factor["credential_key"] + struct.pack("<H", len(cred_id)) + cred_id
        )
    if kind == TOUCH_ID:
        return factor["enclave_key"]
    return b""


def entry_bytes(factor):
    params = params_for(factor)
    return bytes([factor["kind"]]) + factor["salt"] + struct.pack("<H", len(params)) + params


def description(slot):
    factors = sorted(slot["factors"], key=lambda f: (f["kind"], f["salt"]))
    return slot["id"] + bytes([len(factors)]) + b"".join(entry_bytes(f) for f in factors)


def header_bytes(store):
    return (
        b"OFKR" + bytes([1, store["platform"]]) + store["store_id"] + store["sender_pk"]
        + struct.pack("<QQ", store["generation"], store["state_gen"]) + store["binding_id"]
        + bytes([len(store["slots"])])
    )


def transcript(static_header, desc):
    return sha256(L_SLOT + b"\0" + static_header + desc)


def slot_seed(t_i, outputs):
    return hkdf(t_i, b"".join(outputs), L_SEED + b"\0")


def state_key(store_id, master_key):
    return hkdf(store_id, master_key, L_STATE + b"\0")


def slot_set_key(r, master_key, store_id):
    return hkdf(r, master_key, L_SET + b"\0" + store_id)


def slot_outputs(slot):
    factors = sorted(slot["factors"], key=lambda f: (f["kind"], f["salt"]))
    return [f["output"] for f in factors]


def wrap(store, slot, header, t_i, pk_i):
    info, aad = L_WRAP + b"\0", header + t_i
    if store["platform"] in (PHONE, MAC_SIGNER):
        return seal_auth(
            MODE_AUTH_PSK, pk_i, store["sender_sk"], slot["ikm_e"], info, aad,
            store["master_key"], slot["binding"], psk_id(store["binding_id"], slot["id"]),
        )
    return seal_auth(MODE_AUTH, pk_i, store["sender_sk"], slot["ikm_e"], info, aad, store["master_key"])


def slot_set_plaintext(store, rows):
    out = bytes([1]) + struct.pack("<QQ", store["generation"], store["state_gen"])
    out += store["binding_id"] + store["sender_sk"] + bytes([len(rows)])
    return out + b"".join(slot_id + t_i + pk_i for slot_id, t_i, pk_i in rows)


def seal_slots(store):
    """Seals every slot's wrap, and returns the header, each record's parts and the slot-set rows."""
    store["slots"].sort(key=lambda s: s["id"])
    header = header_bytes(store)
    records, rows = [], []
    for slot in store["slots"]:
        desc = description(slot)
        t_i = transcript(header[:87], desc)
        _, pk_i = derive_key_pair(slot_seed(t_i, slot_outputs(slot)))
        enc, ct = wrap(store, slot, header, t_i, pk_i)
        assert len(enc) == 65 and len(ct) == 48
        records.append((desc, enc, ct))
        rows.append((slot["id"], t_i, pk_i))
    return header, records, rows


def seal_slot_set(store, header, plaintext):
    key = slot_set_key(store["r"], store["master_key"], store["store_id"])
    return store["r"] + ChaCha20Poly1305(key).encrypt(bytes(12), plaintext, header)


def assemble(header, records, sealed):
    body = b"".join(desc + enc + ct for desc, enc, ct in records)
    return header + body + struct.pack("<H", len(sealed)) + sealed


def build_keyring(store):
    """Serializes a whole keyring, and returns its bytes and the parts the vectors name."""
    header, records, rows = seal_slots(store)
    plaintext = slot_set_plaintext(store, rows)
    assert len(plaintext) == 66 + 113 * len(rows)
    sealed = seal_slot_set(store, header, plaintext)
    return assemble(header, records, sealed), header, plaintext, sealed


