#![forbid(unsafe_code)]
use ofw_app::{
    fixtures,
    send::{Draft, Payee, Problem},
    AddressState, Chain, Issuance,
};

const DEST: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
fn payment() -> Draft {
    let mut d = Draft::default();
    d.payees[0] = Payee::new(DEST, "30000");
    d
}

#[test]
fn change_is_reserved_once_and_never_recycled_by_a_new_draft() {
    let mut w = fixtures::normal();
    let mut first = payment();
    let a = first.review(&mut w.issuance, &w.coins, &[]).unwrap();
    let again = first.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert_eq!(a.change(), again.change());
    let index = w.issuance.highest_issued(Chain::Change).unwrap();
    let row = w.issuance.get(Chain::Change, index).unwrap();
    assert_eq!(row.state, AddressState::Reserved);
    assert_eq!(Some(row.address), a.change());
    assert!(row.request_id.is_none());
    drop(first);
    let mut next = payment();
    let b = next.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert_ne!(a.change(), b.change());
    assert_eq!(w.issuance.highest_issued(Chain::Change), Some(index + 1));
}

#[test]
fn only_the_unsigned_draft_that_reserved_a_fresh_receive_can_pay_it() {
    let mut w = fixtures::normal();
    let mut d = payment();
    for a in w.issuance.clone().addresses() {
        d.payees[0] = Payee::new(&a.address.to_uppercase(), "5000");
        assert!(matches!(
            d.review(&mut w.issuance, &w.coins, &[]),
            Err(Problem::Own(0))
        ));
    }
    d.fresh(0, &mut w.issuance, &w.coins).unwrap();
    let fresh = d.payees[0].address.clone();
    assert!(d.review(&mut w.issuance, &w.coins, &[]).is_ok());
    let mut other = payment();
    other.payees[0] = Payee::new(&fresh, "9000");
    assert!(matches!(
        other.review(&mut w.issuance, &w.coins, &[]),
        Err(Problem::Own(0))
    ));
    let index = w.issuance.highest_issued(Chain::Receive).unwrap();
    assert!(w.issuance.mark_paid(index));
    assert!(matches!(
        d.review(&mut w.issuance, &w.coins, &[]),
        Err(Problem::Own(0))
    ));
}

#[test]
fn open_drafts_duplicate_outputs_and_past_payments_warn_without_blocking() {
    let mut w = fixtures::normal();
    let mut d = payment();
    assert!(!d.review(&mut w.issuance, &w.coins, &[]).unwrap().reuse());
    let other = payment();
    assert!(d
        .review(&mut w.issuance, &w.coins, &[other])
        .unwrap()
        .reuse());
    d.payees.push(Payee::new(&DEST.to_uppercase(), "2700"));
    assert!(d.review(&mut w.issuance, &w.coins, &[]).unwrap().reuse());
    d.payees.pop();
    w.issuance.record_payee(DEST).unwrap();
    assert!(d.review(&mut w.issuance, &w.coins, &[]).unwrap().reuse());
}

#[test]
fn strict_uris_bind_amount_network_and_script_and_never_supply_a_private_label() {
    let w = fixtures::normal();
    let mut book = Issuance::default();
    let mut d = payment();
    let uri = format!("bitcoin:{DEST}?amount=0.0001&label=Remote");
    d.payees[0] = Payee::new(&uri, "");
    let p = d.review(&mut book, &w.coins, &[]).unwrap();
    assert_eq!(p.selection().sent, 10000);
    assert_eq!(p.selection().outputs[0].script, ofw_select::Script::P2TR);
    assert!(p.labelled(" ").is_err());
    let tx = p.labelled("Rent").unwrap();
    assert_eq!(tx.outputs[0].label.as_deref(), Some("Rent"));
    assert_eq!(tx.outputs[1].label.as_deref(), Some("Change: Rent"));
    assert!(tx.outputs[1].is_inferred_change);
    assert!(!format!("{p:?} {d:?}").contains(DEST));
    d.payees[0] = Payee::new(&uri, "2000");
    assert!(d.review(&mut book, &w.coins, &[]).is_err());
    for bad in [
        format!("bitcoin:{DEST}?req-test=1"),
        "1BoatSLRHtKNngkdXEeobR76b53LETtpyT".into(),
    ] {
        d.payees[0] = Payee::new(&bad, "10000");
        assert!(d.review(&mut book, &w.coins, &[]).is_err());
    }
}

#[test]
fn max_uses_the_selector_and_manual_frozen_inputs_are_refused() {
    let mut w = fixtures::normal();
    let mut d = payment();
    d.payees[0].amount = "max".into();
    let before = w.issuance.highest_issued(Chain::Change);
    let plan = d.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert!(plan.change().is_none());
    assert_eq!(before, w.issuance.highest_issued(Chain::Change));
    assert_eq!(plan.selection().method, ofw_select::Method::SendMax);
    assert!(plan.selection().coins.iter().all(|c| !c.frozen));
    let frozen = w.coins.iter().find(|c| c.frozen).unwrap();
    d.picks = Some([frozen.outpoint.clone()].into());
    d.payees[0].amount = "5000".into();
    assert!(matches!(
        d.review(&mut w.issuance, &w.coins, &[]),
        Err(Problem::Select(ofw_select::Error::Frozen(_)))
    ));
}

#[test]
fn fee_and_dust_refusals_do_not_burn_an_index() {
    let mut w = fixtures::normal();
    let mut d = payment();
    let before = w.issuance.clone();
    d.payees[0].amount = "1".into();
    assert!(matches!(
        d.review(&mut w.issuance, &w.coins, &[]),
        Err(Problem::Select(ofw_select::Error::Dust { .. }))
    ));
    d.rate = "0".into();
    assert!(d.review(&mut w.issuance, &w.coins, &[]).is_err());
    assert_eq!(w.issuance, before);
}

#[test]
fn fresh_replacing_a_retired_payee_checks_link_amount_before_issuing() {
    let mut w = fixtures::normal();
    let old = w.issuance.open_requests().next().unwrap().address;
    let uri = format!("bitcoin:{old}?amount=0.0001");
    let before = w.issuance.highest_issued(Chain::Receive);
    for amount in ["2000", "max"] {
        let mut d = payment();
        d.payees[0] = Payee::new(&uri, amount);
        assert!(matches!(
            d.fresh(0, &mut w.issuance, &w.coins),
            Err(Problem::Amount(0))
        ));
        assert_eq!(d.payees[0].address, uri);
        assert_eq!(w.issuance.highest_issued(Chain::Receive), before);
    }
}

#[test]
fn fresh_rejects_dust_and_excessive_totals_before_issuance() {
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let mut d = payment();
    d.payees.push(Payee::new(DEST, "1"));
    assert!(matches!(
        d.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Select(ofw_select::Error::Dust { index: 1, .. }))
    ));
    d.payees[1].amount = ofw_select::MAX_MONEY.to_string();
    assert!(matches!(
        d.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Select(ofw_select::Error::AmountOutOfRange))
    ));
    assert_eq!(before, w.issuance);
}

#[test]
fn manual_picks_in_two_hex_cases_select_one_coin() {
    let mut w = fixtures::normal();
    let mut d = payment();
    let key = &w.coins[1].outpoint;
    d.picks = Some([key.clone(), key.to_ascii_uppercase()].into());
    let plan = d.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert_eq!(plan.selection().coins.len(), 1);
    assert_eq!(&plan.diagram().inputs[0].outpoint, key);
}

#[test]
fn fresh_checks_manual_picks_and_live_funds_before_issuing() {
    let mut w = fixtures::normal();
    let frozen = w.coins.iter().find(|c| c.frozen).unwrap();
    let missing = format!("{}:1", "ff".repeat(32));
    let old = w.issuance.open_requests().next().unwrap().address;
    let before = w.issuance.clone();
    for picks in [
        Some(Default::default()),
        Some(["broken".into()].into()),
        Some([missing].into()),
        Some([frozen.outpoint.clone()].into()),
        None,
    ] {
        let mut d = payment();
        let amount = if picks.is_none() { "40000000" } else { "5000" };
        d.payees[0] = Payee::new(old, amount);
        d.picks = picks;
        assert!(d.fresh(0, &mut w.issuance, &w.coins).is_err());
        assert_eq!(w.issuance, before);
        assert_eq!(d.payees[0].address, old);
        assert_eq!(d.payees[0].amount, amount);
    }
}

#[test]
fn fresh_checks_dust_on_the_new_script_and_preserves_the_old_link_on_error() {
    let mut w = fixtures::normal();
    let small = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx";
    let link = format!("bitcoin:{small}?amount=0.000003");
    for (address, amount) in [(small, "300"), (link.as_str(), "")] {
        let mut d = payment();
        d.payees[0] = Payee::new(address, amount);
        assert!(d.review(&mut w.issuance.clone(), &w.coins, &[]).is_ok());
        let before = w.issuance.clone();
        assert!(matches!(
            d.fresh(0, &mut w.issuance, &w.coins),
            Err(Problem::Select(ofw_select::Error::Dust {
                index: 0,
                minimum: 330
            }))
        ));
        assert_eq!(w.issuance, before);
        assert_eq!(d.payees[0].address, address);
        assert_eq!(d.payees[0].amount, amount);
    }
}

#[test]
fn fresh_keeps_the_link_amount_but_only_review_takes_change() {
    let mut w = fixtures::normal();
    let mut d = payment();
    let link = format!("bitcoin:{DEST}?amount=0.0001");
    d.payees[0] = Payee::new(&link, "");
    let before = w.issuance.highest_issued(Chain::Change);
    d.fresh(0, &mut w.issuance, &w.coins).unwrap();
    assert_eq!(w.issuance.highest_issued(Chain::Change), before);
    assert_eq!(d.payees[0].amount, "10000");
    let plan = d.review(&mut w.issuance, &w.coins, &[]).unwrap();
    assert_eq!(plan.selection().sent, 10000);
    assert!(plan.change().is_some());
}
