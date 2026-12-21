use super::App;
use crate::{Event, Key, Role};

impl App {
    /// Require a release between button and check box activations, even if the
    /// first activation moved focus. Hosts must send key-up and focus events.
    /// Text input, pointer presses and accessibility actions are independent.
    pub fn with_single_press_buttons(mut self) -> Self {
        self.held_activation = Some(Vec::new());
        self
    }
    fn focused_role_for_activation(&self) -> Option<Role> {
        self.focus
            .current()
            .and_then(|id| self.snapshot.node(id))
            .map(|n| n.role)
    }
    pub(super) fn repeat_on_button(&mut self, event: &Event) -> bool {
        let role = self.focused_role_for_activation();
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
                // IME composition may consume the corresponding release.
                if matches!(role, Some(Role::TextField | Role::SecureTextField)) {
                    return false;
                }
                if held.contains(&key) {
                    return matches!(role, Some(Role::Button | Role::CheckBox));
                }
                held.push(key);
            }
            _ => {}
        }
        false
    }
}
