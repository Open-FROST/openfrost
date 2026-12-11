//! Pointer, drawing, clip and menu test widget used by integration tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, Cursor, Event, EventCx,
    Handled, LayoutCx, MenuEntry, MenuSpec, MouseButton, NodeId, PaintCx, Point, Rect, Role, Size,
    TextStyle, Widget,
};

pub struct PointerProbe {
    id: NodeId,
    pref: Size,
    size: Size,
    points: Rc<RefCell<Vec<Point>>>,
    exposed: bool,
    capture_key: Option<A11yKey>,
}

impl PointerProbe {
    pub fn new(id: NodeId, pref: Size, points: Rc<RefCell<Vec<Point>>>) -> PointerProbe {
        PointerProbe {
            id,
            pref,
            size: Size::ZERO,
            points,
            exposed: true,
            capture_key: None,
        }
    }

    /// `capturing_by` makes the probe capture the pointer under the id its key maps to now,
    /// rather than under its own id.
    pub fn capturing_by(mut self, key: A11yKey) -> PointerProbe {
        self.capture_key = Some(key);
        self
    }

    /// `hidden` builds a probe that paints and takes input but adds no accessibility node, like a
    /// drag handle.
    pub fn hidden(id: NodeId, pref: Size, points: Rc<RefCell<Vec<Point>>>) -> PointerProbe {
        PointerProbe {
            exposed: false,
            ..PointerProbe::new(id, pref, points)
        }
    }
}

impl Widget for PointerProbe {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let measured = cx.measure_line("Send", TextStyle::Body);
        self.size = Size::new(
            self.pref.w.max(measured.w).min(max.w),
            self.pref.h.min(max.h),
        );
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rounded_rect(
            Rect::new(0.0, 0.0, self.size.w, self.size.h),
            4.0,
            cx.theme().surface_alt,
        );
        cx.stroke_rect(
            Rect::new(0.0, 0.0, self.size.w, self.size.h),
            1.0,
            cx.theme().ink,
        );
        cx.push_clip(Rect::new(2.0, 2.0, self.size.w - 4.0, self.size.h - 4.0));
        cx.draw_text(
            "Send",
            Point::new(4.0, 4.0),
            TextStyle::Strong,
            cx.theme().ink,
        );
        cx.pop_clip();
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        match *ev {
            Event::MouseDown {
                at,
                button: MouseButton::Left,
                ..
            } => {
                self.points.borrow_mut().push(at);
                let target = match &self.capture_key {
                    Some(key) => cx.id_for_key(key.clone()),
                    None => self.id,
                };
                cx.capture_pointer(self, target);
                cx.set_cursor(self, Cursor::Pointer);
                cx.set_clipboard(self, "copied".into());
                Handled::Yes
            }
            Event::MouseDown {
                at,
                button: MouseButton::Right,
                ..
            } => {
                let spec = MenuSpec {
                    items: vec![MenuEntry::Separator],
                };
                cx.show_menu(self, spec, at);
                Handled::Yes
            }
            Event::MouseMove { at, .. } | Event::MouseUp { at, .. } => {
                self.points.borrow_mut().push(at);
                Handled::Yes
            }
            _ => Handled::No,
        }
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        if !self.exposed {
            return None;
        }
        Some(builder.add_leaf(A11yNode::new(
            self.id,
            Role::Button,
            "Probe",
            builder.bounds(self.size),
        )))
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
