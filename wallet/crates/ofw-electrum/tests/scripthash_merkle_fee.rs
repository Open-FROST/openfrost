//! Unit tests for Electrum scripthashes, Merkle SPV proofs, fee parsing and error hygiene.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::io;

use ofw_codec::hex;
use ofw_electrum::{
    parse_electrum_feerate_sat_per_kvb, verify_merkle_root, ElectrumError, MerkleProof, ScriptHash,
    StatusHash, Txid, MAX_MERKLE_DEPTH, MAX_MONEY,
};
use ofw_json::{Limits, Number, Value};
use sha2::{Digest, Sha256};

/// Builds a synthetic 80-byte Bitcoin header carrying `merkle_root` at bytes `36..68`.
fn header_with_root(merkle_root: [u8; 32]) -> [u8; 80] {
    let mut header = [0u8; 80];
    header[36..68].copy_from_slice(&merkle_root);
    header
}

/// Computes `SHA256(SHA256(left || right))` for building deterministic Merkle test trees.
fn sha256d_pair(left: [u8; 32], right: [u8; 32]) -> [u8; 32] {
    let mut first = Sha256::new();
    first.update(left);
    first.update(right);
    Sha256::digest(first.finalize()).into()
}

/// Builds a distinct deterministic 32-byte internal leaf digest from a tag byte.
fn leaf(tag: u8) -> [u8; 32] {
    Sha256::digest([tag]).into()
}

/// Decodes a 160-char hex string into an 80-byte Bitcoin block header.
fn header_from_hex(text: &str) -> [u8; 80] {
    hex::decode(text).unwrap().try_into().unwrap()
}

/// Asserts that `verify_merkle_root` refuses `proof` with `InvalidMerkleProof`.
fn assert_bad_proof(tx: [u8; 32], proof: &MerkleProof, hdr: &[u8; 80]) {
    assert!(matches!(
        verify_merkle_root(&Txid::from_bytes(tx), proof, hdr),
        Err(ElectrumError::InvalidMerkleProof)
    ));
}

/// Parses a single JSON number string through `ofw-json` so tests exercise the real type.
fn json_number(raw: &str) -> Number {
    match ofw_json::parse(raw.as_bytes(), Limits::default()).expect("valid JSON number") {
        Value::Number(num) => num,
        other => panic!("expected number, got {other:?}"),
    }
}

#[test]
fn canonical_scripthash_vectors() {
    let p2pkh = hex::decode("76a91462e907b15cbf27d5425399ebf6f0fb50ebb88f1888ac").unwrap();
    let p2wpkh = hex::decode("0014751e76e8199196d454941c45d1b3a323f1433bd6").unwrap();
    let p2tr = hex::decode("5120a60869f0dbcf1dc659c9cecbaf8050135ea9e8cdc487053f1dc6880949dc684c")
        .unwrap();
    let sh_p2pkh = ScriptHash::from_script(&p2pkh);
    let sh_p2wpkh = ScriptHash::from_script(&p2wpkh);
    let sh_p2tr = ScriptHash::from_script(&p2tr);
    assert_eq!(
        sh_p2pkh.to_hex(),
        "8b01df4e368ea28f8dc0423bcf7a4923e3a12d307c875e47a0cfbf90b5c39161"
    );
    assert_eq!(
        sh_p2wpkh.to_hex(),
        "9623df75239b5daa7f5f03042d325b51498c4bb7059c7748b17049bf96f73888"
    );
    assert_eq!(
        sh_p2tr.to_hex(),
        "a4215acda4621d8290b4903f3e497d32a2559a85360eba3daf8a29f6e0a824d5"
    );
    let set = BTreeSet::from([sh_p2pkh, sh_p2wpkh, sh_p2tr]);
    assert_eq!(set.len(), 3);
    assert_eq!(ScriptHash::from_hex(&sh_p2tr.to_hex()).unwrap(), sh_p2tr);
    assert!(matches!(
        ScriptHash::from_hex("abcd"),
        Err(ElectrumError::Protocol)
    ));
}

#[test]
fn txid_and_status_hex_byte_orders() {
    let display = "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16";
    let txid = Txid::from_hex(display).unwrap();
    assert_eq!(txid.to_hex(), display);
    assert_eq!(txid.as_bytes()[0], 0x16);
    assert_eq!(txid.as_bytes()[31], 0xf4);
    let status = StatusHash::from_hex(display).unwrap();
    assert_eq!(status.to_hex(), display);
    assert_eq!(status.as_bytes()[0], 0xf4);
    assert!(matches!(Txid::from_hex("zz"), Err(ElectrumError::Protocol)));
}

#[test]
fn merkle_verifies_real_genesis_header() {
    let hdr = header_from_hex(
        "010000000000000000000000000000000000000000000000000000000000000000000000\
         3ba3edfd7a7b12b27ac72c3e67768f617fc81bc3888a51323a9fb8aa4b1e5e4a29ab5f49ffff001d1dac2b7c",
    );
    let tx =
        Txid::from_hex("4a5e1e4baab89f3a32518a88c31bc87f618f76673e2cc77ab2127b7afdeda33b").unwrap();
    let proof = MerkleProof {
        block_height: 0,
        merkle: vec![],
        pos: 0,
    };
    verify_merkle_root(&tx, &proof, &hdr).unwrap();
}

#[test]
fn merkle_verifies_real_block_170_header() {
    let hdr = header_from_hex(
        "0100000055bd840a78798ad0da853f68974f3d183e2bd1db6a842c1feecf222a00000000\
         ff104ccb05421ab93e63f8c3ce5c2c2e9dbb37de2764b3a3175c8166562cac7d51b96a49ffff001d283e9e70",
    );
    let tx0 =
        Txid::from_hex("b1fea52486ce0c62bb442b530a3f0132b826c74e473d1f2c220bfa78111c5082").unwrap();
    let tx1 =
        Txid::from_hex("f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16").unwrap();
    let proof0 = MerkleProof {
        block_height: 170,
        merkle: vec![*tx1.as_bytes()],
        pos: 0,
    };
    let proof1 = MerkleProof {
        block_height: 170,
        merkle: vec![*tx0.as_bytes()],
        pos: 1,
    };
    verify_merkle_root(&tx0, &proof0, &hdr).unwrap();
    verify_merkle_root(&tx1, &proof1, &hdr).unwrap();
}

#[test]
fn merkle_rejects_flipped_sibling_and_bad_pos() {
    let (a, b) = (leaf(1), leaf(2));
    let hdr = header_with_root(sha256d_pair(a, b));
    let mut bad_sibling = b;
    bad_sibling[0] ^= 0x01;
    let flipped = MerkleProof {
        block_height: 1,
        merkle: vec![bad_sibling],
        pos: 0,
    };
    assert_bad_proof(a, &flipped, &hdr);
    let bad_pos = MerkleProof {
        block_height: 1,
        merkle: vec![b],
        pos: 2,
    };
    assert_bad_proof(a, &bad_pos, &hdr);
}

#[test]
fn merkle_rejects_depth_overflow_without_shift_panic() {
    let (a, b) = (leaf(1), leaf(2));
    let hdr = header_with_root(sha256d_pair(a, b));
    let too_deep = MerkleProof {
        block_height: 1,
        merkle: vec![b; MAX_MERKLE_DEPTH + 1],
        pos: 0,
    };
    let max_depth = MerkleProof {
        block_height: 1,
        merkle: vec![b; MAX_MERKLE_DEPTH],
        pos: u64::MAX,
    };
    assert_bad_proof(a, &too_deep, &hdr);
    assert_bad_proof(a, &max_depth, &hdr);
}

#[test]
fn merkle_blocks_cve_2012_2459_while_accepting_odd_blocks() {
    let (a, b, c) = (leaf(1), leaf(2), leaf(3));
    let h_ab = sha256d_pair(a, b);
    let hdr3 = header_with_root(sha256d_pair(h_ab, sha256d_pair(c, c)));
    let valid_c = MerkleProof {
        block_height: 3,
        merkle: vec![c, h_ab],
        pos: 2,
    };
    verify_merkle_root(&Txid::from_bytes(c), &valid_c, &hdr3).unwrap();
    assert_bad_proof(c, &MerkleProof { pos: 3, ..valid_c }, &hdr3);
    let hdr_dup_top = header_with_root(sha256d_pair(a, a));
    let dup_top = MerkleProof {
        block_height: 2,
        merkle: vec![a],
        pos: 0,
    };
    assert_bad_proof(a, &dup_top, &hdr_dup_top);
}

#[test]
fn merkle_handles_six_tx_odd_level_and_rejects_interior_duplicates() {
    let txs: Vec<[u8; 32]> = (1..=6).map(leaf).collect();
    let h23 = sha256d_pair(txs[2], txs[3]);
    let h45 = sha256d_pair(txs[4], txs[5]);
    let left = sha256d_pair(sha256d_pair(txs[0], txs[1]), h23);
    let hdr6 = header_with_root(sha256d_pair(left, sha256d_pair(h45, h45)));
    let valid_tx4 = MerkleProof {
        block_height: 6,
        merkle: vec![txs[5], h45, left],
        pos: 4,
    };
    verify_merkle_root(&Txid::from_bytes(txs[4]), &valid_tx4, &hdr6).unwrap();
    let forged_tx4 = MerkleProof {
        pos: 6,
        ..valid_tx4
    };
    assert_bad_proof(txs[4], &forged_tx4, &hdr6);
    let hdr_interior = header_with_root(sha256d_pair(sha256d_pair(txs[0], txs[0]), h23));
    let interior_dup = MerkleProof {
        block_height: 4,
        merkle: vec![txs[0], h23],
        pos: 0,
    };
    assert_bad_proof(txs[0], &interior_dup, &hdr_interior);
}

#[test]
fn feerate_parser_accepts_scientific_and_fixed_point_without_floats() {
    let cases = [
        ("1e-05", Some(1_000)),
        ("2.5e-05", Some(2_500)),
        ("0.00012345", Some(12_345)),
        ("1e-08", Some(1)),
        ("0.0000000100", Some(1)),
        ("21000000", Some(MAX_MONEY)),
        ("-1", None),
        ("-1.0", None),
        ("-1e0", None),
    ];
    for (raw, expected) in cases {
        let parsed = parse_electrum_feerate_sat_per_kvb(&json_number(raw)).unwrap();
        assert_eq!(parsed, expected, "unexpected feerate for {raw}");
    }
}

#[test]
fn feerate_parser_rejects_bad_values_sub_satoshi_and_overflow() {
    let invalid = [
        "0",
        "0.0",
        "-0",
        "-2",
        "-0.5",
        "-1e-05",
        "1e-09",
        "0.000000001",
        "1.23456789e-04",
        "21000000.00000001",
        "1e21",
        "1e-21",
        "0e21",
        "1e10",
    ];
    for raw in invalid {
        let err = parse_electrum_feerate_sat_per_kvb(&json_number(raw));
        assert!(
            matches!(err, Err(ElectrumError::AmountOverflow)),
            "expected AmountOverflow for {raw}, got {err:?}"
        );
    }
}

#[test]
fn error_sanitizes_rpc_message_and_io_payloads() {
    let raw = format!("bad\n\t{}SECRET", "a".repeat(200));
    let ElectrumError::Rpc { code, message } = ElectrumError::rpc(-32602, &raw) else {
        panic!("expected Rpc variant");
    };
    assert_eq!(code, -32602);
    assert_eq!(message.len(), 160);
    assert!(message.starts_with("bad??aaa"));
    assert!(!message.contains("SECRET"));

    let io_err = ElectrumError::from(io::Error::new(io::ErrorKind::BrokenPipe, "secret-token"));
    assert!(!format!("{io_err}").contains("secret-token"));
    assert!(!format!("{io_err:?}").contains("secret-token"));
}
