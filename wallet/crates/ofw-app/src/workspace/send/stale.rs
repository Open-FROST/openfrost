use super::*;

#[test]
fn stale_remove_cannot_delete_the_last_recipient_or_an_absent_one() {
    let mut flow = Flow::default();
    flow.remove_recipient(flow.draft.payees[0].id);
    assert_eq!(flow.draft.payees.len(), 1);
    flow.add_recipient();
    flow.remove_recipient(ItemId::default());
    assert_eq!(flow.draft.payees.len(), 2);
}
#[test]
fn stale_field_does_not_edit_another_row() {
    let mut flow = Flow::default();
    let mut field = flow.field(Field::Address(4), "Old", |_| "Stale");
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

#[test]
fn missing_widget_does_not_block_future_commands() {
    let mut app = crate::wallet(crate::fixtures::normal());
    let _ = app.update_root(|root, _| {
        let w = child::<Workspace>(root).unwrap();
        w.flow.fields.insert(Field::Address(0), NodeId::next());
        w.flow.fields.insert(Field::Amount(0), NodeId::next());
        w.flow.pending.set(Some(Act::Review));
        w.send_command();
        assert!(w.flow.fields.is_empty());
        assert!(!w.flow.asked);
        w.flow.pending.set(Some(Act::Add));
        w.send_command();
        assert_eq!(w.flow.draft.payees.len(), 2);
    });
}

#[test]
fn draining_a_second_time_cannot_repeat_a_press() {
    let mut app = crate::wallet(crate::fixtures::normal());
    let _ = app.update_root(|root, _| {
        let w = child::<Workspace>(root).unwrap();
        w.flow.pending.set(Some(Act::Add));
        w.send_command();
        w.send_command();
        assert!(w.flow.pending.get().is_none());
        assert_eq!(w.flow.draft.payees.len(), 2);
    });
}

#[test]
fn reading_unchanged_payment_fields_keeps_both_draft_buffers() {
    let mut flow = Flow::default();
    let link = format!("bitcoin:{EXAMPLE}?amount=0.0003&message=Lunch");
    flow.draft.payees[0] = Payee::new(&link, EXAMPLE_SATS);
    let mut root = Column::new()
        .push(flow.field(Field::Address(0), "Address", |d| &d.payees[0].address))
        .push(flow.field(Field::Amount(0), "Amount", |d| &d.payees[0].amount));
    assert!(flow.read(&mut root).is_ok());
    let buffers = |flow: &Flow| {
        let p = &flow.draft.payees[0];
        (p.address.as_ptr(), p.amount.as_ptr())
    };
    let before = buffers(&flow);
    assert!(flow.read(&mut root).is_ok());
    assert_eq!(buffers(&flow), before);
}
