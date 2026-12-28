use super::App;
use crate::{Event, Key, Role};

impl App {
    /// Require a release between control activations, even if the
    /// first activation moved focus. Hosts must send key-up and focus events.
    /// Text input, pointer presses and accessibility actions are independent.
    pub fn with_single_press_buttons(mut self) -> Self {
        self.held_activation = Some(Vec::new());
        self
    }
    /// Check a host's physical key-down before interpretation. A repeat can
    /// arrive without its first press if composition consumed the press or
    /// focus moved. A fresh press also ends any hold whose release was lost.
    pub fn allow_key_down(&mut self, key: Key, repeat: bool) -> bool {
        if self.allow_key_equivalent(key, repeat) {
            return true;
        }
        if !self.focused_text_field() {
            return false;
        }
        // Let the input method interpret Return, but never let a repeated
        // command bubble out of the editor into a dialog's default button.
        if let Some(held) = &mut self.held_activation {
            if key == Key::Enter && !held.contains(&key) {
                held.push(key);
            }
        }
        true
    }

    /// Admit a menu key equivalent. A menu activation never types into a field.
    pub fn allow_key_equivalent(&mut self, key: Key, repeat: bool) -> bool {
        if !matches!(key, Key::Space | Key::Enter) {
            return true;
        }
        let Some(held) = &mut self.held_activation else {
            return true;
        };
        if !repeat {
            held.retain(|&k| k != key);
            return true;
        }
        false
    }

    // Any other focus stop can bind Space or Enter, including a custom control.
    fn focused_text_field(&self) -> bool {
        let focused = self.focus.current().and_then(|id| self.snapshot.node(id));
        matches!(
            focused.map(|n| n.role),
            Some(Role::TextField | Role::SecureTextField)
        )
    }

    pub(super) fn repeated_activation(&mut self, event: &Event) -> bool {
        let typing = self.focused_text_field();
        let Some(held) = &mut self.held_activation else {
            return false;
        };
        match *event {
            Event::FocusWindow(false) => held.clear(),
            Event::Key {
                key, down: false, ..
            } => held.retain(|&k| k != key),
            Event::Key {
                key: key @ (Key::Space | Key::Enter),
                down: true,
                ..
            } => {
                // A held space can type several spaces.
                if typing && key == Key::Space {
                    return false;
                }
                if held.contains(&key) {
                    return true;
                }
                held.push(key);
            }
            _ => {}
        }
        false
    }
}
