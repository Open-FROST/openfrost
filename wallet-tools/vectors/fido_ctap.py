"""CTAP 2.1's canonical CBOR, PIN/UV auth protocol 2 and the messages ofw-fido sends and reads,
written from the CTAP 2.1 spec (fido-v2.1-ps-20210615) and design 24.

HMAC and HKDF come from Python's standard library. P-256, AES-256-CBC and ECDSA come from
`cryptography`.
"""

import hashlib
import hmac as std_hmac

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes

CURVE = ec.SECP256R1()
ORDER = 0xFFFFFFFF00000000FFFFFFFFFFFFFFFFBCE6FAADA7179E84F3B9CAC2FC632551

GET_INFO, CLIENT_PIN, MAKE_CREDENTIAL, GET_ASSERTION = 0x04, 0x06, 0x01, 0x02
SUB_RETRIES, SUB_KEY_AGREEMENT, SUB_TOKEN_UV, SUB_TOKEN_PIN = 0x01, 0x02, 0x06, 0x09
PERMISSION_MC, PERMISSION_GA = 0x01, 0x02
ALG_KEY_AGREEMENT, ALG_ES256 = -25, -7
FLAG_UP, FLAG_UV, FLAG_AT, FLAG_ED = 0x01, 0x04, 0x40, 0x80
PROTOCOL = 2


# CBOR, CTAP 2.1 section 8: shortest heads, definite lengths, keys sorted by major type, then by
# encoded length, then bytewise.

def _head(major, value):
    if value < 24:
        return bytes([major << 5 | value])
    for info, size in ((24, 1), (25, 2), (26, 4), (27, 8)):
        if value < 1 << (8 * size):
            return bytes([major << 5 | info]) + value.to_bytes(size, "big")
    raise ValueError("integer too large")


def cbor(value):
    if value is True or value is False:
        return b"\xf5" if value else b"\xf4"
    if isinstance(value, int):
        return _head(0, value) if value >= 0 else _head(1, -1 - value)
    if isinstance(value, bytes):
        return _head(2, len(value)) + value
    if isinstance(value, str):
        raw = value.encode()
        return _head(3, len(raw)) + raw
    if isinstance(value, list):
        return _head(4, len(value)) + b"".join(cbor(item) for item in value)
    if isinstance(value, dict):
        keys = sorted(
            ((cbor(key), key) for key in value),
            key=lambda pair: (pair[0][0] >> 5, len(pair[0]), pair[0]),
        )
        return _head(5, len(value)) + b"".join(raw + cbor(value[key]) for raw, key in keys)
    raise TypeError(type(value))


# HMAC-SHA-256 and HKDF (RFC 5869).

def hmac_sha256(key, message):
    return std_hmac.new(key, message, hashlib.sha256).digest()


def hkdf(salt, ikm, info, length):
    prk = hmac_sha256(salt, ikm)
    out, block, counter = b"", b"", 1
    while len(out) < length:
        block = hmac_sha256(prk, block + info + bytes([counter]))
        out += block
        counter += 1
    return out[:length]


# PIN/UV auth protocol 2, CTAP 2.1 section 6.5.7.

def private_key(scalar_bytes):
    return ec.derive_private_key(int.from_bytes(scalar_bytes, "big"), CURVE)


def point(key):
    numbers = key.public_key().public_numbers()
    return b"\x04" + numbers.x.to_bytes(32, "big") + numbers.y.to_bytes(32, "big")


def ecdh_z(own, peer_point):
    peer = ec.EllipticCurvePublicKey.from_encoded_point(CURVE, peer_point)
    return own.exchange(ec.ECDH(), peer)


def kdf(z):
    salt = b"\x00" * 32
    return hkdf(salt, z, b"CTAP2 HMAC key", 32) + hkdf(salt, z, b"CTAP2 AES key", 32)


def encrypt(shared, iv, plaintext):
    enc = Cipher(algorithms.AES(shared[32:]), modes.CBC(iv)).encryptor()
    return iv + enc.update(plaintext) + enc.finalize()


def decrypt(shared, ciphertext):
    dec = Cipher(algorithms.AES(shared[32:]), modes.CBC(ciphertext[:16])).decryptor()
    return dec.update(ciphertext[16:]) + dec.finalize()


def authenticate(key, message):
    return hmac_sha256(key[:32], message)


def cose(point_bytes, alg):
    return {1: 2, 3: alg, -1: 1, -2: point_bytes[1:33], -3: point_bytes[33:]}


# Requests, as design 24 "Security keys" lists their fields.

def client_pin(subcommand, extra=None):
    params = {1: PROTOCOL, 2: subcommand}
    params.update(extra or {})
    return bytes([CLIENT_PIN]) + cbor(params)


def token_request(platform_point, permission, rp, pin_hash_enc=None):
    extra = {3: cose(platform_point, ALG_KEY_AGREEMENT), 9: permission, 10: rp}
    if pin_hash_enc is None:
        return client_pin(SUB_TOKEN_UV, extra)
    extra[6] = pin_hash_enc
    return client_pin(SUB_TOKEN_PIN, extra)


def make_credential(cdh, rp, slot_id, cred_protect, rk, param):
    params = {
        1: cdh,
        2: {"id": rp, "name": "OpenFROST"},
        3: {"id": slot_id, "name": "keyslot"},
        4: [{"alg": ALG_ES256, "type": "public-key"}],
        6: {"credProtect": cred_protect, "hmac-secret": True},
    }
    if rk:
        params[7] = {"rk": False}
    if param is not None:
        params[8] = param
        params[9] = PROTOCOL
    return bytes([MAKE_CREDENTIAL]) + cbor(params)


def get_assertion(rp, cdh, credential_id, platform_point, salt_enc, salt_auth, param):
    hmac_input = {1: cose(platform_point, ALG_KEY_AGREEMENT), 2: salt_enc, 3: salt_auth, 4: PROTOCOL}
    params = {
        1: rp,
        2: cdh,
        3: [{"id": credential_id, "type": "public-key"}],
        4: {"hmac-secret": hmac_input},
        5: {"up": True},
    }
    if param is not None:
        params[6] = param
        params[7] = PROTOCOL
    return bytes([GET_ASSERTION]) + cbor(params)


# Answers from a key, signed with deterministic ECDSA so a rerun writes the same bytes.

def ok(value):
    return b"\x00" + cbor(value)


def sign(key, message):
    return key.sign(message, ec.ECDSA(hashes.SHA256(), deterministic_signing=True))


def auth_data(rp, flags, attested=b"", extensions=None):
    out = hashlib.sha256(rp.encode()).digest() + bytes([flags]) + (5).to_bytes(4, "big")
    return out + attested + (cbor(extensions) if extensions is not None else b"")


def attested_data(aaguid, credential_id, credential_point):
    length = len(credential_id).to_bytes(2, "big")
    return aaguid + length + credential_id + cbor(cose(credential_point, ALG_ES256))


def credential_response(credential, rp, cdh, flags, aaguid, credential_id, cred_protect):
    extensions = {"credProtect": cred_protect, "hmac-secret": True}
    attested = attested_data(aaguid, credential_id, point(credential))
    data = auth_data(rp, flags, attested, extensions)
    att_stmt = {"alg": ALG_ES256, "sig": sign(credential, data + cdh)}
    return ok({1: "packed", 2: data, 3: att_stmt})


def assertion_response(credential, rp, cdh, flags, credential_id, output_enc):
    data = auth_data(rp, flags, extensions={"hmac-secret": output_enc})
    descriptor = {"id": credential_id, "type": "public-key"}
    return ok({1: descriptor, 2: data, 3: sign(credential, data + cdh)})
