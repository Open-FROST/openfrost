use super::*;
use ofw_app::send::{Draft, Payee, Problem};

fn private(draft: &mut Draft) {
    let mut wallet = fixtures::normal();
    assert!(matches!(
        draft.review(&mut wallet.issuance, &wallet.coins, &[]),
        Err(Problem::PrivateKeyRefused)
    ));
}

#[test]
fn keys_take_priority_over_length_in_either_argument() {
    const OVERSIZED: usize = 70_000;
    let big = "a".repeat(OVERSIZED);
    for p in [Payee::new(WIF, &big), Payee::new(&big, WIF)] {
        let mut draft = Draft::default();
        draft.payees[0] = p;
        private(&mut draft);
    }
}

#[test]
fn review_checks_an_amount_changed_after_construction() {
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(DEST, "5000");
    draft.payees[0].amount = WIF.replace('5', "%35");
    private(&mut draft);
    draft.payees.insert(0, Payee::new("invalid", "0"));
    private(&mut draft);
}

#[test]
fn review_checks_rate_before_other_errors() {
    let mut draft = Draft::default();
    draft.rate = WIF.into();
    private(&mut draft);
    draft.payees[0] = Payee::new(DEST, "5000");
    private(&mut draft);
}

#[test]
fn fresh_refuses_before_link_conflicts_or_issuance() {
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let mut draft = Draft::default();
    let uri = format!("bitcoin:{DEST}?amount=0.001");
    let mut bad_amount = Payee::new(&uri, "");
    bad_amount.amount = WIF.replace('5', "%35");
    let mut bad_address = Payee::default();
    bad_address.address = WIF.into();
    for payee in [Payee::new(WIF, ""), bad_address, bad_amount] {
        draft.payees[0] = payee;
        assert!(matches!(
            draft.fresh(0, &mut w.issuance, &w.coins),
            Err(Problem::PrivateKeyRefused)
        ));
        assert_eq!(w.issuance, before);
    }
}

#[test]
fn fresh_rejects_oversized_payee_inputs_including_constructor_errors() {
    const OVERSIZED: usize = 70_000;
    let big = "a".repeat(OVERSIZED);
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(&big, "");
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Address(0))
    ));
    draft.payees[0] = Payee::new(DEST, "5000");
    draft.payees[0].amount = big;
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Amount(0))
    ));
    assert_eq!(w.issuance, before);
}

#[test]
fn fresh_checks_all_inputs_before_format_and_amount_errors() {
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(DEST, "bad");
    draft.rate = WIF.into();
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::PrivateKeyRefused)
    ));
    draft.rate = "1".into();
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Amount(0))
    ));
    draft.payees[0] = Payee::new("bad", "5000");
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Address(0))
    ));
    assert_eq!(before, w.issuance);
}

#[test]
fn fresh_checks_the_rate_before_reserving() {
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let own = w.issuance.open_requests().next().unwrap().address;
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(own, "5000");
    draft.rate = "0".into();
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Select(ofw_select::Error::InvalidFeeRate))
    ));
    assert_eq!(w.issuance, before);
}

#[test]
fn fresh_allows_only_the_target_ownership_conflict() {
    let mut w = fixtures::normal();
    let before = w.issuance.clone();
    let own = w.issuance.open_requests().next().unwrap().address;
    let mut draft = Draft::default();
    draft.payees[0] = Payee::new(own, "5000");
    draft.payees.push(Payee::new("bad", "5000"));
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Address(1))
    ));
    draft.payees[1] = Payee::new(own, "5000");
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Own(1))
    ));
    draft.payees[1] = Payee::new(DEST, "max");
    assert!(matches!(
        draft.fresh(0, &mut w.issuance, &w.coins),
        Err(Problem::Amount(1))
    ));
    assert_eq!(w.issuance, before);
    draft.payees[1] = Payee::new(DEST, "5000");
    assert!(draft.fresh(0, &mut w.issuance, &w.coins).is_ok());
}
