//! This module holds [`EventBatch`], [`TextInputHost`], [`ImeDriverHost`] and focus sync helpers.

use ofw_ui::{A11ySnapshot, App, AppEffect, Event, Handled, NodeId};

use crate::effects::{is_secure_focus, WipeEffects};
use crate::key_wipe::wipe_event;
use crate::secure::SecureInputState;
use crate::text_input::ImeState;
use crate::wipe::{WipeEventGuard, WipeEvents};

/// `EventBatch` pairs events built from one callback with the node focused when the batch started.
#[derive(Clone, Debug, PartialEq)]
pub struct EventBatch {
    /// This field records the focused node when the batch was built.
    pub origin_focus: Option<NodeId>,
    /// This list holds the ordered events produced by the callback.
    pub events: Vec<Event>,
    origin_secure: Option<bool>,
}

impl EventBatch {
    /// `new` builds a batch tied to `origin_focus`.
    pub fn new(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
            origin_secure: None,
        }
    }

    /// `secure` builds a batch pinned to secure focus before any composition discard can run.
    pub fn secure(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
            origin_secure: Some(true),
        }
    }

    pub(crate) fn plain(origin_focus: Option<NodeId>, events: Vec<Event>) -> EventBatch {
        EventBatch {
            origin_focus,
            events,
            origin_secure: Some(false),
        }
    }

    /// `deliver` dispatches each event while focus stays on `origin_focus` with matching secure
    /// status, skipping `Text` after a handled `Key` and wiping every skipped or remaining event.
    pub fn deliver<H: TextInputHost, M: PartialEq>(
        mut self,
        host: &mut H,
        mut mark: impl FnMut(&mut H) -> M,
    ) {
        let origin = self.origin_focus;
        let mut guard = WipeEvents(std::mem::take(&mut self.events));
        if guard.0.is_empty() {
            return;
        }
        let sec = self
            .origin_secure
            .unwrap_or_else(|| is_secure_focus(&host.snapshot()));
        let mut suppress_text = false;
        for ev in &mut guard.0 {
            if !matches_target(&host.snapshot(), origin, sec) {
                break;
            }
            if suppress_text && matches!(ev, Event::Text(_)) {
                wipe_event(ev);
                continue;
            }
            let before = mark(host);
            suppress_text |= dispatch_and_wipe(host, ev);
            if mark(host) != before {
                break;
            }
        }
    }
}

impl Drop for EventBatch {
    fn drop(&mut self) {
        for ev in &mut self.events {
            wipe_event(ev);
        }
    }
}

fn dispatch_and_wipe<H: TextInputHost>(host: &mut H, ev: &mut Event) -> bool {
    let is_key = matches!(ev, Event::Key { .. });
    let handled = host.dispatch_mut(ev).is_handled();
    wipe_event(ev);
    handled && is_key
}

fn matches_target(snap: &A11ySnapshot, origin: Option<NodeId>, want_sec: bool) -> bool {
    snap.focus == origin && is_secure_focus(snap) == want_sec
}

/// `TextInputHost` connects platform-free IME and key batching to [`App`] or native `AppState`.
pub trait TextInputHost {
    /// Ask the focused field to check the complete edit before buffering text.
    /// A refusal cancels the field's preedit and reports its error. Hosts without
    /// validated fields can use the default.
    fn refuse_ime_edit(
        &mut self,
        _text: &str,
        _range: Option<(usize, usize)>,
        _marked: bool,
    ) -> bool {
        false
    }
    /// Read the ordinary field's actual text. Custom widgets that publish
    /// their document unchanged in the snapshot can use the default.
    fn ime_text(&self) -> Option<ofw_ui::ImeText> {
        None
    }
    /// `snapshot` returns the latest published accessibility snapshot.
    fn snapshot(&self) -> A11ySnapshot;
    /// `focus` returns the currently focused node identifier.
    fn focus(&self) -> Option<NodeId>;
    /// `focus_changes` returns [`App::focus_changes`] for the host's `App`.
    fn focus_changes(&self) -> u64;
    /// `dispatch` delivers one event, reports whether a widget handled it and wipes its text on
    /// every path.
    fn dispatch(&mut self, mut ev: Event) -> Handled {
        let guard = WipeEventGuard(&mut ev);
        self.dispatch_mut(guard.0)
    }
    /// `dispatch_mut` delivers one event in place. The caller owns `ev` and wipes it, so a host
    /// never moves its text out of the caller's guard.
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled;
    /// `deliver_to` sends `ev` directly to `id` when eligible and wipes its text on every path.
    fn deliver_to(&mut self, id: NodeId, mut ev: Event) -> Handled {
        let guard = WipeEventGuard(&mut ev);
        self.deliver_to_mut(id, guard.0)
    }
    /// `deliver_to_mut` sends `ev` directly to `id` in place. The caller owns `ev` and wipes it.
    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled;
    /// `cancel_composition` sends the cancel of a discarded composition to `owner` through
    /// [`App::cancel_composition`], even behind a modal or while the window is locked.
    fn cancel_composition(&mut self, owner: NodeId);
    /// `discard_input_context` tells the native input context to abandon marked text.
    fn discard_input_context(&mut self) {}
    /// `reconcile_secure_input` syncs Carbon secure event input before AppKit re-entry.
    fn reconcile_secure_input(&mut self) {}
}

impl TextInputHost for App {
    fn refuse_ime_edit(&mut self, text: &str, range: Option<(usize, usize)>, marked: bool) -> bool {
        App::refuse_ime_edit(self, text, range, marked)
            .map(WipeEffects)
            .is_some()
    }

    fn ime_text(&self) -> Option<ofw_ui::ImeText> {
        App::ime_text(self)
    }

    fn snapshot(&self) -> A11ySnapshot {
        self.a11y_snapshot()
    }

    fn focus(&self) -> Option<NodeId> {
        self.focus()
    }

    fn focus_changes(&self) -> u64 {
        App::focus_changes(self)
    }

    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        discard_effects(self.handle_event_mut(ev))
    }

    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        discard_effects(App::deliver_to_mut(self, id, ev))
    }

    fn cancel_composition(&mut self, owner: NodeId) {
        drop(WipeEffects(App::cancel_composition(self, owner)));
    }
}

/// `discard_effects` drops the effects of a step this host does not run, wiping clipboard text.
fn discard_effects((handled, effects): (Handled, Vec<AppEffect>)) -> Handled {
    drop(WipeEffects(effects));
    handled
}

/// `ImeDriverHost` extends [`TextInputHost`] with scoped access to [`ImeState`] so native
/// callbacks hold no state borrow while dispatching events or calling AppKit.
pub trait ImeDriverHost: TextInputHost {
    /// `with_ime` mutates the host's [`ImeState`] without holding the borrow across dispatches.
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R;
}

/// `drive_batch` delivers `batch` through `host`. The batch stops once focus has left its origin
/// or changed secure status.
pub fn drive_batch(host: &mut impl TextInputHost, batch: EventBatch) {
    batch.deliver(host, |h| h.focus_changes());
}

/// `drive_ime_batch` delivers `batch` through `host`. The batch also stops after a dispatch that
/// aborts the key press, discards a composition or runs a nested key press.
pub fn drive_ime_batch(host: &mut impl ImeDriverHost, batch: EventBatch) {
    batch.deliver(host, |h| (h.focus_changes(), h.with_ime(|ime| ime.epoch)));
}

/// `sync_focus_state` syncs `ime` and `secure_input` to `app`'s snapshot and cancels any abandoned
/// composition owner, reporting whether a composition was discarded.
pub fn sync_focus_state(
    app: &mut App,
    ime: &mut ImeState,
    secure_input: &mut SecureInputState,
    effects: &mut Vec<AppEffect>,
) -> bool {
    let mut snap = app.a11y_snapshot();
    let discarded = ime.sync_snapshot(&snap);
    if let Some(owner) = discarded.and_then(|d| d.owner) {
        effects.extend(app.cancel_composition(owner));
        snap = app.a11y_snapshot();
    }
    secure_input.set_secure_focus(is_secure_focus(&snap));
    discarded.is_some()
}
