use super::*;
use crate::common::a11y_objc::{msg_id_range, msg_isize, read_str, Range2};
use ofw_ui::{
    sanitize_live_arg, A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, CustomAction,
    EventCx, Handled, LayoutCx, PaintCx, Rect, Size, States, Widget,
};

const LITERAL: &str = "[U+202E RLO]";
const MIXED: &str = "A\u{202e}B [U+202E RLO] \u{200b}";
const WORDS: &str = "A right-to-left override B [U+202E RLO] zero width space";

struct Leaf(A11yNode);

impl Widget for Leaf {
    fn id(&self) -> NodeId {
        self.0.id
    }
    fn layout(&mut self, _: &mut LayoutCx, max: Size) -> Size {
        max
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        Some(b.add_leaf(self.0.clone()))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![]
    }
}

fn node(role: Role) -> A11yNode {
    A11yNode::new(
        NodeId::next(),
        role,
        MIXED,
        Rect::new(0.0, 0.0, 100.0, 40.0),
    )
}

fn host(n: A11yNode) -> HeadlessA11y {
    HeadlessA11y::new(App::new(Box::new(Leaf(n)), Theme::light()))
}

pub(super) fn custom_names() {
    let mut n = node(Role::Button);
    n.description = Some(MIXED.into());
    n.value = Some(A11yValue::int(1, MIXED));
    let id = n.id;
    let host = host(n);
    for selector in [
        c"accessibilityLabel",
        c"accessibilityTitle",
        c"accessibilityHelp",
        c"accessibilityValue",
        c"accessibilityValueDescription",
    ] {
        assert_eq!(msg_str(host.element(id), selector).as_deref(), Some(WORDS));
    }
}

pub(super) fn custom_actions() {
    let mut n = node(Role::Button);
    n.actions.custom.push(CustomAction {
        id: "show".into(),
        name: sanitize_live_arg(RAW),
    });
    n.actions.custom.push(CustomAction {
        id: "other".into(),
        name: MIXED.into(),
    });
    let id = n.id;
    let host = host(n);
    let actions = read_array(msg_id(host.element(id), c"accessibilityCustomActions"));
    assert_eq!(actions.len(), 2);
    assert_eq!(msg_str(actions[0], c"name").as_deref(), Some(SPEECH));
    assert_eq!(msg_str(actions[1], c"name").as_deref(), Some(WORDS));
}

pub(super) fn literal_values() {
    for role in Role::ALL {
        let mut n = node(role);
        n.value = Some(A11yValue::Text(LITERAL.into()));
        if matches!(role, Role::TextField | Role::SearchField | Role::ComboBox) {
            n.states.insert(States::EDITABLE);
            n.actions.set_text = true;
        }
        let id = n.id;
        let host = host(n);
        let elem = host.element(id);
        if role == Role::Window && elem.is_null() {
            continue;
        }
        let expected =
            (!matches!(role, Role::SecureTextField | Role::ColumnHeader)).then_some(LITERAL);
        assert_eq!(
            msg_str(elem, c"accessibilityValue").as_deref(),
            expected,
            "{role:?}"
        );
    }
}

fn check_input_range(snapshot: &ofw_ui::A11ySnapshot) {
    use ofw_mac::text_input::{substring_from_snapshot, Utf16Range};
    let range = Utf16Range::new(0, 10);
    let (text, actual) = substring_from_snapshot(snapshot, range).unwrap();
    assert_eq!(text, "😀◊[LF]◊◊!");
    assert_eq!(actual, range);
}

pub(super) fn marked_value() {
    let id = NodeId::next();
    let (mut mock, _) = crate::common::a11y_text_mock::TextMock::plain(
        id,
        "😀\u{202e}[LF]\u{200b}\u{110bd}!",
        false,
    );
    mock.info.marked_range = Some((1, 7));
    mock.info.selection = (1, 7);
    let mut app = App::new(Box::new(mock), Theme::light());
    let _ = app.set_focus(Some(id));
    check_input_range(&app.a11y_snapshot());
    let host = HeadlessA11y::new(app);
    let elem = host.element(id);
    assert_eq!(
        msg_str(elem, c"accessibilityValue").as_deref(),
        Some("😀◊[LF]◊◊!")
    );
    assert_eq!(msg_isize(elem, c"accessibilityNumberOfCharacters"), 10);
    assert_eq!(
        msg_str(elem, c"accessibilitySelectedText").as_deref(),
        Some("◊[LF]◊")
    );
    let range = Range2 {
        location: 8,
        length: 2,
    };
    let slice = msg_id_range(elem, c"accessibilityStringForRange:", range);
    assert_eq!(read_str(slice).as_deref(), Some("◊!"));
}

pub(super) fn spoken_diff() {
    check_diff(Role::Text, c"accessibilityValue", A11yValue::Text);
    check_diff(Role::Slider, c"accessibilityValueDescription", |text| {
        A11yValue::int(1, text)
    });
}

fn check_diff(role: Role, selector: &std::ffi::CStr, value: fn(ofw_ui::A11yText) -> A11yValue) {
    let mut n = node(role);
    n.value = Some(value(sanitize_live_arg("\n")));
    let id = n.id;
    let mut h = host(n);
    let _ = h.take_posted_notifications();
    for (next, changed) in [("line feed", false), ("[LF]", true)] {
        h.with_app(|app| {
            let _ = app.update_root(|root, _| {
                let leaf = (root as &mut dyn std::any::Any)
                    .downcast_mut::<Leaf>()
                    .unwrap();
                leaf.0.value = Some(value(next.into()));
            });
        });
        h.sync();
        assert_eq!(msg_str(h.element(id), selector).as_deref(), Some(next));
        assert_eq!(
            h.take_posted_notifications().contains(&"AXValueChanged"),
            changed
        );
    }
}
