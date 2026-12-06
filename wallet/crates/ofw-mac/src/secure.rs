//! This module holds the pure secure-input state machine and key-down routing decision.

use ofw_ui::{A11ySnapshot, Event};

use crate::effects::is_secure_focus;
use crate::events::clean_typed_text;
use crate::text_input::EventBatch;

/// `SecureInputTransition` names the OS call needed to keep Carbon secure input balanced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecureInputTransition {
    /// This variant reports that the OS secure event input count needs no change.
    None,
    /// This variant asks the shell to call `EnableSecureEventInput` once.
    Enable,
    /// This variant asks the shell to call `DisableSecureEventInput` once.
    Disable,
}

/// `SecureInputState` tracks focus, key-window, app-active and close flags to balance OS calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecureInputState {
    secure_focus: bool,
    window_key: bool,
    app_active: bool,
    closed: bool,
    enabled: bool,
}

impl SecureInputState {
    /// `new` starts an open, active application state before the window becomes key.
    pub const fn new() -> SecureInputState {
        SecureInputState {
            secure_focus: false,
            window_key: false,
            app_active: true,
            closed: false,
            enabled: false,
        }
    }

    /// `is_enabled` reports whether Carbon secure event input is currently active.
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// `set_secure_focus` updates whether the focused node is a secure text field.
    pub fn set_secure_focus(&mut self, secure: bool) -> SecureInputTransition {
        self.secure_focus = secure;
        self.settle()
    }

    /// `set_window_key` updates whether the wallet window is the key window.
    pub fn set_window_key(&mut self, key: bool) -> SecureInputTransition {
        self.window_key = key;
        self.settle()
    }

    /// `set_app_active` updates whether the application is active.
    pub fn set_app_active(&mut self, active: bool) -> SecureInputTransition {
        self.app_active = active;
        self.settle()
    }

    /// `close_window` marks the window closed and disables secure input when active.
    pub fn close_window(&mut self) -> SecureInputTransition {
        self.closed = true;
        self.settle()
    }

    fn settle(&mut self) -> SecureInputTransition {
        let want = self.secure_focus && self.window_key && self.app_active && !self.closed;
        if want && !self.enabled {
            self.enabled = true;
            SecureInputTransition::Enable
        } else if !want && self.enabled {
            self.enabled = false;
            SecureInputTransition::Disable
        } else {
            SecureInputTransition::None
        }
    }
}

/// `KeyDownPlan` selects between AppKit IME interpretation and direct secure key delivery.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyDownPlan {
    /// This variant sends the event through `interpretKeyEvents:`.
    Ime,
    /// This variant skips `interpretKeyEvents:`, discards composition and dispatches this batch.
    Direct(EventBatch),
}

/// `plan_key_down` decides whether `keyDown:` uses IME or sends direct events for a secure field.
pub fn plan_key_down(
    snapshot: &A11ySnapshot,
    key_event: Option<Event>,
    characters: Option<&str>,
) -> KeyDownPlan {
    if !is_secure_focus(snapshot) {
        return KeyDownPlan::Ime;
    }
    let shortcut = matches!(
        key_event,
        Some(Event::Key { mods, .. }) if mods.cmd || mods.ctrl
    );
    let mut events = Vec::new();
    if let Some(ev) = key_event {
        events.push(ev);
    }
    if !shortcut {
        if let Some(text) = characters.and_then(clean_typed_text) {
            events.push(Event::Text(text));
        }
    }
    KeyDownPlan::Direct(EventBatch::new(snapshot.focus, events))
}
