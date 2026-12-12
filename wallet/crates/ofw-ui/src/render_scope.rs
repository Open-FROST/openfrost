//! This module tracks paint scopes and unwinds leaked clips and origins for [`PaintCx`].

use super::PaintCx;
use crate::access::{NodeId, NodeIdMap};
use crate::access_builder::Kid;
use crate::access_record::Records;
use crate::geometry::Point;
use crate::pointer_capture::PointerCapture;
use crate::widget::Widget;

/// `PaintFocus` tells a paint which node holds focus, which widget holds pointer capture and which
/// widget its keys go to.
#[derive(Clone, Copy)]
pub(crate) struct PaintFocus<'a> {
    /// This id is the live id of the focused node.
    pub(crate) focused: Option<NodeId>,
    /// This capture is the live pointer capture, if any.
    pub(crate) capture: Option<PointerCapture>,
    pub(crate) id_map: &'a NodeIdMap,
    /// These are the records of the published build.
    pub(crate) records: &'a Records,
}

/// `Painting` is a widget a paint is inside: its record in the published build, and its children
/// as `children()` lists them, so a child it paints is found by its slot.
pub(super) struct Painting {
    pub(super) record: Option<usize>,
    pub(super) kids: Vec<Kid>,
}

impl Painting {
    pub(super) fn of(record: Option<usize>, widget: &dyn Widget) -> Painting {
        let kids = widget.children().into_iter().map(Kid::of).collect();
        Painting { record, kids }
    }
}

impl Drop for PaintCx<'_> {
    fn drop(&mut self) {
        self.unwind_clips(0);
    }
}

pub(super) struct PaintScope<'b, 'a> {
    pub(super) cx: &'b mut PaintCx<'a>,
    saved_origin: Point,
    saved_clips: usize,
    saved_floor: usize,
    pushed: bool,
}

impl<'b, 'a> PaintScope<'b, 'a> {
    pub(super) fn enter(cx: &'b mut PaintCx<'a>, entry: Option<Painting>, offset: Point) -> Self {
        let saved_origin = cx.origin;
        cx.origin = cx.origin.offset(offset.x, offset.y);
        let (saved_clips, saved_floor) = (cx.clip_depth, cx.clip_floor);
        cx.clip_floor = cx.clip_depth;
        let pushed = entry.is_some();
        if let Some(entry) = entry {
            cx.painting.push(entry);
        }
        PaintScope {
            cx,
            saved_origin,
            saved_clips,
            saved_floor,
            pushed,
        }
    }
}

impl Drop for PaintScope<'_, '_> {
    fn drop(&mut self) {
        self.cx.unwind_clips(self.saved_clips);
        self.cx.clip_floor = self.saved_floor;
        if self.pushed {
            let _ = self.cx.painting.pop();
        }
        self.cx.origin = self.saved_origin;
    }
}
