use super::*;
use bitcoin::hashes::Hash;
use bitcoin::{Amount, TxOut, Witness};
use ofw_wallet::MAX_MONEY;

#[test]
fn known_outpoints_cannot_hide_behind_missing_hints_or_final_fields() {
    let mut p = proposal();
    p.inputs[0].tap_key_origins.clear();
    p.inputs[0].tap_internal_key = None;
    p.inputs[0].final_script_witness = Some(Witness::new());
    reject(&p, Error::FinalizedInput(0));
    p.inputs[0].final_script_witness = None;
    p.inputs[0].final_script_sig = Some(ScriptBuf::new());
    reject(&p, Error::FinalizedInput(0));
    p.inputs[0].final_script_sig = None;
    reject(&p, Error::WalletInput(0));
}

#[test]
fn require_exact_prevout_key_and_any_supplied_origin() {
    let cases: [fn(&mut bitcoin::psbt::Input); 7] = [
        |i| i.witness_utxo.as_mut().unwrap().value = Amount::from_sat(1),
        |i| i.witness_utxo.as_mut().unwrap().script_pubkey = payee(),
        |i| i.tap_internal_key = None,
        |i| i.tap_key_origins.values_mut().next().unwrap().1 .0 = Default::default(),
        |i| {
            i.tap_key_origins
                .values_mut()
                .next()
                .unwrap()
                .0
                .push(bitcoin::TapLeafHash::all_zeros())
        },
        |i| i.tap_merkle_root = Some(bitcoin::TapNodeHash::all_zeros()),
        |i| i.redeem_script = Some(payee()),
    ];
    for edit in cases {
        let mut p = proposal();
        edit(&mut p.inputs[1]);
        reject(&p, Error::WalletInput(1));
    }
    let mut p = proposal();
    p.inputs[0].sighash_type = Some(bitcoin::sighash::TapSighashType::All.into());
    reject(&p, Error::Sighash(0));
}

#[test]
fn do_not_spend_unknown_or_frozen_wallet_coins() {
    let mut p = proposal();
    p.unsigned_tx.input[0].previous_output.vout += 1;
    reject(&p, Error::UnknownCoin(0));
    let p = proposal();
    let mut known = coins();
    known[1].coin.frozen = true;
    assert_eq!(
        context().reader(&known).parse(&p.serialize()).err(),
        Some(Error::Frozen(1))
    );
    known[1] = known[0];
    assert_eq!(
        context().reader(&known).parse(&p.serialize()).err(),
        Some(Error::DuplicateCoin)
    );
}

#[test]
fn missing_prevouts_bad_txids_and_conflicting_utxos_fail() {
    let mut p = proposal();
    let old = p.inputs[0].witness_utxo.take().unwrap();
    reject(&p, Error::Prevout(0));
    let mut funding = p.unsigned_tx.clone();
    funding.output = vec![old.clone()];
    p.inputs[0].non_witness_utxo = Some(funding.clone());
    reject(&p, Error::Prevout(0));
    let outpoint = bitcoin::OutPoint::new(funding.compute_txid(), 0);
    p.unsigned_tx.input[0].previous_output = outpoint;
    let mut known = coins();
    known[0].coin.outpoint = OutPoint {
        txid: outpoint.txid.to_byte_array(),
        vout: 0,
    };
    let d = context();
    let reader = d.reader(&known);
    assert!(reader.parse(&p.serialize()).is_ok());
    p.inputs[0].witness_utxo = Some(old);
    assert!(reader.parse(&p.serialize()).is_ok());
    p.inputs[0].witness_utxo.as_mut().unwrap().value = Amount::ZERO;
    assert_eq!(reader.parse(&p.serialize()).err(), Some(Error::Prevout(0)));
    p.unsigned_tx.input[0].previous_output.vout = 1;
    reject(&p, Error::Prevout(0));
}

#[test]
fn transaction_structure_and_output_totals_follow_wallet_rules() {
    let mut p = proposal();
    p.unsigned_tx.input[1] = p.unsigned_tx.input[0].clone();
    reject(&p, Error::Transaction);
    p.unsigned_tx.input[1].previous_output = bitcoin::OutPoint::null();
    reject(&p, Error::Transaction);
    let mut p = proposal();
    p.unsigned_tx.output[0].value = Amount::from_sat(MAX_MONEY);
    reject(&p, Error::Transaction);
    p.unsigned_tx.output[0].value = Amount::from_sat(u64::MAX);
    reject(&p, Error::Transaction);
    p.unsigned_tx.output.clear();
    p.outputs.clear();
    reject(&p, Error::Transaction);
    let mut p = proposal();
    p.unsigned_tx.input.clear();
    p.inputs.clear();
    reject(&p, Error::Transaction);
}

#[test]
fn forbidden_64_byte_base_and_negative_fee_fail() {
    let mut p = proposal();
    p.inputs.pop();
    p.unsigned_tx.input.pop();
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    p.unsigned_tx.output[0].script_pubkey = ScriptBuf::from_bytes(vec![1; 4]);
    assert_eq!(p.unsigned_tx.base_size(), 64);
    reject(&p, Error::Transaction);
    let mut p = proposal();
    p.unsigned_tx.output[0].value = Amount::from_sat(20001);
    reject(&p, Error::Amount);
}

#[test]
fn cumulative_foreign_amounts_cannot_exceed_the_supply_or_wrap() {
    for value in [MAX_MONEY, u64::MAX] {
        let mut p = proposal();
        p.unsigned_tx.input[0].previous_output.vout += 1;
        p.inputs[0] = bitcoin::psbt::Input {
            witness_utxo: Some(TxOut {
                value: Amount::from_sat(value),
                script_pubkey: payee(),
            }),
            ..Default::default()
        };
        reject(&p, Error::Amount);
    }
}

#[test]
fn a_default_taproot_signature_cannot_carry_an_explicit_zero_byte() {
    let mut p = proposal();
    let key = raw::Key {
        type_value: 0x13,
        key: vec![],
    };
    p.inputs[0].unknown.insert(key, vec![0; 65]);
    reject(&p, Error::Encoding);
}

#[test]
fn tagged_change_requires_an_unhardened_bounded_child() {
    let mut p = proposal();
    let origin = &mut p.outputs[1].tap_key_origins.values_mut().next().unwrap().1;
    origin.1 = "m/86'/0'/0'/9/7/65536".parse().unwrap();
    reject(&p, Error::Change);
}

#[test]
fn high_fee_is_visible_and_extreme_rates_fit() {
    let mut p = proposal();
    let mut known = coins();
    known[0].coin.value = MAX_MONEY - known[1].coin.value;
    p.inputs[0].witness_utxo.as_mut().unwrap().value = Amount::from_sat(known[0].coin.value);
    let reviewed = context().reader(&known).parse(&p.serialize()).unwrap();
    assert!(reviewed.review().warnings.contains(&Warning::HighFee));
    assert!(reviewed.review().fee_rate_sat_per_kvb > 0);
}

#[test]
fn signed_weight_is_checked_before_requesting_wallet_signatures() {
    let mut p = proposal();
    let tx = &mut p.unsigned_tx;
    tx.output[0].script_pubkey = ScriptBuf::from_bytes(vec![0; 999_000]);
    let grow = 999_990 - tx.base_size();
    tx.output[0].script_pubkey = ScriptBuf::from_bytes(vec![0; 999_000 + grow]);
    assert_eq!(tx.base_size(), 999_990);
    assert!(p.serialize().len() <= MAX_PSBT_BYTES);
    reject(&p, Error::Transaction);
}

#[test]
fn reject_all_hash_preimages_on_owned_key_path_inputs() {
    use bitcoin::hashes::{hash160, ripemd160, sha256, sha256d};
    let data = b"hashlock";
    let mut p = proposal();
    p.inputs[0]
        .ripemd160_preimages
        .insert(ripemd160::Hash::hash(data), data.to_vec());
    reject(&p, Error::WalletInput(0));
    p.inputs[0].ripemd160_preimages.clear();
    p.inputs[0]
        .sha256_preimages
        .insert(sha256::Hash::hash(data), data.to_vec());
    reject(&p, Error::WalletInput(0));
    p.inputs[0].sha256_preimages.clear();
    p.inputs[0]
        .hash160_preimages
        .insert(hash160::Hash::hash(data), data.to_vec());
    reject(&p, Error::WalletInput(0));
    p.inputs[0].hash160_preimages.clear();
    p.inputs[0]
        .hash256_preimages
        .insert(sha256d::Hash::hash(data), data.to_vec());
    reject(&p, Error::WalletInput(0));
}

#[test]
fn omitted_origins_still_require_the_wallet_key_and_prevout() {
    let mut p = proposal();
    p.inputs[1].tap_key_origins.clear();
    assert_eq!(check(&p).unwrap().review().owned_inputs, [0, 1]);
    p.inputs[1].tap_internal_key = p.inputs[0].tap_internal_key;
    reject(&p, Error::WalletInput(1));
    p.inputs[1].tap_internal_key = proposal().inputs[1].tap_internal_key;
    p.inputs[1].witness_utxo = p.inputs[0].witness_utxo.clone();
    reject(&p, Error::WalletInput(1));
}

#[test]
fn unknown_wallet_prevouts_cannot_become_foreign_by_stripping_origins() {
    let mut p = proposal();
    let data = context();
    let snapshot = coins();
    let reader = data.reader(&snapshot[1..]);
    p.inputs[0] = bitcoin::psbt::Input {
        witness_utxo: p.inputs[0].witness_utxo.take(),
        ..Default::default()
    };
    let chain = KeychainKind::External;
    for index in [4, data.wallet.derived_count(chain) - 1] {
        let script = data.wallet.script_at(chain, index).unwrap();
        p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = script;
        assert_eq!(
            reader.parse(&p.serialize()).err(),
            Some(Error::UnknownCoin(0))
        );
    }
    p.inputs[0].final_script_witness = Some(Witness::new());
    assert_eq!(
        reader.parse(&p.serialize()).err(),
        Some(Error::UnknownCoin(0))
    );
}

#[test]
fn replacement_snapshot_includes_original_inputs_with_current_freeze_policy() {
    let mut p = proposal();
    p.inputs[0].tap_key_origins.clear();
    p.unsigned_tx.output[1].value = Amount::from_sat(1000);
    let data = context();
    let mut snapshot = coins();
    assert_eq!(
        data.reader(&snapshot[1..]).parse(&p.serialize()).err(),
        Some(Error::UnknownCoin(0))
    );
    let checked = data.reader(&snapshot).parse(&p.serialize()).unwrap();
    assert_eq!(checked.review().owned_inputs, [0, 1]);
    snapshot[0].coin.frozen = true;
    assert_eq!(
        data.reader(&snapshot).parse(&p.serialize()).err(),
        Some(Error::Frozen(0))
    );
}
