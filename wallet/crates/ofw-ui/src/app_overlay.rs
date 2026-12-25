//! Track the opening and return target that the window actually published.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::app_focus::{
    same_modal_instance, same_widget, CloseRestore, ModalInstance, RestoreTarget, Turn,
};
use crate::{Dialog, Header, MenuLayer, NodeId, NodeIdMap, States, Widget};

/// A local counter would restart when a screen rebuilds a dialog on the same ids.
static NEXT_OPENING: AtomicU64 = AtomicU64::new(1);

#[derive(Default)]
pub(crate) struct OverlayState {
    open_gen: u64,
    published_modal: Option<ModalInstance>,
    published_restore: Option<CloseRestore>,
    pending_close_restore: Option<CloseRestore>,
}

impl OverlayState {
    pub(crate) fn begin(&mut self) {
        *self = Self::default();
        self.renew_generation();
    }

    /// An open sheet can replace its review without losing its published return.
    pub(crate) fn renew_generation(&mut self) {
        self.open_gen = NEXT_OPENING.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn close(&mut self) {
        self.pending_close_restore = self.published_restore;
    }

    fn clear_published(&mut self) {
        self.published_modal = None;
        self.published_restore = None;
    }

    fn publish(
        &mut self,
        stack: &[ModalInstance],
        target: Option<RestoreTarget>,
        ids: &NodeIdMap,
        previous_stack: &[ModalInstance],
    ) {
        let Some(index) = stack.iter().position(|m| m.gen == self.open_gen) else {
            self.clear_published();
            return;
        };
        let modal = stack[index];
        // A popup can precede the first review and outlive it. Bind the return
        // to the first opening below it, even if that opening appears later.
        let retained = self
            .published_modal
            .is_some_and(|old| same_modal_instance(old, modal, ids));
        let previous = self
            .published_restore
            .filter(|r| retained && Some(r.target) == target);
        let below = previous
            .and_then(|r| r.below)
            .or_else(|| first_below(&stack[..index], previous_stack, ids));
        self.published_modal = Some(modal);
        self.published_restore = target.map(|target| CloseRestore {
            modal,
            target,
            below,
        });
    }
}

/// A popup can open in the update that replaces the review it came from.
/// The last unlocked stack still names that review, even across a lock.
fn first_below(
    lower: &[ModalInstance],
    previous: &[ModalInstance],
    ids: &NodeIdMap,
) -> Option<ModalInstance> {
    let below = lower.last()?;
    previous
        .iter()
        .find(|old| same_widget(old.id, below.id, Some(ids)))
        .or(Some(below))
        .copied()
}

#[derive(Default)]
pub(crate) struct Overlays {
    pub(crate) stack: Vec<ModalInstance>,
    pub(crate) closing: Vec<CloseRestore>,
    pub(crate) heading: Option<NodeId>,
    pub(crate) entry: Option<NodeId>,
}

impl Overlays {
    pub(crate) fn collect(root: &mut dyn Widget, turn: &Turn<'_>) -> Self {
        let mut overlays = Self::default();
        overlays.stack.extend(
            turn.snapshot
                .nodes
                .iter()
                .filter(|n| n.states.contains(States::MODAL))
                .map(|n| ModalInstance { id: n.id, gen: 0 }),
        );
        walk_overlays(root, false, &mut |overlay, hidden| {
            if hidden {
                overlay.dismiss_hidden_popup(turn.ids);
            }
            overlays.collect_one(overlay, hidden, turn);
        });
        overlays
    }

    fn collect_one(&mut self, overlay: &mut Overlay<'_>, hidden: bool, turn: &Turn<'_>) {
        let open = overlay.open();
        let (raw, state, _) = overlay.parts();
        if let Some(close) = state.pending_close_restore.take() {
            self.closing.push(close);
        }
        if !open || hidden {
            return;
        }
        let live = turn.ids.resolve_live(raw);
        let records = &turn.build.records;
        if records.publisher(live).and_then(|i| records.raw(i)) != Some(raw) {
            return;
        }
        let Some(m) = self.stack.iter_mut().find(|m| m.id == live) else {
            return;
        };
        m.gen = state.open_gen;
        if crate::focus::is_active_modal(turn.snapshot, live) {
            self.choose_entry(overlay, live, turn);
        }
    }

    fn choose_entry(&mut self, overlay: &Overlay<'_>, live: NodeId, turn: &Turn<'_>) {
        match overlay {
            Overlay::Dialog(d) => {
                self.heading = Some(turn.ids.resolve_live(d.heading()));
                self.entry = d.resolve_initial_focus(turn.snapshot, turn.ids, turn.order);
            }
            Overlay::Popup(p) => {
                self.entry =
                    (p.needs_initial_focus() && turn.order.contains(&live)).then_some(live);
            }
        }
    }

    pub(crate) fn top(&self) -> Option<ModalInstance> {
        self.stack.last().copied()
    }

    pub(crate) fn commit(
        &self,
        root: &mut dyn Widget,
        turn: &Turn<'_>,
        consumed: Option<ModalInstance>,
        previous: &[ModalInstance],
    ) {
        walk_overlays(root, false, &mut |overlay, _| {
            let prior = match overlay {
                Overlay::Popup(_) => previous,
                Overlay::Dialog(_) => &[],
            };
            let closed = !overlay.open();
            let (_, state, target) = overlay.parts();
            if closed {
                state.clear_published();
            } else if !turn.snapshot.locked {
                state.publish(&self.stack, target, turn.ids, prior);
            }
            let entered = !closed && consumed.is_some_and(|m| m.gen == state.open_gen);
            match overlay {
                Overlay::Dialog(d) if entered => d.consume_initial_focus(),
                Overlay::Dialog(_) => {}
                Overlay::Popup(p) => p.finish_turn(entered),
            }
        });
    }
}

enum Overlay<'a> {
    Dialog(&'a mut Dialog),
    Popup(&'a mut MenuLayer),
}

impl Overlay<'_> {
    // A newly prepared popup may still be waiting for its host to appear.
    // Only dismiss one the screen has already shown.
    fn dismiss_hidden_popup(&mut self, ids: &NodeIdMap) {
        if let Self::Popup(p) = self {
            if p.is_open() && p.overlay().1.published_modal.is_some() {
                let _ = p.close();
                p.sync_restore(None, ids);
            }
        }
    }

    fn open(&self) -> bool {
        match self {
            Self::Dialog(d) => d.is_open(),
            Self::Popup(p) => p.is_open(),
        }
    }

    fn parts(&mut self) -> (NodeId, &mut OverlayState, Option<RestoreTarget>) {
        match self {
            Self::Dialog(d) => d.overlay(),
            Self::Popup(p) => p.overlay(),
        }
    }
}

pub(crate) fn settle_overlays(
    root: &mut dyn Widget,
    focus: Option<(NodeId, NodeId)>,
    ids: &NodeIdMap,
) {
    walk_overlays(root, false, &mut |overlay, _| {
        if let Overlay::Popup(p) = overlay {
            p.sync_restore(focus, ids);
        }
    });
}

/// Only overlay bookkeeping may reach these hidden children. They stay out
/// of the build, input routing and ordinary widget queue drains.
fn walk_overlays(
    widget: &mut dyn Widget,
    hidden: bool,
    visit: &mut impl FnMut(&mut Overlay<'_>, bool),
) {
    if let Some(d) = (widget as &mut dyn Any).downcast_mut::<Dialog>() {
        visit(&mut Overlay::Dialog(d), hidden);
        walk_overlays(d.background_mut(), hidden, visit);
        let covered = hidden || !d.is_open();
        walk_overlays(d.content_mut(), covered, visit);
        return;
    }
    if let Some(h) = (widget as &mut dyn Any).downcast_mut::<Header>() {
        if let Some(action) = h.hidden_action_mut() {
            walk_overlays(action, true, visit);
            return;
        }
    }
    if let Some(p) = (widget as &mut dyn Any).downcast_mut::<MenuLayer>() {
        visit(&mut Overlay::Popup(p), hidden);
    }
    for child in widget.children_mut() {
        walk_overlays(child, hidden, visit);
    }
}
