//! These tests verify that `PaintCx` unwinds leaked `Canvas` clips on caught `paint` and
//! `paint_child` panics and stops a child from popping an ancestor's clip.

use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use ofw_raster::Color;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, LayoutCx, NodeId,
    PaintCx, Point, Rect, Size, Theme, Widget,
};

const VIEW: Size = Size::new(100.0, 100.0);
const FILL: Color = Color::hex(0x10_2F3B);
const FILL_U32: u32 = 0xFF10_2F3B;

macro_rules! stub_widget {
    () => {
        fn layout(&mut self, _: &mut LayoutCx, max: Size) -> Size {
            max
        }
        fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
            Handled::No
        }
        fn build_a11y(&self, _: &mut A11yBuilder) -> Option<NodeId> {
            None
        }
        fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
            A11yResult::Unsupported
        }
    };
}

enum BadKind {
    ClipPanic(Rc<Cell<bool>>),
    ExtraPop,
}

struct BadLeaf(NodeId, BadKind);

impl Widget for BadLeaf {
    stub_widget!();
    fn id(&self) -> NodeId {
        self.0
    }
    fn paint(&self, cx: &mut PaintCx) {
        match &self.1 {
            BadKind::ClipPanic(boom) => {
                cx.push_clip(Rect::new(0.0, 0.0, 4.0, 4.0));
                assert!(!boom.get(), "paint panic with active clip");
                cx.fill_rect(Rect::from_origin_size(Point::ZERO, VIEW), FILL);
                cx.pop_clip();
            }
            BadKind::ExtraPop => {
                cx.pop_clip();
                cx.pop_clip();
                cx.fill_rect(Rect::from_origin_size(Point::ZERO, VIEW), FILL);
            }
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct SolidBox(NodeId);

impl Widget for SolidBox {
    stub_widget!();
    fn id(&self) -> NodeId {
        self.0
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.fill_rect(Rect::from_origin_size(Point::ZERO, VIEW), FILL);
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}

struct ClipParent {
    id: NodeId,
    clip: Rect,
    paint_after: bool,
    child: BadLeaf,
}

impl Widget for ClipParent {
    stub_widget!();
    fn id(&self) -> NodeId {
        self.id
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.push_clip(self.clip);
        let rect = Rect::from_origin_size(Point::ZERO, VIEW);
        let _ = catch_unwind(AssertUnwindSafe(|| cx.paint_child(rect, &self.child)));
        if self.paint_after {
            cx.fill_rect(rect, FILL);
        }
        cx.pop_clip();
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.child]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.child]
    }
}

#[test]
fn caught_root_paint_panic_unwinds_canvas_clips_across_frames() {
    let boom = Rc::new(Cell::new(true));
    let root = BadLeaf(NodeId::next(), BadKind::ClipPanic(boom));
    let mut app = App::new(Box::new(root), Theme::light());
    app.resize(VIEW, 1.0);
    let caught = catch_unwind(AssertUnwindSafe(|| {
        let _ = app.render();
    }));
    assert!(caught.is_err());
    app.republish();
    let _ = app.set_root(Box::new(SolidBox(NodeId::next())));
    let canvas = app.render();
    assert_eq!(canvas.pixel(50, 50), FILL_U32);
}

#[test]
fn caught_child_paint_panic_unwinds_only_child_clips_and_keeps_parent_clip() {
    let parent = ClipParent {
        id: NodeId::next(),
        clip: Rect::new(0.0, 0.0, 60.0, 60.0),
        paint_after: true,
        child: BadLeaf(NodeId::next(), BadKind::ClipPanic(Rc::new(Cell::new(true)))),
    };
    let mut app = App::new(Box::new(parent), Theme::light());
    app.resize(VIEW, 1.0);
    let canvas = app.render();
    assert_eq!(canvas.pixel(40, 40), FILL_U32);
    assert_ne!(canvas.pixel(80, 80), FILL_U32);
}

#[test]
fn child_extra_pop_clip_cannot_pop_parent_clip_or_panic() {
    let parent = ClipParent {
        id: NodeId::next(),
        clip: Rect::new(0.0, 0.0, 40.0, 40.0),
        paint_after: false,
        child: BadLeaf(NodeId::next(), BadKind::ExtraPop),
    };
    let mut app = App::new(Box::new(parent), Theme::light());
    app.resize(VIEW, 1.0);
    let canvas = app.render();
    assert_eq!(canvas.pixel(20, 20), FILL_U32);
    assert_ne!(canvas.pixel(80, 80), FILL_U32);
}
