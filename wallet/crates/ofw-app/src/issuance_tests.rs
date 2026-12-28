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

use crate::send::{Draft, Payee, Problem};
fn payment() -> Draft {
    let mut d = Draft::default();
    d.payees[0] = Payee::new(
        "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c",
        "30000",
    );
    d
}

#[test]
fn prior_payments_block_open_reserved_and_future_owned_destinations() {
    let mut w = crate::fixtures::normal();
    let mut draft = payment();
    let (id, address) = w.issuance.reserve(Chain::Receive).unwrap();
    let request = w.issuance.open("Rent").unwrap().clone();
    let change = draft
        .review(&mut w.issuance, &w.coins, &[])
        .unwrap()
        .change()
        .unwrap();
    let mut incoming = Issuance::default();
    for addr in [address, request.address, change] {
        incoming
            .record_payee(&format!("bitcoin:{}?label=A", addr.to_uppercase()))
            .unwrap();
    }
    let future = w.issuance.highest_issued(Chain::Receive).unwrap() + 1;
    let next = fixture_text(Chain::Receive, future as usize).unwrap();
    incoming.record_payee(next).unwrap();
    incoming.retain_history(&w.issuance);
    assert!(incoming.held(Chain::Receive, id).is_none());
    assert!(incoming.reopen(request.request_id.unwrap()).is_none());
    assert_ne!(incoming.open("New").unwrap().address, next);
    assert_ne!(
        draft.review(&mut incoming, &w.coins, &[]).unwrap().change(),
        Some(change)
    );
}
#[test]
fn prior_future_change_and_paid_held_receive_are_never_offered() {
    let mut w = crate::fixtures::normal();
    let mut d = payment();
    let next = d
        .review(&mut w.issuance.clone(), &w.coins, &[])
        .unwrap()
        .change()
        .unwrap();
    w.issuance.record_payee(next).unwrap();
    let mut other = payment();
    assert_ne!(
        other
            .review(&mut w.issuance, &w.coins, &[])
            .unwrap()
            .change(),
        Some(next)
    );
    d.fresh(0, &mut w.issuance, &w.coins).unwrap();
    w.issuance.record_payee(&d.payees[0].address).unwrap();
    assert!(matches!(
        d.review(&mut w.issuance, &w.coins, &[]),
        Err(Problem::Own(0))
    ));
}
#[test]
fn an_observed_output_is_not_a_conflicting_owner() {
    let mut w = crate::fixtures::normal();
    for chain in [Chain::Receive, Chain::Change] {
        let mut local = Issuance::default();
        let (owner, _) = local.reserve(chain).unwrap();
        let mut incoming = Issuance::default();
        incoming.seed(chain, &w.coins.remove(0)).unwrap();
        let observed = incoming.get(chain, 0).unwrap().clone();
        incoming.retain_history(&local);
        let row = incoming.get(chain, 0).unwrap();
        assert_eq!(row.state, AddressState::Used);
        assert_eq!(row.label, observed.label);
        assert_eq!(row.owner, Some(owner));
        local.retain_history(&incoming);
        assert_eq!(local.get(chain, 0).unwrap().outpoint, observed.outpoint);
    }
}
#[test]
fn a_genuine_conflict_stays_retired_but_the_draft_can_continue() {
    let mut w = crate::fixtures::normal();
    let mut old = w.issuance.clone();
    let mut d = payment();
    let a = d.review(&mut old, &w.coins, &[]).unwrap().change();
    let b = payment()
        .review(&mut w.issuance, &w.coins, &[])
        .unwrap()
        .change();
    assert_eq!(a, b);
    w.issuance.retain_history(&old);
    let last = w.issuance.change.last().unwrap();
    assert_eq!(last.state, AddressState::Disputed);
    assert_ne!(
        d.review(&mut w.issuance, &w.coins, &[]).unwrap().change(),
        a
    );
}
#[test]
fn a_disputed_spent_row_never_gets_an_input_note() {
    let mut w = crate::fixtures::normal();
    let plan = payment().review(&mut w.issuance, &w.coins, &[]).unwrap();
    let mut model = plan.diagram().clone();
    let row = &mut w.issuance.receive[0];
    row.state = AddressState::Disputed;
    row.label = None;
    model.inputs[0].outpoint = row.outpoint.clone().unwrap();
    model.inputs[0].label = Some("Injected".into());
    w.issuance.record_demo(&model, "demo");
    assert!(w.issuance.receive[0].label.is_none());
}
