#![forbid(unsafe_code)]

//! A wrapper may declare the stop of a secure field it places. A wrapper with no node of its own is
//! then secure and takes no keys, so the focus order drops that stop. The dialog around it offers
//! its heading instead, so it still opens with a focus stop.

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yResult, A11yValue, App, Button, Dialog, Event, EventCx,
    Handled, LayoutCx, NodeId, NodeIdMap, PaintCx, SecureTextField, Size, States, Theme, Widget,
};

/// `Wrap` places a secure field and declares the field's stop, with no node of its own.
struct Wrap {
    id: NodeId,
    field: SecureTextField,
}

impl Widget for Wrap {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.field.layout(cx, max)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focus_stops(&self) -> Vec<NodeId> {
        vec![self.field.id()]
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.field)
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.field]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.field]
    }
}

fn id(ids: &mut NodeIdMap, k: &str) -> NodeId {
    ids.id_for_key(A11yKey::widget(k))
}

#[test]
fn dialog_heading_takes_focus_when_a_nodeless_wrapper_declares_its_secure_field() {
    let mut ids = NodeIdMap::new();
    let (wrap, field, heading) = (
        id(&mut ids, "wrap"),
        id(&mut ids, "pw"),
        id(&mut ids, "head"),
    );
    let content = Wrap {
        id: wrap,
        field: SecureTextField::new(32).with_id(field),
    };
    let mut dlg = Dialog::new(Button::new("BG"), content)
        .heading_id(heading)
        .title("Unlock");
    let _ = dlg.open_from(None);
    let mut app = App::with_id_map(Box::new(dlg), Theme::light(), ids);
    app.resize(Size::new(400.0, 260.0), 1.0);
    assert!(!app.is_locked());
    let node = app.a11y_snapshot().node(heading).cloned().unwrap();
    let focusable = node.states.contains(States::FOCUSABLE);
    assert!(focusable, "the heading stayed out of the focus order");
    assert_eq!(
        app.focus(),
        Some(heading),
        "the dialog opened with no focus"
    );
}
