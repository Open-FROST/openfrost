use super::*;
use crate::{AddressHistory, ChangeReservation, Error};
use ofw_wallet::KeychainKind::Internal;

#[test]
fn cancelled_or_completed_records_invalidate_even_a_retained_reservation() {
    let mut data = fixture(&wallet(), Some(12));
    let p = proposal();
    data.history.reserved_change = None;
    assert_eq!(
        data.reader(&coins()).parse(&p.serialize()).err(),
        Some(Error::Change)
    );
    data.history.reserved_change = Some(12);
    data.wallet.mark_used(Internal, 12).unwrap();
    assert_eq!(
        data.reader(&coins()).check_outputs(&p.unsigned_tx).err(),
        Some(Error::Change)
    );
}

#[test]
fn keeping_change_requires_one_input_shared_with_all_live_versions() {
    let mut data = fixture(&wallet(), Some(12));
    let tx = proposal().unsigned_tx;
    let shared = tx.input[0].previous_output;
    data.history.common_inputs = Some([shared].into());
    let mut replacement = tx.clone();
    replacement.input.remove(0);
    assert_eq!(
        data.reader(&coins()).check_outputs(&replacement).err(),
        Some(Error::Change)
    );
    assert!(data.reader(&coins()).check_outputs(&tx).is_ok());
    data.history.common_inputs = Some(Default::default());
    assert_eq!(
        data.reader(&coins()).check_outputs(&tx).err(),
        Some(Error::Change)
    );
}

fn record(index: u32) -> AddressHistory {
    AddressHistory {
        reserved_change: Some(index),
        ..Default::default()
    }
}

#[test]
fn restart_recovers_an_older_draft_without_advancing_issuance() {
    let old = fixture(&wallet(), Some(12)).change.unwrap().index();
    for later_used in [false, true] {
        let mut data = fixture(&wallet(), None);
        if later_used {
            data.wallet.mark_used(Internal, old + 1).unwrap();
        } else {
            while data.wallet.highest_revealed(Internal) < Some(old) {
                data.wallet.reveal_next(Internal).unwrap();
            }
        }
        let before = data.wallet.highest_revealed(Internal);
        data.history = record(old);
        data.change = Some(ChangeReservation::restore(&data.wallet, &data.history).unwrap());
        assert!(data.reader(&coins()).parse(&proposal().serialize()).is_ok());
        assert_eq!(data.wallet.highest_revealed(Internal), before);
        let next = ChangeReservation::reserve(&mut data.wallet).unwrap();
        assert!(next.index() > old);
    }
}

#[test]
fn a_synced_replacement_restores_change_only_for_the_conflicting_payment() {
    let mut data = fixture(&wallet(), None);
    let mut p = proposal();
    let shared = p.unsigned_tx.input[0].previous_output;
    data.wallet.mark_used(Internal, 12).unwrap();
    data.history = record(12);
    assert!(ChangeReservation::restore(&data.wallet, &data.history).is_err());
    data.history.common_inputs = Some([shared].into());
    data.change = Some(ChangeReservation::restore(&data.wallet, &data.history).unwrap());
    p.unsigned_tx.output[1].value = bitcoin::Amount::from_sat(1000);
    let r = data.reader(&coins()).parse(&p.serialize()).unwrap();
    assert_eq!(r.review().change.as_ref().unwrap().index, 12);
    assert_eq!(r.review().owned_inputs, [0, 1]);
    assert_eq!(data.wallet.highest_revealed(Internal), None);
    data.history.common_inputs = Some(Default::default());
    assert_eq!(
        data.reader(&coins()).parse(&p.serialize()).err(),
        Some(Error::Change)
    );
}

#[test]
fn the_cursor_alone_cannot_restore_a_gap_burned_or_retired_index() {
    let data = fixture(&wallet(), Some(12));
    let restore = |h: &AddressHistory| ChangeReservation::restore(&data.wallet, h).err();
    assert_eq!(restore(&record(13)), Some(Error::Change));
    assert_eq!(restore(&AddressHistory::default()), Some(Error::Change));
    let mut history = record(12);
    let script = data.wallet.script_at(Internal, 12).unwrap();
    history.retired.insert(script);
    assert_eq!(restore(&history), Some(Error::Change));
}

#[test]
fn disjoint_live_versions_cannot_restore_change_below_a_later_used_index() {
    let mut data = fixture(&wallet(), Some(12));
    data.wallet.mark_used(Internal, 15).unwrap();
    data.history.common_inputs = Some(Default::default());
    assert_eq!(
        ChangeReservation::restore(&data.wallet, &data.history).err(),
        Some(Error::Change)
    );
}
