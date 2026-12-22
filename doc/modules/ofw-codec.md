# ofw-codec

[`ofw-codec`](../../wallet/crates/ofw-codec/) reads and writes hex and
standard RFC 4648 Base64. Hex accepts either case and emits lowercase.
Base64 requires the standard alphabet, exact padding and zero spare bits.
The decoder checks the characters first, then the padding and spare bits.

## Secrets in memory

Nostr messages can contain coordinator randomness, recovery images and key
material. Callers own the input and must wipe borrowed text and bytes.
Use `base64::encode_into` with a wiping writer. The encoder clears its
four-byte `Secret` before each group and wipes the allocation on drop.

`base64::decode_secret` checks the input before allocation. It writes each
byte from two adjacent symbols into the returned `Secret`. No temporary
array holds even a partial group. The caller drops the result to wipe
its full allocation. Ordinary `decode` returns an unwiped vector.

These measures cannot erase register copies, compiler temporaries or
copies made by a writer. The codec makes no constant-time guarantee.
