use super::*;
use crate::{tests::proposal, MAX_PSBT_BYTES};
use bitcoin::psbt::raw::{Key, ProprietaryKey};
use bitcoin::ScriptBuf;

#[test]
fn export_preflight_stops_large_maps_before_the_serializer_can_copy_them() {
    let mut p = proposal();
    let key = Key {
        type_value: 0xaa,
        key: vec![],
    };
    p.unknown.insert(key, vec![0; MAX_PSBT_BYTES]);
    assert_eq!(preflight(&p), Err(Error::TooLarge));
    p.unknown.clear();
    let extension = ProprietaryKey {
        prefix: vec![1; MAX_PSBT_BYTES / 2],
        subtype: 1,
        key: vec![],
    };
    p.inputs[0]
        .proprietary
        .insert(extension, vec![0; MAX_PSBT_BYTES / 2]);
    assert_eq!(preflight(&p), Err(Error::TooLarge));
    p.inputs[0].proprietary.clear();
    p.outputs[0].witness_script = Some(ScriptBuf::from_bytes(vec![1; MAX_PSBT_BYTES]));
    assert_eq!(preflight(&p), Err(Error::TooLarge));
}

#[test]
fn export_preflight_includes_framing_and_every_map() {
    let mut p = proposal();
    let key = Key {
        type_value: 0xaa,
        key: vec![1; 253],
    };
    p.inputs[1].unknown.insert(key.clone(), vec![1; 65_536]);
    p.outputs[1]
        .unknown
        .insert(key.clone(), vec![0; MAX_PSBT_BYTES]);
    let excess = p.serialize().len() - MAX_PSBT_BYTES;
    let target = MAX_PSBT_BYTES - excess;
    p.outputs[1].unknown.get_mut(&key).unwrap().truncate(target);
    assert_eq!(p.serialize().len(), MAX_PSBT_BYTES);
    assert_eq!(preflight(&p), Ok(MAX_PSBT_BYTES));
    p.outputs[1].unknown.get_mut(&key).unwrap().push(0);
    assert_eq!(preflight(&p), Err(Error::TooLarge));
}

#[test]
fn typed_input_and_output_fields_match_the_encoders_size() {
    use bitcoin::hashes::{hash160, ripemd160, sha256, sha256d, Hash};
    let mut p = proposal();
    p.inputs[0].non_witness_utxo = Some(p.unsigned_tx.clone());
    let i = &mut p.inputs[0];
    let data = vec![3; 253];
    i.ripemd160_preimages
        .insert(ripemd160::Hash::hash(&data), data.clone());
    i.sha256_preimages
        .insert(sha256::Hash::hash(&data), data.clone());
    i.hash160_preimages
        .insert(hash160::Hash::hash(&data), data.clone());
    i.hash256_preimages
        .insert(sha256d::Hash::hash(&data), data.clone());
    let pk = i
        .tap_internal_key
        .unwrap()
        .public_key(bitcoin::secp256k1::Parity::Even);
    let sig = bitcoin::secp256k1::ecdsa::Signature::from_compact(&[1; 64]).unwrap();
    i.partial_sigs.insert(
        bitcoin::PublicKey::new_uncompressed(pk),
        bitcoin::ecdsa::Signature::sighash_all(sig),
    );
    i.bip32_derivation.insert(pk, Default::default());
    i.sighash_type = Some(bitcoin::TapSighashType::All.into());
    i.final_script_witness = Some(bitcoin::Witness::from_slice(&[data]));
    i.final_script_sig = Some(ScriptBuf::from_bytes(vec![0; 253]));
    p.outputs[0].bip32_derivation = i.bip32_derivation.clone();
    assert_eq!(preflight(&p), Ok(p.serialize().len()));
}

#[test]
fn tree_and_script_signature_sizes_include_versions_and_proofs() {
    use bitcoin::taproot::{LeafVersion, Signature, TaprootBuilder};
    let mut p = proposal();
    let i = &mut p.inputs[0];
    let key = i.tap_internal_key.unwrap();
    let secp = bitcoin::secp256k1::Secp256k1::verification_only();
    let script = ScriptBuf::from_bytes(vec![1; 253]);
    let leaf = (script.clone(), LeafVersion::TapScript);
    let builder = TaprootBuilder::new().add_leaf(0, script.clone()).unwrap();
    let spend = builder.clone().finalize(&secp, key).unwrap();
    let proof = spend.control_block(&leaf).unwrap();
    let hash = script.tapscript_leaf_hash();
    i.tap_merkle_root = spend.merkle_root();
    i.tap_scripts.insert(proof, leaf);
    i.tap_script_sigs
        .insert((key, hash), Signature::from_slice(&[1; 65]).unwrap());
    i.tap_key_sig = Some(Signature::from_slice(&[1; 64]).unwrap());
    i.tap_key_origins.get_mut(&key).unwrap().0 = vec![hash; 253];
    p.outputs[1].tap_tree = Some(builder.try_into_taptree().unwrap());
    assert_eq!(preflight(&p), Ok(p.serialize().len()));
}

#[test]
fn export_checks_the_unsigned_transaction_and_network_consistency() {
    let mut p = proposal();
    p.unsigned_tx.input[1] = p.unsigned_tx.input[0].clone();
    assert_eq!(Export::new(&p).err(), Some(Error::Transaction));
    let mut p = proposal();
    p.unsigned_tx.output[0].value = bitcoin::Amount::from_sat(ofw_wallet::MAX_MONEY);
    assert_eq!(Export::new(&p).err(), Some(Error::Transaction));
    let mut p = proposal();
    let mut key: bitcoin::bip32::Xpub = crate::tests::XPUB.parse().unwrap();
    let origin = &p.inputs[0].tap_key_origins.values().next().unwrap().1;
    let source = (origin.0, "m/86'/0'/0'".parse().unwrap());
    p.xpub.insert(key, source.clone());
    assert!(Export::new(&p).is_ok());
    key.network = bitcoin::NetworkKind::Test;
    p.xpub.insert(key, source);
    assert_eq!(Export::new(&p).err(), Some(Error::Network));
}
