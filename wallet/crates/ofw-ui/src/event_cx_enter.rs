//! This module enters widgets for an [`EventCx`]. It runs a widget's event with that widget on the
//! emitter chain, and it hands an event from a container to one of the container's children.

use std::sync::OnceLock;

use super::EventCx;
use crate::access::{NodeId, NodeIdMap};
use crate::access_builder::Kid;
use crate::app_a11y::BuildRecord;
use crate::event::{Event, Handled};
use crate::flex_axis::event_point;
use crate::geometry::{Point, Rect};
use crate::pointer_capture::translate_event;
use crate::render::Fonts;
use crate::theme::Theme;
use crate::widget::Widget;

static ACTION_FONTS: OnceLock<Fonts> = OnceLock::new();
static ACTION_BUILD: OnceLock<BuildRecord> = OnceLock::new();

/// `Entry` is what an event context keeps of a widget it entered: the widget's record, its raw id,
/// its caller identity, and its children as `children()` listed them on entry.
pub(crate) struct Entry {
    pub(super) record: usize,
    pub(super) raw: NodeId,
    pub(super) caller: Option<Kid>,
    kids: Vec<Kid>,
}

impl Entry {
    /// `of` enters `widget`, which the record `record` names, to run its event.
    pub(crate) fn of(record: usize, widget: &dyn Widget) -> Entry {
        let kids = widget.children().into_iter().map(Kid::of).collect();
        Entry {
            record,
            raw: widget.id(),
            caller: Some(Kid::of(widget)),
            kids,
        }
    }

    /// `passing` enters the widget `raw`, which the record `record` names, on the way to another
    /// widget. Its event doesn't run, so it hands no event to a child.
    fn passing(record: usize, raw: NodeId) -> Entry {
        Entry {
            record,
            raw,
            caller: None,
            kids: Vec::new(),
        }
    }
}

impl EventCx<'_> {
    /// `wipe_event` marks the active event for volatile wiping when dispatch ends, when `caller`
    /// is the widget entered now.
    pub fn wipe_event(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.wipe_event = true;
        }
    }

    /// `for_a11y_action` builds a standalone context entered on `caller` so an accessibility
    /// action can run the same callback as keyboard or pointer input.
    pub(crate) fn for_a11y_action<'a>(
        caller: &dyn Widget,
        theme: &'a Theme,
        id_map: &'a mut NodeIdMap,
    ) -> EventCx<'a> {
        let fonts = ACTION_FONTS.get_or_init(Fonts::bundled);
        let build = ACTION_BUILD.get_or_init(BuildRecord::default);
        let mut cx = EventCx::new(theme, fonts, id_map, None, None, build);
        cx.entered.push(Entry::of(0, caller));
        cx
    }

    /// `dispatch_child` delivers `ev` to `child`, translating pointer points into child space.
    /// `child` must be one of the children that the widget that calls it listed in `children()`
    /// when the toolkit entered it. The toolkit finds the child's slot in that list by its
    /// address, concrete type and id, and checks the raw id of the record the published build
    /// placed there. Any other
    /// widget gets nothing. So does a child that moved after the toolkit entered its container: a
    /// container that changes its children during an event, and then dispatches to a moved child,
    /// gets nothing for that event. A pointer event needs a child that routes the pointer. Any
    /// other event needs a child that takes keys. That holds for keys, and also for window focus,
    /// text, paste, menu and input-method events. A container that forwards `FocusWindow(false)`
    /// to a disabled child therefore drops it.
    pub fn dispatch_child(&mut self, rect: Rect, child: &mut dyn Widget, ev: &Event) -> Handled {
        match self.child_record(child) {
            Some(index) => self.dispatch_record(index, rect, child, ev),
            None => Handled::No,
        }
    }

    /// `child_record` names the record of `child`, which the widget that runs now listed when the
    /// toolkit entered it. A child at no slot of that list, or not the one the build placed in its
    /// slot, gets `None`.
    fn child_record(&self, child: &dyn Widget) -> Option<usize> {
        let now = self.entered.last()?;
        let slot = now.kids.iter().position(|&kid| kid == Kid::of(child))?;
        let records = self.records();
        let kid = records.at_slot(now.record, slot)?;
        (records.raw(kid) == Some(child.id())).then_some(kid)
    }

    /// `dispatch_record` delivers `ev` to the widget `index` names, as `dispatch_child` describes.
    pub(crate) fn dispatch_record(
        &mut self,
        index: usize,
        rect: Rect,
        widget: &mut dyn Widget,
        ev: &Event,
    ) -> Handled {
        let is_pointer = event_point(ev).is_some();
        let reached = if is_pointer {
            self.routes_pointer(index)
        } else {
            self.takes_keys(index)
        };
        if !reached {
            return Handled::No;
        }
        let next_origin = self.origin.offset(rect.x, rect.y);
        if is_pointer {
            let local = translate_event(ev, rect.origin());
            self.enter(Entry::of(index, widget), next_origin, |cx| {
                widget.event(cx, &local)
            })
        } else {
            // Pass non-pointer events by reference so string buffers are never cloned unwiped.
            self.enter(Entry::of(index, widget), next_origin, |cx| {
                widget.event(cx, ev)
            })
        }
    }

    /// `within` runs `f` with the widget `raw_id`, which the record `index` names, on the emitter
    /// chain and the origin unchanged. A walk that passes through a widget on the way to its
    /// target thus tags the target's effects with it.
    pub(crate) fn within<R>(
        &mut self,
        index: usize,
        raw_id: NodeId,
        f: impl FnOnce(&mut EventCx<'_>) -> R,
    ) -> R {
        let origin = self.origin;
        self.enter(Entry::passing(index, raw_id), origin, f)
    }

    /// `enter` runs `f` for the widget `entry` names, at `origin`. The emitter chain holds raw
    /// widget ids, so the clipboard guard matches them against each publish's secure widgets.
    /// Dropping the scope puts back the stack and origin on return or unwind.
    pub(crate) fn enter<R>(
        &mut self,
        entry: Entry,
        origin: Point,
        f: impl FnOnce(&mut EventCx<'_>) -> R,
    ) -> R {
        let scope = EnterScope::enter(self, entry, origin);
        f(scope.cx)
    }
}

struct EnterScope<'b, 'a> {
    cx: &'b mut EventCx<'a>,
    saved_origin: Point,
}

impl<'b, 'a> EnterScope<'b, 'a> {
    fn enter(cx: &'b mut EventCx<'a>, entry: Entry, origin: Point) -> Self {
        let saved_origin = std::mem::replace(&mut cx.origin, origin);
        cx.entered.push(entry);
        EnterScope { cx, saved_origin }
    }
}

impl Drop for EnterScope<'_, '_> {
    fn drop(&mut self) {
        let _ = self.cx.entered.pop();
        self.cx.origin = self.saved_origin;
    }
}
