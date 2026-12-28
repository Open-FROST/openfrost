"""P256_XMD:SHA-256_SSWU_RO_, RFC 9380 section 8.2, written from the RFC in plain Python.

This code only makes test vectors. It isn't constant time, and nothing here ships in the wallet.
"""

import hashlib

P = 0xffffffff00000001000000000000000000000000ffffffffffffffffffffffff
A = P - 3
B = 0x5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b
Z = P - 10
L = 48

RFC_DST = b"QUUX-V01-CS02-with-P256_XMD:SHA-256_SSWU_RO_"

# RFC 9380 appendix J.1.1: msg, P.x, P.y, u[0] and u[1]. Copied from the tests of the vendored
# RustCrypto crate, wallet/vendor/p256/src/arithmetic/hash2curve.rs.
RFC_VECTORS = [
    (b"",
     "2c15230b26dbc6fc9a37051158c95b79656e17a1a920b11394ca91c44247d3e4",
     "8a7a74985cc5c776cdfe4b1f19884970453912e9d31528c060be9ab5c43e8415",
     "ad5342c66a6dd0ff080df1da0ea1c04b96e0330dd89406465eeba11582515009",
     "8c0f1d43204bd6f6ea70ae8013070a1518b43873bcd850aafa0a9e220e2eea5a"),
    (b"abc",
     "0bb8b87485551aa43ed54f009230450b492fead5f1cc91658775dac4a3388a0f",
     "5c41b3d0731a27a7b14bc0bf0ccded2d8751f83493404c84a88e71ffd424212e",
     "afe47f2ea2b10465cc26ac403194dfb68b7f5ee865cda61e9f3e07a537220af1",
     "379a27833b0bfe6f7bdca08e1e83c760bf9a338ab335542704edcd69ce9e46e0"),
    (b"abcdef0123456789",
     "65038ac8f2b1def042a5df0b33b1f4eca6bff7cb0f9c6c1526811864e544ed80",
     "cad44d40a656e7aff4002a8de287abc8ae0482b5ae825822bb870d6df9b56ca3",
     "0fad9d125a9477d55cf9357105b0eb3a5c4259809bf87180aa01d651f53d312c",
     "b68597377392cd3419d8fcc7d7660948c8403b19ea78bbca4b133c9d2196c0fb"),
    (b"q128_" + b"q" * 128,
     "4be61ee205094282ba8a2042bcb48d88dfbb609301c49aa8b078533dc65a0b5d",
     "98f8df449a072c4721d241a3b1236d3caccba603f916ca680f4539d2bfb3c29e",
     "3bbc30446f39a7befad080f4d5f32ed116b9534626993d2cc5033f6f8d805919",
     "76bb02db019ca9d3c1e02f0c17f8baf617bbdae5c393a81d9ce11e3be1bf1d33"),
    (b"a512_" + b"a" * 512,
     "457ae2981f70ca85d8e24c308b14db22f3e3862c5ea0f652ca38b5e49cd64bc5",
     "ecb9f0eadc9aeed232dabc53235368c1394c78de05dd96893eefa62b0f4757dc",
     "4ebc95a6e839b1ae3c63b847798e85cb3c12d3817ec6ebc10af6ee51adb29fec",
     "4e21af88e22ea80156aff790750121035b3eefaa96b425a8716e0d20b4e269ee"),
]


def expand_message_xmd(msg, dst, length):
    """RFC 9380 section 5.3.1 with SHA-256."""
    assert 0 < len(dst) <= 255 and length <= 255 * 32
    dst_prime = dst + bytes([len(dst)])
    b0 = hashlib.sha256(bytes(64) + msg + length.to_bytes(2, "big") + b"\0" + dst_prime).digest()
    block, out = bytes(32), b""
    for i in range(1, (length + 31) // 32 + 1):
        mixed = bytes(x ^ y for x, y in zip(b0, block))
        block = hashlib.sha256(mixed + bytes([i]) + dst_prime).digest()
        out += block
    return out[:length]


def hash_to_field(msg, dst):
    """RFC 9380 section 5.2 for two elements of GF(p)."""
    data = expand_message_xmd(msg, dst, 2 * L)
    return [int.from_bytes(data[i:i + L], "big") % P for i in (0, L)]


def inv0(x):
    return pow(x, P - 2, P)


def curve(x):
    return (x * x * x + A * x + B) % P


def map_to_curve(u):
    """The simplified SWU map, RFC 9380 section 6.6.2."""
    tv1 = inv0((Z * Z * pow(u, 4, P) + Z * u * u) % P)
    x = B * inv0(Z * A % P) % P if tv1 == 0 else (P - B) * inv0(A) * (1 + tv1) % P
    if pow(curve(x), (P - 1) // 2, P) == P - 1:
        x = Z * u * u * x % P
    y = pow(curve(x), (P + 1) // 4, P)
    assert y * y % P == curve(x)
    return x, y if y % 2 == u % 2 else P - y


def add(p, q):
    """Adds two affine points. A sum at infinity can't come from a hash in practice."""
    (x1, y1), (x2, y2) = p, q
    assert x1 != x2 or y1 == y2, "the sum is the point at infinity"
    slope = (3 * x1 * x1 + A) * inv0(2 * y1) if p == q else (y2 - y1) * inv0(x2 - x1)
    x = (slope * slope - x1 - x2) % P
    return x, (slope * (x1 - x) - y1) % P


def hash_to_curve(msg, dst):
    """Returns the uncompressed point for `msg`. The P-256 cofactor is 1."""
    x, y = add(*(map_to_curve(u) for u in hash_to_field(msg, dst)))
    return b"\x04" + x.to_bytes(32, "big") + y.to_bytes(32, "big")


def check_rfc_vectors():
    """Reproduces every vector of appendix J.1.1, and returns the (msg, point) pairs."""
    passed = []
    for msg, x, y, *us in RFC_VECTORS:
        assert hash_to_field(msg, RFC_DST) == [int(u, 16) for u in us], "hash_to_field differs"
        point = bytes.fromhex("04" + x + y)
        assert hash_to_curve(msg, RFC_DST) == point, "hash_to_curve differs from RFC 9380"
        passed.append((msg, point))
    return passed
