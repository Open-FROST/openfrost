use super::finalize::{packet, read, sign};
use super::*;
use crate::{Error, Warning};
use bitcoin::{psbt::Input, Psbt, TxOut, Witness};

fn mixed(script_pubkey: ScriptBuf, script: Option<ScriptBuf>, witness: Option<Witness>) -> Psbt {
    let mut p = packet(1);
    p.inputs[0] = Input {
        witness_utxo: Some(TxOut {
            script_pubkey,
            value: bitcoin::Amount::from_sat(coins()[0].coin.value),
        }),
        final_script_sig: script,
        final_script_witness: witness,
        ..Default::default()
    };
    p
}

fn incomplete(p: &Psbt) {
    let r = read(p, &coins()[1..]);
    let local = sign(&r, 1, 1, true);
    assert_eq!(r.finalize(&[local]).err(), Some(Error::IncompleteInput(0)));
    assert!(r.review().warnings.contains(&Warning::EstimatedRate));
    assert_eq!(r.review().vbytes, selection().weight.div_ceil(4));
}

fn complete(p: &Psbt) {
    let r = read(p, &coins()[1..]);
    assert!(!r.review().warnings.contains(&Warning::EstimatedRate));
    let local = sign(&r, 1, 1, true);
    let done = r.finalize(&[local]).unwrap();
    assert_eq!(done.transaction().vsize(), r.review().vbytes);
    assert_eq!(done.psbt().inputs[0], p.inputs[0]);
}

fn pushed(s: &Script) -> ScriptBuf {
    let data = bitcoin::script::PushBytesBuf::try_from(s.to_bytes()).unwrap();
    bitcoin::script::Builder::new()
        .push_slice(data)
        .into_script()
}

fn truth() -> ScriptBuf {
    bitcoin::script::Builder::new().push_int(1).into_script()
}

#[test]
fn legacy_final_fields_cannot_carry_witness_padding() {
    let redeem = truth();
    let mut p = mixed(redeem.to_p2sh(), Some(pushed(&redeem)), None);
    complete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[vec![0; 400_000]]));
    incomplete(&p);
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey =
        ScriptBuf::new_p2pkh(&"abababababababababababababababababababab".parse().unwrap());
    incomplete(&p);
}

#[test]
fn wrapped_witness_requires_one_minimal_push_and_matching_redeem_script() {
    let program = truth().to_p2wsh();
    let script = pushed(&program);
    let witness = Witness::from_slice(&[truth().as_bytes()]);
    let mut p = mixed(program.to_p2sh(), Some(script.clone()), Some(witness));
    complete(&p);
    for prefix in [0, 0x4c] {
        let mut bytes = vec![prefix];
        bytes.extend(script.as_bytes());
        p.inputs[0].final_script_sig = Some(ScriptBuf::from_bytes(bytes));
        incomplete(&p);
    }
    p.inputs[0].final_script_sig = Some(pushed(&payee()));
    incomplete(&p);
    p.inputs[0].final_script_sig = Some(script);
    p.inputs[0].final_script_witness = None;
    incomplete(&p);
}

#[test]
fn native_witness_checks_program_and_stack_shape() {
    let witness = Witness::from_slice(&[truth().as_bytes()]);
    let mut p = mixed(truth().to_p2wsh(), None, Some(witness));
    complete(&p);
    p.inputs[0].final_script_sig = Some(truth());
    incomplete(&p);
    p.inputs[0].final_script_sig = None;
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = payee().to_p2wsh();
    incomplete(&p);
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = payee();
    incomplete(&p);
    p.inputs[0].witness_utxo = packet(2).inputs[0].witness_utxo.clone();
    incomplete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[vec![0; 65]]));
    incomplete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[vec![], vec![0; 32]]));
    incomplete(&p);
}

#[test]
fn public_key_hash_spends_need_a_signature_and_the_committed_key() {
    let key: bitcoin::bip32::Xpub = XPUB.parse().unwrap();
    let pk = bitcoin::PublicKey::new(key.public_key);
    let sig = bitcoin::secp256k1::ecdsa::Signature::from_compact(&[1; 64]).unwrap();
    let sig = bitcoin::ecdsa::Signature::sighash_all(sig);
    let witness = Witness::p2wpkh(&sig, &key.public_key);
    let mut p = mixed(
        ScriptBuf::new_p2wpkh(&pk.wpubkey_hash().unwrap()),
        None,
        Some(witness),
    );
    complete(&p);
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = payee();
    incomplete(&p);
    let script = bitcoin::script::Builder::new()
        .push_slice(sig.serialize())
        .push_key(&pk)
        .into_script();
    let mut p = mixed(ScriptBuf::new_p2pkh(&pk.pubkey_hash()), Some(script), None);
    complete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[[1]]));
    incomplete(&p);
    p.inputs[0].final_script_witness = None;
    p.inputs[0].final_script_sig = Some(truth());
    incomplete(&p);
}

#[test]
fn foreign_taproot_script_spends_verify_the_control_block_commitment() {
    use bitcoin::taproot::{LeafVersion, TaprootBuilder};
    let secp = bitcoin::secp256k1::Secp256k1::verification_only();
    let key = packet(2).inputs[0].tap_internal_key.unwrap();
    let spend = TaprootBuilder::new()
        .add_leaf(0, truth())
        .unwrap()
        .finalize(&secp, key)
        .unwrap();
    let proof = spend
        .control_block(&(truth(), LeafVersion::TapScript))
        .unwrap()
        .serialize();
    let script = ScriptBuf::new_p2tr_tweaked(spend.output_key());
    let witness = Witness::from_slice(&[truth().to_bytes(), proof.clone()]);
    let mut p = mixed(script, None, Some(witness));
    complete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[payee().to_bytes(), proof]));
    incomplete(&p);
}

#[test]
fn pay_to_anchor_completes_only_without_spending_data() {
    let mut p = mixed(ScriptBuf::new_p2a(), None, None);
    complete(&p);
    p.inputs[0].final_script_witness = Some(Witness::new());
    complete(&p);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[[1]]));
    incomplete(&p);
    p.inputs[0].final_script_witness = None;
    p.inputs[0].final_script_sig = Some(truth());
    incomplete(&p);
    p.inputs[0].final_script_sig = None;
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey =
        ScriptBuf::from_bytes(vec![0x51, 2, 0x4e, 0x74]);
    incomplete(&p);
}
