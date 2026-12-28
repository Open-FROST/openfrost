"""The security key and Touch ID stores, with every peer point from `hash_to_curve`."""

from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat

from hash_to_curve import hash_to_curve
from hpke_rfc9180 import derive_key_pair, hmac_sha256
from keyslot_format import (
    DESKTOP, MAC_SIGNER, SECURITY_KEY, TOUCH_ID, build_keyring, description, label, psk_id, sha256,
    slot_seed, transcript,
)

STORE, SLOT, SALT, TOUCH_SALT = b"\x11" * 16, b"\x22" * 16, b"\x33" * 32, b"\x44" * 32
BINDING = b"\x99" * 16
# Every private scalar repeats one byte. The fake Enclave gives its first key 1 and its second 2.
CREDENTIAL_SCALAR, ATTACKER_SCALAR = 0x62, 0x0A
CRED_RANDOM = b"\xb0" * 32


def private_key(octet):
    return ec.derive_private_key(int.from_bytes(bytes([octet]) * 32, "big"), ec.SECP256R1())


def public_key(octet):
    key = private_key(octet).public_key()
    return key.public_bytes(Encoding.X962, PublicFormat.UncompressedPoint)


def agree(octet, peer):
    point = ec.EllipticCurvePublicKey.from_encoded_point(ec.SECP256R1(), peer)
    return private_key(octet).exchange(ec.ECDH(), point)


def touch_peer():
    return hash_to_curve(STORE + SLOT + TOUCH_SALT, label(b"touch-id-peer"))


def bind_peer():
    return hash_to_curve(STORE + BINDING + SLOT, label(b"bind-peer"))


def salt1():
    return sha256(label(b"fido-salt") + b"\0" + STORE + SLOT + SALT)


def touch_tag(platform):
    """The Enclave's application tag of the Touch ID key, with the first 8 bytes of its salt."""
    app = "signer" if platform == MAC_SIGNER else "wallet"
    return f"org.openfrost.{app}.ks.{STORE.hex()}.{SLOT.hex()}.{TOUCH_SALT[:8].hex()}"


def bind_tag():
    return f"org.openfrost.signer.bind.{BINDING.hex()}"


def factors(enclave_scalar, touch):
    security = dict(
        kind=SECURITY_KEY, salt=SALT, uv=1, transports=2, aaguid=b"\xee" * 16,
        credential_key=public_key(CREDENTIAL_SCALAR), credential_id=bytes(range(64)),
        output=hmac_sha256(CRED_RANDOM, salt1()),
    )
    biometric = dict(
        kind=TOUCH_ID, salt=TOUCH_SALT, enclave_key=public_key(enclave_scalar), output=touch,
    )
    return [security, biometric]


def hardware_store(platform, enclave_scalar, touch):
    sender_sk, sender_pk = derive_key_pair(b"\x66" * 32)
    slot = dict(id=SLOT, factors=factors(enclave_scalar, touch), ikm_e=b"\x55" * 32)
    binding_id = bytes(16)
    if platform == MAC_SIGNER:
        binding_id = BINDING
        slot["binding"] = agree(1, bind_peer())
    return dict(
        platform=platform, store_id=STORE, master_key=b"\x77" * 32, binding_id=binding_id,
        sender_sk=sender_sk, sender_pk=sender_pk, generation=1, state_gen=1, r=b"\x88" * 32,
        slots=[slot],
    )


def store_fields(store, peer):
    slot = store["slots"][0]
    keyring, header, *_ = build_keyring(store)
    t_i = transcript(header[:87], description(slot))
    security, touch = (factor["output"] for factor in slot["factors"])
    return [
        ("store", STORE), ("slot", SLOT), ("salt", SALT), ("touch_salt", TOUCH_SALT),
        ("ikm_e", slot["ikm_e"]), ("sender", b"\x66" * 32), ("master", store["master_key"]),
        ("r", store["r"]), ("salt1", salt1()), ("security", security), ("peer", peer),
        ("touch", touch), ("transcript", t_i), ("seed", slot_seed(t_i, [security, touch])),
        ("keyring", keyring), ("touch_tag", touch_tag(store["platform"])),
    ]


def hardware_cases():
    peer = touch_peer()
    desktop = hardware_store(DESKTOP, 1, agree(1, peer))
    mac = hardware_store(MAC_SIGNER, 2, agree(2, peer))
    binding = [
        ("binding_id", BINDING), ("bind_peer", bind_peer()),
        ("binding", mac["slots"][0]["binding"]), ("psk_id", psk_id(BINDING, SLOT)),
        ("bind_tag", bind_tag()),
    ]
    return [
        ("desktop", store_fields(desktop, peer)),
        ("mac-signer", store_fields(mac, peer) + binding),
        ("chosen-peer", chosen_peer_fields()),
    ]


def chosen_peer_fields():
    """A writer who knows only the Touch ID public key picks the peer aG and computes the answer."""
    touch = agree(ATTACKER_SCALAR, public_key(1))
    peer = public_key(ATTACKER_SCALAR)
    assert touch == agree(1, peer), "the key would give the writer's answer for the peer aG"
    return store_fields(hardware_store(DESKTOP, 1, touch), peer)


def pending_record(platform, origin, entries):
    """The OFWPEND1 record of recorded Enclave keys, from doc/modules/ofw-keyslot.md."""
    body = b"OFWPEND1" + bytes([platform]) + STORE + bytes([origin, len(entries)])
    for tag, kind, pk in sorted(entries):
        body += bytes([kind, len(tag)]) + tag.encode() + pk
    return body + sha256(body)


def pending_cases():
    created, retiring, change = 1, 2, 2
    desktop = [
        (touch_tag(DESKTOP), created, bytes(65)),
        (f"org.openfrost.wallet.ks.{STORE.hex()}.{'33' * 16}.{'55' * 8}", retiring, public_key(1)),
    ]
    mac = [
        (bind_tag(), retiring, public_key(2)),
        (touch_tag(MAC_SIGNER), created, bytes(65)),
    ]
    for name, platform, entries in (("desktop", DESKTOP, desktop), ("mac-signer", MAC_SIGNER, mac)):
        fields = [("platform", platform), ("store", STORE), ("origin", change)]
        for i, (tag, kind, pk) in enumerate(entries):
            fields += [(f"tag{i}", tag), (f"kind{i}", kind), (f"pk{i}", pk)]
        yield name, fields + [("record", pending_record(platform, change, entries))]
