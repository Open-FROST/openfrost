mod forms;
mod pages;
mod refresh;
mod sheets;
use super::*;
use crate::preferences::{self, Info, Preview};
use crate::receive::find;
use crate::{Connection, Factor};
use ofw_ui::{widgets::dialog::ScrollPane, Announcement, Button, TextField, Theme};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Section {
    Index,
    Backend,
    Wallet,
    Unlock,
    Display,
    About,
    Import,
    Results,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Document {
    Name,
    Card,
    Descriptor,
    Labels,
    Pin,
    Version,
    License,
    Font,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Add,
    Replace(u16),
    Remove(u16),
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Action {
    Go(Section),
    Switch,
    Option,
    Check,
    Preview,
    Read(Document),
    Warn(Document),
    Explain(Slot),
}
type Pending = Rc<Cell<Option<(NodeId, Action)>>>;

pub(super) struct Panel {
    info: Info,
    section: Section,
    ids: BTreeMap<Action, NodeId>,
    pending: Pending,
    modal: sheets::Queue,
    dirty: bool,
    next: Option<NodeId>,
    form: forms::Form,
    result: Option<Preview>,
    size: NodeId,
    motion: NodeId,
}
impl Panel {
    pub fn new(info: Info) -> Self {
        Self {
            form: forms::Form::new(&info.settings.backend),
            info,
            section: Section::Index,
            ids: BTreeMap::new(),
            pending: Default::default(),
            modal: Default::default(),
            dirty: true,
            next: None,
            result: None,
            size: NodeId::next(),
            motion: NodeId::next(),
        }
    }
    fn id(&mut self, act: Action) -> NodeId {
        *self.ids.entry(act).or_insert_with(NodeId::next)
    }
    fn button(&mut self, name: impl Into<String>, act: Action) -> Button {
        let id = self.id(act);
        let pending = self.pending.clone();
        Button::new(name).with_id(id).on_press(move |button, cx| {
            pending.set(Some((button.id(), act)));
            cx.request_layout(button);
        })
    }
    fn go(&mut self, dest: Section) {
        let from = self.section;
        if dest == Section::Backend {
            self.form = forms::Form::new(&self.info.settings.backend);
        }
        self.section = dest;
        self.dirty = true;
        self.ids.clear();
        if dest != Section::Results {
            self.result = None;
        }
        if from == Section::Import && dest == Section::Wallet {
            self.form.clear_input();
        }
        self.next = Some(match dest {
            Section::Index => self.id(Action::Go(from)),
            Section::Import => self.form.input.id,
            Section::Results => self.id(Action::Go(Section::Import)),
            Section::Wallet if from == Section::Import => self.id(Action::Go(Section::Import)),
            _ => self.id(Action::Go(Section::Index)),
        });
    }

    fn page(&mut self) -> MenuLayer {
        let page = match self.section {
            Section::Index => self.index(),
            Section::Backend => self.backend(),
            Section::Wallet => self.wallet(),
            Section::Unlock => self.unlock(),
            Section::Display => self.display(),
            Section::About => self.about(),
            Section::Import => self.import(),
            Section::Results => self.results(),
        };
        self.dirty = false;
        MenuLayer::new(ScrollPane::intrinsic(page).reveal_groups())
    }
    fn display_values(&self, root: &mut dyn Widget, theme: &Theme) {
        const PERCENT: f32 = 100.;
        if let Some(label) = find::<Label>(root, self.size) {
            label.set_text(format!("{:.0}%", theme.text_scale * PERCENT));
        }
        if let Some(label) = find::<Label>(root, self.motion) {
            label.set_text(if theme.reduced_motion {
                "Reduced"
            } else {
                "Standard"
            });
        }
    }
}

impl Workspace {
    pub(super) fn start_settings(&mut self) {
        self.panel.reset();
    }
    pub(super) fn sync_settings(&mut self, theme: &Theme) {
        let p = &mut self.panel;
        if p.dirty {
            self.layer = p.page();
            self.receive.focus = p.next.take();
        }
        if p.section == Section::Display {
            p.display_values(self.layer.background_mut(), theme);
        }
    }
    pub(super) fn settings_command(&mut self) {
        let p = &mut self.panel;
        let root = self.layer.background_mut();
        p.form.sync(root, p.section);
        let Some((id, act)) = p.pending.take() else {
            return;
        };
        if p.ids.get(&act) != Some(&id) {
            return;
        }
        match act {
            Action::Read(_) | Action::Warn(_) | Action::Explain(_) => p.modal.request(id, act),
            Action::Go(dest) => p.go(dest),
            _ => match p.submit(root, act) {
                Ok(message) => self.receive.announcement = message.map(Announcement::polite),
                Err((field, message)) => {
                    self.receive.focus = Some(field);
                    self.receive.announcement = Some(Announcement::assertive(message));
                }
            },
        }
    }
}
impl Panel {
    fn reset(&mut self) {
        self.ids.clear();
        self.section = Section::Index;
        self.dirty = true;
        self.next = None;
        self.form = forms::Form::new(&self.info.settings.backend);
        self.result = None;
        self.modal = Default::default();
        self.pending.take();
    }
}

fn column() -> Column {
    Column::new().gap(GAP).padding(Padding::xy(MARGIN, GAP))
}
fn line() -> Row {
    Row::new().align(CrossAlign::Center).gap(MARGIN)
}
fn pair(label: &str, value: Label) -> Row {
    line()
        .push_flex(1., Label::new(label).muted())
        .push(value.style(TextStyle::Strong))
}
