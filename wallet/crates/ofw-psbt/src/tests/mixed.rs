use super::finalize::{packet, read, sign, verify};
use super::*;
use crate::{Error, Warning};
use bitcoin::{Psbt, Witness};

fn mixed() -> Psbt {
    let mut p = packet(1);
    p.inputs[0] = packet(2).inputs.remove(0);
    p
}

fn check_rate(p: &Psbt, vbytes: u64) {
    let r = read(p, &coins()[1..]);
    let review = r.review();
    assert_eq!(review.owned_inputs, [1]);
    assert_eq!(review.fee, selection().fee);
    assert_eq!(review.vbytes, vbytes);
    assert_eq!(review.fee_rate_sat_per_kvb, review.fee * 1000 / vbytes);
    assert!(review.warnings.contains(&Warning::EstimatedRate));
    assert!(review.warnings.contains(&Warning::OtherInputsNotChecked));
    assert!(review.warnings.contains(&Warning::ForeignInput(0)));
}

#[test]
fn rate_uses_the_stated_prevout_type_even_with_both_final_fields() {
    let mut p = mixed();
    let taproot = p.inputs[0]
        .witness_utxo
        .as_ref()
        .unwrap()
        .script_pubkey
        .clone();
    let legacy = ScriptBuf::new_p2pkh(&"abababababababababababababababababababab".parse().unwrap());
    for (script, vbytes) in [
        (payee(), 210),
        (payee().to_p2sh(), 233),
        (payee().to_p2wsh(), 247),
        (legacy, 291),
        (taproot, 200),
        (ScriptBuf::new_p2a(), 184),
        (ScriptBuf::new(), 291),
    ] {
        p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = script;
        check_rate(&p, vbytes);
        p.inputs[0].final_script_sig = Some(ScriptBuf::from_bytes(vec![1; 20_000]));
        p.inputs[0].final_script_witness = Some(Witness::from_slice(&[vec![2; 400_000]]));
        check_rate(&p, vbytes);
        p.inputs[0].final_script_sig = None;
        p.inputs[0].final_script_witness = None;
    }
}

#[test]
fn a_signed_foreign_input_cannot_change_the_review_size() {
    let mut p = mixed();
    let sig = sign(&read(&p, &coins()[1..]), 2, 0, true);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[sig]));
    check_rate(&p, 200);
    p.inputs[0]
        .final_script_witness
        .as_mut()
        .unwrap()
        .push(vec![0x50; 400_000]);
    check_rate(&p, 200);
}

#[test]
fn every_foreign_input_needs_a_final_field_even_for_an_anchor() {
    let mut p = mixed();
    let mut extra = p.unsigned_tx.input[0].clone();
    extra.previous_output.vout += 1;
    p.unsigned_tx.input.push(extra);
    p.inputs.push(p.inputs[0].clone());
    p.inputs[0].final_script_sig = Some(ScriptBuf::new());
    p.inputs[2].witness_utxo.as_mut().unwrap().script_pubkey = ScriptBuf::new_p2a();
    let r = read(&p, &coins()[1..]);
    let sig = sign(&r, 1, 1, true);
    assert_eq!(r.finalize(&[sig]).err(), Some(Error::IncompleteInput(2)));
    p.inputs[2].final_script_witness = Some(Witness::new());
    let r = read(&p, &coins()[1..]);
    assert!(r.finalize(&[sig]).is_ok());
}

fn pending() -> (crate::NeedsMempoolTest, crate::Reviewed) {
    let mut p = mixed();
    let first = read(&p, &coins()[1..]);
    let foreign = sign(&first, 2, 0, true);
    p.inputs[0].final_script_witness = Some(Witness::from_slice(&[foreign]));
    let r = read(&p, &coins()[1..]);
    let local = sign(&r, 1, 1, true);
    let result = r.finalize(&[local]).unwrap();
    let crate::Extraction::NeedsMempoolTest(pending) = result else {
        panic!("mixed transaction must pass testmempoolaccept");
    };
    (pending, r)
}

#[test]
fn mixed_packet_requires_acceptance_of_the_exact_extracted_transaction() {
    let (pending, r) = pending();
    let mut tested = Vec::new();
    let ready = pending
        .test_mempool_accept(|bytes| {
            let tx = bitcoin::consensus::deserialize(bytes).unwrap();
            verify(&tx, &r);
            tested.extend_from_slice(bytes);
            Some(crate::MempoolResult {
                allowed: true,
                wtxid: tx.compute_wtxid(),
            })
        })
        .unwrap();
    assert_eq!(tested, ready.transaction().raw_bytes());
    assert_eq!(ready.psbt().inputs[0], r.psbt().inputs[0]);
}

#[test]
fn missing_rejected_or_different_witness_results_never_release_the_transaction() {
    let test = |allowed, change| {
        pending()
            .0
            .test_mempool_accept(|bytes| {
                let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(bytes).unwrap();
                if change {
                    tx.input[0].witness.push([1]);
                }
                Some(crate::MempoolResult {
                    allowed,
                    wtxid: tx.compute_wtxid(),
                })
            })
            .err()
    };
    let refused = Some(Error::MempoolAcceptance);
    assert_eq!(pending().0.test_mempool_accept(|_| None).err(), refused);
    assert_eq!(test(false, false), refused);
    assert_eq!(test(true, true), refused);
}

#[test]
fn foreign_final_fields_count_toward_transaction_limits_before_signing() {
    let data = fixture(&finalize::signing_wallet(1), Some(12));
    let snapshot = coins();
    let reader = data.reader(&snapshot[1..]);
    let mut p = mixed();
    p.unsigned_tx.output[0].script_pubkey = ScriptBuf::from_bytes(vec![0; 950_000]);
    assert!(reader.parse(&p.serialize()).is_ok());
    p.inputs[0].final_script_sig = Some(ScriptBuf::from_bytes(vec![0; 60_000]));
    assert!(p.serialize().len() < crate::MAX_PSBT_BYTES);
    assert_eq!(reader.parse(&p.serialize()).err(), Some(Error::Transaction));
}

#[test]
fn foreign_final_script_cannot_create_a_forbidden_base_size() {
    let data = fixture(&finalize::signing_wallet(1), None);
    let mut p = packet(2);
    p.inputs.pop();
    p.unsigned_tx.input.pop();
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    p.unsigned_tx.output[0].value = bitcoin::Amount::from_sat(9_000);
    p.unsigned_tx.output[0].script_pubkey = ScriptBuf::from_bytes(vec![1]);
    assert_eq!(p.unsigned_tx.base_size(), 61);
    p.inputs[0].final_script_sig = Some(ScriptBuf::from_bytes(vec![1; 3]));
    assert_eq!(
        data.reader(&[]).parse(&p.serialize()).err(),
        Some(Error::Transaction)
    );
}

#[test]
fn a_foreign_only_review_has_no_signature_binding_the_fee() {
    let foreign = read(&packet(2), &[]);
    let partial = read(&mixed(), &coins()[1..]);
    let ours = read(&packet(1), &coins());
    for (reviewed, unverified) in [(foreign, true), (partial, false), (ours, false)] {
        assert_eq!(
            reviewed.review().warnings.contains(&Warning::UnverifiedFee),
            unverified
        );
    }
}
