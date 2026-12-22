use super::*;

#[test]
fn stale_remove_cannot_delete_the_last_recipient_or_an_absent_one() {
    let mut flow = Flow::default();
    flow.remove_recipient(0);
    assert_eq!(flow.draft.payees.len(), 1);
    flow.add_recipient();
    flow.remove_recipient(9);
    assert_eq!(flow.draft.payees.len(), 2);
}
#[test]
fn stale_field_does_not_edit_another_row() {
    let mut flow = Flow::default();
    let mut field = flow.field(Field::Address(4), "Old", "Stale".into());
    assert!(flow.read(&mut field).is_err());
    assert!(flow.draft.payees.first().unwrap().address.is_empty());
}
#[test]
fn broadcast_refuses_changed_funding_and_announces_the_reason() {
    let mut app = crate::wallet(crate::fixtures::normal());
    let _ = app.update_root(|root, _| {
        let w = child::<Workspace>(root).unwrap();
        let coins = w.current_coins();
        let f = &mut w.flow;
        f.draft.payees = vec![Payee::new(EXAMPLE, EXAMPLE_SATS)];
        f.draft.label = "Lunch".into();
        f.plan = Some(f.draft.review(&mut w.receive.book, &coins, &[]).unwrap());
        f.stage = Stage::Ready;
        f.signed.insert(1);
        f.pending.set(Some(Act::Broadcast));
        w.coins = Records::new(Vec::new());
        w.send_command();
        assert_eq!(
            w.receive.announcement.as_ref().unwrap().text,
            "Payment changed. Review it again."
        );
        assert!(w.flow.stage == Stage::Compose && w.flow.plan.is_none() && !w.flow.posted);
    });
}
