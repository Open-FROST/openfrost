use super::*;
use crate::{ChangeReservation, Error, Warning};
use bitcoin::psbt::Output;
use bitcoin::{Amount, Psbt};
use ofw_wallet::KeychainKind::{External, Internal};

fn review(data: &Fixture, p: &Psbt) -> crate::Result<crate::Reviewed> {
    data.reader(&coins()).parse(&p.serialize())
}

#[test]
fn retired_and_open_scripts_are_refused_even_with_forged_or_missing_origins() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    data.wallet.mark_used(External, 30).unwrap();
    let used = data.wallet.script_at(External, 30).unwrap();
    let open = data.wallet.reveal_next(External).unwrap().2;
    data.history.retired.insert(used.clone());
    data.history.open_requests.insert(open.clone());
    for (script, error) in [
        (used, Error::RetiredAddress(0)),
        (open, Error::OpenRequest(0)),
    ] {
        p.unsigned_tx.output[0].script_pubkey = script;
        for hints in [Output::default(), p.outputs[1].clone()] {
            p.outputs[0] = hints;
            assert_eq!(review(&data, &p).err(), Some(error));
        }
    }
}

#[test]
fn unmarked_receive_outputs_match_the_issued_range_and_last_gap_child() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    data.wallet.mark_used(External, 40).unwrap();
    let (issued, _, _) = data.wallet.reveal_next(External).unwrap();
    let last = issued + data.wallet.gap_limit();
    assert_eq!(data.wallet.derived_count(External), last + 1);
    for index in [last, issued + 1, issued, 0] {
        p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, index).unwrap();
        refuse_both(&data, &p, Error::ReusedAddress(0));
    }
    for index in [issued + 1, last] {
        p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, index).unwrap();
        while data.wallet.highest_revealed(External) < Some(index) {
            data.wallet.reveal_next(External).unwrap();
        }
        data.history.reserved_receives.insert(index);
        let r = review(&data, &p).unwrap();
        assert_eq!(
            r.review().recipients[0].wallet_location,
            Some((External, index))
        );
    }
}

#[test]
fn retired_and_requested_change_fail_even_with_a_matching_reservation() {
    let p = proposal();
    let script = p.unsigned_tx.output[1].script_pubkey.clone();
    let mut data = fixture(&wallet(), Some(12));
    data.history.retired.insert(script.clone());
    assert_eq!(review(&data, &p).err(), Some(Error::RetiredAddress(1)));
    data.history.retired.clear();
    data.history.open_requests.insert(script);
    assert_eq!(review(&data, &p).err(), Some(Error::OpenRequest(1)));
}

#[test]
fn only_a_reservation_for_this_wallet_and_draft_can_mark_change() {
    let p = proposal();
    let mut data = fixture(&wallet(), Some(12));
    let first = data.change.take().unwrap();
    assert_eq!(first.index(), 12);
    assert_eq!(data.wallet.highest_revealed(Internal), Some(12));
    let next = ChangeReservation::reserve(&mut data.wallet).unwrap();
    assert_eq!(next.index(), 13);
    data.change = Some(next);
    assert_eq!(review(&data, &p).err(), Some(Error::Change));
    data.change = fixture(&finalize::signing_wallet(1), Some(12)).change;
    assert_eq!(review(&data, &p).err(), Some(Error::Change));
    data.change = Some(first);
    assert!(review(&data, &p).is_ok());
    let again = data
        .reader(&coins())
        .parse_base64(&crate::Export::new(&p).unwrap().base64());
    assert!(again.is_ok());
    let mut stale = fixture(&wallet(), None);
    stale.change = data.change;
    assert_eq!(review(&stale, &p).err(), Some(Error::Change));
}

#[test]
fn warn_for_each_duplicate_payee_previous_payment_and_other_draft() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    let mut duplicate = p.unsigned_tx.output[0].clone();
    duplicate.value = Amount::from_sat(1);
    p.unsigned_tx.output.push(duplicate);
    p.outputs.push(Output::default());
    data.history.paid_before.insert(payee());
    data.history.other_drafts.insert(payee());
    let r = review(&data, &p).unwrap();
    assert_eq!(r.review().recipients.len(), 2);
    for vout in [0, 2] {
        let w = &r.review().warnings;
        assert!(w.contains(&Warning::PaidBefore(vout)));
        assert!(w.contains(&Warning::DuplicatePayment(vout)));
        assert!(w.contains(&Warning::OtherDraft(vout)));
    }
    assert_eq!(r.review().warnings.len(), 6);
}

#[test]
fn current_history_is_checked_again_on_the_raw_outputs() {
    let mut data = fixture(&finalize::signing_wallet(1), Some(12));
    let mut p = finalize::packet(1);
    let script = data.reserve_receive();
    p.unsigned_tx.output[0].script_pubkey = script.clone();
    let r = review(&data, &p).unwrap();
    let signatures = [0, 1].map(|vin| finalize::sign(&r, 1, vin, true));
    let done = ready(r.finalize(&signatures).unwrap());
    let tx = done.transaction().transaction();
    assert!(data.reader(&coins()).check_outputs(tx).unwrap().is_empty());
    data.history.open_requests.insert(script);
    assert_eq!(
        data.reader(&coins()).check_outputs(tx).err(),
        Some(Error::OpenRequest(0))
    );
}

fn refuse_both(data: &Fixture, p: &Psbt, expected: Error) {
    let snapshot = coins();
    let reader = data.reader(&snapshot);
    assert_eq!(reader.parse(&p.serialize()).err(), Some(expected));
    assert_eq!(reader.check_outputs(&p.unsigned_tx).err(), Some(expected));
}

#[test]
fn a_cancelled_receive_request_cannot_become_a_self_payment() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    let (_, _, issued) = data.wallet.reveal_next(External).unwrap();
    p.unsigned_tx.output[0].script_pubkey = issued;
    refuse_both(&data, &p, Error::ReusedAddress(0));
}

#[test]
fn duplicate_payments_to_a_fresh_wallet_address_are_refused() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    p.unsigned_tx.output[0].script_pubkey = data.reserve_receive();
    let mut duplicate = p.unsigned_tx.output[0].clone();
    duplicate.value = Amount::from_sat(1);
    p.unsigned_tx.output.push(duplicate);
    p.outputs.push(Output::default());
    refuse_both(&data, &p, Error::ReusedAddress(0));
}

#[test]
fn spending_a_coin_retires_its_address_even_when_history_lags() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    data.wallet =
        ofw_wallet::DerivationState::new(wallet(), ofw_wallet::DEFAULT_GAP_LIMIT).unwrap();
    let index = coins()[0].index;
    for _ in 0..=index {
        data.wallet.reveal_next(External).unwrap();
    }
    p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, index).unwrap();
    data.wallet.mark_used(Internal, 11).unwrap();
    data.wallet.reveal_next(Internal).unwrap();
    refuse_both(&data, &p, Error::RetiredAddress(0));
}

#[test]
fn a_self_payment_can_revisit_only_its_own_active_reservation() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    let (index, _, issued) = data.wallet.reveal_next(External).unwrap();
    p.unsigned_tx.output[0].script_pubkey = issued;
    data.history.reserved_receives.insert(index);
    assert!(review(&data, &p).is_ok());
    data.history.reserved_receives.clear();
    refuse_both(&data, &p, Error::ReusedAddress(0));
}

#[test]
fn an_unissued_gap_index_needs_an_active_receive_reservation() {
    let mut data = fixture(&wallet(), Some(12));
    let mut p = proposal();
    let (last, _, _) = data.wallet.reveal_next(External).unwrap();
    let next = last + 1;
    p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, next).unwrap();
    refuse_both(&data, &p, Error::ReusedAddress(0));
    data.history.reserved_receives.insert(next);
    refuse_both(&data, &p, Error::ReusedAddress(0));
    assert_eq!(data.wallet.reveal_next(External).unwrap().0, next);
    assert!(review(&data, &p).is_ok());
}
