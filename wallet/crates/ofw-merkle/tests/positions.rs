//! Every position of small blocks has exactly one proof, also where a level is odd.

#![forbid(unsafe_code)]

use ofw_merkle::{merkle_root, MAX_MERKLE_DEPTH};
use sha2::{Digest, Sha256};

type Hash = [u8; 32];

fn pair(left: Hash, right: Hash) -> Hash {
    Sha256::digest(Sha256::digest([left, right].concat())).into()
}

/// Returns the root of `level` and the branch of the leaf at `at`.
fn tree(mut level: Vec<Hash>, mut at: usize) -> (Hash, Vec<Hash>) {
    let mut branch = Vec::new();
    while level.len() > 1 {
        if level.len() % 2 == 1 {
            level.push(level[level.len() - 1]);
        }
        branch.push(level[at ^ 1]);
        at /= 2;
        level = level.chunks(2).map(|p| pair(p[0], p[1])).collect();
    }
    (level[0], branch)
}

#[test]
fn each_leaf_reaches_the_root_only_from_its_own_position() {
    for count in 1..=17u8 {
        let leaves: Vec<Hash> = (0..count).map(|tag| Sha256::digest([tag]).into()).collect();
        for at in 0..leaves.len() {
            let (root, branch) = tree(leaves.clone(), at);
            for pos in 0..64 {
                let reached = merkle_root(leaves[at], &branch, pos) == Some(root);
                assert_eq!(reached, pos == at as u64, "leaf {at} of {count} at {pos}");
            }
        }
    }
}

#[test]
fn a_branch_over_the_depth_limit_has_no_root() {
    let branch = vec![[1; 32]; MAX_MERKLE_DEPTH + 1];
    assert_eq!(merkle_root([0; 32], &branch, 0), None);
    assert!(merkle_root([0; 32], &branch[1..], u64::MAX).is_some());
}

/// Serializes a transaction with one input and one output whose scripts take four bytes together.
fn small_transaction(script: u8) -> [u8; 64] {
    let mut tx = vec![1, 0, 0, 0, 1];
    tx.extend([7; 36]);
    tx.push(script);
    tx.extend(vec![0x51; script.into()]);
    tx.extend([0xff; 4]);
    tx.push(1);
    tx.extend(1_000u64.to_le_bytes());
    tx.push(4 - script);
    tx.extend(vec![0x51; usize::from(4 - script)]);
    tx.extend([0; 4]);
    tx.try_into().unwrap()
}

/// Walks one level from each half of `node`. Both walks must agree.
fn walk(node: &[u8; 64]) -> Option<Hash> {
    let left: Hash = node[..32].try_into().unwrap();
    let right: Hash = node[32..].try_into().unwrap();
    let root = merkle_root(left, &[right], 0);
    assert_eq!(root, merkle_root(right, &[left], 1));
    root
}

#[test]
fn a_node_that_is_a_64_byte_transaction_has_no_root() {
    for script in 0..=4 {
        let tx = small_transaction(script);
        assert_eq!(walk(&tx), None, "script of {script} bytes");
        let outputs = 46 + usize::from(script);
        for at in [4, 41, outputs, outputs + 8, outputs + 9] {
            let mut other = tx;
            other[at] = 9;
            assert!(walk(&other).is_some(), "script {script}, byte {at}");
        }
    }
}
