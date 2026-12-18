//! `Probe` is a focusable text field that logs every event and runs scripted reactions.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    MenuEntry, MenuSpec, NodeId, PaintCx, Point, Role, Size, States, TextInfo, Widget,
};

const PROBE_SIZE: Size = Size::new(160.0, 32.0);
/// This command id names the one item of the menu a probe opens.
pub const MENU_ITEM: u32 = 1;

/// `On` names the event that fires a scripted reaction.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum On {
    /// An `Event::ImeReplace` fires the reaction.
    Replace,
    /// An empty `Event::ImePreedit`, the cancel of a discarded composition, fires the reaction.
    Cancel,
    /// An `Event::ImeCommit` fires the reaction.
    Commit,
    /// A key press fires the reaction.
    KeyDown,
    /// An `Event::MenuCommand` fires the reaction.
    Menu,
}

/// `Act` names what a probe does when its trigger fires.
#[derive(Clone, Copy)]
pub enum Act {
    /// The probe requests focus for this node.
    Focus(NodeId),
    /// The probe opens a one-item context menu.
    OpenMenu,
    /// The probe panics.
    Panic,
    /// The probe copies the text this function makes to the clipboard.
    Copy(fn() -> String),
}

/// `ProbeHandle` shares a probe's state with the test that built the probe.
#[derive(Clone)]
pub struct ProbeHandle {
    pub id: NodeId,
    pub role: Rc<RefCell<Role>>,
    pub text: Rc<RefCell<String>>,
    pub preedit: Rc<RefCell<String>>,
    pub events: Rc<RefCell<Vec<Event>>>,
    rules: Rc<RefCell<Vec<(On, Act)>>>,
}

impl ProbeHandle {
    /// `on` adds a reaction that runs `act` each time `on` fires.
    pub fn on(&self, on: On, act: Act) {
        self.rules.borrow_mut().push((on, act));
    }

    fn acts_for(&self, ev: &Event) -> Vec<Act> {
        let Some(fired) = trigger(ev) else {
            return Vec::new();
        };
        let rules = self.rules.borrow();
        rules
            .iter()
            .filter(|(on, _)| *on == fired)
            .map(|(_, act)| *act)
            .collect()
    }
}

fn trigger(ev: &Event) -> Option<On> {
    match ev {
        Event::ImeReplace { .. } => Some(On::Replace),
        Event::ImePreedit { text, .. } if text.is_empty() => Some(On::Cancel),
        Event::ImeCommit(_) => Some(On::Commit),
        Event::Key { down: true, .. } => Some(On::KeyDown),
        Event::MenuCommand(_) => Some(On::Menu),
        _ => None,
    }
}

/// `Probe` declines keys and takes text, composition and menu events.
pub struct Probe {
    handle: ProbeHandle,
}

impl Probe {
    /// `new` builds a probe with `role` and `text` and returns its shared handle.
    pub fn new(role: Role, text: &str) -> (Probe, ProbeHandle) {
        let handle = ProbeHandle {
            id: NodeId::next(),
            role: Rc::new(RefCell::new(role)),
            text: Rc::new(RefCell::new(text.into())),
            preedit: Rc::new(RefCell::new(String::new())),
            events: Rc::new(RefCell::new(Vec::new())),
            rules: Rc::new(RefCell::new(Vec::new())),
        };
        let probe = Probe {
            handle: handle.clone(),
        };
        (probe, handle)
    }

    fn apply(&self, ev: &Event) -> Handled {
        let h = &self.handle;
        match ev {
            Event::Text(s) => h.text.borrow_mut().push_str(s),
            Event::ImePreedit { text, .. } => *h.preedit.borrow_mut() = text.clone(),
            Event::ImeCommit(s) => {
                h.preedit.borrow_mut().clear();
                h.text.borrow_mut().push_str(s);
            }
            Event::ImeReplace { range, text } => {
                let cur = h.text.borrow().clone();
                let pre: String = cur.chars().take(range.0).collect();
                let suf: String = cur.chars().skip(range.1).collect();
                *h.text.borrow_mut() = format!("{pre}{text}{suf}");
            }
            Event::MenuCommand(_) => {}
            _ => return Handled::No,
        }
        Handled::Yes
    }
}

fn run(caller: &dyn Widget, act: Act, cx: &mut EventCx) {
    match act {
        Act::Focus(id) => cx.request_focus(caller, Some(id)),
        Act::OpenMenu => {
            let item = MenuEntry::Item {
                id: MENU_ITEM,
                title: "Item".into(),
                key: None,
                enabled: true,
            };
            cx.show_menu(caller, MenuSpec { items: vec![item] }, Point::ZERO);
        }
        Act::Panic => panic!("probe panic"),
        Act::Copy(make) => cx.set_clipboard(caller, make()),
    }
}

impl Widget for Probe {
    fn id(&self) -> NodeId {
        self.handle.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        PROBE_SIZE
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.handle.events.borrow_mut().push(ev.clone());
        let handled = self.apply(ev);
        for act in self.handle.acts_for(ev) {
            run(self, act, cx);
        }
        cx.request_redraw(self);
        handled
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let role = *self.handle.role.borrow();
        let mut node = A11yNode::new(self.handle.id, role, "Probe", b.bounds(PROBE_SIZE));
        node.states = States::FOCUSABLE | States::EDITABLE;
        let text = self.handle.text.borrow().clone();
        node.text = Some(TextInfo {
            caret: text.chars().count(),
            value: text,
            ..TextInfo::default()
        });
        Some(b.add_leaf(node))
    }
    fn perform_a11y(&mut self, _id: NodeId, _a: A11yAction, _v: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
