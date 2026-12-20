use super::*;
use crate::tests::proposal;
use bitcoin::consensus::serialize;
use bitcoin::psbt::raw::Key;

fn field(tag: u8) -> Key {
    Key {
        type_value: tag,
        key: Vec::new(),
    }
}

fn refused(p: &Psbt) {
    let bytes = p.serialize();
    assert!(bytes.len() <= MAX_PSBT_BYTES);
    assert_eq!(check_lengths(&bytes).err(), Some(Error::Encoding));
}

#[test]
fn bound_inner_witness_counts_and_item_sizes_before_decode() {
    let huge = [0xfe, 0x00, 0x09, 0x3d, 0x00, 0xfe, 0xfb, 0x08, 0x3d, 0x00];
    for data in [huge.to_vec(), vec![1, 0xfe, 0xfb, 8, 0x3d, 0], vec![0, 0]] {
        let mut p = proposal();
        p.inputs[0].unknown.insert(field(8), data.clone());
        refused(&p);
        let mut p = proposal();
        let mut tx = p.unsigned_tx.clone();
        tx.input[0].witness.push([1]);
        let mut bytes = serialize(&tx);
        let end = bytes.len() - 4;
        bytes.splice(end - 4..end - 1, data);
        p.inputs[0].unknown.insert(field(0), bytes);
        refused(&p);
    }
}

#[test]
fn bound_transaction_vectors_and_scripts_before_decode() {
    let huge = [0xfe, 0, 9, 0x3d, 0];
    for data in [huge.to_vec(), [vec![0], huge.to_vec()].concat()] {
        let mut bytes = b"psbt\xff\x01\x00".to_vec();
        bytes.extend(serialize(&[vec![0; 4], data].concat()));
        bytes.push(0);
        assert_eq!(check_lengths(&bytes), Err(Error::Encoding));
    }
    let mut p = proposal();
    p.inputs[0]
        .unknown
        .insert(field(1), [vec![0; 8], huge.to_vec()].concat());
    refused(&p);
    let mut p = proposal();
    p.inputs[0].unknown.insert(
        field(0),
        [vec![0; 4], vec![1], vec![0; 36], huge.to_vec()].concat(),
    );
    refused(&p);
}

#[test]
fn bound_leaf_hash_counts_in_both_kinds_of_origin() {
    let huge = vec![0xff; 9];
    let mut p = proposal();
    p.inputs[0].unknown.insert(field(0x16), huge.clone());
    refused(&p);
    let mut p = proposal();
    p.outputs[0].unknown.insert(field(7), huge);
    refused(&p);
}

#[test]
fn limit_even_well_framed_map_and_pair_counts() {
    let mut p = proposal();
    p.unsigned_tx.output.resize(90_000, bitcoin::TxOut::NULL);
    p.outputs.resize_with(90_000, Default::default);
    refused(&p);
    let mut p = proposal();
    p.unsigned_tx.input.resize(18_000, Default::default());
    p.inputs.resize_with(18_000, Default::default);
    refused(&p);
    let mut p = proposal();
    for i in 0..20_000u32 {
        p.unknown.insert(
            Key {
                type_value: 0xaa,
                key: i.to_le_bytes().to_vec(),
            },
            vec![],
        );
    }
    refused(&p);
}

fn tree(data: Vec<u8>) -> Psbt {
    let mut p = proposal();
    p.outputs[0].unknown.insert(field(6), data);
    p
}

#[test]
fn bound_tap_tree_before_building_merkle_branches() {
    let mut leaves = [128, 0xc0, 0].repeat(1 << 18);
    for depth in (1..=110).rev() {
        leaves.extend([depth, 0xc0, 0]);
    }
    refused(&tree(leaves));
    refused(&tree(vec![33, 0xc0, 0]));
    refused(&tree(vec![0, 0xc0, 3, 1]));
    refused(&tree([9, 0xc0, 0].repeat(512)));
}

#[test]
fn tap_tree_limits_span_every_output() {
    let mut p = tree([8, 0xc0, 0].repeat(256));
    assert!(decode(&p.serialize()).is_ok());
    p.outputs[1].unknown.insert(field(6), vec![0, 0xc0, 0]);
    refused(&p);
    let mut leaf = vec![0, 0xc0];
    leaf.extend(serialize(&vec![0u8; 65_536]));
    let mut p = tree(leaf);
    assert!(decode(&p.serialize()).is_ok());
    p.outputs[1]
        .unknown
        .insert(field(6), vec![0, 0xc0, 1, 0x51]);
    refused(&p);
}

#[test]
fn reject_truncated_proprietary_prefixes_and_subtypes_before_decode() {
    for key in [
        vec![0xfe, 0, 9, 0x3d, 0],
        vec![1],
        vec![0],
        vec![0, 0xfd],
        vec![0, 0xfd, 1, 0],
    ] {
        let mut p = proposal();
        p.inputs[0].unknown.insert(
            Key {
                type_value: 0xfc,
                key,
            },
            vec![],
        );
        refused(&p);
    }
}

#[test]
fn proprietary_subtypes_use_minimal_compact_size_in_all_maps() {
    use bitcoin::psbt::raw::ProprietaryKey;
    for (subtype, key, valid) in [
        (0xfc, vec![], true),
        (0xfd, vec![], false),
        (0xfd, vec![0xfc, 0], false),
        (0xfd, vec![0xfd, 0, 42], true),
        (0xfe, vec![0, 0, 1, 0], true),
    ] {
        let mut p = proposal();
        let k = ProprietaryKey {
            prefix: b"example".to_vec(),
            subtype,
            key,
        };
        p.proprietary.insert(k.clone(), vec![1]);
        p.inputs[0].proprietary.insert(k.clone(), vec![2]);
        p.outputs[0].proprietary.insert(k, vec![3]);
        if valid {
            assert_eq!(decode(crate::Export::new(&p).unwrap().bytes()).unwrap(), p);
        } else {
            assert_eq!(crate::Export::new(&p).err(), Some(Error::Encoding));
        }
    }
}
