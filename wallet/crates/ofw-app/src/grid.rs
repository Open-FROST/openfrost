use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{format_btc_sats, format_grouped_u64, MAX_BTC_SATS};

const DATE_WIDTH: f32 = 91.0;
const LABEL_WIDTH: f32 = 54.0;
const AMOUNT_WIDTH: f32 = 136.0;
const CONFIRMATIONS_WIDTH: f32 = 132.0;
const STATUS_WIDTH: f32 = 176.0;

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Field {
    Date,
    Label,
    Amount,
    Confirmations,
    Status,
}

impl Field {
    fn column(self) -> Column {
        let (title, width, align) = match self {
            Self::Date => ("Date", DATE_WIDTH, Align::Left),
            Self::Label => ("Label", LABEL_WIDTH, Align::Left),
            Self::Amount => ("Amount", AMOUNT_WIDTH, Align::Right),
            Self::Confirmations => ("Confirmations", CONFIRMATIONS_WIDTH, Align::Left),
            Self::Status => ("Status", STATUS_WIDTH, Align::Left),
        };
        Column {
            title: title.into(),
            width,
            min_width: width,
            align,
            sortable: true,
        }
    }
}

pub(crate) trait Record {
    const IS_OUTPUT: bool = false;
    fn identity(&self) -> &str;
    fn compare(&self, other: &Self, field: Field) -> Ordering;
    fn text(&self, field: Field) -> String;
    fn confirmation_count(&self) -> u32;
    fn sats(&self) -> Option<i64>;
    fn warning(&self, field: Field) -> Option<&str>;
}

pub(crate) struct Records<T> {
    pub rows: Vec<T>,
    keys: Vec<u64>,
    slots: BTreeMap<u64, usize>,
    revision: Cell<u64>,
}

impl<T: Record + 'static> Records<T> {
    pub fn new(rows: Vec<T>) -> Rc<Self> {
        // Table keys are narrower than txids. Resolve collisions in identifier
        // order so reordering the snapshot cannot move a key to another row.
        let mut keys = vec![0; rows.len()];
        let mut slots = BTreeMap::new();
        let mut ids: Vec<_> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.identity(), i))
            .collect();
        ids.sort_unstable();
        for (id, slot) in ids {
            let mut hash = DefaultHasher::new();
            id.hash(&mut hash);
            let mut key = hash.finish();
            while slots.contains_key(&key) {
                key = key.wrapping_add(1);
            }
            keys[slot] = key;
            slots.insert(key, slot);
        }
        Rc::new(Self {
            keys,
            slots,
            rows,
            revision: Cell::new(0),
        })
    }

    pub fn slot(&self, key: u64) -> Option<usize> {
        self.slots.get(&key).copied()
    }

    pub fn changed(&self) {
        self.revision.set(self.revision.get().wrapping_add(1));
    }

    fn widest(&self, field: Field, cx: &ofw_ui::LayoutCx) -> String {
        self.rows
            .iter()
            .map(|row| row.text(field))
            .map(|value| (cx.measure_line(&value, ofw_ui::TextStyle::Body).w, value))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, value)| value)
            .unwrap_or_default()
    }

    pub fn table(
        self: &Rc<Self>,
        title: &str,
        fields: [Field; 4],
        empty: &str,
        cx: &ofw_ui::LayoutCx,
    ) -> Table {
        let data = Grid {
            // Counts and amounts stay fixed for the life of this snapshot.
            amount_sample: self.widest(Field::Amount, cx),
            // Two wide glyphs leave room for the confirmation icon.
            confirmation_sample: format!("MM{}", self.widest(Field::Confirmations, cx)),
            source: self.clone(),
            order: (0..self.rows.len()).collect(),
            positions: (0..self.rows.len()).collect(),
            fields,
        };
        let columns = fields.into_iter().map(Field::column).collect();
        Table::new(columns, Box::new(data))
            .scrollable_columns(usize::from(fields[0] == Field::Date))
            .with_name(title)
            .status(self.rows.is_empty().then(|| empty.to_owned()))
    }
}

// The inverse permutation avoids scanning the table for each selected key.
struct Grid<T> {
    amount_sample: String,
    confirmation_sample: String,
    source: Rc<Records<T>>,
    order: Vec<usize>,
    positions: Vec<usize>,
    fields: [Field; 4],
}

impl<T: Record + 'static> TableModel for Grid<T> {
    fn rows(&self) -> usize {
        self.order.len()
    }

    fn row_key(&self, row: usize) -> u64 {
        self.source.keys[self.order[row]]
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        self.positions.get(self.source.slot(key)?).copied()
    }

    fn revision(&self) -> u64 {
        self.source.revision.get()
    }

    fn cell(&self, row: usize, col: usize) -> String {
        self.source.rows[self.order[row]].text(self.fields[col])
    }

    fn confirmations_are_outputs(&self) -> bool {
        T::IS_OUTPUT
    }
    fn confirmations(&self, row: usize, col: usize) -> Option<u32> {
        (self.fields[col] == Field::Confirmations)
            .then(|| self.source.rows[self.order[row]].confirmation_count())
    }

    fn column_sample(&self, col: usize) -> String {
        match self.fields[col] {
            Field::Amount => self.amount_sample.clone(),
            Field::Status => "Address reused (frozen)".into(),
            Field::Confirmations => self.confirmation_sample.clone(),
            Field::Date => "M0000-00-00".into(),
            _ => String::new(),
        }
    }

    fn cell_integer(&self, row: usize, col: usize) -> Option<i64> {
        if self.fields[col] == Field::Amount {
            self.source.rows[self.order[row]].sats()
        } else {
            None
        }
    }

    fn cell_warning(&self, row: usize, col: usize) -> Option<&str> {
        self.source.rows[self.order[row]].warning(self.fields[col])
    }

    fn sort(&mut self, col: usize, ascending: bool) {
        let rows = &self.source.rows;
        let field = self.fields[col];
        self.order.sort_by(|&i, &j| {
            let order = rows[i].compare(&rows[j], field);
            if ascending {
                order
            } else {
                order.reverse()
            }
        });
        for (row, &slot) in self.order.iter().enumerate() {
            self.positions[slot] = row;
        }
        self.source.changed();
    }
}

pub(crate) fn confirmations(n: u32) -> String {
    if n == 0 {
        "Waiting".into()
    } else {
        format!("Confirmed {}", format_grouped_u64(n.into()))
    }
}

pub(crate) fn amount(sats: Option<i64>, signed: bool) -> String {
    let Some(value) = sats else {
        return "Amount invalid".into();
    };
    let sign = if value < 0 {
        "-"
    } else if signed && value > 0 {
        "+"
    } else {
        ""
    };
    format!("{sign}{}", format_btc_sats(value.unsigned_abs()))
}

pub(crate) fn valid(sats: i64) -> Option<i64> {
    (sats.unsigned_abs() <= MAX_BTC_SATS).then_some(sats)
}

pub(crate) fn label(source: &Option<String>) -> Option<&str> {
    // Keep controls and line separators for the toolkit to display and name.
    source.as_deref().filter(|s| {
        s.chars()
            .any(|c| !c.is_whitespace() || c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    })
}
