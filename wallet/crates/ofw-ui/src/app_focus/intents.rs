//! Widget drains carry the path the builder placed, while callbacks are
//! authorized at dispatch, before a layout can remove their source.

use super::*;

#[derive(Clone, Copy)]
pub(crate) struct Explicit(pub(crate) Option<NodeId>);

#[derive(Clone, Copy)]
pub(crate) struct TabMove {
    pub(crate) backwards: bool,
}

#[derive(Clone)]
pub(crate) struct Queued {
    pub(crate) stack: Vec<NodeId>,
    pub(crate) slots: Vec<usize>,
    pub(crate) intent: Explicit,
}

impl Queued {
    pub(crate) fn authorized(&self, build: &BuildRecord) -> bool {
        build.records.placed(&self.stack, &self.slots)
            && self
                .stack
                .last()
                .and_then(|&id| build.records.find(id))
                .is_some_and(|idx| build.reach.takes_keys(idx))
    }
}

#[derive(Default, Clone)]
pub(crate) struct Intents {
    pub(crate) direct: Option<Explicit>,
    pub(crate) callbacks: Vec<Explicit>,
    pub(crate) pre: Vec<Explicit>,
    pub(crate) tab: Option<TabMove>,
    pub(crate) post: Vec<Queued>,
}

impl Explicit {
    fn accept(self, turn: &Turn<'_>) -> Option<Decision> {
        match self.0 {
            Some(id) => turn.valid(id).map(Decision::focus),
            None => Some(Decision::clear()),
        }
    }
}

impl Intents {
    pub(crate) fn after_layout(post: Vec<Queued>) -> Self {
        Self {
            post,
            ..Self::default()
        }
    }

    fn before_tab(&self, entered: bool) -> impl Iterator<Item = Explicit> + '_ {
        let pre = self
            .callbacks
            .iter()
            .rev()
            .chain(self.pre.iter().rev())
            .filter(move |req| req.0.is_some() || !entered)
            .copied();
        self.direct.into_iter().chain(pre)
    }
}

impl FocusHistory {
    pub(super) fn explicit(
        &self,
        turn: &Turn<'_>,
        overlays: &Overlays,
        current: Option<NodeId>,
        intents: Intents,
    ) -> Option<Decision> {
        let entered = overlays.top().is_some_and(|m| {
            self.prev_modals
                .last()
                .is_none_or(|&old| !same_modal_instance(old, m, turn.ids))
        });
        let accept = |req: Explicit| req.accept(turn);
        if let Some(winner) = intents.before_tab(entered).find_map(accept) {
            return Some(winner);
        }
        if let Some(tab) = intents.tab.filter(|_| !entered && !turn.order.is_empty()) {
            let id = self.step(turn, current, tab.backwards);
            return Some(Decision {
                traversed: true,
                ..Decision::focus(id)
            });
        }
        intents
            .post
            .into_iter()
            .rev()
            .filter(|q| q.authorized(turn.build))
            .find_map(|q| accept(q.intent))
    }

    fn step(&self, turn: &Turn<'_>, current: Option<NodeId>, backwards: bool) -> NodeId {
        let order = turn.order;
        if let Some(i) = order.iter().position(|&id| Some(id) == current) {
            return order[adjacent(i, order.len(), backwards)];
        }
        if let Some(mut i) = self.prev_order.iter().position(|&id| Some(id) == current) {
            for _ in 1..self.prev_order.len() {
                i = adjacent(i, self.prev_order.len(), backwards);
                if let Some(id) = turn.valid(self.prev_order[i]) {
                    return id;
                }
            }
        }
        order[if backwards { order.len() - 1 } else { 0 }]
    }
}

fn adjacent(index: usize, len: usize, backwards: bool) -> usize {
    if backwards {
        (index + len - 1) % len
    } else {
        (index + 1) % len
    }
}
