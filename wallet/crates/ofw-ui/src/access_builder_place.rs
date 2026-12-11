//! This module places widgets in an [`A11yBuilder`] build. The toolkit builds each widget's nodes
//! once, in the widget's own scope, and then places every child that the widget left out. Each
//! placed widget gets a [`WidgetRecord`].

use std::any::{Any, TypeId};

use super::A11yBuilder;
use crate::access_id::NodeId;
use crate::access_record::WidgetRecord;
use crate::access_state::States;
use crate::geometry::Point;
use crate::widget::Widget;

/// `Frame` records what a build knows of one widget while that widget builds: its record, its
/// children, and which of them it placed.
pub(super) struct Frame<'a> {
    record: usize,
    /// These are the widget's children, in the order `children` lists them.
    listed: Vec<&'a dyn Widget>,
    /// These name the same children, at the same places.
    kids: Vec<Kid>,
    placed: Vec<bool>,
}

impl<'a> A11yBuilder<'a> {
    /// `build_child` places `child`: the toolkit builds the child's nodes under the node that is
    /// open here, in the child's own scope. `child` must be one of the children that the widget
    /// built now lists in [`Widget::children`], and the widget places each child at most once.
    /// Placing any other widget, or one child twice, locks the window, as
    /// [`crate::App::is_locked`] describes. `child` picks a slot of that list by its address,
    /// concrete type and id. The toolkit then builds the widget the list holds in that slot. A
    /// wrapper's first field, passed by mistake, has a different concrete type, so it matches no
    /// slot and locks the window.
    ///
    /// After a widget's [`Widget::build_a11y`] returns, the toolkit places each child the widget
    /// didn't place, in order. It builds them under the widget's first node, or under the node
    /// open around the widget when the widget published none. A container that calls a child's
    /// `build_a11y` itself therefore builds that child twice, and the duplicate ids lock the
    /// window. A widget that publishes a modal node places each child itself, because the toolkit
    /// would place a child it left out inside the modal. Leaving one out locks the window.
    ///
    /// The builder returns to the current widget, origin, parent and clip when the child's build
    /// returns or unwinds. A container that catches a child's panic around this call therefore
    /// still publishes its own later nodes, in their own place. A container may catch a child's
    /// panic only around this call. `with_origin`, `with_clip` and `with_node` put back their state
    /// only when `f` returns. A panic caught around one of them therefore leaves that state behind.
    /// A panic caught inside their `f`, around this call, leaves nothing behind.
    pub fn build_child(&mut self, child: &dyn Widget) -> Option<NodeId> {
        let Some((slot, listed)) = self.claim(Kid::of(child)) else {
            // No record could name the nodes of a widget placed twice or from outside the tree.
            self.ambiguous = true;
            return None;
        };
        self.place(listed, Some(slot))
    }

    /// `build_root` builds the whole tree from `root`.
    pub(crate) fn build_root(&mut self, root: &'a dyn Widget) {
        let _ = self.place(root, None);
    }

    /// `current` names the record of the widget built now.
    pub(super) fn current(&self) -> Option<usize> {
        self.frames.last().map(|frame| frame.record)
    }

    /// `claim` marks the first child of the widget built now that `kid` names and isn't placed
    /// yet. It gives that child's slot in `children`, and the child listed there.
    fn claim(&mut self, kid: Kid) -> Option<(usize, &'a dyn Widget)> {
        let frame = self.frames.last_mut()?;
        let mut open = frame.kids.iter().zip(&frame.placed);
        let slot = open.position(|(&listed, &placed)| listed == kid && !placed)?;
        frame.placed[slot] = true;
        Some((slot, frame.listed[slot]))
    }

    /// `place` builds `widget`, the child in `slot` of the widget built now, in its own scope. It
    /// then places the children `widget` left out.
    fn place(&mut self, widget: &'a dyn Widget, slot: Option<usize>) -> Option<NodeId> {
        let mut scope = ChildScope::enter(self, widget, slot);
        let top = widget.build_a11y(scope.builder);
        scope.place_rest();
        top
    }

    /// `enter_record` records `widget`, placed under the open node, in `slot` of the widget built
    /// now. It gives the index of the new record.
    fn enter_record(&mut self, widget: &dyn Widget, kids: usize, slot: Option<usize>) -> usize {
        let parent = self.current().zip(slot);
        let record = WidgetRecord {
            raw: widget.id(),
            parent: None,
            kids: vec![None; kids],
            own: Vec::new(),
            anchor: self.parent_stack.last().copied(),
            stops: widget.focus_stops(),
            completed: false,
        };
        self.records.enter(parent, record)
    }

    /// `publishes_modal` reports whether the widget `record` names published a modal node.
    fn publishes_modal(&self, record: usize) -> bool {
        let own = self
            .records
            .get(record)
            .map_or(&[][..], |r| r.own.as_slice());
        let modal = |&index: &usize| self.nodes[index].states.contains(States::MODAL);
        own.iter().filter_map(|id| self.assigned.get(id)).any(modal)
    }
}

/// `Kid` names a child by its address, its concrete type and its id. Zero-sized siblings share an
/// address, and a wrapper shares an address with its first field even when both share an id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Kid {
    address: usize,
    type_id: TypeId,
    id: NodeId,
}

impl Kid {
    /// `of` names `widget` as a child.
    pub(crate) fn of(widget: &dyn Widget) -> Kid {
        Kid {
            address: std::ptr::from_ref(widget).cast::<()>().addr(),
            type_id: <dyn Any as Any>::type_id(widget as &dyn Any),
            id: widget.id(),
        }
    }
}

/// `ChildScope` makes a widget the one a builder builds now. Dropping it, on return or on unwind,
/// puts back the builder state from before the widget: the current widget, the origin, and the
/// parent and clip stacks. A widget whose build unwinds inside `with_node`, `with_origin` or
/// `with_clip` therefore leaves nothing behind for the nodes built after it.
struct ChildScope<'b, 'a> {
    builder: &'b mut A11yBuilder<'a>,
    parent: NodeId,
    origin: Point,
    parents: usize,
    clips: usize,
}

impl<'b, 'a> ChildScope<'b, 'a> {
    fn enter(
        builder: &'b mut A11yBuilder<'a>,
        widget: &'a dyn Widget,
        slot: Option<usize>,
    ) -> Self {
        let listed = widget.children();
        let record = builder.enter_record(widget, listed.len(), slot);
        builder.frames.push(Frame {
            record,
            kids: listed.iter().map(|&kid| Kid::of(kid)).collect(),
            placed: vec![false; listed.len()],
            listed,
        });
        let parent = std::mem::replace(&mut builder.widget, widget.id());
        let (origin, parents) = (builder.origin, builder.parent_stack.len());
        let clips = builder.clip_stack.len();
        ChildScope {
            builder,
            parent,
            origin,
            parents,
            clips,
        }
    }

    /// `place_rest` places each child the widget left out, in order. It builds them at the
    /// widget's own origin and clip, under the widget's first node, or under the node open around
    /// the widget when it published none. A widget that published a modal node must place each
    /// child itself, so leaving one out locks the window.
    fn place_rest(&mut self) {
        self.restore();
        let builder = &mut *self.builder;
        let Some(frame) = builder.frames.last() else {
            return;
        };
        let record = frame.record;
        let left: Vec<(usize, &'a dyn Widget)> = (frame.listed.iter().enumerate())
            .filter(|&(slot, _)| !frame.placed[slot])
            .map(|(slot, &kid)| (slot, kid))
            .collect();
        // The first node may be the modal, and a background pane placed under it would sit inside.
        builder.ambiguous |= !left.is_empty() && builder.publishes_modal(record);
        let top = builder.records.get(record).and_then(|r| r.own.first());
        builder.parent_stack.extend(top.copied());
        for (slot, kid) in left {
            let _ = builder.place(kid, Some(slot));
        }
        builder.records.complete(record);
    }

    /// `restore` puts back the origin and the parent and clip stacks from before the widget.
    fn restore(&mut self) {
        let builder = &mut *self.builder;
        builder.origin = self.origin;
        builder.parent_stack.truncate(self.parents);
        builder.clip_stack.truncate(self.clips);
    }
}

impl Drop for ChildScope<'_, '_> {
    fn drop(&mut self) {
        self.restore();
        let _ = self.builder.frames.pop();
        self.builder.widget = self.parent;
    }
}

#[cfg(test)]
mod tests {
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
}
