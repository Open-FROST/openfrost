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
    for index in [0, issued, issued + data.wallet.gap_limit()] {
        p.unsigned_tx.output[0].script_pubkey = data.wallet.script_at(External, index).unwrap();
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
    let script = data.wallet.script_at(External, 5).unwrap();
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
