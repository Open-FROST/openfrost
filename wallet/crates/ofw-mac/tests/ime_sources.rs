#![forbid(unsafe_code)]

use ofw_mac::text_input::{first_rect_from_snapshot, Utf16Range};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, LayoutCx, NodeId,
    PaintCx, Size, TextField, Theme, Widget,
};

struct Wrapper(NodeId, TextField);

impl Widget for Wrapper {
    fn id(&self) -> NodeId {
        self.0
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.1.layout(cx, max)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, event: &Event) -> Handled {
        cx.dispatch_child(ofw_ui::Rect::ZERO, &mut self.1, event)
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.1.id()]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.1)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.1]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.1]
    }
}

#[test]
fn the_field_publishing_a_wrapped_stop_provides_the_document_and_preview() {
    const RAW: &str = "A\u{E0100}B";
    let field = TextField::new().with_value(RAW).with_validator(|s| {
        if s.ends_with("BC") {
            Err("Refused.")
        } else {
            Ok(())
        }
    });
    let id = field.id();
    let mut app = App::new(Box::new(Wrapper(NodeId::next(), field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    assert_eq!(app.ime_text().unwrap().info().value, RAW);
    assert!(app.refuse_ime_edit("C", None, false).is_some());
    assert_eq!(app.ime_text().unwrap().info().value, RAW);
}

#[test]
fn hidden_line_breaks_do_not_split_a_single_line_field() {
    for text in ["A\nB", "A\rB"] {
        let field = TextField::new().with_value(text);
        let id = field.id();
        let mut app = App::new(Box::new(field), Theme::light());
        assert!(app.set_focus(Some(id)).0);
        let doc = app.ime_text().unwrap();
        let whole = Utf16Range::new(0, 3);
        let (bounds, actual) = first_rect_from_snapshot(&doc, whole);
        assert_eq!(actual, whole);
        assert_eq!(bounds.right(), doc.info().char_bounds[2].right());
    }
}

#[test]
fn a_wrapper_can_forward_edits_and_disable_a_composing_field() {
    let field = TextField::new();
    let id = field.id();
    let mut app = App::new(Box::new(Wrapper(NodeId::next(), field)), Theme::light());
    assert!(app.set_focus(Some(id)).0);
    app.handle(Event::Text("A".into()));
    assert_eq!(app.ime_text().unwrap().info().value, "A");
    app.handle(Event::ImePreedit {
        text: "B".into(),
        caret: 1,
    });
    assert_eq!(app.ime_text().unwrap().info().value, "AB");
    let _ = app.update_root(|root, _| {
        let wrapper = (root as &mut dyn std::any::Any)
            .downcast_mut::<Wrapper>()
            .unwrap();
        wrapper.1 = std::mem::take(&mut wrapper.1).disabled(true);
    });
    app.cancel_composition(id);
    let snap = app.a11y_snapshot();
    let text = snap.node(id).unwrap().text.as_ref().unwrap();
    assert_eq!(text.marked_range, None);
    assert_eq!(text.value, "A");
}
