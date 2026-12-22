use std::cell::Cell;
use std::cmp::Ordering;
use std::rc::Rc;

use ofw_ui::{Column, LayoutCx};

use crate::actions::Actions;
use crate::grid::{amount, confirmations, label, valid, Field, Record, Records};
use crate::workspace::page;
use crate::Coin;

const EMPTY: &str = "Unspent outputs from payments you receive will appear here.";
const FIELDS: [Field; 4] = [
    Field::Label,
    Field::Amount,
    Field::Confirmations,
    Field::Status,
];
const TITLE: &str = "Coins";

pub(crate) fn missing(coin: &Coin) -> bool {
    !coin
        .label
        .as_deref()
        .is_some_and(crate::issuance::has_label)
}

pub(crate) struct Output {
    pub coin: Coin,
    pub frozen: Cell<bool>,
}

impl From<Coin> for Output {
    fn from(coin: Coin) -> Self {
        Self {
            frozen: Cell::new(coin.frozen),
            coin,
        }
    }
}

pub(crate) fn view(
    coins: &Rc<Records<Output>>,
    actions: &Actions,
    cx: &LayoutCx,
    readers: &crate::workspace::Readers,
) -> Column {
    let theme = cx.theme();
    let count = coins.rows.len();
    let unlabeled = coins.rows.iter().filter(|c| missing(&c.coin)).count();
    let (summary, ink) = match unlabeled {
        0 => (format!("{count} total"), theme.muted_text),
        1 => (format!("{count} total   /   1 needs a label"), theme.wait),
        n => (format!("{count} total   /   {n} need a label"), theme.wait),
    };
    let body = page(TITLE, summary, ink);
    let table = coins.table(TITLE, FIELDS, EMPTY, cx);
    if count == 0 {
        body.push_flex(1.0, table)
    } else {
        body.push_flex(1.0, readers.table(actions.bind(table)))
            .push(actions.footer())
    }
}

impl Output {
    fn reused(&self) -> bool {
        self.coin.reuse.is_some()
    }

    fn status(&self) -> &'static str {
        match (self.reused(), self.frozen.get()) {
            (true, true) => "Address reused (frozen)",
            (true, false) => "Address reused",
            (false, true) => "Frozen",
            (false, false) => "Available",
        }
    }
}

impl Record for Output {
    const IS_OUTPUT: bool = true;
    fn identity(&self) -> &str {
        &self.coin.outpoint
    }
    fn warning(&self, field: Field) -> Option<&str> {
        match field {
            Field::Label if missing(&self.coin) => label(&self.coin.label),
            Field::Status => self.coin.reuse.map(crate::Reuse::description),
            Field::Confirmations if self.coin.confirmations == 0 => {
                Some("This output is unconfirmed.")
            }
            _ => None,
        }
    }

    fn compare(&self, other: &Self, field: Field) -> Ordering {
        let (a, b) = (&self.coin, &other.coin);
        match field {
            Field::Label => label(&a.label).cmp(&label(&b.label)),
            Field::Amount => a.amount.cmp(&b.amount),
            Field::Confirmations => a.confirmations.cmp(&b.confirmations),
            Field::Status => self.status().cmp(other.status()),
            Field::Date => Ordering::Equal,
        }
    }

    fn text(&self, field: Field) -> String {
        match field {
            Field::Label if missing(&self.coin) => "Needs a label".into(),
            Field::Label => self.coin.label.clone().unwrap_or_default(),
            Field::Amount => amount(self.sats(), false),
            Field::Confirmations => confirmations(self.coin.confirmations),
            Field::Status => self.status().into(),
            Field::Date => String::new(),
        }
    }

    fn confirmation_count(&self) -> u32 {
        self.coin.confirmations
    }

    fn sats(&self) -> Option<i64> {
        i64::try_from(self.coin.amount).ok().and_then(valid)
    }
}
