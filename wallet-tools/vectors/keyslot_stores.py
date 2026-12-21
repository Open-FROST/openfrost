"""Fixed stores for the vectors. Factor outputs and binding answers come from fixed HMAC keys, as a
phone's StrongBox keys would make them, and password outputs come from Argon2id.
"""

from hpke_rfc9180 import argon2id, derive_key_pair, hmac_sha256
from keyslot_format import (
    ARGON2_SET, DESKTOP, FINGERPRINT, KEYCHAIN, PASSWORD, PHONE, PIN, SECURITY_KEY, TOUCH_ID,
    binding_message, factor_message, fixed,
)


def hmac_output(name, message):
    return hmac_sha256(fixed("key/" + name, 32), message)


def make_factor(store, slot_id, name, kind, **extra):
    salt = fixed(name + "/salt", 32)
    factor = {"kind": kind, "salt": salt, **extra}
    if kind in (PIN, FINGERPRINT):
        factor["output"] = hmac_output(name, factor_message(store["store_id"], slot_id, kind, salt))
    elif kind == PASSWORD:
        factor["output"] = argon2id(extra["password"], salt, *ARGON2_SET)
    else:
        factor["output"] = fixed(name + "/output", 32)
    return factor


def make_store(name, platform, generation, state_gen, binding_name=None):
    sender_sk, sender_pk = derive_key_pair(fixed(name + "/sender", 32))
    binding_id = fixed(binding_name, 16) if platform == PHONE else bytes(16)
    return {
        "name": name, "platform": platform, "store_id": fixed(name + "/store", 16),
        "sender_sk": sender_sk, "sender_pk": sender_pk, "generation": generation,
        "state_gen": state_gen, "binding_id": binding_id, "binding_name": binding_name,
        "master_key": fixed(name + "/master/" + str(generation), 32),
        "r": fixed(name + "/r/" + str(generation), 32), "slots": [],
    }


def add_slot(store, slot_name, factor_specs):
    slot_id = fixed(store["name"] + "/slot/" + slot_name, 16)
    factors = [
        make_factor(store, slot_id, f"{store['name']}/{slot_name}/{i}", kind, **extra)
        for i, (kind, extra) in enumerate(factor_specs)
    ]
    slot = {"id": slot_id, "factors": factors}
    slot["ikm_e"] = fixed(f"{store['name']}/{slot_name}/eph/{store['generation']}", 32)
    if store["platform"] == PHONE:
        message = binding_message(store["store_id"], store["binding_id"], slot_id)
        slot["binding"] = hmac_output(store["binding_name"], message)
    store["slots"].append(slot)


def security_key(name, uv, transports, id_len):
    _, credential_key = derive_key_pair(fixed(name + "/credential", 32))
    return (SECURITY_KEY, {
        "uv": uv, "transports": transports, "aaguid": fixed(name + "/aaguid", 16),
        "credential_key": credential_key, "credential_id": fixed(name + "/id", id_len),
    })


def phone_store():
    store = make_store("phone", PHONE, 1, 1, "phone/binding/1")
    add_slot(store, "pin", [(PIN, {})])
    add_slot(store, "finger-password", [(FINGERPRINT, {}), (PASSWORD, {"password": b"correct horse"})])
    return store


def desktop_store():
    store = make_store("desktop", DESKTOP, 5, 4)
    add_slot(store, "password", [(PASSWORD, {"password": b"wallet password 1"})])
    _, enclave_key = derive_key_pair(fixed("desktop/enclave", 32))
    add_slot(store, "keychain-touch", [(KEYCHAIN, {}), (TOUCH_ID, {"enclave_key": enclave_key})])
    return store


def phone_keys_store():
    store = make_store("phone-keys", PHONE, 9, 7, "phone-keys/binding/9")
    add_slot(store, "pin-key", [(PIN, {}), security_key("phone-keys/a", 1, 1, 40)])
    add_slot(store, "password", [(PASSWORD, {"password": b" !~printable ASCII~! "})])
    add_slot(store, "finger-keys", [
        (FINGERPRINT, {}), security_key("phone-keys/b", 2, 3, 1),
        security_key("phone-keys/c", 0, 1, 1023),
    ])
    return store


def rekeyed(store, binding_name):
    """The same store after a re-key: new master key, binding and state, the same slots."""
    after = dict(store)
    after["generation"] = store["generation"] + 1
    after["state_gen"] = after["generation"]
    after["binding_id"] = fixed(binding_name, 16)
    after["binding_name"] = binding_name
    after["master_key"] = fixed(store["name"] + "/master/" + str(after["generation"]), 32)
    after["r"] = fixed(store["name"] + "/r/" + str(after["generation"]), 32)
    after["slots"] = []
    for slot in store["slots"]:
        moved = dict(slot)
        moved["ikm_e"] = fixed(f"{store['name']}/{slot['id'].hex()}/eph/{after['generation']}", 32)
        message = binding_message(after["store_id"], after["binding_id"], slot["id"])
        moved["binding"] = hmac_output(binding_name, message)
        moved["stale_binding"] = slot["binding"]
        after["slots"].append(moved)
    return after


def native_store():
    """Keep the mixed case's consecutive bytes and the final zero in the keychain secret."""
    store = make_store("desktop-password-keychain", DESKTOP, 1, 1)
    store["store_id"] = bytes(range(16))
    store["sender_ikm"] = bytes(range(32, 64))
    store["sender_sk"], store["sender_pk"] = derive_key_pair(store["sender_ikm"])
    password = b"desktop factor example"
    salt = bytes(range(64, 96))
    factors = [
        {"kind": PASSWORD, "salt": salt, "password": password,
         "output": argon2id(password, salt, *ARGON2_SET)},
        {"kind": KEYCHAIN, "salt": bytes(range(160, 192)),
         "output": bytes(range(255, 224, -1)) + b"\0"},
    ]
    store["slots"].append({
        "id": bytes(range(16, 32)), "factors": factors,
        "ikm_e": fixed(store["name"] + "/eph/1", 32),
    })
    return store
