//! This module places widgets in an [`A11yBuilder`] build. The toolkit builds each widget's nodes
//! once, in the widget's own scope, and then places every child that the widget left out.

use super::A11yBuilder;
use crate::access_id::NodeId;
use crate::geometry::Point;
use crate::widget::Widget;

/// `Frame` records what a build knows of one widget while that widget builds: where each of its
/// children lives, which of them it placed, and the first node it published.
pub(super) struct Frame {
    /// These are the addresses of the widget's children, in the order `children` lists them.
    kids: Vec<usize>,
    placed: Vec<bool>,
    top: Option<NodeId>,
}

impl A11yBuilder<'_> {
    /// `build_child` places `child`: the toolkit builds the child's nodes under the node that is
    /// open here, in the child's own scope. `child` must be one of the children that the widget
    /// built now lists in [`Widget::children`], and the widget places each child at most once.
    /// Placing any other widget, or one child twice, locks the window, as
    /// [`crate::App::is_locked`] describes.
    ///
    /// After a widget's [`Widget::build_a11y`] returns, the toolkit places each child the widget
    /// didn't place, in order. It builds them under the widget's first node, or under the node
    /// open around the widget when the widget published none. A container that calls a child's
    /// `build_a11y` itself therefore builds that child twice, and the duplicate ids lock the
    /// window.
    ///
    /// The builder returns to the current widget, origin, parent and clip when the child's build
    /// returns or unwinds. A container that catches a child's panic around this call therefore
    /// still publishes its own later nodes, in their own place. A container may catch a child's
    /// panic only around this call. `with_origin`, `with_clip` and `with_node` put back their state
    /// only when `f` returns. A panic caught around one of them therefore leaves that state behind.
    /// A panic caught inside their `f`, around this call, leaves nothing behind.
    pub fn build_child(&mut self, child: &dyn Widget) -> Option<NodeId> {
        if !self.claim(address(child)) {
            // No record could name the nodes of a widget placed twice or from outside the tree.
            self.ambiguous = true;
            return None;
        }
        self.place(child)
    }

    /// `build_root` builds the whole tree from `root`.
    pub(crate) fn build_root(&mut self, root: &dyn Widget) {
        let _ = self.place(root);
    }

    /// `note_top` records `id` as the first node of the widget built now, unless it has one.
    pub(super) fn note_top(&mut self, id: NodeId) {
        if let Some(frame) = self.frames.last_mut() {
            frame.top.get_or_insert(id);
        }
    }

    /// `claim` marks the first child of the widget built now that lives at `addr` and isn't
    /// placed yet. It reports whether it found one.
    fn claim(&mut self, addr: usize) -> bool {
        let Some(frame) = self.frames.last_mut() else {
            return false;
        };
        let mut open = frame.kids.iter().zip(&frame.placed);
        let slot = open.position(|(&kid, &placed)| kid == addr && !placed);
        slot.map(|slot| frame.placed[slot] = true).is_some()
    }

    /// `place` builds `widget` in its own scope and then places the children it left out.
    fn place(&mut self, widget: &dyn Widget) -> Option<NodeId> {
        let kids = widget.children();
        let mut scope = ChildScope::enter(self, widget.id(), &kids);
        let top = widget.build_a11y(scope.builder);
        scope.place_rest(&kids);
        top
    }
}

/// `address` gives the address of `widget`, which tells a child apart from its siblings.
fn address(widget: &dyn Widget) -> usize {
    std::ptr::from_ref(widget).cast::<()>().addr()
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
    fn enter(builder: &'b mut A11yBuilder<'a>, id: NodeId, kids: &[&dyn Widget]) -> Self {
        builder.frames.push(Frame {
            kids: kids.iter().map(|&kid| address(kid)).collect(),
            placed: vec![false; kids.len()],
            top: None,
        });
        let parent = std::mem::replace(&mut builder.widget, id);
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
    /// the widget when it published none.
    fn place_rest(&mut self, kids: &[&dyn Widget]) {
        self.restore();
        let builder = &mut *self.builder;
        let Some(frame) = builder.frames.last() else {
            return;
        };
        let left: Vec<usize> = (0..kids.len())
            .filter(|&slot| !frame.placed[slot])
            .collect();
        builder.parent_stack.extend(frame.top);
        for slot in left {
            let _ = builder.place(kids[slot]);
        }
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
