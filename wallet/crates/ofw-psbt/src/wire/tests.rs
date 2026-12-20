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
