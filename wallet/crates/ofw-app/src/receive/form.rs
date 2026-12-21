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
    pub(super) fn form(&mut self, theme: &Theme, draft: &str, error: Option<IssueError>) -> Column {
        let hint = self.message(error, theme);
        self.invalid_hint = (error == Some(IssueError::Label)).then_some(hint.id());
        let mut view = page("Receive", "New request".into(), theme.muted_text)
            .push(hint)
            .push(self.input(draft, error));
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

    pub(crate) fn clear_error(&mut self, view: &mut dyn Widget) {
        let Some(id) = self.invalid_hint else { return };
        let Some(field) = crate::workspace::child::<TextField>(view) else {
            return;
        };
        if valid_label(field.value()) {
            field.set_invalid(false);
            if let Some(hint) = super::find::<Label>(view, id) {
                hint.set_text(HINT);
            }
            self.invalid_hint = None;
        }
    }

    fn message(&self, error: Option<IssueError>, theme: &Theme) -> Label {
        let message = match error {
            None => return Label::new(HINT).muted(),
            Some(IssueError::Label) => {
                return Label::new(format!("Enter a visible label of up to {MAX_REQUEST_LABEL} characters for this payment.")).muted();
            }
            Some(IssueError::Exhausted) => "No fresh demo addresses remain.".to_owned(),
        };
        Label::new(message).color(theme.wait)
    }

    fn input(&self, draft: &str, error: Option<IssueError>) -> Row {
        let field = TextField::new()
            .with_name("Payment label")
            .placeholder("What is this payment for?")
            .required(true)
            .fill_width()
            .invalid(error == Some(IssueError::Label))
            .with_value(draft);
        Row::new()
            .align(CrossAlign::Center)
            .gap(GAP)
            .push_flex(1.0, field)
            .push(self.button("Create request", Command::Create).primary())
    }

    fn recent(&self) -> Option<Row> {
        let mut labels = Vec::new();
        for label in self.book.recent_labels().filter(|s| valid_label(s)) {
            if !labels.contains(&label) {
                labels.push(label);
            }
            if labels.len() == RECENTS {
                break;
            }
        }
        if labels.is_empty() {
            return None;
        }
        let mut row = Row::new()
            .gap(GAP)
            .align(CrossAlign::Center)
            .push(Label::new("Recent").muted());
        for label in labels {
            let name = format!("Use label “{label}”");
            row = row.push_flex(1.0, self.button(&name, Command::Fill(label.into())));
        }
        Some(row)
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
