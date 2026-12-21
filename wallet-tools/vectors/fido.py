#!/usr/bin/env python3
"""Makes the test vectors of ofw-fido (design 24) apart from the Rust code under test.

CTAP 2.1's canonical CBOR and PIN/UV auth protocol 2 are written out in fido_ctap.py from the
spec. Before it writes any file, the script checks them against Yubico's python-fido2. It also
checks each Wycheproof case it copies with `cryptography`: the ECDH curve check and shared secret,
and the ECDSA verdict.

Usage: fido.py <ecdh_secp256r1_ecpoint_test.json> <ecdsa_secp256r1_sha256_test.json> <output dir>

The two JSON files are Wycheproof's, from github.com/C2SP/wycheproof at commit
c0cfeee0654850a5f407628a00381e6e685227cd, in testvectors_v1/. Every other input is a fixed value
derived from a name, so a rerun writes the same files.
"""

import hashlib
import json
import sys
from pathlib import Path

from fido2 import cbor as fido2_cbor
from fido2.ctap2.pin import PinProtocolV2

from fido_cases import (
    CBOR_CASES, CTAP20_GET_ASSERTION_RESPONSE, CTAP21_HMAC_SECRET_SAMPLE, wycheproof_ecdh,
    wycheproof_ecdsa,
)
from fido_ctap import (
    FLAG_AT, FLAG_ED, FLAG_UP, FLAG_UV, ALG_KEY_AGREEMENT, PERMISSION_GA, PERMISSION_MC,
    SUB_KEY_AGREEMENT, SUB_RETRIES, assertion_response, authenticate, cbor, client_pin, cose,
    credential_response, decrypt, ecdh_z, encrypt, get_assertion, hmac_sha256, kdf,
    make_credential, ok, point, private_key, token_request,
)

RP = "openfrost:signer"
PIN = b"4826"
PIN_RETRIES_FIELD, INITIAL_RETRIES = 0x03, 8
AAGUID = bytes.fromhex("cb69481e8ff7403993ec0a2729a154a8")
L_FIDO = b"openfrost/keyslot/v1/fido-salt"
UV_OFF, UV_PIN, UV_BUILTIN = 0, 1, 2
OPTIONS = {
    "pin": {"rk": True, "up": True, "clientPin": True, "pinUvAuthToken": True},
    "builtin": {"rk": True, "up": True, "uv": True, "pinUvAuthToken": True},
    None: {"up": True, "clientPin": False},
}


def fixed(name, length):
    """Returns `length` bytes derived from `name`, for inputs that a test must repeat."""
    out, counter = b"", 0
    while len(out) < length:
        out += hashlib.sha256(b"ofw-fido vector/" + name.encode() + bytes([counter])).digest()
        counter += 1
    return out[:length]


# These fields carry one command or status byte before the CBOR map.
CTAP_MESSAGES = {
    "request", "response", "info", "key_agreement", "token_request", "token_response",
    "assertion_request", "assertion_response", "credential_request", "credential_response",
}


class Writer:
    def __init__(self, path, comment):
        self.path = path
        self.lines = [f"# {line}".rstrip() for line in comment.strip().splitlines()]
        self.maps = []

    def case(self, name, fields):
        self.lines += ["", f"[{name}]"]
        for key, value in fields:
            text = value.hex() if isinstance(value, bytes) else str(value)
            self.lines.append(f"{key} = {text}")
            if key == "cbor" and dict(fields).get("expect", "ok") == "ok":
                self.maps.append((name, key, value))
            elif key in CTAP_MESSAGES and (name, key) != ("get-info", "request"):
                # getInfo has no parameters. Every other message has a map.
                self.maps.append((name, key, value[1:]))

    def save(self):
        self.path.write_text("\n".join(self.lines) + "\n")


def info_response(options):
    return ok({1: ["FIDO_2_0", "FIDO_2_1"], 2: ["credProtect", "hmac-secret"], 3: AAGUID,
               4: options, 5: 1200, 6: [2, 1]})


def salt1(store_id, slot_id, salt):
    return hashlib.sha256(L_FIDO + b"\x00" + store_id + slot_id + salt).digest()


def write_protocol2(out):
    w = Writer(out / "protocol2.txt", "PIN/UV auth protocol 2 with fixed key pairs and IVs.")
    for name in ("p2-a", "p2-b"):
        platform_sk, key_sk = fixed(name + "/platform", 32), fixed(name + "/key", 32)
        platform, key = private_key(platform_sk), private_key(key_sk)
        z = ecdh_z(platform, point(key))
        shared = kdf(z)
        assert shared == kdf(ecdh_z(key, point(platform)))
        pin_hash = hashlib.sha256(PIN).digest()[:16]
        token, cdh = fixed(name + "/token", 32), fixed(name + "/cdh", 32)
        ids = fixed(name + "/store", 16), fixed(name + "/slot", 16), fixed(name + "/salt", 32)
        s1 = salt1(*ids)
        iv_pin, iv_token = fixed(name + "/iv-pin", 16), fixed(name + "/iv-token", 16)
        iv_salt, iv_output = fixed(name + "/iv-salt", 16), fixed(name + "/iv-output", 16)
        salt_enc = encrypt(shared, iv_salt, s1)
        output = hmac_sha256(fixed(name + "/cred-random", 32), s1)
        w.case(name, [
            ("platform_sk", platform_sk), ("key_sk", key_sk), ("platform_pk", point(platform)),
            ("key_pk", point(key)), ("z", z), ("shared", shared), ("pin", PIN),
            ("pin_hash", pin_hash), ("iv_pin", iv_pin), ("pin_hash_enc", encrypt(shared, iv_pin, pin_hash)),
            ("token", token), ("token_enc", encrypt(shared, iv_token, token)),
            ("store_id", ids[0]), ("slot_id", ids[1]), ("salt", ids[2]), ("salt1", s1),
            ("iv_salt", iv_salt), ("salt_enc", salt_enc), ("salt_auth", authenticate(shared, salt_enc)),
            ("output", output), ("output_enc", encrypt(shared, iv_output, output)),
            ("client_data_hash", cdh), ("pin_uv_auth_param", authenticate(token, cdh)),
        ])
    return w


def write_salt1(out):
    w = Writer(out / "salt1.txt", "salt1 = SHA-256(L_fido || 0x00 || store_id || slot_id || salt).")
    for name in ("salt1-a", "salt1-b", "salt1-c"):
        ids = fixed(name + "/store", 16), fixed(name + "/slot", 16), fixed(name + "/salt", 32)
        w.case(name, [("store_id", ids[0]), ("slot_id", ids[1]), ("salt", ids[2]), ("salt1", salt1(*ids))])
    return w


def write_cbor(out):
    w = Writer(out / "cbor.txt", "CTAP 2.1 canonical CBOR, and the error each refused form gives.")
    for name, data, expect in CBOR_CASES:
        w.case(name, [("cbor", data), ("expect", expect)])
    return w


def exchange_fields(name, path, permission):
    """The fields of one exchange up to its token: key agreement, then the PIN or UV request."""
    platform_sk, key = fixed(name + "/platform", 32), private_key(fixed(name + "/key", 32))
    platform = private_key(platform_sk)
    shared = kdf(ecdh_z(platform, point(key)))
    fields = [("platform_sk", platform_sk), ("key_agreement", ok({1: cose(point(key), ALG_KEY_AGREEMENT)}))]
    if path is None:
        return fields, shared, platform, None
    pin_hash_enc = None
    if path == "pin":
        iv_pin = fixed(name + "/iv-pin", 16)
        pin_hash_enc = encrypt(shared, iv_pin, hashlib.sha256(PIN).digest()[:16])
        fields += [("pin", PIN), ("iv_pin", iv_pin)]
    token = fixed(name + "/token", 32)
    fields += [
        ("token_request", token_request(point(platform), permission, RP, pin_hash_enc)),
        ("token_response", ok({2: encrypt(shared, fixed(name + "/iv-token", 16), token)})),
    ]
    return fields, shared, platform, token


def unlock_case(name, path):
    credential = private_key(fixed("credential", 32))
    fields, shared, platform, token = exchange_fields(name, path, PERMISSION_GA)
    cdh, iv_salt, s1 = fixed(name + "/cdh", 32), fixed(name + "/iv-salt", 16), fixed(name + "/salt1", 32)
    salt_enc = encrypt(shared, iv_salt, s1)
    credential_id = fixed(name + "/credential-id", 48)
    param = authenticate(token, cdh) if token else None
    request = get_assertion(RP, cdh, credential_id, point(platform), salt_enc, authenticate(shared, salt_enc), param)
    output = hmac_sha256(fixed(name + "/cred-random", 32), s1)
    output_enc = encrypt(shared, fixed(name + "/iv-output", 16), output)
    flags = FLAG_UP | FLAG_ED | (FLAG_UV if path else 0)
    uv = {None: UV_OFF, "pin": UV_PIN, "builtin": UV_BUILTIN}[path]
    return [("info", info_response(OPTIONS[path]))] + fields + [
        ("client_data_hash", cdh), ("iv_salt", iv_salt), ("salt1", s1),
        ("credential_id", credential_id), ("credential_pk", point(credential)), ("uv", uv),
        ("assertion_request", request),
        ("assertion_response", assertion_response(credential, RP, cdh, flags, credential_id, output_enc)),
        ("output", output),
    ]


def enroll_case(name, path, on, rk):
    credential = private_key(fixed("credential", 32))
    options = dict(OPTIONS[path], **({"rk": True} if rk else {}))
    if not rk:
        options.pop("rk", None)
    # Tokenless creation needs no key agreement, so its case starts no exchange.
    fields, _, _, token = exchange_fields(name, path, PERMISSION_MC) if path else ([], None, None, None)
    cdh, slot_id = fixed(name + "/cdh", 32), fixed(name + "/slot-id", 16)
    cred_protect = 3 if on else 2
    param = authenticate(token, cdh) if token else None
    credential_id = fixed(name + "/credential-id", 64)
    flags = FLAG_UP | FLAG_AT | FLAG_ED | (FLAG_UV if path else 0)
    uv = {"pin": UV_PIN, "builtin": UV_BUILTIN}[path] if on else UV_OFF
    return [("info", info_response(options))] + fields + [
        ("client_data_hash", cdh), ("slot_id", slot_id), ("setting", "on" if on else "off"),
        ("credential_request", make_credential(cdh, RP, slot_id, cred_protect, rk, param)),
        ("credential_response", credential_response(credential, RP, cdh, flags, AAGUID, credential_id, cred_protect)),
        ("transports", 3), ("uv", uv), ("aaguid", AAGUID), ("credential_pk", point(credential)),
        ("credential_id", credential_id),
    ]


def write_flows(out):
    w = Writer(out / "flows.txt", """
Whole unlocks and enrollments from fixed draws and fixed key answers: every request the crate
must send, byte for byte, and every answer it must accept, with the output or entry it yields.
The two requests that come before any key agreement are the first cases.""")
    w.case("get-info", [("request", bytes([0x04]))])
    w.case("pin-retries", [
        ("request", client_pin(SUB_RETRIES)), ("response", ok({PIN_RETRIES_FIELD: INITIAL_RETRIES})),
    ])
    w.case("key-agreement", [("request", client_pin(SUB_KEY_AGREEMENT))])
    for name, path in (("unlock-pin", "pin"), ("unlock-builtin", "builtin"), ("unlock-off", None)):
        w.case(name, unlock_case(name, path))
    for name, path, on, rk in (
        ("enroll-pin-on", "pin", True, True), ("enroll-pin-off", "pin", False, True),
        ("enroll-builtin-on", "builtin", True, True), ("enroll-tokenless", None, False, False),
        ("enroll-tokenless-rk", None, False, True),
    ):
        w.case(name, enroll_case(name, path, on, rk))
    return w


def write_examples(out):
    w = Writer(out / "examples.txt", """
Published examples. CTAP 2.1 prints its messages in diagnostic notation, so the sample hmac-secret
request is encoded here. CTAP 2.0 prints a whole getAssertion response in bytes.""")
    sample = CTAP21_HMAC_SECRET_SAMPLE
    w.case("ctap21-hmac-secret-request", [("cbor", cbor(sample))])
    w.case("ctap20-get-assertion-response", [("response", CTAP20_GET_ASSERTION_RESPONSE)])
    return w


def write_wycheproof(out, ecdh, ecdsa):
    cases, skipped = wycheproof_ecdh(ecdh)
    w = Writer(out / "wycheproof_ecdh.txt", f"""
Wycheproof's ECDH P-256 cases with an uncompressed point, the only form a COSE_Key carries.
The {skipped} cases with another encoding are left out.""")
    for tc, fields in cases:
        w.case(f"tc-{tc}", fields)
    v = Writer(out / "wycheproof_ecdsa.txt", "Wycheproof's ECDSA P-256 SHA-256 cases, with DER signatures.")
    for tc, fields in wycheproof_ecdsa(ecdsa):
        v.case(f"tc-{tc}", fields)
    return [w, v]


def check_against_fido2(writers):
    """Checks protocol 2 and each positive CBOR map against python-fido2."""
    v2 = PinProtocolV2()
    z = fixed("check/z", 32)
    shared = kdf(z)
    assert v2.kdf(z) == shared
    assert v2.decrypt(shared, encrypt(shared, fixed("check/iv", 16), b"\x07" * 32)) == b"\x07" * 32
    assert decrypt(shared, v2.encrypt(shared, b"\x09" * 16)) == b"\x09" * 16
    assert v2.authenticate(shared, b"message") == authenticate(shared, b"message")
    for writer in writers:
        for name, key, body in writer.maps:
            decoded = fido2_cbor.decode(body)
            if not isinstance(decoded, dict):
                raise ValueError(f"{name}.{key} must contain a CBOR map")
            if cbor(decoded) != body or fido2_cbor.encode(decoded) != body:
                raise ValueError(f"{name}.{key} is not canonical CTAP CBOR")


def main():
    ecdh = json.loads(Path(sys.argv[1]).read_text())
    ecdsa = json.loads(Path(sys.argv[2]).read_text())
    out = Path(sys.argv[3])
    out.mkdir(parents=True, exist_ok=True)
    writers = [write_protocol2(out), write_cbor(out), write_flows(out), write_examples(out)]
    check_against_fido2(writers)
    writers += [write_salt1(out)] + write_wycheproof(out, ecdh, ecdsa)
    for writer in writers:
        writer.save()


if __name__ == "__main__":
    main()
