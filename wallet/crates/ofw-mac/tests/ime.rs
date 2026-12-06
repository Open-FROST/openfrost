//! These tests verify `NSTextInputClient` state transitions, UTF-16 ranges and IME queries.

use ofw_mac::events::drain_a11y_destroyed;
use ofw_mac::text_input::{
    first_rect_from_snapshot, marked_range_from_snapshot, scalar_offset_to_utf16,
    scalar_range_to_utf16, selected_range_from_snapshot, slice_utf16_range,
    substring_from_snapshot, utf16_offset_to_scalar, ImeState, Utf16Range, NS_NOT_FOUND,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, App, Event, EventCx,
    Handled, Key, LayoutCx, Mods, NodeId, NodeIdMap, PaintCx, Rect, Role, Row, Size, States,
    TextInfo, Theme, Widget,
};

struct SampleField {
    id: NodeId,
    role: Role,
    text: String,
    selection: (usize, usize),
    marked: Option<(usize, usize)>,
    char_bounds: Vec<Rect>,
}

impl Widget for SampleField {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(200.0, 32.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            self.role,
            "Memo",
            builder.bounds(Size::new(200.0, 32.0)),
        );
        node.states = States::FOCUSABLE | States::EDITABLE;
        node.text = Some(TextInfo {
            value: self.text.clone(),
            selection: self.selection,
            caret: self.selection.1,
            marked_range: self.marked,
            attributes: Vec::new(),
            char_bounds: self.char_bounds.clone(),
        });
        Some(builder.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        _id: NodeId,
        _action: A11yAction,
        _value: Option<A11yValue>,
    ) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

fn key_down(key: Key, mods: Mods) -> Event {
    Event::Key {
        key,
        mods,
        down: true,
    }
}

#[test]
fn pinyin_ime_preedit_and_commit_suppress_raw_key_events() {
    let mut ime = ImeState::new();
    assert!(!ime.has_marked_text());
    assert_eq!(ime.marked_range(), Utf16Range::NOT_FOUND);

    ime.begin_key_down();
    assert_eq!(
        ime.set_marked_text("n".into(), Utf16Range::new(1, 0)),
        Event::ImePreedit {
            text: "n".into(),
            caret: 1
        }
    );
    assert!(ime.has_marked_text());
    assert_eq!(ime.marked_range(), Utf16Range::new(0, 1));
    assert!(ime
        .finish_key_down(Some(key_down(Key::Char('n'), Mods::NONE)))
        .is_empty());

    ime.begin_key_down();
    assert_eq!(
        ime.set_marked_text("ni".into(), Utf16Range::new(2, 0)),
        Event::ImePreedit {
            text: "ni".into(),
            caret: 2
        }
    );
    assert!(ime
        .finish_key_down(Some(key_down(Key::Char('i'), Mods::NONE)))
        .is_empty());

    ime.begin_key_down();
    assert_eq!(ime.insert_text("你".into()), None);
    assert_eq!(
        ime.finish_key_down(Some(key_down(Key::Space, Mods::NONE))),
        vec![Event::ImeCommit("你".into())]
    );
    assert!(!ime.has_marked_text());
    assert_eq!(ime.marked_range(), Utf16Range::NOT_FOUND);
}

#[test]
fn ime_cancel_and_async_candidate_click_behave_cleanly() {
    let mut ime = ImeState::new();
    ime.begin_key_down();
    let _ = ime.set_marked_text("ni".into(), Utf16Range::new(2, 0));
    let _ = ime.finish_key_down(None);

    ime.begin_key_down();
    assert_eq!(
        ime.unmark_text(),
        Some(Event::ImePreedit {
            text: String::new(),
            caret: 0
        })
    );
    assert!(ime
        .finish_key_down(Some(key_down(Key::Escape, Mods::NONE)))
        .is_empty());

    ime.begin_key_down();
    let _ = ime.set_marked_text("ni".into(), Utf16Range::new(2, 0));
    let _ = ime.finish_key_down(None);
    assert_eq!(
        ime.insert_text("你".into()),
        Some(Event::ImeCommit("你".into()))
    );
    assert!(!ime.has_marked_text());
    assert_eq!(ime.insert_text("₿".into()), Some(Event::Text("₿".into())));
}

#[test]
fn plain_typing_and_command_keys_emit_expected_events() {
    let mut ime = ImeState::new();
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };

    ime.begin_key_down();
    assert_eq!(ime.insert_text("A".into()), None);
    assert_eq!(
        ime.finish_key_down(Some(key_down(Key::Char('a'), shift))),
        vec![key_down(Key::Char('a'), shift), Event::Text("A".into())]
    );

    ime.begin_key_down();
    ime.do_command();
    assert_eq!(
        ime.finish_key_down(Some(key_down(Key::Tab, Mods::NONE))),
        vec![key_down(Key::Tab, Mods::NONE)]
    );
}

#[test]
fn utf16_conversions_handle_bmp_cjk_and_surrogate_pairs() {
    // "a😀你": 'a' (1 UTF-16), '😀' (2 UTF-16), '你' (1 UTF-16).
    let sample = "a😀你";
    assert_eq!(utf16_offset_to_scalar(sample, 0), 0);
    assert_eq!(utf16_offset_to_scalar(sample, 1), 1);
    assert_eq!(utf16_offset_to_scalar(sample, 2), 1);
    assert_eq!(utf16_offset_to_scalar(sample, 3), 2);
    assert_eq!(utf16_offset_to_scalar(sample, 4), 3);
    assert_eq!(utf16_offset_to_scalar(sample, 99), 3);

    assert_eq!(scalar_offset_to_utf16(sample, 0), 0);
    assert_eq!(scalar_offset_to_utf16(sample, 1), 1);
    assert_eq!(scalar_offset_to_utf16(sample, 2), 3);
    assert_eq!(scalar_offset_to_utf16(sample, 3), 4);
    assert_eq!(scalar_range_to_utf16(sample, (1, 3)), Utf16Range::new(1, 3));

    assert_eq!(
        slice_utf16_range(sample, Utf16Range::new(1, 3)),
        Some(("😀你".into(), Utf16Range::new(1, 3)))
    );
    // Asking for the middle of a surrogate pair snaps to the character boundary cleanly.
    assert_eq!(
        slice_utf16_range(sample, Utf16Range::new(2, 2)),
        Some(("😀你".into(), Utf16Range::new(1, 3)))
    );
    assert_eq!(
        slice_utf16_range(sample, Utf16Range::new(NS_NOT_FOUND, 1)),
        None
    );
}

#[test]
fn snapshot_queries_read_plain_fields_and_hide_secure_fields() {
    let field_id = NodeId::next();
    let field = SampleField {
        id: field_id,
        role: Role::TextField,
        text: "a😀你".into(),
        selection: (1, 2),
        marked: Some((2, 3)),
        char_bounds: vec![
            Rect::new(10.0, 20.0, 8.0, 16.0),
            Rect::new(18.0, 20.0, 14.0, 16.0),
            Rect::new(32.0, 20.0, 14.0, 16.0),
        ],
    };
    let mut app = App::new(Box::new(field), Theme::light());
    app.resize(Size::new(300.0, 120.0), 1.0);
    assert!(app.set_focus(Some(field_id)).0);
    let snap = app.a11y_snapshot();

    let mut ime = ImeState::new();
    assert_eq!(
        selected_range_from_snapshot(&snap, &ime),
        Utf16Range::new(1, 2)
    );
    assert_eq!(
        marked_range_from_snapshot(&snap, &ime),
        Utf16Range::NOT_FOUND
    );
    ime.begin_key_down();
    let _ = ime.set_marked_text("你".into(), Utf16Range::new(1, 0));
    let _ = ime.finish_key_down(None);
    assert_eq!(
        marked_range_from_snapshot(&snap, &ime),
        Utf16Range::new(3, 1)
    );
    assert_eq!(
        substring_from_snapshot(&snap, Utf16Range::new(3, 1)),
        Some(("你".into(), Utf16Range::new(3, 1)))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, Utf16Range::new(3, 1)),
        Rect::new(32.0, 20.0, 14.0, 16.0)
    );

    // A secure text field strips `text` in `ofw-ui`, so IME never reads password bytes.
    let sec_id = NodeId::next();
    let sec = SampleField {
        id: sec_id,
        role: Role::SecureTextField,
        text: "secret".into(),
        selection: (0, 6),
        marked: None,
        char_bounds: Vec::new(),
    };
    let mut sec_app = App::new(Box::new(sec), Theme::light());
    sec_app.resize(Size::new(300.0, 120.0), 1.0);
    assert!(sec_app.set_focus(Some(sec_id)).0);
    let sec_snap = sec_app.a11y_snapshot();
    assert_eq!(
        substring_from_snapshot(&sec_snap, Utf16Range::new(0, 6)),
        None
    );
    assert_eq!(
        first_rect_from_snapshot(&sec_snap, Utf16Range::new(0, 0)),
        Rect::new(0.0, 0.0, 200.0, 32.0)
    );
}

#[test]
fn frame_drain_clears_pending_a11y_events_and_releases_destroyed_ids() {
    let mut ids = NodeIdMap::new();
    let key = A11yKey::widget("panel");
    let panel_id = ids.id_for_key(key.clone());
    let root = Row::new().with_id(panel_id).with_a11y(Role::Group, "Panel");
    let mut app = App::with_id_map(Box::new(root), Theme::light(), ids);
    let _ = app.set_root(Box::new(Row::new()));
    assert_eq!(drain_a11y_destroyed(&mut app), 1);
    assert!(app.a11y_snapshot().events.is_empty());
    assert_eq!(app.id_for_key(key), panel_id);
}
