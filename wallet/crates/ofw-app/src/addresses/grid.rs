use std::cmp::Ordering;

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};

use crate::grid::label;
use crate::payment_code::short;
use crate::{Address, AddressState, Chain, Issuance};

const INDEX_WIDTH: f32 = 112.0;
const ADDRESS_WIDTH: f32 = 198.0;
const LABEL_WIDTH: f32 = 104.0;
const STATE_WIDTH: f32 = 140.0;
const EMPTY: &str = "Issued addresses will appear here.";
const REASON: &str = "This address received more than one payment.";

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Index,
    Address,
    Label,
    State,
}
const FIELDS: [Field; 4] = [Field::Index, Field::Address, Field::Label, Field::State];
pub(super) const LABEL_COLUMN: usize = 2;

fn column(field: Field) -> Column {
    let (title, width) = match field {
        Field::Index => ("Index", INDEX_WIDTH),
        Field::Address => ("Address", ADDRESS_WIDTH),
        Field::Label => ("Label", LABEL_WIDTH),
        Field::State => ("State", STATE_WIDTH),
    };
    Column {
        title: title.into(),
        width,
        min_width: width,
        align: Align::Left,
        sortable: true,
    }
}

// Insertion order is stable for the life of the table. Sorting moves a
// record together with its key, even for identical labels on both chains.
struct Addresses {
    rows: Vec<(usize, Address)>,
    revision: u64,
}

pub(super) fn table(book: &Issuance) -> Table {
    let rows: Vec<_> = book.addresses().cloned().enumerate().collect();
    let status = rows.is_empty().then(|| EMPTY.to_owned());
    let columns = FIELDS.into_iter().map(column).collect();
    Table::new(columns, Box::new(Addresses { rows, revision: 0 }))
        .with_name("Addresses")
        .status(status)
}

impl TableModel for Addresses {
    fn rows(&self) -> usize {
        self.rows.len()
    }
    fn revision(&self) -> u64 {
        self.revision
    }
    fn row_key(&self, row: usize) -> u64 {
        self.rows[row].0 as u64
    }

    fn cell(&self, row: usize, col: usize) -> String {
        let a = &self.rows[row].1;
        match FIELDS[col] {
            Field::Index => index(a),
            Field::Address => a.address.into(),
            Field::Label => label(&a.label).unwrap_or("No label").into(),
            Field::State => state(a).into(),
        }
    }

    fn display_cell(&self, row: usize, col: usize) -> String {
        match FIELDS[col] {
            Field::Address => short(self.rows[row].1.address),
            _ => self.cell(row, col),
        }
    }

    fn cell_warning(&self, row: usize, col: usize) -> Option<&str> {
        (FIELDS[col] == Field::State && self.rows[row].1.state == AddressState::Reused)
            .then_some(REASON)
    }

    fn sort(&mut self, col: usize, ascending: bool) {
        self.rows.sort_by(|(_, a), (_, b)| {
            let order = compare(a, b, FIELDS[col]);
            if ascending {
                order
            } else {
                order.reverse()
            }
        });
        self.revision = self.revision.wrapping_add(1);
    }
}

pub(super) fn index(a: &Address) -> String {
    let chain = match a.chain {
        Chain::Receive => "Receive",
        Chain::Change => "Change",
    };
    format!("{chain} {}", a.index)
}

fn state(a: &Address) -> &'static str {
    match a.state {
        AddressState::Open => "Open request",
        AddressState::Used => "Used",
        AddressState::Reused => "Address reused",
    }
}

fn compare(a: &Address, b: &Address, field: Field) -> Ordering {
    match field {
        Field::Index => (a.chain, a.index).cmp(&(b.chain, b.index)),
        Field::Address => a.address.cmp(b.address),
        Field::Label => label(&a.label).cmp(&label(&b.label)),
        Field::State => state(a).cmp(state(b)),
    }
}
