"""HPKE (RFC 9180) for DHKEM(P-256, HKDF-SHA256), HKDF-SHA256 and ChaCha20-Poly1305, and Argon2id.

Both sit on Python's `cryptography` package, version 44 or later. HPKE is written out from
RFC 9180, and `check_hpke_vectors` checks it against the HPKE test-vector set before any keyslot
vector is made.
"""

import struct

from cryptography.hazmat.primitives import hashes, hmac, serialization
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.argon2 import Argon2id

# P-256's group order, from SEC 2.
P256_ORDER = 0xFFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551

KEM_P256 = 0x0010
KDF_SHA256 = 0x0001
AEAD_CHACHA = 0x0003
MODE_AUTH = 2
MODE_AUTH_PSK = 3


# HMAC, HKDF and SHA-256, from `cryptography`.


def hmac_sha256(key, message):
    mac = hmac.HMAC(key, hashes.SHA256())
    mac.update(message)
    return mac.finalize()


def hkdf_extract(salt, ikm):
    return hmac_sha256(salt if salt else bytes(32), ikm)


def hkdf_expand(prk, info, length):
    out, block, counter = b"", b"", 1
    while len(out) < length:
        block = hmac_sha256(prk, block + info + bytes([counter]))
        out += block
        counter += 1
    return out[:length]


def hkdf(salt, ikm, info, length=32):
    return hkdf_expand(hkdf_extract(salt, ikm), info, length)


def sha256(data):
    digest = hashes.Hash(hashes.SHA256())
    digest.update(data)
    return digest.finalize()


# HPKE, RFC 9180, for DHKEM(P-256, HKDF-SHA256), HKDF-SHA256 and ChaCha20-Poly1305.

KEM_SUITE = b"KEM" + struct.pack(">H", KEM_P256)
HPKE_SUITE = b"HPKE" + struct.pack(">HHH", KEM_P256, KDF_SHA256, AEAD_CHACHA)


def labeled_extract(suite, salt, name, ikm):
    return hkdf_extract(salt, b"HPKE-v1" + suite + name + ikm)


def labeled_expand(suite, prk, name, info, length):
    labeled_info = struct.pack(">H", length) + b"HPKE-v1" + suite + name + info
    return hkdf_expand(prk, labeled_info, length)


def private_key(sk_bytes):
    return ec.derive_private_key(int.from_bytes(sk_bytes, "big"), ec.SECP256R1())


def point_bytes(public_key):
    return public_key.public_bytes(
        serialization.Encoding.X962, serialization.PublicFormat.UncompressedPoint
    )


def public_key(pk_bytes):
    return ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), pk_bytes)


def derive_key_pair(ikm):
    """RFC 9180 section 7.1.3, DeriveKeyPair for P-256, with a bitmask of 0xFF."""
    prk = labeled_extract(KEM_SUITE, b"", b"dkp_prk", ikm)
    for counter in range(256):
        candidate = labeled_expand(KEM_SUITE, prk, b"candidate", bytes([counter]), 32)
        value = int.from_bytes(candidate, "big")
        if 0 < value < P256_ORDER:
            return candidate, point_bytes(private_key(candidate).public_key())
    raise ValueError("DeriveKeyPair failed")


def dh(sk_bytes, pk_bytes):
    return private_key(sk_bytes).exchange(ec.ECDH(), public_key(pk_bytes))


def auth_encap(pk_r, sk_s, ikm_e):
    sk_e, pk_e = derive_key_pair(ikm_e)
    pk_s = point_bytes(private_key(sk_s).public_key())
    dh_value = dh(sk_e, pk_r) + dh(sk_s, pk_r)
    kem_context = pk_e + pk_r + pk_s
    eae_prk = labeled_extract(KEM_SUITE, b"", b"eae_prk", dh_value)
    shared = labeled_expand(KEM_SUITE, eae_prk, b"shared_secret", kem_context, 32)
    return shared, pk_e


def key_schedule(mode, shared, info, psk, psk_id):
    psk_id_hash = labeled_extract(HPKE_SUITE, b"", b"psk_id_hash", psk_id)
    info_hash = labeled_extract(HPKE_SUITE, b"", b"info_hash", info)
    context = bytes([mode]) + psk_id_hash + info_hash
    secret = labeled_extract(HPKE_SUITE, shared, b"secret", psk)
    key = labeled_expand(HPKE_SUITE, secret, b"key", context, 32)
    base_nonce = labeled_expand(HPKE_SUITE, secret, b"base_nonce", context, 12)
    return key, base_nonce


def seal_auth(mode, pk_r, sk_s, ikm_e, info, aad, pt, psk=b"", psk_id=b""):
    """SealAuth or SealAuthPSK of one message, at sequence number 0."""
    shared, enc = auth_encap(pk_r, sk_s, ikm_e)
    key, base_nonce = key_schedule(mode, shared, info, psk, psk_id)
    return enc, ChaCha20Poly1305(key).encrypt(base_nonce, pt, aad)


def check_hpke_vectors(entries):
    """Checks this file's HPKE against the test-vector set, and returns the entries it passed."""
    passed = []
    for entry in entries:
        if (entry["kem_id"], entry["kdf_id"], entry["aead_id"]) != (KEM_P256, KDF_SHA256, AEAD_CHACHA):
            continue
        if entry["mode"] not in (MODE_AUTH, MODE_AUTH_PSK):
            continue
        h = {k: bytes.fromhex(v) for k, v in entry.items() if isinstance(v, str)}
        first = entry["encryptions"][0]
        aad, pt, ct = (bytes.fromhex(first[k]) for k in ("aad", "pt", "ct"))
        assert derive_key_pair(h["ikmE"]) == (h["skEm"], h["pkEm"])
        assert derive_key_pair(h["ikmR"]) == (h["skRm"], h["pkRm"])
        assert derive_key_pair(h["ikmS"]) == (h["skSm"], h["pkSm"])
        enc, sealed = seal_auth(
            entry["mode"], h["pkRm"], h["skSm"], h["ikmE"], h["info"], aad, pt,
            h.get("psk", b""), h.get("psk_id", b""),
        )
        assert (enc, sealed) == (h["enc"], ct), "HPKE differs from the test-vector set"
        passed.append((entry, h, aad, pt, ct))
    assert {e["mode"] for e, *_ in passed} == {MODE_AUTH, MODE_AUTH_PSK}
    return passed


# Argon2id, from `cryptography`.


def argon2id(password, salt, memory_kib, passes, lanes, secret=b"", ad=b""):
    kdf = Argon2id(
        salt=salt, length=32, iterations=passes, lanes=lanes, memory_cost=memory_kib,
        ad=ad or None, secret=secret or None,
    )
    return kdf.derive(password)


RFC9106_TAG = bytes.fromhex("0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659")

