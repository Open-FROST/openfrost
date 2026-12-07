//! These tests verify `NSTextInputClient` state transitions, UTF-16 ranges and IME queries.

use ofw_mac::text_input::{
    first_rect_from_snapshot, marked_range_from_snapshot, scalar_offset_to_utf16,
    scalar_range_to_utf16, selected_range_from_snapshot, slice_utf16_range,
    substring_from_snapshot, utf16_offset_to_scalar, ImeState, Utf16Range, NS_NOT_FOUND,
};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, App, Event, EventCx, Handled, Key,
    LayoutCx, Mods, NodeId, PaintCx, Rect, Role, Row, Size, States, TextInfo, Theme, Widget,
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
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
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

fn empty_snap() -> ofw_ui::A11ySnapshot {
    App::new(Box::new(Row::new()), Theme::light()).a11y_snapshot()
}

fn sample_snapshot(
    role: Role,
    text: &str,
    selection: (usize, usize),
    marked: Option<(usize, usize)>,
    char_bounds: Vec<Rect>,
) -> ofw_ui::A11ySnapshot {
    let id = NodeId::next();
    let field = SampleField {
        id,
        role,
        text: text.into(),
        selection,
        marked,
        char_bounds,
    };
    let mut app = App::new(Box::new(field), Theme::light());
    app.resize(Size::new(300.0, 120.0), 1.0);
    assert!(app.set_focus(Some(id)).0);
    app.a11y_snapshot()
}

fn assert_preedit_step(
    ime: &mut ImeState,
    snap: &ofw_ui::A11ySnapshot,
    text: &str,
    caret: usize,
    raw_char: char,
) {
    ime.begin_key_down(snap.focus);
    assert_eq!(
        ime.set_marked_text(
            snap,
            text.into(),
            Utf16Range::new(caret, 0),
            Utf16Range::NOT_FOUND
        ),
        vec![Event::ImePreedit {
            text: text.into(),
            caret
        }]
    );
    assert!(ime.has_marked_text());
    assert!(ime
        .finish_key_down(Some(key_down(Key::Char(raw_char), Mods::NONE)))
        .is_empty());
}

#[test]
fn pinyin_ime_preedit_and_commit_suppress_raw_key_events() {
    let snap = empty_snap();
    let mut ime = ImeState::new();
    assert!(!ime.has_marked_text());
    assert_preedit_step(&mut ime, &snap, "n", 1, 'n');
    assert_preedit_step(&mut ime, &snap, "ni", 2, 'i');

    ime.begin_key_down(snap.focus);
    let mut commit = ime.insert_text(&snap, "你".into(), Utf16Range::NOT_FOUND);
    commit.extend(ime.finish_key_down(Some(key_down(Key::Space, Mods::NONE))));
    assert_eq!(commit, vec![Event::ImeCommit("你".into())]);
    assert!(!ime.has_marked_text());
}

#[test]
fn ime_unmark_commits_marked_text() {
    let snap = empty_snap();
    let mut ime = ImeState::new();
    ime.begin_key_down(snap.focus);
    let _ = ime.set_marked_text(
        &snap,
        "ni".into(),
        Utf16Range::new(2, 0),
        Utf16Range::NOT_FOUND,
    );
    let _ = ime.finish_key_down(None);

    ime.begin_key_down(snap.focus);
    let mut unmarked = ime.unmark_text(&snap);
    unmarked.extend(ime.finish_key_down(Some(key_down(Key::Escape, Mods::NONE))));
    assert_eq!(unmarked, vec![Event::ImeCommit("ni".into())]);
    assert!(!ime.has_marked_text());
}

#[test]
fn async_candidate_commit_and_emoji_insert_emit_cleanly() {
    let snap = empty_snap();
    let mut ime = ImeState::new();
    ime.begin_key_down(snap.focus);
    let _ = ime.set_marked_text(
        &snap,
        "ni".into(),
        Utf16Range::new(2, 0),
        Utf16Range::NOT_FOUND,
    );
    let _ = ime.finish_key_down(None);
    assert_eq!(
        ime.insert_text(&snap, "你".into(), Utf16Range::NOT_FOUND),
        vec![Event::ImeCommit("你".into())]
    );
    assert!(!ime.has_marked_text());
    assert_eq!(
        ime.insert_text(&snap, "₿".into(), Utf16Range::NOT_FOUND),
        vec![Event::Text("₿".into())]
    );
}

#[test]
fn plain_typing_and_command_keys_emit_expected_events() {
    let snap = empty_snap();
    let mut ime = ImeState::new();
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };

    ime.begin_key_down(snap.focus);
    assert!(ime
        .insert_text(&snap, "A".into(), Utf16Range::NOT_FOUND)
        .is_empty());
    assert_eq!(
        ime.finish_key_down(Some(key_down(Key::Char('a'), shift))),
        vec![key_down(Key::Char('a'), shift), Event::Text("A".into())]
    );

    ime.begin_key_down(snap.focus);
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
    for (u16_idx, scalar_idx) in [(0, 0), (1, 1), (2, 1), (3, 2), (4, 3), (99, 3)] {
        assert_eq!(utf16_offset_to_scalar(sample, u16_idx), scalar_idx);
    }
    for (scalar_idx, u16_idx) in [(0, 0), (1, 1), (2, 3), (3, 4)] {
        assert_eq!(scalar_offset_to_utf16(sample, scalar_idx), u16_idx);
    }
    let tail = Utf16Range::new(1, 3);
    assert_eq!(scalar_range_to_utf16(sample, (1, 3)), tail);
    assert_eq!(slice_utf16_range(sample, tail), Some(("😀你".into(), tail)));
    // Asking for the middle of a surrogate pair snaps to the character boundary cleanly.
    assert_eq!(
        slice_utf16_range(sample, Utf16Range::new(2, 2)),
        Some(("😀你".into(), tail))
    );
    assert_eq!(
        slice_utf16_range(sample, Utf16Range::new(NS_NOT_FOUND, 1)),
        None
    );
}

#[test]
fn snapshot_queries_read_plain_fields() {
    let bounds = vec![
        Rect::new(10.0, 20.0, 8.0, 16.0),
        Rect::new(18.0, 20.0, 14.0, 16.0),
        Rect::new(32.0, 20.0, 14.0, 16.0),
    ];
    let snap = sample_snapshot(Role::TextField, "a😀你", (1, 2), Some((2, 3)), bounds);
    let mut ime = ImeState::new();
    let none = Utf16Range::NOT_FOUND;
    assert_eq!(selected_range_from_snapshot(&snap), Utf16Range::new(1, 2));
    assert_eq!(marked_range_from_snapshot(&snap, &ime), none);
    let _ = ime.set_marked_text(&snap, "你".into(), Utf16Range::new(1, 0), none);
    let target = Utf16Range::new(3, 1);
    assert_eq!(marked_range_from_snapshot(&snap, &ime), target);
    assert_eq!(
        substring_from_snapshot(&snap, target),
        Some(("你".into(), target))
    );
    assert_eq!(
        first_rect_from_snapshot(&snap, target),
        (Rect::new(32.0, 20.0, 14.0, 16.0), target)
    );
}

#[test]
fn snapshot_queries_hide_secure_fields() {
    // A secure text field strips `text` in `ofw-ui`, so IME never reads password bytes.
    let sec_snap = sample_snapshot(Role::SecureTextField, "secret", (0, 6), None, Vec::new());
    assert_eq!(
        substring_from_snapshot(&sec_snap, Utf16Range::new(0, 6)),
        None
    );
    assert_eq!(
        first_rect_from_snapshot(&sec_snap, Utf16Range::new(0, 0)),
        (Rect::new(0.0, 0.0, 200.0, 32.0), Utf16Range::NOT_FOUND)
    );
}
