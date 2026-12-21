use super::App;
use crate::{Event, Key, Role};

impl App {
    /// Require a release between keyboard button activations, even if the
    /// first activation moved focus. Hosts must send key-up and focus events.
    /// Text input, pointer presses and accessibility actions are independent.
    pub fn with_single_press_buttons(mut self) -> Self {
        self.held_activation = Some(Vec::new());
        self
    }
    pub(super) fn repeat_on_button(&mut self, event: &Event) -> bool {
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
                if held.contains(&key) {
                    return self
                        .focus
                        .current()
                        .and_then(|id| self.snapshot.node(id))
                        .is_some_and(|node| node.role == Role::Button);
                }
                held.push(key);
            }
            _ => {}
        }
        false
    }
}
