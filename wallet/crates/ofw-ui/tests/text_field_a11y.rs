use ofw_ui::{
    A11yAction, A11yEvent, A11yKey, A11yResult, A11yValue, App, Event, NodeId, NodeIdMap, Role,
    Size, States, TextField, Theme,
};

fn field_app(field: TextField, id: NodeId, ids: NodeIdMap) -> App {
    let mut app = App::with_id_map(Box::new(field), Theme::light(), ids);
    app.resize(Size::new(260.0, 60.0), 1.0);
    let _ = app.set_focus(Some(id));
    let _ = app.take_a11y_events();
    app
}

fn field_ref(app: &App) -> &TextField {
    (app.root() as &dyn std::any::Any)
        .downcast_ref::<TextField>()
        .expect("root is TextField")
}

fn assert_preedit_node(app: &App, id: NodeId) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("preedit snapshot validates");
    let text = snap.node(id).unwrap().text.as_ref().unwrap();
    assert_eq!(text.value, "hi にほ");
    assert_eq!(text.marked_range, Some((3, 5)));
    assert_eq!(text.caret, 5);
    assert!(text
        .attributes
        .iter()
        .any(|r| r.start == 3 && r.end == 5 && r.underline));
    assert_eq!(text.char_bounds.len(), 5);
}

#[test]
fn ime_preedit_commit_and_cancel_publish_marked_range_and_events() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("ime"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Recipient")
        .with_value("hi ");
    let mut app = field_app(field, id, ids);

    app.handle(Event::ImePreedit {
        text: "にほ".into(),
        caret: 2,
    });
    assert_preedit_node(&app, id);

    let _ = app.take_a11y_events();
    app.handle(Event::ImeCommit("日本".into()));
    assert_eq!(field_ref(&app).value(), "hi 日本");
    let events = app.take_a11y_events();
    assert!(events.iter().any(|e| matches!(
        e,
        A11yEvent::CompositionCommitted { id: n, text } if *n == id && text == "日本"
    )));
}

#[test]
fn ime_empty_preedit_cancels_without_composition_committed() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("ime-cancel"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Memo")
        .with_value("ok");
    let mut app = field_app(field, id, ids);

    app.handle(Event::ImePreedit {
        text: "abc".into(),
        caret: 3,
    });
    let _ = app.take_a11y_events();
    app.handle(Event::ImePreedit {
        text: String::new(),
        caret: 0,
    });
    assert_eq!(field_ref(&app).value(), "ok");
    let snap = app.a11y_snapshot();
    snap.validate().expect("cancelled snapshot validates");
    assert_eq!(
        snap.node(id).unwrap().text.as_ref().unwrap().marked_range,
        None
    );
    let events = app.take_a11y_events();
    assert!(!events
        .iter()
        .any(|e| matches!(e, A11yEvent::CompositionCommitted { .. })));
}

fn run_handled(app: &mut App, id: NodeId, action: A11yAction, val: Option<A11yValue>) {
    assert_eq!(app.perform_a11y(id, action, val).0, A11yResult::Handled);
}

#[test]
fn perform_a11y_text_writes_respect_max_chars() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("a11y-edit"));
    let field = TextField::new().with_id(id).with_name("Label").max_chars(8);
    let mut app = field_app(field, id, ids);

    let set = Some(A11yValue::Text("hello".into()));
    run_handled(&mut app, id, A11yAction::SetText, set);
    assert_eq!(field_ref(&app).value(), "hello");

    let ins = A11yAction::InsertText {
        at: 5,
        text: " world!".into(),
    };
    run_handled(&mut app, id, ins, None);
    assert_eq!(field_ref(&app).value(), "hello wo");

    let rep = A11yAction::ReplaceText {
        range: (0, 5),
        text: "hi".into(),
    };
    run_handled(&mut app, id, rep, None);
    assert_eq!(field_ref(&app).value(), "hi wo");
    app.a11y_snapshot().validate().expect("a11y edits validate");
}

#[test]
fn perform_a11y_delete_caret_and_selection_update_field() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("a11y-del"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Label")
        .with_value("hi wo");
    let mut app = field_app(field, id, ids);

    let del = A11yAction::DeleteText { range: (2, 5) };
    assert_eq!(app.perform_a11y(id, del, None).0, A11yResult::Handled);
    assert_eq!(field_ref(&app).value(), "hi");

    assert_eq!(
        app.perform_a11y(id, A11yAction::SetSelection(0, 2), None).0,
        A11yResult::Handled
    );
    assert_eq!(field_ref(&app).selection(), (0, 2));

    assert_eq!(
        app.perform_a11y(id, A11yAction::SetCaret(1), None).0,
        A11yResult::Handled
    );
    assert_eq!(field_ref(&app).caret(), 1);
    app.a11y_snapshot().validate().expect("a11y nav validates");
}

fn has_pixel_in_box(canvas: &ofw_raster::Canvas, color: u32) -> bool {
    (4..28).any(|y| (8..70).any(|x| canvas.pixel(x, y) == color))
}

#[test]
fn field_paints_selection_glacier_invalid_border_and_disabled_dash() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("sel"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Note")
        .with_value("Bitcoin")
        .invalid(true);
    let mut app = field_app(field, id, ids);
    let _ = app.perform_a11y(id, A11yAction::SetSelection(0, 7), None);
    let canvas = app.render();
    assert_eq!(canvas.pixel(20, 0), 0xFF9A_3B2E);
    assert!(has_pixel_in_box(canvas, 0xFF8D_D4DA));

    let disabled = TextField::new()
        .with_name("Locked")
        .with_value("abc")
        .disabled(true);
    let mut d_app = App::new(Box::new(disabled), Theme::light());
    d_app.resize(Size::new(220.0, 40.0), 1.0);
    let d_canvas = d_app.render();
    let row: Vec<u32> = (4..40).map(|x| d_canvas.pixel(x, 0)).collect();
    assert!(row.contains(&0xFF10_2F3B) && row.contains(&0xFFFF_FFFF));
}

#[test]
fn read_only_invalid_required_and_disabled_states_publish_cleanly() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("ro"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Address")
        .with_value("bc1qabc")
        .read_only(true)
        .required(true)
        .invalid(true);
    let mut app = field_app(field, id, ids);

    let snap = app.a11y_snapshot();
    snap.validate().expect("read-only snapshot validates");
    let node = snap.node(id).unwrap();
    assert_eq!(node.role, Role::TextField);
    assert!(node
        .states
        .contains(States::READ_ONLY | States::REQUIRED | States::INVALID));
    assert!(!node.states.contains(States::EDITABLE));

    // Read-only blocks SetText but allows SetSelection.
    let (r, _) = app.perform_a11y(id, A11yAction::SetText, Some(A11yValue::Text("x".into())));
    assert_eq!(r, A11yResult::Rejected);
    let (r, _) = app.perform_a11y(id, A11yAction::SetSelection(0, 4), None);
    assert_eq!(r, A11yResult::Handled);
    assert_eq!(field_ref(&app).selection(), (0, 4));
}

#[test]
fn ime_replace_updates_scalar_range() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("replace"));
    let field = TextField::new()
        .with_id(id)
        .with_name("Amount")
        .with_value("₿10.5");
    let mut app = field_app(field, id, ids);

    app.handle(Event::ImeReplace {
        range: (1, 3),
        text: "25".into(),
    });
    assert_eq!(field_ref(&app).value(), "₿25.5");
    assert_eq!(field_ref(&app).caret(), 3);
    app.a11y_snapshot()
        .validate()
        .expect("ime replace validates");
}

#[test]
fn a_painted_trailing_accent_stays_in_the_visible_range() {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("accent"));
    let field = TextField::new().with_id(id).with_value("e\u{301}");
    let app = field_app(field, id, ids);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let node = snap.node(id).unwrap();
    let text = node.text.as_ref().unwrap();
    let clip = node.clip.unwrap_or(node.bounds);
    let last = text
        .char_bounds
        .iter()
        .rposition(|rect| rect.intersect(clip).is_some());
    assert_eq!(last, Some(1));
    assert_eq!(text.range_bounds((1, 2)), text.range_bounds((0, 1)));
    assert_eq!(text.caret, 2);
    assert_eq!(text.range_bounds((1, 1)), text.range_bounds((2, 2)));
}

#[test]
fn a_border_hides_the_base_and_accent_without_shrinking_the_field() {
    const WIDTH: f32 = 85.0;
    const INSET: f32 = 2.0;
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("border"));
    let field = TextField::new()
        .with_id(id)
        .with_value("eeeeeeeeeee\u{301}");
    let mut app = field_app(field, id, ids);
    run_handled(&mut app, id, A11yAction::SetCaret(0), None);
    let full = app.a11y_snapshot();
    let before = full.node(id).unwrap().text.as_ref().unwrap();
    app.resize(Size::new(WIDTH, 60.0), 1.0);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    let node = snap.node(id).unwrap();
    let bounds = node.bounds;
    let clip = bounds.intersect(node.clip.unwrap_or(bounds)).unwrap();
    assert_eq!(clip.w, WIDTH);
    let text = node.text.as_ref().unwrap();
    assert_eq!(text.range_bounds((0, 0)), before.range_bounds((0, 0)));
    let last = text
        .char_bounds
        .iter()
        .rposition(|r| r.intersect(clip).is_some());
    assert_eq!(last, Some(9));
    assert_eq!(text.char_bounds[9].right(), WIDTH - INSET);
    assert!(text.char_bounds[10..].iter().all(|r| r.is_empty()));
}
