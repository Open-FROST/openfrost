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
    Activate(usize),
    Selected,
    New,
}

pub(crate) struct Receive {
    pub book: Issuance,
    pub signet: bool,
    pending: Rc<Cell<Option<Command>>>,
    shown: Option<u32>,
    dirty: bool,
    stacked: bool,
    invalid_hint: Option<NodeId>,
    reopen: Option<NodeId>,
    selected: Option<u32>,
    pub focus: Option<NodeId>,
    pub announcement: Option<Announcement>,
}

impl Receive {
    pub fn new(book: Issuance, network: NetworkKind) -> Self {
        Self {
            book,
            signet: network == NetworkKind::Signet,
            pending: Rc::default(),
            shown: None,
            dirty: false,
            stacked: false,
            invalid_hint: None,
            reopen: None,
            selected: None,
            focus: None,
            announcement: None,
        }
    }

    pub fn start(&mut self, theme: &Theme) -> Column {
        self.pending.take();
        self.shown = None;
        self.dirty = false;
        if self.signet {
            self.form(theme, "", None)
        } else {
            page(
                "Receive",
                "Only available on signet in this demo.".into(),
                theme.wait,
            )
        }
    }

    pub fn changed(&mut self, index: u32) {
        if self.signet && self.shown.is_none_or(|i| index == i) {
            self.dirty = true;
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
        if std::mem::take(&mut self.dirty)
            || (self.shown.is_some() && self.stacked != layout::stack(theme))
        {
            self.pending.take();
            return self.refresh(view, theme);
        }
        let selected = selection(view);
        if self.selected != selected {
            self.selected = selected;
            if let Some(button) = self.reopen.and_then(|id| find::<Button>(view, id)) {
                // Invalidate any held press on the previous request.
                *button = self
                    .button("Reopen request", Command::Selected)
                    .disabled(selected.is_none());
                self.reopen = Some(button.id());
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
            Command::New => {
                let form = self.start(theme);
                return Some(self.focus_form(form));
            }
            Command::Fill(label) => {
                let field = child::<TextField>(view)?;
                field.set_value(label);
                self.focus = Some(field.id());
                self.clear_error(view);
                return None;
            }
            Command::Create => return self.create(view, theme),
            Command::Activate(row) => {
                u32::try_from(child::<Table>(view)?.model().row_key(row)).ok()?
            }
            Command::Selected => selected?,
        };
        let request = self.book.get(Chain::Receive, index)?.request_id?;
        self.book.reopen(request)?;
        self.detail(index, theme)
    }

    fn create(&mut self, view: &mut dyn Widget, theme: &Theme) -> Option<Column> {
        let draft = child::<TextField>(view)?.value();
        match self.book.open(draft) {
            Ok(entry) => {
                let index = entry.index;
                self.detail(index, theme)
            }
            Err(error) => {
                let form = self.form(theme, draft, Some(error));
                Some(self.focus_form(form))
            }
        }
    }

    fn refresh(&mut self, view: &mut dyn Widget, theme: &Theme) -> Option<Column> {
        if let Some(index) = self.shown {
            return self.detail(index, theme);
        }
        let draft = child::<TextField>(view)?.value();
        let form = self.form(theme, draft, None);
        Some(self.focus_form(form))
    }

    fn focus_form(&mut self, mut view: Column) -> Column {
        self.focus = child::<TextField>(&mut view).map(|field| field.id());
        view
    }

    fn detail(&mut self, index: u32, theme: &Theme) -> Option<Column> {
        let entry = self.book.get(Chain::Receive, index)?;
        let summary = format!("Request {}", index + 1);
        let label = entry.label.as_deref()?;
        let mut body = page("Receive", summary, theme.muted_text)
            .push(Label::new(format!("Private label   /   {label}")));
        let new = self.button("New request", Command::New);
        self.stacked = layout::stack(theme);
        self.shown = Some(index);
        self.reopen = None;
        self.invalid_hint = None;
        if let Some(uri) = self.book.payment_uri(entry.request_id?) {
            let copy = copy_button(entry.address);
            self.focus = Some(copy.id());
            if self.stacked {
                return Some(layout::stacked(body, entry, &uri, copy, new));
            }
            body = body
                .push(payment(entry, &uri))
                .push(buttons(copy, entry.address, new));
        } else {
            let text = receipt(entry.confirmed);
            self.announcement = Some(Announcement::polite(text));
            self.focus = Some(new.id());
            body = layout::paid(body, text, theme, new);
        }
        Some(body)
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
        .primary()
        .on_press(move |button, cx| {
            cx.set_clipboard(button, address.into());
            cx.announce(
                button,
                Announcement::polite(format!("Address copied. {NOTE}")),
            );
        })
}

fn read_button(address: &'static str) -> Button {
    Button::new("Read as character groups").on_press(move |button, cx| {
        cx.announce(button, Announcement::polite(groups(address)));
    })
}

fn selection(view: &mut dyn Widget) -> Option<u32> {
    let key = child::<Table>(view)?.single_selected_key()?;
    u32::try_from(key).ok()
}

fn find<T: Widget>(view: &mut dyn Widget, id: NodeId) -> Option<&mut T> {
    if view.id() == id {
        return (view as &mut dyn std::any::Any).downcast_mut::<T>();
    }
    view.children_mut()
        .into_iter()
        .find_map(|child| find(child, id))
}

fn buttons(copy: Button, address: &'static str, new: Button) -> Row {
    Row::new()
        .gap(GAP)
        .push(copy)
        .push(read_button(address))
        .push(new)
}
