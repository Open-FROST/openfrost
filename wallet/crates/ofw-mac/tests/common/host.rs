//! `ProbeHost` drives an `App` of probes the way the AppKit host does. Each dispatch syncs
//! `ImeState` and runs every context menu the dispatch opened.

use ofw_mac::secure::SecureInputState;
use ofw_mac::text_input::{sync_focus_state, ImeDriverHost, ImeState, TextInputHost};
use ofw_ui::{A11ySnapshot, App, AppEffect, Column, Event, Handled, NodeId, Theme};

use super::probe::{Probe, MENU_ITEM};

/// `Nested` stands in for a nested run loop that runs inside one dispatch.
pub type Nested = Box<dyn FnOnce(&mut ProbeHost)>;

pub struct ProbeHost {
    pub app: App,
    pub ime: ImeState,
    pub secure: SecureInputState,
    /// This hook runs once at the end of the next dispatch.
    pub nested: Option<Nested>,
}

impl ProbeHost {
    /// `new` puts `probes` in a column and focuses `focus`.
    pub fn new(probes: Vec<Probe>, focus: NodeId) -> ProbeHost {
        let mut col = Column::new();
        for probe in probes {
            col = col.push(probe);
        }
        let mut app = App::new(Box::new(col), Theme::light());
        assert!(app.set_focus(Some(focus)).0);
        let mut secure = SecureInputState::new();
        secure.set_window_key(true);
        ProbeHost {
            app,
            ime: ImeState::new(),
            secure,
            nested: None,
        }
    }

    fn settle(&mut self, mut effects: Vec<AppEffect>) {
        let _ = sync_focus_state(&mut self.app, &mut self.ime, &mut self.secure, &mut effects);
        let openers: Vec<NodeId> = effects.iter().filter_map(menu_opener).collect();
        for opener in openers {
            // The user picks the menu's item while the menu's run loop holds this dispatch.
            let (_, more) = self.app.deliver_to(opener, Event::MenuCommand(MENU_ITEM));
            self.settle(more);
        }
    }
}

fn menu_opener(effect: &AppEffect) -> Option<NodeId> {
    match effect {
        AppEffect::ShowMenu { opener, .. } => *opener,
        _ => None,
    }
}

impl TextInputHost for ProbeHost {
    fn snapshot(&self) -> A11ySnapshot {
        self.app.a11y_snapshot()
    }
    fn focus(&self) -> Option<NodeId> {
        self.app.focus()
    }
    fn focus_changes(&self) -> u64 {
        self.app.focus_changes()
    }
    fn dispatch(&mut self, ev: Event) -> Handled {
        let (handled, effects) = self.app.handle_event(ev);
        self.settle(effects);
        if let Some(nested) = self.nested.take() {
            nested(self);
        }
        handled
    }
    fn deliver_to(&mut self, id: NodeId, ev: Event) -> Handled {
        let (handled, effects) = self.app.deliver_to(id, ev);
        self.settle(effects);
        handled
    }
}

impl ImeDriverHost for ProbeHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        f(&mut self.ime)
    }
}
