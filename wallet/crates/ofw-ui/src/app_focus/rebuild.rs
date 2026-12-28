//! A layout for scroll geometry can change which modal is on top.

use super::*;

impl Resolution {
    /// Retain a valid decision in its own scope. A replacement opening must
    /// decide for itself even if the control under it reused the same id.
    pub(crate) fn recheck(
        &mut self,
        root: &mut dyn Widget,
        turn: &Turn<'_>,
        history: &FocusHistory,
        focus: &mut FocusManager,
        previous: &FocusManager,
    ) {
        let overlays = Overlays::collect(root, turn);
        let top = overlays.top();
        let active = top.filter(|m| is_active_modal(turn.snapshot, m.id));
        let same = match (self.overlays.top(), top) {
            (Some(a), Some(b)) => same_modal_instance(a, b, turn.ids),
            (a, b) => a == b,
        };
        if turn.snapshot.locked {
            self.decision = Decision::default();
        } else if !same || !self.retains(turn) {
            let current = previous.current().filter(|_| same);
            self.decision = history.automatic(turn, &overlays, active, current);
        }
        self.active = active;
        self.overlays = overlays;
        // A transient move must not increment the platform's focus count.
        *focus = previous.clone();
        focus.set(self.decision.target, turn.order);
    }

    fn retains(&self, turn: &Turn<'_>) -> bool {
        if let Some(restore) = self.decision.restore {
            return turn.restore(restore) == self.decision.target;
        }
        self.decision.clear
            || self
                .decision
                .target
                .is_some_and(|id| turn.order.contains(&id))
    }
}
