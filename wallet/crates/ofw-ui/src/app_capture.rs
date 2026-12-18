//! This module tracks pointer capture lifetime and cursor resets across focus, modal, blur and
//! tree updates for [`App`].

use super::App;
use crate::access::NodeId;
use crate::app_dispatch::{holds_widget, track_held_buttons};
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, Event};
use crate::widget::{EventOutcome, PointerCapture};

impl App {
    pub(super) fn apply_post_event(&mut self, ev: &Event, out: &EventOutcome) {
        track_held_buttons(&mut self.held_buttons, ev);
        if *ev == Event::FocusWindow(false) {
            // The release goes to another window, so the capture ends here with no release.
            self.drop_live_capture();
            self.pointer_capture = None;
            if self.cursor != Cursor::Default {
                self.pending_cursor_reset = true;
            }
        } else if let Some(capture) = out.pointer_capture {
            if capture.is_none() {
                self.drop_live_capture();
            }
            self.pointer_capture = capture.map(|c| c.started_by(ev, &self.held_buttons));
        } else if let Event::MouseUp { button, .. } = *ev {
            if self.pointer_capture.is_some_and(|c| c.ends_at(button)) {
                self.drop_live_capture();
                self.pointer_capture = None;
            }
        }
        if out.needs_layout {
            self.layout_tree();
        }
    }

    pub(super) fn has_live_capture(&self) -> bool {
        self.pointer_capture.is_some_and(|c| c.live)
    }

    pub(super) fn keeps_live_capture(
        &self,
        started_capture: bool,
        prev_focus: Option<NodeId>,
    ) -> bool {
        self.has_live_capture()
            && (started_capture
                || self.pointer_capture.is_some_and(|c| {
                    self.focus.current() == c.focus_stop && self.focus.current() == prev_focus
                }))
    }

    /// `settle_capture` stops a capture's delivery once its widget left the tree.
    pub(super) fn settle_capture(&mut self) {
        let held = |c: &PointerCapture| holds_widget(self.root.as_ref(), c.holder);
        let missing = self.pointer_capture.is_some_and(|c| c.live && !held(&c));
        if missing {
            self.drop_live_capture();
        }
    }

    pub(super) fn drop_live_capture(&mut self) {
        if let Some(capture) = &mut self.pointer_capture {
            if capture.live {
                capture.live = false;
                if self.cursor != Cursor::Default {
                    self.pending_cursor_reset = true;
                }
            }
        }
    }

    /// `sync_capture_state` drops a live capture after a publish that locks the window, removes
    /// the capture's widget or puts it behind an open modal. It also drops a capture when focus
    /// moved away from the focus the capture started with.
    pub(super) fn sync_capture_state(&mut self, started_capture: bool, prev_focus: Option<NodeId>) {
        let Some(capture) = self.pointer_capture.filter(|c| c.live) else {
            return;
        };
        let holder = self.build.records.find(capture.holder);
        let reached = holder.is_some_and(|index| self.build.reach.routes_pointer(index));
        if self.is_locked() || !reached {
            self.drop_live_capture();
            return;
        }
        if started_capture {
            if let Some(cap) = &mut self.pointer_capture {
                cap.focus_stop = self.focus.current();
            }
            return;
        }
        let cur_focus = self.focus.current();
        if cur_focus != capture.focus_stop || cur_focus != prev_focus {
            self.drop_live_capture();
        }
    }

    /// `take_widget_cursor` takes the cursor a widget chose during the event out of `effects`. The
    /// widget's choice is newer than a reset pending from before the event, so that reset drops.
    /// A reset raised later in the event, such as a capture that ends, still wins over the choice.
    pub(super) fn take_widget_cursor(&mut self, effects: &mut Vec<TaggedEffect>) -> Option<Cursor> {
        let mut chosen = None;
        effects.retain(|fx| match fx.effect {
            AppEffect::SetCursor(cursor) => {
                chosen = Some(cursor);
                false
            }
            _ => true,
        });
        if let Some(cursor) = chosen {
            self.cursor = cursor;
            self.pending_cursor_reset = false;
        }
        chosen
    }

    /// `resolve_event_cursor` pushes the cursor the event leaves when it differs from the cursor
    /// the host shows. A reset pending at the end of the event goes to the default cursor, whatever
    /// a widget chose. A move outside a live capture on which no widget chose a cursor also goes to
    /// the default cursor. After `republish`, the host may show another cursor, so the cursor
    /// reaches the host even when it did not change.
    pub(super) fn resolve_event_cursor(
        &mut self,
        ev: &Event,
        prev_cursor: Cursor,
        widget_cursor: Option<Cursor>,
        effects: &mut Vec<AppEffect>,
    ) {
        let flush = std::mem::take(&mut self.pending_cursor_reset);
        let stale = std::mem::take(&mut self.host_cursor_stale);
        let hover_left = matches!(ev, Event::MouseMove { .. })
            && widget_cursor.is_none()
            && !self.has_live_capture();
        if flush || hover_left {
            self.cursor = Cursor::Default;
        }
        if self.cursor != prev_cursor || stale {
            effects.push(AppEffect::SetCursor(self.cursor));
        }
    }

    pub(super) fn note_cursor_effects(&mut self, effects: &[TaggedEffect]) {
        if let Some(cursor) = effects.iter().rev().find_map(|fx| match fx.effect {
            AppEffect::SetCursor(c) => Some(c),
            _ => None,
        }) {
            self.cursor = cursor;
            self.pending_cursor_reset = false;
        }
    }

    /// `flush_cursor_reset` ends a path outside an event. It pushes a pending reset to the default
    /// cursor. Once these effects carry a `SetCursor`, either a widget's or the reset, the host's
    /// cursor is no longer stale.
    pub(super) fn flush_cursor_reset(&mut self, effects: &mut Vec<AppEffect>) {
        if std::mem::take(&mut self.pending_cursor_reset) {
            self.cursor = Cursor::Default;
            if effects.last() != Some(&AppEffect::SetCursor(Cursor::Default)) {
                effects.push(AppEffect::SetCursor(Cursor::Default));
            }
        }
        if effects
            .iter()
            .any(|fx| matches!(fx, AppEffect::SetCursor(_)))
        {
            self.host_cursor_stale = false;
        }
    }
}
