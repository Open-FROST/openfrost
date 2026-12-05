mod common;

use common::ValidatingField;
use ofw_ui::{
    A11yAction, A11yEvent, A11yKey, A11yResult, A11yValue, App, Column, NodeIdMap, Size, States,
    Theme,
};

#[test]
fn rejected_action_still_publishes_the_widget_state_it_changed() {
    let mut ids = NodeIdMap::new();
    let field = ids.id_for_key(A11yKey::widget("address"));
    let root = Column::new().push(ValidatingField::new(field));
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    app.resize(Size::new(200.0, 100.0), 1.0);
    let _ = app.take_a11y_events();
    let before = app.a11y_snapshot().revision;

    let bad = Some(A11yValue::Text("bc1q bad".into()));
    let (result, _) = app.perform_a11y(field, A11yAction::SetText, bad);
    assert_eq!(result, A11yResult::Rejected);
    let snap = app.a11y_snapshot();
    assert!(
        snap.revision > before,
        "the invalid state is a semantic change"
    );
    assert!(snap.node(field).unwrap().states.contains(States::INVALID));
    assert!(snap.events.contains(&A11yEvent::StateChanged(field)));
    assert!(snap.events.iter().any(
        |ev| matches!(ev, A11yEvent::Announcement(a) if a.text == "The address isn't valid.")
    ));
    snap.validate().expect("published snapshot stays valid");
}
