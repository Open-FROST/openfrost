# ofw-merkle

[`ofw-merkle`](../../wallet/crates/ofw-merkle/) computes the Merkle root that a Bitcoin inclusion
proof leads to. `ofw-electrum` and `ofw-wallet` share this one copy.

`merkle_root(leaf, branch, pos)` walks `branch` from the transaction id `leaf` at the zero-based
position `pos`. All hashes use the internal byte order of a block header. It returns `None` for:

- a branch over `MAX_MERKLE_DEPTH`, 64 levels
- a position with bits past the depth of the branch
- a duplicate subtree (CVE-2012-2459), except the padding of an odd level on the right edge
- a tree node with the shape of a 64-byte transaction, which a miner could use to add a false level

An honest node has the shape of such a transaction less than once in a trillion. The shape needs four
fixed bytes and an amount within 21 million bitcoin.

The root proves nothing by itself. The caller compares it with a header that it has verified, and
refuses a 64-byte transaction as the leaf (CVE-2017-12842). `StoredTx::spv_confirmed` in
[`ofw-wallet`](ofw-wallet.md) does both.

SHA-256 comes from `sha2` (decision 27). `tests/positions.rs` covers every position of blocks with up
to 17 transactions. The fuzz target `merkle_root` in `wallet-tools/fuzz` compares the walk with
`bitcoin`'s own tree.
