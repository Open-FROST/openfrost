use super::*;

#[test]
fn a_refresh_can_supply_missing_request_metadata() {
    let mut fresh = Issuance::default();
    let row = fresh.open("Reserve").unwrap().clone();
    let mut previous = fresh.clone();
    previous.receive[0].request_id = None;
    previous.receive[0].label = None;
    previous.mark_paid(0);
    fresh.retain_history(&previous);
    let merged = fresh.get(Chain::Receive, 0).unwrap();
    assert_eq!(merged.request_id, row.request_id);
    assert_eq!(merged.label, row.label);
    assert_eq!(merged.state, AddressState::Used);
}
