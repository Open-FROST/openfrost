use super::*;
use crate::app_focus::Resolution;
use crate::FocusManager;

impl App {
    /// Return whether a live capture still owes the focused stop a reveal.
    pub(super) fn reveal_focus(
        &mut self,
        next: &mut A11ySnapshot,
        order: &mut Vec<NodeId>,
        change: &Change,
        result: &mut Resolution,
        prev: &FocusManager,
    ) -> bool {
        if next.locked {
            return false;
        }
        let entered = prev.current() != self.focus.current() || result.decision.modal_reset;
        let pending = self.history.pending_post_capture_reveal && !change.wheel;
        if self.keeps_live_capture(change.started_capture, prev.current()) {
            self.track_offset(next);
            return !change.wheel && (pending || entered);
        }
        let turn = Turn::new(next, &self.id_map, &self.build, order);
        if (entered || pending) && turn.reveal_composite(self.root.as_mut(), self.focus.current()) {
            self.rebuild(next, order, result, prev);
        }
        let force = entered || pending || change.scroll_focus || result.decision.modal_reset;
        if !next.locked && self.reveal(next, force, change) {
            self.rebuild(next, order, result, prev);
        }
        if change.scroll_target.is_some() && !next.locked {
            self.track_offset(next);
        }
        false
    }

    fn rebuild(
        &mut self,
        next: &mut A11ySnapshot,
        order: &mut Vec<NodeId>,
        result: &mut Resolution,
        prev: &FocusManager,
    ) {
        self.layout_tree();
        *next = self.build_raw_next();
        *order = self.build.focus_order(next);
        let turn = Turn::new(next, &self.id_map, &self.build, order);
        result.recheck(
            self.root.as_mut(),
            &turn,
            &self.history,
            &mut self.focus,
            prev,
        );
    }

    fn reveal(&mut self, next: &A11ySnapshot, force: bool, change: &Change) -> bool {
        let mode = Reveal::for_publish(force || change.scroll_target.is_some(), change.wheel);
        let focused = change.scroll_target.or(self.focus.current());
        scroll_focused_dialog(self.root.as_mut(), next, &self.id_map, focused, mode)
    }

    // Remember the current bounds so later tracking respects an intervening
    // wheel or an accessibility scroll that left keyboard focus elsewhere.
    fn track_offset(&mut self, next: &A11ySnapshot) {
        scroll_focused_dialog(
            self.root.as_mut(),
            next,
            &self.id_map,
            self.focus.current(),
            Reveal::Hold,
        );
    }
}

pub(super) fn target(
    next: &A11ySnapshot,
    id: NodeId,
    action: &A11yAction,
    result: A11yResult,
) -> Option<NodeId> {
    if result != A11yResult::Handled {
        return None;
    }
    match action {
        A11yAction::ScrollTo => Some(id),
        A11yAction::ScrollToRow(row) => next
            .nodes
            .iter()
            .find(|n| {
                n.parent == Some(id)
                    && n.role == crate::Role::Row
                    && n.table_info.as_ref().and_then(|t| t.row) == Some(*row)
            })
            .map(|n| n.id),
        _ => None,
    }
}
