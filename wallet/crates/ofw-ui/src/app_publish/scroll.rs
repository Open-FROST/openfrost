use super::*;
impl App {
    /// `reveal` keeps the focus target of each dialog in view, as `reveal` decides,
    /// and rebuilds when a dialog scrolled.
    pub(super) fn reveal(
        &mut self,
        mut next: A11ySnapshot,
        moved: bool,
        wheel: bool,
        target: Option<NodeId>,
    ) -> A11ySnapshot {
        let reveal = Reveal::for_publish(moved, wheel);
        let focused = target.or(self.focus.current());
        let reveal = if target.is_some() {
            Reveal::Force
        } else {
            reveal
        };
        if scroll_focused_dialog(self.root.as_mut(), &next, &self.id_map, focused, reveal) {
            self.layout_tree();
            next = self.build_raw_next();
        }
        if target.is_some() {
            // Track keyboard focus at the new offset so a later publish keeps the requested view.
            scroll_focused_dialog(
                self.root.as_mut(),
                &next,
                &self.id_map,
                self.focus.current(),
                Reveal::Hold,
            );
        }
        next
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
