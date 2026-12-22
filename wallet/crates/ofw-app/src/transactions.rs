use std::cmp::Ordering;

use ofw_ui::{Column, LayoutCx};

use crate::grid::{amount, confirmations, label, valid, Field, Record, Records};
use crate::workspace::page;
use crate::Transaction;

const EMPTY: &str = "Incoming and outgoing payments will appear here.";
const FIELDS: [Field; 4] = [
    Field::Date,
    Field::Label,
    Field::Amount,
    Field::Confirmations,
];
const TITLE: &str = "Transactions";

pub(crate) fn view(
    history: &std::rc::Rc<Records<Transaction>>,
    cx: &LayoutCx,
    readers: &crate::workspace::Readers,
) -> Column {
    let theme = cx.theme();
    let count = history.rows.len();
    let pending = history
        .rows
        .iter()
        .filter(|tx| tx.confirmations == 0)
        .count();
    let (summary, ink) = if pending > 0 {
        (format!("{count} total   /   {pending} waiting"), theme.wait)
    } else {
        (format!("{count} total"), theme.muted_text)
    };
    page(TITLE, summary, ink).push_flex(1.0, readers.table(history.table(TITLE, FIELDS, EMPTY, cx)))
}

impl Record for Transaction {
    fn identity(&self) -> &str {
        &self.txid
    }
    fn warning(&self, field: Field) -> Option<&str> {
        (field == Field::Confirmations && self.confirmations == 0)
            .then_some("This transaction is unconfirmed.")
    }

    fn compare(&self, other: &Self, field: Field) -> Ordering {
        match field {
            Field::Date => self.time.cmp(&other.time),
            Field::Label => label(&self.label).cmp(&label(&other.label)),
            Field::Amount => self.net.cmp(&other.net),
            Field::Confirmations => self.confirmations.cmp(&other.confirmations),
            Field::Status => Ordering::Equal,
        }
    }

    fn text(&self, field: Field) -> String {
        match field {
            Field::Date => self
                .time
                .split_once('T')
                .map_or(self.time.as_str(), |t| t.0)
                .into(),
            Field::Label => label(&self.label).unwrap_or("No label").into(),
            Field::Amount => amount(self.sats(), true),
            Field::Confirmations => confirmations(self.confirmations),
            Field::Status => String::new(),
        }
    }

    fn confirmation_count(&self) -> u32 {
        self.confirmations
    }

    fn sats(&self) -> Option<i64> {
        valid(self.net)
    }
}
