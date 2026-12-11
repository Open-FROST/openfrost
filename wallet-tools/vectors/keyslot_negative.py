"""Negative keyslot vectors, design 24 "Negative keyslot cases".

Each case is a keyring that the crate must refuse, with the error it must give. A format case
names a `FormatError` that `Keyring::parse` returns. An open case parses, names a slot with its
outputs and binding answer, and names the `OpenError` that opening that slot returns.
"""

import struct

from hpke_rfc9180 import derive_key_pair
from keyslot_format import (
    ARGON2_ALGORITHM, PIN, assemble, build_keyring, fixed, header_bytes, seal_slot_set,
    seal_slots, slot_outputs, slot_set_plaintext,
)
from keyslot_stores import add_slot, phone_store, rekeyed

SLOT_COUNT_AT = 119
SENDER_PK_AT = 22
POINT_LEN = 65
UNKNOWN_KIND = 0x07
OUTSIDE_TABLE_MEMORY_KIB = 32768


def split_entries(desc):
    """Splits a slot description into its id and its factor entries, as written."""
    slot_id, count, rest = desc[:16], desc[16], desc[17:]
    entries = []
    for _ in range(count):
        params_len = struct.unpack("<H", rest[33:35])[0]
        entries.append(rest[:35 + params_len])
        rest = rest[35 + params_len:]
    assert not rest
    return slot_id, entries


def join_entries(slot_id, entries):
    return slot_id + bytes([len(entries)]) + b"".join(entries)


def with_entries(record, change):
    desc, enc, ct = record
    slot_id, entries = split_entries(desc)
    return join_entries(slot_id, change(entries)), enc, ct


def password_with_memory(entry, memory_kib):
    params = bytes([ARGON2_ALGORITHM]) + struct.pack("<III", memory_kib, 3, 4)
    return entry[:33] + struct.pack("<H", len(params)) + params


def next_salt(entry):
    salt = (int.from_bytes(entry[1:33], "big") + 1).to_bytes(32, "big")
    return entry[:1] + salt + entry[33:]


def two_factor_store():
    """The phone store, its sealed parts, and the index of its two-factor slot."""
    store = phone_store()
    header, records, rows = seal_slots(store)
    pair = next(i for i, slot in enumerate(store["slots"]) if len(slot["factors"]) == 2)
    sealed = seal_slot_set(store, header, slot_set_plaintext(store, rows))
    return store, header, records, rows, sealed, pair


def entry_cases(header, records, sealed, pair):
    def changed(change):
        out = list(records)
        out[pair] = with_entries(records[pair], change)
        return assemble(header, out, sealed)

    password_at = 1
    yield "factors-out-of-order", changed(lambda e: [e[1], e[0]]), "FactorOrder"
    yield "repeated-factor-entry", changed(lambda e: [e[0], e[0], e[1]]), "FactorOrder"
    yield "two-factors-of-one-kind", changed(lambda e: [e[0], next_salt(e[0])]), "DuplicateFactorKind"
    yield "unknown-kind", changed(lambda e: [e[0], bytes([UNKNOWN_KIND]) + e[1][1:]]), "UnknownFactorKind"
    outside = lambda e: [e[0], password_with_memory(e[password_at], OUTSIDE_TABLE_MEMORY_KIB)]
    yield "argon2-set-outside-table", changed(outside), "UnsupportedPasswordParams"


def layout_cases(header, records, sealed):
    keyring = assemble(header, records, sealed)
    yield "trailing-byte", keyring + b"\0", "TrailingBytes"
    no_slots = header[:SLOT_COUNT_AT] + bytes([0])
    yield "zero-slots", assemble(no_slots, [], sealed), "BadSlotCount"
    seventeen = header[:SLOT_COUNT_AT] + bytes([17])
    yield "seventeen-slots", assemble(seventeen, records, sealed), "BadSlotCount"
    yield "slot-records-out-of-order", assemble(header, records[::-1], sealed), "SlotOrder"
    yield "repeated-slot-id", assemble(header, [records[0], records[0]], sealed), "SlotOrder"


def slot_set_length_cases(store, header, records, rows):
    missing = seal_slot_set(store, header, slot_set_plaintext(store, rows[:1]))
    yield "slot-set-missing-slot", assemble(header, records, missing), "BadSlotSetLength"
    extra = seal_slot_set(store, header, slot_set_plaintext(store, rows + rows[:1]))
    yield "slot-set-extra-slot", assemble(header, records, extra), "BadSlotSetLength"


def format_cases():
    store, header, records, rows, sealed, pair = two_factor_store()
    yield from entry_cases(header, records, sealed, pair)
    yield from layout_cases(header, records, sealed)
    yield from slot_set_length_cases(store, header, records, rows)
    yield removed_slot_put_back()


def removed_slot_put_back():
    """A re-key removes a slot, and a writer puts the removed slot's old record back."""
    before = phone_store()
    _, old_records, _ = seal_slots(before)
    after = rekeyed(before, "phone/binding/2")
    removed_id = after["slots"][1]["id"]
    after["slots"] = [after["slots"][0]]
    _, records, rows = seal_slots(after)
    header = header_bytes(after)[:SLOT_COUNT_AT] + bytes([2])
    sealed = seal_slot_set(after, header_bytes(after), slot_set_plaintext(after, rows))
    spliced = sorted(records + [r for r in old_records if r[0][:16] == removed_id])
    return "removed-slot-put-back", assemble(header, spliced, sealed), "BadSlotSetLength"


def open_case(name, store, keyring, index, expect):
    slot = store["slots"][index]
    fields = [
        ("platform", store["platform"]), ("keyring", keyring), ("slot", index),
        ("outputs", b"".join(slot_outputs(slot))), ("binding", slot["binding"]),
    ]
    return name, fields + [("expect", expect)]


def slot_set_cases():
    store = phone_store()
    header, records, rows = seal_slots(store)

    def resealed(name, plaintext, expect):
        keyring = assemble(header, records, seal_slot_set(store, header, plaintext))
        return open_case(name, store, keyring, 0, expect)

    swapped = slot_set_plaintext(store, rows[::-1])
    yield resealed("slot-set-swapped-slots", swapped, "SlotSet(SlotIdMismatch)")
    newer = slot_set_plaintext({**store, "generation": store["generation"] + 1}, rows)
    yield resealed("slot-set-generation-mismatch", newer, "SlotSet(GenerationMismatch)")
    other = slot_set_plaintext({**store, "binding_id": fixed("other binding", 16)}, rows)
    yield resealed("slot-set-binding-mismatch", other, "SlotSet(BindingIdMismatch)")


def after_add(store):
    """The same store after an add: the same master key, binding and sender, one more slot."""
    after = dict(store)
    after["generation"] = store["generation"] + 1
    after["r"] = fixed(store["name"] + "/r/" + str(after["generation"]), 32)
    after["slots"] = []
    for slot in store["slots"]:
        moved = dict(slot)
        moved["ikm_e"] = fixed(f"{store['name']}/{slot['id'].hex()}/eph/{after['generation']}", 32)
        after["slots"].append(moved)
    add_slot(after, "added", [(PIN, {})])
    return after


def wrap_from_older_generation():
    """A writer moves a slot's wrap from generation g into the keyring of g + 1 after an add."""
    older = phone_store()
    _, old_records, _ = seal_slots(older)
    newer = after_add(older)
    header, records, rows = seal_slots(newer)
    target = next(i for i, r in enumerate(records) if r[0] == old_records[0][0])
    records[target] = old_records[0]
    sealed = seal_slot_set(newer, header, slot_set_plaintext(newer, rows))
    keyring = assemble(header, records, sealed)
    return open_case("wrap-from-older-generation", newer, keyring, target, "WrapFailed")


def swapped_sender_key():
    """A writer puts another sender key in the header, so every transcript changes."""
    store = phone_store()
    keyring, header, _, sealed = build_keyring(store)
    _, other_pk = derive_key_pair(fixed("other sender", 32))
    swapped = header[:SENDER_PK_AT] + other_pk + header[SENDER_PK_AT + POINT_LEN:]
    _, records, _ = seal_slots(store)
    forged = assemble(swapped, records, sealed)
    assert len(forged) == len(keyring)
    return open_case("swapped-sender-key", store, forged, 0, "WrapFailed")


def open_cases():
    yield from slot_set_cases()
    yield wrap_from_older_generation()
    yield swapped_sender_key()
