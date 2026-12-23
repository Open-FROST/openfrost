use super::*;

#[cfg(test)]
thread_local! {
    pub(super) static CHECKS: Cell<usize> = const { Cell::new(0) };
}

#[test]
#[ignore = "Pending Send validation"]
fn only_a_committed_edit_rechecks_funding_on_the_event_path() {
    use ofw_ui::{A11yAction, A11yResult, Mods};
    let mut app = crate::wallet(crate::fixtures::normal());
    let _ = app.update_root(|root, _| {
        let w = child::<Workspace>(root).unwrap();
        w.requested.set(Page::Send);
        w.flow.draft.payees[0] = Payee::new(EXAMPLE, "40000000");
    });
    let tree = app.a11y_snapshot();
    let named = |name: &str| tree.nodes.iter().find(|n| n.name == name).unwrap();
    let review = named("Review").id;
    let result = app.perform_a11y(review, A11yAction::Press, None).0;
    assert_eq!(result, A11yResult::Handled);
    let amount = named("Amount 1 in sats");
    assert!(app.set_focus(Some(amount.id)).0);
    CHECKS.set(0);
    app.handle(Event::MouseMove {
        at: amount.bounds.origin(),
        mods: Mods::NONE,
    });
    assert_eq!(CHECKS.get(), 0);
    app.handle(Event::Text("1".into()));
    assert!(CHECKS.get() > 0);
}
