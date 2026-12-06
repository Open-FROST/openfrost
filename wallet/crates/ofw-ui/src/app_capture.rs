//! This module tracks pointer capture lifetime and cursor resets across focus, modal, blur and
//! tree updates for [`App`].

use super::App;
use crate::access::NodeId;
use crate::app_dispatch::{holds_widget, track_held_buttons};
use crate::app_secure::TaggedEffect;
use crate::event::{AppEffect, Cursor, Event};
use crate::focus::modal_reach;
use crate::widget::EventOutcome;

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

    /// `settle_capture` stops a capture's delivery once its widget left the tree.
    pub(super) fn settle_capture(&mut self) {
        let missing = self
            .pointer_capture
            .is_some_and(|c| c.live && !holds_widget(self.root.as_ref(), c.target));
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

    pub(super) fn sync_capture_state(&mut self, started_capture: bool, prev_focus: Option<NodeId>) {
        let Some(capture) = self.pointer_capture.filter(|c| c.live) else {
            return;
        };
        let live_target = self.id_map.resolve_live(capture.target);
        let blocked = modal_reach(self.root.as_ref(), &self.snapshot, &self.id_map)
            .is_some_and(|reach| !reach.routes_pointer(live_target));
        if blocked || !holds_widget(self.root.as_ref(), capture.target) {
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

    /// `take_widget_cursor` takes the cursor a widget chose during the event out of `effects`. A
    /// pending reset stays pending, so `resolve_event_cursor` still tells the host.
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
        }
        chosen
    }

    /// `resolve_event_cursor` pushes the cursor the event leaves. A pending reset always reaches
    /// the host, even when `App` already holds that cursor, because after a caught panic the host
    /// may show another one. The reset goes to the default cursor unless a widget chose one.
    pub(super) fn resolve_event_cursor(
        &mut self,
        ev: &Event,
        prev_cursor: Cursor,
        widget_cursor: Option<Cursor>,
        effects: &mut Vec<AppEffect>,
    ) {
        let flush = std::mem::take(&mut self.pending_cursor_reset);
        let hover_left = matches!(ev, Event::MouseMove { .. }) && !self.has_live_capture();
        let reset = widget_cursor.is_none() && (flush || hover_left);
        if reset {
            self.cursor = Cursor::Default;
        }
        if self.cursor != prev_cursor || flush {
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

    pub(super) fn flush_cursor_reset(&mut self, effects: &mut Vec<AppEffect>) {
        if std::mem::take(&mut self.pending_cursor_reset) {
            self.cursor = Cursor::Default;
            if effects.last() != Some(&AppEffect::SetCursor(Cursor::Default)) {
                effects.push(AppEffect::SetCursor(Cursor::Default));
            }
        }
    }
}
