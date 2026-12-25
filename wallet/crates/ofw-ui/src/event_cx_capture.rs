//! Pointer capture changes requested by the entered widget.
use super::{EventCx, NodeId, PointerCapture, Widget};

impl EventCx<'_> {
    /// `capture_pointer` routes pointer moves and releases to `caller` under `target` until
    /// released.
    pub fn capture_pointer(&mut self, caller: &dyn Widget, target: NodeId) {
        if !self.runs_for(caller) {
            return;
        }
        let Some(holder) = self.runs_now() else {
            return;
        };
        self.pointer_capture = Some(Some(PointerCapture {
            target,
            holder,
            origin: self.origin,
            live: true,
            button: None,
            focus_stop: None,
        }));
    }

    /// `release_pointer` clears any active pointer capture for `caller`.
    pub fn release_pointer(&mut self, caller: &dyn Widget) {
        if self.runs_for(caller) {
            self.pointer_capture = Some(None);
        }
    }
}
