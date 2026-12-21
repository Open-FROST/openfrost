mod form;
mod layout;
pub(crate) use layout::stack;

use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    Announcement, Button, Column, CrossAlign, Label, NodeId, Row, TextField, TextStyle, Theme,
    Widget,
};

use crate::payment_code::{groups, ReceivingAddress, Symbol};
use crate::workspace::{child, page};
use crate::{Address, Chain, Issuance, NetworkKind};

const NOTE: &str = "Use this address for one payment.";
const GAP: f32 = 12.0;
const COLUMN_GAP: f32 = 24.0;

#[derive(Clone)]
enum Command {
    Fill(String),
    Create,
    Issued(u32),
    Activate(usize),
    Selected,
    New,
}

pub(crate) struct Receive {
    pub readers: crate::workspace::Readers,
    pub book: Issuance,
    pub signet: bool,
    pending: Rc<Cell<Option<Command>>>,
    shown: Option<u32>,
    dirty: bool,
    stacked: bool,
    controls: layout::Controls,
    hint: Option<NodeId>,
    correctable: bool,
    composing: bool,
    reopen: Option<NodeId>,
    selected: Option<u32>,
    pub focused: Option<NodeId>,
    pub focus: Option<NodeId>,
    pub announcement: Option<Announcement>,
}

impl Receive {
    pub fn new(book: Issuance, network: NetworkKind) -> Self {
        Self {
            book,
            readers: Default::default(),
            signet: network == NetworkKind::Signet,
            pending: Rc::default(),
            shown: None,
            dirty: false,
            stacked: false,
            controls: layout::Controls::new(),
            hint: None,
            correctable: false,
            composing: false,
            reopen: None,
            selected: None,
            focused: None,
            focus: None,
            announcement: None,
        }
    }

    pub fn start(&mut self, theme: &Theme) -> Column {
        self.pending.take();
        self.shown = None;
        self.controls = layout::Controls::new();
        self.dirty = false;
        if self.signet {
            self.form(theme)
        } else {
            page(
                "Receive",
                "Only available on signet in this demo.".into(),
                theme.wait,
            )
        }
    }

    pub fn changed(&mut self, index: u32, view: &mut dyn Widget) {
        if self.shown == Some(index) {
            self.dirty = true;
        } else if self.shown.is_none() {
            form::remove_paid(view, index);
        }
    }

    fn button(&self, name: &str, command: Command) -> Button {
        let pending = self.pending.clone();
        Button::new(name).on_press(move |button, cx| {
            pending.set(Some(command.clone()));
            cx.request_layout(button);
        })
    }

    pub fn sync(&mut self, view: &mut dyn Widget, theme: &Theme) -> Option<Column> {
        if !self.signet {
            return None;
        }
        let transition = std::mem::take(&mut self.dirty);
        if transition || (self.shown.is_some() && self.stacked != layout::stack(theme)) {
            self.pending.take();
            return self.detail(self.shown?, theme, transition);
        }
        let selected = selection(view);
        if self.selected != selected {
            self.selected = selected;
            if let Some(button) = self.reopen.and_then(|id| find::<Button>(view, id)) {
                // Invalidate any held press on the previous request.
                *button = self
                    .button("Reopen request", Command::Selected)
                    .with_id(button.id())
                    .disabled(selected.is_none());
                if selected.is_none() && self.focused == Some(button.id()) {
                    self.focus = child::<Table>(view).map(|t| t.id());
                }
            }
        }
        let command = self.pending.take()?;
        self.run(command, view, theme, selected)
    }

    fn run(
        &mut self,
        command: Command,
        view: &mut dyn Widget,
        theme: &Theme,
        selected: Option<u32>,
    ) -> Option<Column> {
        let index = match command {
            Command::New => return Some(self.focus_form(theme)),
            Command::Fill(label) => {
                let field = child::<TextField>(view)?;
                field.set_value(label);
                self.focus = Some(field.id());
                self.clear_error(view);
                return None;
            }
            Command::Create => return None,
            Command::Issued(index) => index,
            Command::Activate(row) => {
                u32::try_from(child::<Table>(view)?.model().row_key(row)).ok()?
            }
            Command::Selected => selected?,
        };
        let request = self.book.get(Chain::Receive, index)?.request_id?;
        self.book.reopen(request)?;
        self.focus = Some(self.controls.copy);
        self.detail(index, theme, false)
    }

    fn focus_form(&mut self, theme: &Theme) -> Column {
        let mut view = self.start(theme);
        self.focus = child::<TextField>(&mut view).map(|field| field.id());
        view
    }

    fn detail(&mut self, index: u32, theme: &Theme, transition: bool) -> Option<Column> {
        let entry = self.book.get(Chain::Receive, index)?;
        let summary = format!("Request {}", index + 1);
        let label = entry.label.as_deref()?;
        let body = page("Receive", summary, theme.muted_text).push(self.private_label(label));
        let new = self
            .button("New request", Command::New)
            .with_id(self.controls.new);
        self.stacked = layout::stack(theme);
        self.shown = Some(index);
        self.reopen = None;
        self.hint = None;
        if let Some(uri) = self.book.payment_uri(entry.request_id?) {
            let copy = copy_button(entry.address).with_id(self.controls.copy);
            let read = read_button(entry.address).with_id(self.controls.read);
            if self.stacked {
                return Some(layout::stacked(body, entry, &uri, copy, read, new));
            }
            Some(
                body.push(payment(entry, &uri))
                    .push(buttons(copy, read, new)),
            )
        } else {
            Some(self.paid(body, entry.confirmed, theme, new, transition))
        }
    }

    fn paid(
        &mut self,
        body: Column,
        confirmed: bool,
        theme: &Theme,
        new: Button,
        transition: bool,
    ) -> Column {
        let text = receipt(confirmed);
        if transition {
            self.announcement = Some(Announcement::polite(text));
            if self
                .focused
                .is_some_and(|id| id == self.controls.copy || id == self.controls.read)
            {
                self.focus = Some(new.id());
            }
        }
        layout::paid(body, text, theme, new)
    }
}

fn receipt(confirmed: bool) -> &'static str {
    if confirmed {
        "Payment received"
    } else {
        "Payment detected"
    }
}

fn payment(entry: &Address, uri: &str) -> Row {
    let content = Column::new()
        .gap(GAP)
        .push(
            Label::new("Receiving address")
                .style(TextStyle::Strong)
                .decorative(true),
        )
        .push(ReceivingAddress::new(entry.address))
        .push(Label::new(NOTE));
    let row = Row::new().gap(COLUMN_GAP).align(CrossAlign::Center);
    let row = match Symbol::encode(uri, entry.address) {
        Some(code) => row.push(code),
        None => row.push(Label::new("QR unavailable")),
    };
    row.push_flex(1.0, content)
}

fn copy_button(address: &'static str) -> Button {
    Button::new("Copy full receiving address")
        .description(NOTE)
        .primary()
        .on_press(move |button, cx| {
            cx.set_clipboard(button, address.into());
            cx.announce(
                button,
                Announcement::polite(format!("Address copied. {NOTE}")),
            );
        })
}

pub(crate) fn read_button(address: &str) -> Button {
    let text = groups(address);
    Button::new("Read as character groups").on_press(move |button, cx| {
        cx.announce(button, Announcement::polite(text.clone()));
    })
}

fn selection(view: &mut dyn Widget) -> Option<u32> {
    let key = child::<Table>(view)?.single_selected_key()?;
    u32::try_from(key).ok()
}

pub(crate) fn find<T: Widget>(view: &mut dyn Widget, id: NodeId) -> Option<&mut T> {
    if view.id() == id {
        return (view as &mut dyn std::any::Any).downcast_mut::<T>();
    }
    view.children_mut()
        .into_iter()
        .find_map(|child| find(child, id))
}

fn buttons(copy: Button, read: Button, new: Button) -> Row {
    Row::new().gap(GAP).push(copy).push(read).push(new)
}
