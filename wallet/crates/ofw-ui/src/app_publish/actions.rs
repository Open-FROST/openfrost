//! Resolve direct accessibility focus only from the action publisher.
use super::*;
impl App {
    pub(in crate::app) fn finish_a11y_action(
        &mut self,
        id: NodeId,
        action: A11yAction,
        result: A11yResult,
        origin: Point,
        callbacks: Vec<Explicit>,
    ) -> (A11yResult, Vec<AppEffect>) {
        let before = self.secure_view();
        let publisher = self
            .build
            .records
            .publisher(id)
            .and_then(|i| self.build.records.raw(i));
        let (tagged, mut change, request) = self.prepare_a11y_layout(origin, publisher);
        change.intents.callbacks = callbacks;
        let next = self.build_raw_next();
        let order = self.build.focus_order(&next);
        change.scroll_focus = action == A11yAction::Focus;
        let mut outcome = result;
        if change.scroll_focus && result != A11yResult::Rejected {
            let raw = request.map(|r| r.0.map(|id| self.id_map.resolve_live(id)));
            let target = resolve_a11y_focus_target(id, result, raw, &next, &order);
            change.intents.direct = target.map(Explicit);
            outcome = target.map_or(A11yResult::Rejected, |_| A11yResult::Handled);
        }
        change.scroll_target = scroll::target(&next, id, &action, result);
        let published = self.apply_focus_and_publish(next, order, change);
        self.finish_a11y_effects(tagged, &before, outcome, published.changed)
    }

    pub(super) fn prepare_a11y_layout(
        &mut self,
        origin: Point,
        publisher: Option<NodeId>,
    ) -> (Vec<TaggedEffect>, Change, Option<Explicit>) {
        self.settle_overlays();
        let (mut tagged, explicit, requests) = crate::app_queues::drain_root(self.root.as_mut());
        translate_menu_effects(&mut tagged, origin);
        self.note_cursor_effects(&tagged);
        let request = requests
            .iter()
            .find(|q| q.stack.last().copied() == publisher && q.authorized(&self.build))
            .map(|q| q.intent);
        let pre = self.authorize(requests);
        self.layout_tree();
        let intents = Intents {
            pre,
            post: drain_focus_requests(self.root.as_mut()),
            ..Intents::default()
        };
        let change = Change {
            explicit,
            intents,
            ..Change::default()
        };
        (tagged, change, request)
    }

    fn finish_a11y_effects(
        &mut self,
        tagged: Vec<TaggedEffect>,
        before: &SecureView,
        outcome: A11yResult,
        changed: bool,
    ) -> (A11yResult, Vec<AppEffect>) {
        let mut effects = self.filter_effects(tagged, before);
        self.flush_cursor_reset(&mut effects);
        if outcome != A11yResult::Unsupported || changed {
            push_redraw(&mut effects);
        }
        (outcome, effects)
    }
}
