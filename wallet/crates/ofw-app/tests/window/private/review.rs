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
