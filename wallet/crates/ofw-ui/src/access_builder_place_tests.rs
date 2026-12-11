//! Unit tests for child slot identity in [`super::Kid`].

use super::Kid;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::event::{Event, Handled};
use crate::geometry::Size;
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

struct Inner(NodeId);

#[repr(C)]
struct Wrapper {
    inner: Inner,
}

macro_rules! stub_widget {
    ($ty:ty, $id:expr) => {
        impl Widget for $ty {
            fn id(&self) -> NodeId {
                $id(self)
            }
            fn layout(&mut self, _: &mut LayoutCx, _: Size) -> Size {
                Size::ZERO
            }
            fn paint(&self, _: &mut PaintCx) {}
            fn event(&mut self, _: &mut EventCx, _: &Event) -> Handled {
                Handled::No
            }
            fn build_a11y(&self, _: &mut A11yBuilder) -> Option<NodeId> {
                None
            }
            fn perform_a11y(
                &mut self,
                _: NodeId,
                _: A11yAction,
                _: Option<A11yValue>,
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
    };
}

stub_widget!(Inner, |w: &Inner| w.0);
stub_widget!(Wrapper, |w: &Wrapper| w.inner.0);

#[test]
fn kid_distinguishes_offset_zero_wrapper_from_its_field() {
    let wrapper = Wrapper {
        inner: Inner(NodeId::next()),
    };
    assert!(
        Kid::of(&wrapper) != Kid::of(&wrapper.inner),
        "wrapper and its offset-zero field matched the same Kid"
    );
}
