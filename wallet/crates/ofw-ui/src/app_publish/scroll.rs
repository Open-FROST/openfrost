use super::*;
impl App {
    pub(super) fn reveal_focus(
        &mut self,
        next: &mut A11ySnapshot,
        order: &mut Vec<NodeId>,
        change: &Change,
        moved: bool,
        prev: crate::FocusManager,
    ) -> bool {
        if next.locked || self.keeps_live_capture(change.started_capture, prev.current()) {
            return false;
        }
        let rebuilt = self.reveal(next, moved, change.wheel, change.scroll_target);
        if rebuilt {
            *order = self.build.focus_order(next);
            if self.focus.current().is_some_and(|id| !order.contains(&id)) {
                // The rebuild invalidated the move. Count only the published clear.
                self.focus = prev;
                self.focus.set(None, order);
            }
        }
        rebuilt
    }

    /// `reveal` keeps the focus target of each dialog in view, as `reveal` decides,
    /// and rebuilds when a dialog scrolled.
    pub(super) fn reveal(
        &mut self,
        next: &mut A11ySnapshot,
        moved: bool,
        wheel: bool,
        target: Option<NodeId>,
    ) -> bool {
        let reveal = Reveal::for_publish(moved || target.is_some(), wheel);
        let focused = target.or(self.focus.current());
        let rebuilt =
            scroll_focused_dialog(self.root.as_mut(), next, &self.id_map, focused, reveal);
        if rebuilt {
            self.layout_tree();
            *next = self.build_raw_next();
        }
        if target.is_some() {
            // Track keyboard focus at the new offset so a later publish keeps the requested view.
            scroll_focused_dialog(
                self.root.as_mut(),
                next,
                &self.id_map,
                self.focus.current(),
                Reveal::Hold,
            );
        }
        rebuilt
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
