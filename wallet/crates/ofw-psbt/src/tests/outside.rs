use super::*;
use crate::{AddressHistory, ChangeReservation, Error, Outside};
use ofw_wallet::KeychainKind::{External, Internal};

fn outside<'a>(data: &'a mut Fixture, coins: &'a [WalletCoin]) -> Outside<'a> {
    Outside {
        wallet: &mut data.wallet,
        history: &mut data.history,
        coins,
        lock_time: lock(),
    }
}

#[test]
fn fresh_outside_change_can_skip_indexes_and_omit_all_hints() {
    for tagged in [true, false] {
        let mut data = fixture(&wallet(), None);
        let mut p = proposal();
        if !tagged {
            p.outputs[1] = Default::default();
        }
        let reviewed = outside(&mut data, &coins()).parse(&p.serialize()).unwrap();
        assert_eq!(reviewed.review().change.as_ref().unwrap().index, 12);
        assert_eq!(data.history.reserved_change, Some(12));
        assert_eq!(data.wallet.highest_revealed(Internal), Some(12));
        data.change = Some(ChangeReservation::restore(&data.wallet, &data.history).unwrap());
        let r = data.reader(&coins()).parse(&p.serialize()).unwrap();
        assert_eq!(r.psbt(), &p);
        assert!(data.reader(&coins()).check_outputs(&p.unsigned_tx).is_ok());
        let next = ChangeReservation::reserve(&mut data.wallet).unwrap();
        assert_eq!(next.index(), 13);
    }
}

#[test]
fn raw_import_reserves_both_branches_and_burns_skipped_indexes() {
    let mut data = fixture(&wallet(), None);
    let mut tx = proposal().unsigned_tx;
    tx.output[0].script_pubkey = data.wallet.script_at(External, 6).unwrap();
    outside(&mut data, &coins()).check_outputs(&tx).unwrap();
    assert_eq!(data.wallet.highest_revealed(External), Some(6));
    assert_eq!(data.history.reserved_receives, [6].into());
    assert_eq!(data.history.reserved_change, Some(12));
    assert_eq!(data.wallet.highest_revealed(Internal), Some(12));
    data.change = Some(ChangeReservation::restore(&data.wallet, &data.history).unwrap());
    assert!(data.reader(&coins()).check_outputs(&tx).is_ok());
    data.history = AddressHistory::default();
    data.change = None;
    assert!(outside(&mut data, &coins()).check_outputs(&tx).is_err());
    tx.output[0].script_pubkey = payee();
    for index in [8, 10, 12] {
        tx.output[1].script_pubkey = data.wallet.script_at(Internal, index).unwrap();
        assert!(outside(&mut data, &coins()).check_outputs(&tx).is_err());
    }
}

#[test]
fn failed_or_changeless_packets_leave_issuance_alone() {
    let mut data = fixture(&wallet(), None);
    let mut p = proposal();
    p.outputs[1].tap_internal_key = p.inputs[0].tap_internal_key;
    assert_eq!(
        outside(&mut data, &coins()).parse(&p.serialize()).err(),
        Some(Error::Change)
    );
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    assert!(outside(&mut data, &coins()).parse(&p.serialize()).is_ok());
    assert_eq!(data.wallet.highest_revealed(Internal), None);
    assert_eq!(data.history.reserved_change, None);
}

#[test]
fn a_bad_existing_signature_does_not_burn_any_reservations() {
    let mut data = fixture(&finalize::signing_wallet(1), None);
    let mut p = finalize::packet(1);
    let sig = finalize::sign(&finalize::read(&p, &coins()), 1, 0, true);
    p.inputs[0].tap_key_sig = Some(bitcoin::taproot::Signature::from_slice(&sig).unwrap());
    p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, 5).unwrap();
    let text = crate::Export::new(&p).unwrap().base64();
    assert_eq!(
        outside(&mut data, &coins()).parse_base64(&text).err(),
        Some(Error::Signature(0))
    );
    assert_eq!(data.wallet.highest_revealed(Internal), None);
    assert_eq!(data.wallet.highest_revealed(External), None);
    assert_eq!(data.history.reserved_change, None);
    assert!(data.history.reserved_receives.is_empty());
}

#[test]
fn another_draft_cannot_claim_or_overwrite_a_live_reservation() {
    let mut data = fixture(&wallet(), Some(12));
    let mut tx = proposal().unsigned_tx;
    tx.output[1].script_pubkey = data.wallet.script_at(Internal, 13).unwrap();
    assert_eq!(
        outside(&mut data, &coins()).check_outputs(&tx).err(),
        Some(Error::Change)
    );
    assert_eq!(data.history.reserved_change, Some(12));
    assert_eq!(data.wallet.highest_revealed(Internal), Some(12));
}

#[test]
fn duplicate_internal_outputs_and_retired_destinations_cannot_advance_issuance() {
    let mut data = fixture(&wallet(), None);
    let mut tx = proposal().unsigned_tx;
    tx.output[0].script_pubkey = data.wallet.script_at(Internal, 9).unwrap();
    assert!(outside(&mut data, &coins()).check_outputs(&tx).is_err());
    tx.output[0].script_pubkey = payee();
    data.history
        .retired
        .insert(tx.output[1].script_pubkey.clone());
    assert!(outside(&mut data, &coins()).check_outputs(&tx).is_err());
    assert_eq!(data.wallet.highest_revealed(Internal), None);
    assert_eq!(data.history.reserved_change, None);
}

#[test]
fn outside_change_explains_a_retired_or_open_address_before_any_advance() {
    let mut data = fixture(&wallet(), None);
    let p = proposal();
    let script = p.unsigned_tx.output[1].script_pubkey.clone();
    data.history.retired.insert(script.clone());
    assert_eq!(
        outside(&mut data, &coins()).parse(&p.serialize()).err(),
        Some(Error::RetiredAddress(1))
    );
    data.history.retired.clear();
    data.history.open_requests.insert(script);
    assert_eq!(
        outside(&mut data, &coins())
            .check_outputs(&p.unsigned_tx)
            .err(),
        Some(Error::OpenRequest(1))
    );
    assert_eq!(data.wallet.highest_revealed(Internal), None);
}

#[test]
fn an_advance_cannot_hide_a_second_wallet_output_or_spent_wallet_input() {
    let mut data = fixture(&wallet(), None);
    let mut p = proposal();
    let beyond = data.wallet.script_at(Internal, 13).unwrap();
    p.unsigned_tx.output[0].script_pubkey = beyond.clone();
    assert_eq!(
        outside(&mut data, &coins()).parse(&p.serialize()).err(),
        Some(Error::Change)
    );
    p.unsigned_tx.output[0].script_pubkey = payee();
    p.inputs[0].tap_key_origins.clear();
    p.inputs[0].witness_utxo.as_mut().unwrap().script_pubkey = beyond;
    assert_eq!(
        outside(&mut data, &coins()[1..])
            .parse(&p.serialize())
            .err(),
        Some(Error::UnknownCoin(0))
    );
    assert_eq!(data.wallet.highest_revealed(Internal), None);
}

#[test]
fn an_unspent_snapshot_coin_retires_its_address_before_sync_catches_up() {
    let mut data = fixture(&wallet(), None);
    data.wallet =
        ofw_wallet::DerivationState::new(wallet(), ofw_wallet::DEFAULT_GAP_LIMIT).unwrap();
    let snapshot = coins();
    let unspent = snapshot[0];
    let mut p = proposal();
    p.inputs.remove(0);
    p.unsigned_tx.input.remove(0);
    p.outputs.pop();
    p.unsigned_tx.output.pop();
    let output = &mut p.unsigned_tx.output[0];
    output.script_pubkey = data
        .wallet
        .script_at(unspent.keychain, unspent.index)
        .unwrap();
    output.value = bitcoin::Amount::from_sat(9_000);
    let expected = Some(Error::RetiredAddress(0));
    let bytes = p.serialize();
    assert_eq!(outside(&mut data, &snapshot).parse(&bytes).err(), expected);
    assert_eq!(data.wallet.highest_revealed(External), None);
    assert!(data.history.reserved_receives.is_empty());
    let reader = data.reader(&snapshot);
    assert_eq!(reader.parse(&bytes).err(), expected);
    assert_eq!(reader.check_outputs(&p.unsigned_tx).err(), expected);
}
