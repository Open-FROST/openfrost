//! `ProbeHost` drives an `App` of probes the way the AppKit host does. Each dispatch syncs
//! `ImeState` and runs every context menu the dispatch opened, and panic recovery clears
//! `ImeState` the way `catch_app_panic` does.

use ofw_mac::effects::is_secure_focus;
use ofw_mac::secure::{CarbonHost, RecoveryHost, SecureInputState, CARBON_NO_ERR};
use ofw_mac::text_input::{sync_focus_state, ImeDriverHost, ImeState, TextInputHost};
use ofw_ui::{A11ySnapshot, App, AppEffect, Column, Event, Handled, NodeId, Theme, Widget};

use super::probe::{Probe, MENU_ITEM};

/// `Nested` stands in for a nested run loop that runs inside one dispatch.
pub type Nested = Box<dyn FnOnce(&mut ProbeHost)>;

pub struct ProbeHost {
    pub app: App,
    pub ime: ImeState,
    pub secure: SecureInputState,
    /// This hook runs once at the end of the next dispatch.
    pub nested: Option<Nested>,
    /// This count records each call that discards the native input context's marked text.
    pub discards: usize,
    /// When set, this many `with_ime` calls run before the next one panics. It panics before it
    /// runs its closure, as a native host does when it cannot borrow its state, or after, when
    /// `ime_panic_after_closure` is set.
    pub ime_calls_before_panic: Option<usize>,
    /// This flag moves the panic of `ime_calls_before_panic` after the closure ran.
    pub ime_panic_after_closure: bool,
    /// This count records each `with_ime` call, the one that panics included.
    pub ime_calls: usize,
}

impl ProbeHost {
    /// `new` puts `probes` in a column and focuses `focus`.
    pub fn new(probes: Vec<Probe>, focus: NodeId) -> ProbeHost {
        let mut col = Column::new();
        for probe in probes {
            col = col.push(probe);
        }
        ProbeHost::with_root(Box::new(col), focus)
    }

    /// `with_root` mounts `root` and focuses `focus`.
    pub fn with_root(root: Box<dyn Widget>, focus: NodeId) -> ProbeHost {
        let mut app = App::new(root, Theme::light());
        assert!(app.set_focus(Some(focus)).0);
        let mut secure = SecureInputState::new();
        secure.set_window_key(true);
        ProbeHost {
            app,
            ime: ImeState::new(),
            secure,
            nested: None,
            discards: 0,
            ime_calls_before_panic: None,
            ime_panic_after_closure: false,
            ime_calls: 0,
        }
    }

    fn settle(&mut self, mut effects: Vec<AppEffect>) {
        let _ = sync_focus_state(&mut self.app, &mut self.ime, &mut self.secure, &mut effects);
        let openers: Vec<NodeId> = effects.iter().filter_map(menu_opener).collect();
        for opener in openers {
            // The user picks the menu's item while the menu's run loop holds this dispatch.
            let (_, more) = self
                .app
                .deliver_to_opener(opener, Event::MenuCommand(MENU_ITEM));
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
    fn dispatch_mut(&mut self, ev: &mut Event) -> Handled {
        let (handled, effects) = self.app.handle_event_mut(ev);
        self.settle(effects);
        if let Some(nested) = self.nested.take() {
            nested(self);
        }
        handled
    }
    fn deliver_to_mut(&mut self, id: NodeId, ev: &mut Event) -> Handled {
        let (handled, effects) = self.app.deliver_to_mut(id, ev);
        self.settle(effects);
        handled
    }
    fn cancel_composition(&mut self, owner: NodeId) {
        let effects = self.app.cancel_composition(owner);
        self.settle(effects);
    }
    fn discard_input_context(&mut self) {
        self.discards += 1;
    }
}

impl ImeDriverHost for ProbeHost {
    fn with_ime<R>(&mut self, f: impl FnOnce(&mut ImeState) -> R) -> R {
        self.ime_calls += 1;
        let fails = self.ime_calls_before_panic == Some(0);
        if let Some(left) = self.ime_calls_before_panic.as_mut() {
            *left = left.saturating_sub(1);
        }
        assert!(
            !fails || self.ime_panic_after_closure,
            "the IME state is borrowed"
        );
        let out = f(&mut self.ime);
        assert!(!fails, "the host fails after the IME step ran");
        out
    }
}

impl CarbonHost for ProbeHost {
    fn enable_secure_input(&mut self) -> i32 {
        CARBON_NO_ERR
    }
    fn disable_secure_input(&mut self) -> i32 {
        CARBON_NO_ERR
    }
}

impl RecoveryHost for ProbeHost {
    fn republish_and_clear_ime(&mut self) {
        self.app.republish();
        self.ime.clear_after_panic();
        let secure = is_secure_focus(&self.app.a11y_snapshot());
        self.secure.set_secure_focus(secure);
    }
    fn with_secure_state(&mut self, f: &mut dyn FnMut(&mut SecureInputState)) {
        f(&mut self.secure);
    }
    fn discard_input_context(&mut self) {}
}
