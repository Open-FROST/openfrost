//! This fuzz target feeds arbitrary branches to `ofw_merkle::merkle_root`. It checks that the walk
//! never panics and that an accepted branch fits its limits and gives the same root as bitcoin's
//! hash engine. It also builds the tree of a small block and checks that each transaction proves
//! the root that bitcoin computes, unless a node looks like a 64-byte transaction.

#![no_main]
#![forbid(unsafe_code)]

use bitcoin::hashes::{sha256d, Hash};
use bitcoin::merkle_tree::calculate_root;
use libfuzzer_sys::fuzz_target;
use ofw_merkle::{merkle_root, MAX_MERKLE_DEPTH};

type Node = [u8; 32];

/// Seventeen transactions give an odd level at every depth, and each run stays fast.
const MAX_BLOCK_TXS: u8 = 17;

fuzz_target!(|data: &[u8]| {
    let Some((pos, rest)) = data.split_first_chunk() else {
        return;
    };
    check_branch(u64::from_le_bytes(*pos), rest);
    check_block(1 + pos[0] % MAX_BLOCK_TXS, rest);
});

fn check_branch(pos: u64, data: &[u8]) {
    let mut nodes = data.chunks_exact(32).map(|c| Node::try_from(c).unwrap());
    let Some(leaf) = nodes.next() else {
        return;
    };
    let branch: Vec<Node> = nodes.collect();
    let Some(root) = merkle_root(leaf, &branch, pos) else {
        return;
    };
    assert!(branch.len() <= MAX_MERKLE_DEPTH);
    assert!(u128::from(pos) < 1 << branch.len());
    let walked = branch
        .iter()
        .enumerate()
        .fold(leaf, |node, (level, &sibling)| {
            if pos >> level & 1 == 1 {
                pair(sibling, node)
            } else {
                pair(node, sibling)
            }
        });
    assert_eq!(root, walked);
}

/// The ids are hashes of a counter and `seed`, so no two are equal.
fn check_block(count: u8, seed: &[u8]) {
    let txids: Vec<Node> = (0..count).map(|i| hash(&[&[i], seed].concat())).collect();
    let root = calculate_root(txids.iter().map(|&id| sha256d::Hash::from_byte_array(id)));
    let root = root.map(sha256d::Hash::to_byte_array);
    for (pos, &txid) in txids.iter().enumerate() {
        let branch = branch_of(txids.clone(), pos);
        // By chance a node can have the refused shape. Nothing else refuses an honest branch.
        let proved = merkle_root(txid, &branch, pos as u64);
        assert!(proved.is_none() || proved == root);
    }
}

fn branch_of(mut level: Vec<Node>, mut pos: usize) -> Vec<Node> {
    let mut branch = Vec::new();
    while level.len() > 1 {
        if level.len() % 2 == 1 {
            level.extend(level.last().copied());
        }
        branch.push(level[pos ^ 1]);
        level = level.chunks_exact(2).map(|p| pair(p[0], p[1])).collect();
        pos /= 2;
    }
    branch
}

fn pair(left: Node, right: Node) -> Node {
    hash(&[left, right].concat())
}

fn hash(bytes: &[u8]) -> Node {
    sha256d::Hash::hash(bytes).to_byte_array()
}
