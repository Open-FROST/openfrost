//! This module runs platform-independent [`AppEffect`] routing and secure clipboard filtering.

use ofw_ui::{
    A11ySnapshot, Announcement, AppEffect, Cursor, Event, Mods, MouseButton, NodeId, Point,
};

use crate::menu::{has_popup_items, translate_menu_spec, MacMenuItem};

/// `is_secure_focus` reports whether keys need secure handling, through
/// [`A11ySnapshot::is_secure_focus`]: the focused node is a secure text field, or the snapshot is
/// locked. A locked window has no focus, but its keys still skip the input method, and secure
/// event input stays on while the lock lasts. `ofw-ui` counts each change of this answer as a
/// focus change, so a key press stops at it.
pub fn is_secure_focus(snapshot: &A11ySnapshot) -> bool {
    snapshot.is_secure_focus()
}

/// `track_right_down` records the click location of the latest held right-button press.
pub fn track_right_down(right_down: &mut Option<Point>, ev: &Event) {
    match *ev {
        Event::MouseDown {
            at,
            button: MouseButton::Right,
            ..
        } => *right_down = Some(at),
        Event::MouseUp {
            button: MouseButton::Right,
            ..
        }
        | Event::FocusWindow(false) => *right_down = None,
        _ => {}
    }
}

/// `EffectHost` connects the pure effect loop to native window, clipboard and menu calls.
pub trait EffectHost {
    /// `is_secure_focus` reports whether keys need secure handling: keyboard focus rests on a
    /// secure text field, or the window is locked.
    fn is_secure_focus(&self) -> bool;
    /// `is_locked` reports whether the window is locked against input and spoken announcements.
    fn is_locked(&self) -> bool {
        false
    }
    /// `lifecycle_gen` returns a generation that changes whenever the window closes or locks.
    fn lifecycle_gen(&self) -> u64 {
        0
    }
    /// `set_cursor` sets the native window cursor shape.
    fn set_cursor(&mut self, cursor: Cursor);
    /// `write_clipboard` writes plain UTF-8 text to the system pasteboard.
    fn write_clipboard(&mut self, text: &str);
    /// `popup_context_menu` opens a modal context menu and reports whether the menu loop ran.
    fn popup_context_menu(&mut self, items: &[MacMenuItem], at: Point) -> bool;
    /// `replace_menu_opener` swaps the active context menu opener and returns the previous one.
    fn replace_menu_opener(&mut self, opener: Option<NodeId>) -> Option<NodeId>;
    /// `menu_opener` returns the opener recorded for the currently open context menu, if any.
    fn menu_opener(&self) -> Option<NodeId>;
    /// `deliver_to_opener` sends `ev` to the widget that opened a menu, which `id` names, through
    /// [`ofw_ui::App::deliver_to_opener`].
    fn deliver_to_opener(&mut self, id: NodeId, ev: Event);
    /// `deliver_to_opener_mut` sends `ev` to the menu opener in place so sensitive buffers wipe.
    fn deliver_to_opener_mut(&mut self, id: NodeId, ev: &mut Event) {
        let moved = std::mem::replace(ev, Event::FocusWindow(false));
        self.deliver_to_opener(id, moved);
    }
    /// `take_right_down_point` takes the stored right-button press point, when present.
    fn take_right_down_point(&mut self) -> Option<Point>;
    /// `dispatch_event` sends a follow-up toolkit event into `App`.
    fn dispatch_event(&mut self, ev: Event);
    /// `request_redraw` marks the native view dirty for the next frame.
    fn request_redraw(&mut self);
    /// `announce` delivers a spoken announcement to the platform accessibility bridge.
    fn announce(&mut self, _announcement: &Announcement) {}
}

/// `EffectBatch` pairs [`AppEffect`]s with clipboard and announcement guards recorded when
/// [`ofw_ui::App`] produced them.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectBatch {
    /// This flag blocks clipboard writes when secure focus held at event start or end.
    pub block_clipboard: bool,
    /// This flag blocks spoken announcements when the window was locked at event start or end.
    pub block_announcements: bool,
    /// This list holds the effects returned by [`ofw_ui::App`].
    pub effects: Vec<AppEffect>,
}

impl EffectBatch {
    /// `new` builds an effect batch with recorded clipboard blocking.
    pub fn new(block_clipboard: bool, effects: Vec<AppEffect>) -> EffectBatch {
        EffectBatch {
            block_clipboard,
            block_announcements: false,
            effects,
        }
    }

    /// `from_snapshots` blocks clipboard writes on secure focus and announcements on window lock.
    pub fn from_snapshots(
        before: &A11ySnapshot,
        after: &A11ySnapshot,
        effects: Vec<AppEffect>,
    ) -> EffectBatch {
        EffectBatch::from_step(before, before, after, effects)
    }

    /// `from_step` combines before, intermediate and after snapshots so a transient lock or secure
    /// transition across `sync_focus_state` still blocks clipboard writes and announcements.
    pub fn from_step(
        before: &A11ySnapshot,
        mid: &A11ySnapshot,
        after: &A11ySnapshot,
        effects: Vec<AppEffect>,
    ) -> EffectBatch {
        EffectBatch {
            block_clipboard: is_secure_focus(before)
                || is_secure_focus(mid)
                || is_secure_focus(after),
            block_announcements: before.locked || mid.locked || after.locked,
            effects,
        }
    }
}

/// `run_effect_batch` applies `batch` through `host`, using the clipboard security recorded when
/// [`ofw_ui::App`] produced `batch` even across nested context menu run loops while stopping
/// remaining side effects if the window locks or closes during a nested loop.
pub fn run_effect_batch(host: &mut impl EffectHost, batch: EffectBatch) {
    let start_gen = host.lifecycle_gen();
    let mut needs_redraw = false;
    for effect in batch.effects {
        let invalid = host.is_locked() || host.lifecycle_gen() != start_gen;
        match effect {
            AppEffect::Redraw => needs_redraw = true,
            AppEffect::SetCursor(cursor) if !invalid => host.set_cursor(cursor),
            AppEffect::Clipboard(text) if !batch.block_clipboard && !invalid => {
                host.write_clipboard(&text);
            }
            AppEffect::ShowMenu { opener, spec, at } if !invalid => {
                show_context_menu(host, opener, &spec, at);
            }
            AppEffect::Announce(announcement) if !batch.block_announcements && !invalid => {
                host.announce(&announcement);
            }
            _ => {}
        }
    }
    if needs_redraw {
        host.request_redraw();
    }
}

/// `run_effects` applies [`AppEffect`]s through `host`, snapshotting secure focus before running
/// any effect and releasing the swallowed right mouse button after a context menu closes.
pub fn run_effects(host: &mut impl EffectHost, effects: Vec<AppEffect>) {
    let mut batch = EffectBatch::new(host.is_secure_focus(), effects);
    batch.block_announcements = host.is_locked();
    run_effect_batch(host, batch);
}

/// `route_context_menu_command` delivers a chosen context menu item id to its menu opener through
/// [`ofw_ui::App::deliver_to_opener`], dropping the command when no eligible opener exists.
pub fn route_context_menu_command(host: &mut impl EffectHost, id: u32) {
    if host.is_locked() {
        return;
    }
    if let Some(opener) = host.menu_opener() {
        let mut ev = Event::MenuCommand(id);
        host.deliver_to_opener_mut(opener, &mut ev);
    }
}

fn show_context_menu(
    host: &mut impl EffectHost,
    opener: Option<NodeId>,
    spec: &ofw_ui::MenuSpec,
    at: Point,
) {
    if host.is_locked() || !at.is_finite() {
        return;
    }
    let items = translate_menu_spec(spec);
    if !has_popup_items(&items) {
        return;
    }
    let menu_gen = host.lifecycle_gen();
    let prev = host.replace_menu_opener(opener);
    let popped = host.popup_context_menu(&items, at);
    let valid_after = !host.is_locked() && host.lifecycle_gen() == menu_gen;
    let _ = host.replace_menu_opener(if valid_after { prev } else { None });
    if popped && valid_after {
        if let Some(release_at) = host.take_right_down_point() {
            host.dispatch_event(Event::MouseUp {
                at: release_at,
                button: MouseButton::Right,
                mods: Mods::NONE,
            });
        }
    }
}
