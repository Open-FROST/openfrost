use ofw_ui::widgets::table::{Align, Column as Field, Table, TableModel};
use ofw_ui::{Column, CrossAlign, Label, Row, TextField, TextStyle, Theme, Widget};

use super::{Command, Receive};
use crate::issuance::valid_label;
use crate::workspace::page;
use crate::{Address, IssueError, MAX_REQUEST_LABEL};

const GAP: f32 = 8.0;
const RECENTS: usize = 2;
const INDEX_WIDTH: f32 = 132.0;
const LABEL_WIDTH: f32 = 160.0;
const HINT: &str = "Payment label   /   Only visible in this wallet";
const EMPTY: &str = "Unpaid requests will appear here.";

impl Receive {
    pub(super) fn form(&mut self, theme: &Theme) -> Column {
        let hint = Label::new(HINT).muted();
        self.hint = Some(hint.id());
        self.correctable = false;
        let mut view = page("Receive", "New request".into(), theme.muted_text)
            .push(hint)
            .push(self.input());
        if let Some(recent) = self.recent() {
            view = view.push(recent);
        }
        let reopen = self
            .button("Reopen request", Command::Selected)
            .disabled(true);
        self.reopen = Some(reopen.id());
        self.selected = None;
        let header = Row::new()
            .align(CrossAlign::Center)
            .push_flex(1.0, Label::new("Open requests").style(TextStyle::Strong))
            .push(reopen);
        view.push(header).push_flex(1.0, self.list())
    }

    // Drain before layout so the submitting event carries the error speech.
    pub(crate) fn prepare_form(&mut self, view: &mut dyn Widget) {
        self.clear_error(view);
        let Some(command) = self.pending.take() else {
            return;
        };
        if !matches!(command, Command::Create) {
            self.pending.set(Some(command));
            return;
        }
        self.submit(view);
    }

    fn submit(&mut self, view: &mut dyn Widget) {
        let Some(id) = self.hint else { return };
        let Some(field) = crate::workspace::child::<TextField>(view) else {
            return;
        };
        self.composing = field.has_preedit();
        let (message, retry) = if self.composing {
            ("Finish entering the label first.".to_owned(), true)
        } else {
            match self.book.open(field.value()) {
                Ok(entry) => return self.pending.set(Some(Command::Issued(entry.index))),
                Err(IssueError::PrivateKeyRefused) => (crate::REFUSED.to_owned(), true),
                Err(IssueError::Label) => (requirement(), true),
                Err(IssueError::Exhausted) => ("No fresh demo addresses remain.".to_owned(), false),
            }
        };
        self.correctable = retry;
        self.focus = Some(field.id());
        field.set_invalid(retry);
        field.set_described_by(Some(id));
        self.message(view, id, &message, true);
        self.announcement = Some(ofw_ui::Announcement::polite(message));
    }

    pub(crate) fn clear_error(&mut self, view: &mut dyn Widget) {
        if !self.correctable {
            return;
        }
        let Some(id) = self.hint else { return };
        let Some(field) = crate::workspace::child::<TextField>(view) else {
            return;
        };
        if field.has_preedit() {
            return;
        }
        if self.composing && !valid_label(field.value()) {
            self.composing = false;
            self.message(view, id, &requirement(), true);
            return;
        }
        if valid_label(field.value()) {
            field.set_invalid(false);
            field.set_described_by(None);
            self.message(view, id, HINT, false);
            self.correctable = false;
        }
    }

    fn message(&self, view: &mut dyn Widget, id: ofw_ui::NodeId, text: &str, error: bool) {
        if let Some(hint) = super::find::<Label>(view, id) {
            hint.set_text(text);
            hint.set_hint_error(error);
        }
    }

    fn input(&self) -> Row {
        let field = TextField::new()
            .with_name("Payment label")
            .placeholder("What is this payment for?")
            .required(true)
            .fill_width();
        Row::new()
            .align(CrossAlign::Center)
            .gap(GAP)
            .push_flex(1.0, field)
            .push(self.button("Create request", Command::Create).primary())
    }

    pub(super) fn private_label(&self, label: &str) -> Row {
        Row::new()
            .align(CrossAlign::Center)
            .gap(GAP)
            .push_flex(
                1.,
                Label::new(format!("Private label   /   {label}")).preview(),
            )
            .push(
                self.readers
                    .button("Read label", "Payment label", label)
                    .with_id(self.controls.label),
            )
    }
    fn recent(&self) -> Option<Row> {
        let mut seen = std::collections::BTreeSet::new();
        let mut row = Row::new().gap(GAP).align(CrossAlign::Center);
        for (n, label) in self.book.recent_labels().filter(|(_, s)| valid_label(s)) {
            if !seen.insert(label) {
                continue;
            }
            let name = format!("Use {n} · {label}");
            row = row
                .push_flex(1., self.button(&name, Command::Fill(label.into())))
                .push(
                    self.readers
                        .button(format!("Read {n}"), "Payment label", label),
                );
            if seen.len() == RECENTS {
                break;
            }
        }
        (!seen.is_empty()).then_some(row)
    }
    fn list(&self) -> Table {
        let list = OpenList(self.book.open_requests().cloned().collect(), 0);
        let status = list.0.is_empty().then(|| EMPTY.to_owned());
        let fields = vec![column("Request", INDEX_WIDTH), column("Label", LABEL_WIDTH)];
        let pending = self.pending.clone();
        Table::new(fields, Box::new(list))
            .scrollable_columns(1)
            .with_name("Open requests")
            .status(status)
            .relayout_on_input(true)
            .on_activate(move |row| pending.set(Some(Command::Activate(row))))
    }
}

fn column(title: &str, width: f32) -> Field {
    Field {
        title: title.into(),
        width,
        min_width: width,
        align: Align::Left,
        sortable: false,
    }
}

struct OpenList(Vec<Address>, u64);

pub(super) fn remove_paid(view: &mut dyn Widget, index: u32) {
    let Some(table) = crate::workspace::child::<Table>(view) else {
        return;
    };
    let Some(list) = (table.model_mut() as &mut dyn std::any::Any).downcast_mut::<OpenList>()
    else {
        return;
    };
    let Some(row) = list.row_for_key(index.into()) else {
        return;
    };
    list.0.remove(row);
    list.1 = list.1.wrapping_add(1);
    if list.0.is_empty() {
        table.set_status(Some(EMPTY.into()));
    }
}

impl TableModel for OpenList {
    fn rows(&self) -> usize {
        self.0.len()
    }
    fn revision(&self) -> u64 {
        self.1
    }
    fn row_key(&self, row: usize) -> u64 {
        self.0[row].index.into()
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        self.0
            .binary_search_by(|a| key.cmp(&u64::from(a.index)))
            .ok()
    }
    fn cell(&self, row: usize, col: usize) -> String {
        let entry = &self.0[row];
        if col == 0 {
            format!("Request {}", entry.index + 1)
        } else {
            entry.label.clone().unwrap_or_default()
        }
    }

    fn sort(&mut self, _: usize, _: bool) {}
}

fn requirement() -> String {
    format!("Enter a visible label (up to {MAX_REQUEST_LABEL} characters).")
}
