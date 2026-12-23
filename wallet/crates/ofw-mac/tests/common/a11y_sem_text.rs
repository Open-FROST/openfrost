//! Mock widgets and ObjC helpers for testing AX capabilities, modal ancestors and text geometry.

use std::cell::RefCell;
use std::ffi::{c_char, CStr};
use std::mem::transmute;
use std::rc::Rc;

use super::a11y_objc::{sel, Id, Range2, Sel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Rect, Role, Size, States, TextInfo, Widget,
};

#[link(name = "objc")]
extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_msgSend();
}

pub fn ns_str(text: &str) -> Id {
    // SAFETY: `NSString` responds to `alloc`, `initWithBytes:length:encoding:` and `autorelease`.
    unsafe {
        let cls = objc_getClass(c"NSString".as_ptr());
        let alloc_fn: extern "C" fn(Id, Sel) -> Id = transmute(objc_msgSend as *const ());
        let init_fn: extern "C" fn(Id, Sel, *const u8, usize, usize) -> Id =
            transmute(objc_msgSend as *const ());
        let alloc = alloc_fn(cls, sel(c"alloc"));
        let raw = init_fn(
            alloc,
            sel(c"initWithBytes:length:encoding:"),
            text.as_ptr(),
            text.len(),
            4,
        );
        alloc_fn(raw, sel(c"autorelease"))
    }
}

pub fn msg_set_id(obj: Id, name: &CStr, arg: Id) {
    // SAFETY: Caller passes a valid ObjC object accepting `void (id, SEL, id)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, Id) = transmute(objc_msgSend as *const ());
        f(obj, sel(name), arg);
    }
}

pub fn msg_range_1_i(obj: Id, name: &CStr, idx: isize) -> Range2 {
    // SAFETY: Caller passes a valid ObjC object accepting `NSRange (id, SEL, NSInteger)`.
    unsafe {
        let f: extern "C" fn(Id, Sel, isize) -> Range2 = transmute(objc_msgSend as *const ());
        f(obj, sel(name), idx)
    }
}

pub struct CapabilityWidget {
    pub radio_id: NodeId,
    pub row_id: NodeId,
    pub log: Rc<RefCell<Vec<(NodeId, A11yAction)>>>,
}

impl Widget for CapabilityWidget {
    fn id(&self) -> NodeId {
        self.radio_id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(200.0, 80.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut radio = A11yNode::new(
            self.radio_id,
            Role::RadioButton,
            "Signet",
            b.bounds(Size::new(100.0, 28.0)),
        );
        radio.states = States::SELECTED;
        radio.actions.select = true;
        let row_id = self.row_id;
        Some(b.with_node(radio, |b| {
            let mut row =
                A11yNode::new(row_id, Role::Row, "Tx 1", b.bounds(Size::new(100.0, 28.0)));
            row.actions.press = true;
            row.actions.toggle = true;
            b.add_leaf(row);
        }))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, _: Option<A11yValue>) -> A11yResult {
        self.log.borrow_mut().push((id, a));
        A11yResult::Handled
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct ClippedTextWidget {
    pub id: NodeId,
    pub text: String,
    pub char_bounds: Vec<Rect>,
    pub clip: Option<Rect>,
}

impl Widget for ClippedTextWidget {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(200.0, 30.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::TextField,
            "T",
            b.bounds(Size::new(200.0, 30.0)),
        );
        node.clip = self.clip;
        node.text = Some(TextInfo {
            value: self.text.clone(),
            selection: (0, 0),
            caret: 0,
            marked_range: None,
            attributes: Vec::new(),
            char_bounds: self.char_bounds.clone(),
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub struct ModalAncestorText {
    pub anc_id: NodeId,
    pub modal_id: NodeId,
}

impl Widget for ModalAncestorText {
    fn id(&self) -> NodeId {
        self.anc_id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(240.0, 80.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut anc = A11yNode::new(
            self.anc_id,
            Role::TextField,
            "Anc",
            b.bounds(Size::new(240.0, 80.0)),
        );
        anc.states = States::EDITABLE;
        anc.actions.set_text = true;
        anc.text = Some(TextInfo {
            value: "outer".into(),
            selection: (0, 0),
            caret: 0,
            marked_range: None,
            attributes: Vec::new(),
            char_bounds: Vec::new(),
        });
        let modal_id = self.modal_id;
        Some(b.with_node(anc, |b| {
            let mut m = A11yNode::new(
                modal_id,
                Role::Dialog,
                "Confirm",
                b.bounds(Size::new(200.0, 60.0)),
            );
            m.states = States::MODAL;
            b.add_leaf(m);
        }))
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

pub fn ns_f64(value: f64) -> Id {
    // SAFETY: `NSNumber` responds to `numberWithDouble:` and returns an autoreleased number.
    unsafe {
        let cls = objc_getClass(c"NSNumber".as_ptr());
        let f: extern "C" fn(Id, Sel, f64) -> Id = transmute(objc_msgSend as *const ());
        f(cls, sel(c"numberWithDouble:"), value)
    }
}

pub struct RangeSlider {
    pub id: NodeId,
    pub log: Rc<RefCell<Vec<A11yValue>>>,
}

impl Widget for RangeSlider {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
        Size::new(100.0, 20.0)
    }
    fn paint(&self, _: &mut PaintCx) {}
    fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
        Handled::No
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(
            self.id,
            Role::Slider,
            "Fee",
            b.bounds(Size::new(100.0, 20.0)),
        );
        node.actions.set_value = true;
        node.value = Some(A11yValue::Range {
            value: Some(50.0),
            min: 0.0,
            max: 100.0,
            step: 1.0,
            text: Default::default(),
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        match (id == self.id && a == A11yAction::SetValue, v) {
            (true, Some(value)) => {
                self.log.borrow_mut().push(value);
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
