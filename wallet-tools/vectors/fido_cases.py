"""Fixed inputs for ofw-fido's vectors: CBOR cases, the published examples, and Wycheproof's
P-256 ECDH and ECDSA cases in the vectors' text form."""

from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.asymmetric import ec

from fido_ctap import CURVE, cbor

# Each case is a name, the CBOR bytes and the error the decoder must give, or "ok".
CBOR_CASES = [
    ("cose-key-mixed-widths", cbor({1: 2, 3: -25, -1: 1, -2: b"\x01" * 32, -3: b"\x02" * 32}), "ok"),
    ("int-24-before-minus-1", bytes.fromhex("a2 1818 01 20 02".replace(" ", "")), "ok"),
    ("minus-1-before-24", bytes.fromhex("a2 20 02 1818 01".replace(" ", "")), "KeyOrder"),
    ("ints-before-text", bytes.fromhex("a2 0a 01 61 61 02".replace(" ", "")), "ok"),
    ("text-before-ints", bytes.fromhex("a2 61 61 02 0a 01".replace(" ", "")), "KeyOrder"),
    ("short-text-first", cbor({"up": True, "rk": False, "clientPin": True}), "ok"),
    ("long-text-first", bytes.fromhex("a2 6175 f5 626161 f4".replace(" ", "")), "ok"),
    ("text-length-order", bytes.fromhex("a2 626161 f4 6175 f5".replace(" ", "")), "KeyOrder"),
    ("duplicate-key", bytes.fromhex("a2 01 01 01 02".replace(" ", "")), "KeyOrder"),
    ("bool-key", bytes.fromhex("a1 f5 01".replace(" ", "")), "KeyType"),
    ("bytes-key", bytes.fromhex("a1 4101 02".replace(" ", "")), "ok"),
    ("bytes-before-text", bytes.fromhex("a2 4101 01 6161 02".replace(" ", "")), "ok"),
    ("text-before-bytes", bytes.fromhex("a2 6161 02 4101 01".replace(" ", "")), "KeyOrder"),
    ("uint8-not-shortest", bytes.fromhex("1817"), "NotShortest"),
    ("uint16-not-shortest", bytes.fromhex("1900ff"), "NotShortest"),
    ("uint32-not-shortest", bytes.fromhex("1a0000ffff"), "NotShortest"),
    ("uint64-not-shortest", bytes.fromhex("1b00000000ffffffff"), "NotShortest"),
    ("negative-not-shortest", bytes.fromhex("3817"), "NotShortest"),
    ("bytes-length-not-shortest", bytes.fromhex("5801ff"), "NotShortest"),
    ("map-length-not-shortest", bytes.fromhex("b8010000"), "NotShortest"),
    ("indefinite-bytes", bytes.fromhex("5f4100ff"), "Indefinite"),
    ("indefinite-map", bytes.fromhex("bf0100ff"), "Indefinite"),
    ("lone-break", bytes.fromhex("ff"), "Indefinite"),
    ("tag", bytes.fromhex("c240"), "Tag"),
    ("half-float", bytes.fromhex("f93c00"), "Unsupported"),
    ("single-float", bytes.fromhex("fa3f800000"), "Unsupported"),
    ("double-float", bytes.fromhex("fb3ff0000000000000"), "Unsupported"),
    ("simple-value-32", bytes.fromhex("f820"), "Unsupported"),
    ("reserved-info", bytes.fromhex("1c"), "Reserved"),
    ("depth-4", bytes.fromhex("a101a101a101a10101"), "ok"),
    ("depth-5", bytes.fromhex("a101a101a101a101a10101"), "TooDeep"),
    ("trailing-byte", bytes.fromhex("a000"), "TrailingBytes"),
    ("truncated-bytes", bytes.fromhex("5820" + "00" * 31), "Truncated"),
    ("huge-array", bytes.fromhex("9b" + "ff" * 8), "Truncated"),
    ("bad-utf8", bytes.fromhex("62c328"), "Utf8"),
]

# CTAP 2.1, section 12.5: the sample hmac-secret input of authenticatorGetAssertion, in the
# spec's diagnostic notation, with protocol 1's 64-byte saltEnc and 16-byte saltAuth.
CTAP21_HMAC_SECRET_SAMPLE = {
    1: "example.com",
    2: bytes.fromhex("687134968222EC17202E42505F8ED2B16AE22F16BB05B88C25DB9E602645F141"),
    4: {
        "hmac-secret": {
            1: {
                1: 2,
                3: -25,
                -1: 1,
                -2: bytes.fromhex("0DE6479775C5B704BF780073809DE1B36A29132E187709C1E364F299F8847769"),
                -3: bytes.fromhex("3BBE9BEDCC1AC8328BA6397A5F46AF85FC7C51B35BEDFD9E3E47AC6F34248B35"),
            },
            2: bytes.fromhex(
                "59E195FC58C614C07C99F587495F374871E9873AD37D5BCA1EED200926C3C6BA"
                "528D77A48AF9592BD7E7A88051887F214E13CFDF406C3A1C57D529BABF987D4A"
            ),
            3: bytes.fromhex("17B93F3BDB95380ED512EC6F542CE140"),
        }
    },
}

# CTAP 2.0 (fido-v2.0-ps-20190130), section 5.2: the complete authenticatorGetAssertion
# response example, as the spec prints its bytes. CTAP 2.1 prints no response in bytes.
CTAP20_GET_ASSERTION_RESPONSE = bytes.fromhex("".join((
    "00", "a5", "01", "a2", "62", "6964", "5840",
    "f22006de4f905af68a43942f02", "4f2a5ece603d9c6d4b3df8be08", "ed01fc442646d034858ac75bed",
    "3fd580bf9808d94fcbee82b9b2", "ef6677af0adcc35852ea6b9e",
    "64", "74797065", "6a", "7075626C69632D6B6579",
    "02", "5825", "625ddadf743f5727e66bba8c2e387922", "d1af43c503d9114a8fba104d84d02bfa",
    "0100000011",
    "03", "5847", "304502204a5a9dd39298149d904769b5", "1a451433006f182a34fbdf66de5fc717",
    "d75fb350022100a46b8ea3c3b933821c", "6e7f5ef9daae94ab47f18db474c74790", "eaabb14411e7a0",
    "04", "a4", "62", "6964", "5820",
    "3082019330820138a003020102", "3082019330820138a003020102", "308201933082",
    "64", "69636f6e", "782b", "68747470733a2f2f706963732e6578", "616d706c652e636f6d2f30302f702f",
    "61426a6a6a707150622e706e67",
    "64", "6e616d65", "76", "6a6f686e70736d697468406578616d", "706c652e636f6d",
    "6b", "646973706c61794e616d65", "6d", "4a6f686e20502e20536d697468",
    "05", "01",
)))


def _strip(number_hex, length=32):
    """Wycheproof writes integers in two's complement hex. Returns the 32-byte unsigned form."""
    value = int(number_hex, 16)
    return value.to_bytes(length, "big")


def wycheproof_ecdh(data):
    """Yields (tcId, fields) for each case whose public key is a 65-byte uncompressed point, which
    is the only form a COSE_Key's x and y can carry. Returns the count it skipped. Each case's
    curve check, and each shared secret, must agree with `cryptography`."""
    cases, skipped = [], 0
    for group in data["testGroups"]:
        for test in group["tests"]:
            public = bytes.fromhex(test["public"])
            if len(public) != 65 or public[0] != 0x04:
                skipped += 1
                continue
            on_curve = _on_curve(public)
            if test["result"] == "invalid" and on_curve:
                raise SystemExit(f"Wycheproof ECDH case {test['tcId']} is invalid on the curve")
            if test["result"] != "invalid" and not on_curve:
                raise SystemExit(f"Wycheproof ECDH case {test['tcId']} is valid off the curve")
            fields = [("x", public[1:33]), ("y", public[33:]), ("result", test["result"])]
            if on_curve:
                private, shared = _strip(test["private"]), bytes.fromhex(test["shared"])
                if _ecdh(private, public) != shared:
                    raise SystemExit(f"Wycheproof ECDH case {test['tcId']} has another shared secret")
                fields += [("private", private), ("shared", shared)]
            cases.append((test["tcId"], fields))
    return cases, skipped


def _ecdh(private, public):
    key = ec.derive_private_key(int.from_bytes(private, "big"), CURVE)
    peer = ec.EllipticCurvePublicKey.from_encoded_point(CURVE, public)
    return key.exchange(ec.ECDH(), peer)


def _on_curve(public):
    try:
        ec.EllipticCurvePublicKey.from_encoded_point(CURVE, public)
        return True
    except ValueError:
        return False


def wycheproof_ecdsa(data):
    """Yields (tcId, fields) for every case, after checking each result with `cryptography`: a
    valid signature must verify, and every other must fail."""
    cases = []
    for group in data["testGroups"]:
        public = bytes.fromhex(group["publicKey"]["uncompressed"])
        key = ec.EllipticCurvePublicKey.from_encoded_point(CURVE, public)
        for test in group["tests"]:
            msg, sig = bytes.fromhex(test["msg"]), bytes.fromhex(test["sig"])
            fields = [("public", public), ("msg", msg), ("sig", sig), ("result", test["result"])]
            if _verifies(key, sig, msg) != (test["result"] == "valid"):
                raise SystemExit(f"Wycheproof ECDSA case {test['tcId']} disagrees with its result")
            cases.append((test["tcId"], fields))
    return cases


def _verifies(key, sig, msg):
    try:
        key.verify(sig, msg, ec.ECDSA(hashes.SHA256()))
        return True
    except InvalidSignature:
        return False
