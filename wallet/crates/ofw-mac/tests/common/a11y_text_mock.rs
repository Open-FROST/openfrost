//! Shared `TableModel` and text mock widget for macOS table and text accessibility tests.

use std::cell::RefCell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column as TableCol, Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Event, EventCx, Handled, LayoutCx,
    NodeId, PaintCx, Rect, Role, Size, States, TextInfo, Widget,
};

pub struct ThousandRowModel {
    pub count: usize,
    rev: u64,
    descending: bool,
}

impl ThousandRowModel {
    pub fn new(count: usize) -> ThousandRowModel {
        ThousandRowModel {
            count,
            rev: 1,
            descending: false,
        }
    }
}

impl TableModel for ThousandRowModel {
    fn rows(&self) -> usize {
        self.count
    }
    fn revision(&self) -> u64 {
        self.rev
    }
    fn row_key(&self, row: usize) -> u64 {
        let idx = if self.descending {
            self.count - 1 - row
        } else {
            row
        };
        (idx as u64) + 1
    }
    fn row_for_key(&self, key: u64) -> Option<usize> {
        let idx = key.checked_sub(1)? as usize;
        if idx >= self.count {
            return None;
        }
        Some(if self.descending {
            self.count - 1 - idx
        } else {
            idx
        })
    }
    fn cell(&self, row: usize, col: usize) -> String {
        let id = self.row_key(row) - 1;
        if col == 0 {
            format!("Row-{id}")
        } else {
            format!("Val-{id}")
        }
    }
    fn sort(&mut self, _col: usize, ascending: bool) {
        self.descending = !ascending;
        self.rev += 1;
    }
}

pub fn make_thousand_row_table(id: NodeId) -> Table {
    let cols = vec![
        TableCol {
            title: "Name".into(),
            width: 180.0,
            min_width: 60.0,
            align: Align::Left,
            sortable: true,
        },
        TableCol {
            title: "Amount".into(),
            width: 180.0,
            min_width: 60.0,
            align: Align::Right,
            sortable: false,
        },
    ];
    Table::new(cols, Box::new(ThousandRowModel::new(1000)))
        .with_id(id)
        .with_name("Transactions")
}

pub struct TextMock {
    pub id: NodeId,
    pub role: Role,
    pub read_only: bool,
    pub info: TextInfo,
    pub log: Rc<RefCell<Vec<A11yAction>>>,
}

impl TextMock {
    pub fn plain(
        id: NodeId,
        value: &str,
        read_only: bool,
    ) -> (TextMock, Rc<RefCell<Vec<A11yAction>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let bounds = value
            .chars()
            .enumerate()
            .map(|(i, _)| Rect::new(10.0 + (i as f32) * 10.0, 10.0, 10.0, 20.0))
            .collect();
        let mock = TextMock {
            id,
            role: Role::TextField,
            read_only,
            info: TextInfo {
                value: value.into(),
                selection: (0, 0),
                caret: 0,
                marked_range: None,
                attributes: Vec::new(),
                char_bounds: bounds,
            },
            log: log.clone(),
        };
        (mock, log)
    }
}

impl Widget for TextMock {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, _cx: &mut LayoutCx, _max: Size) -> Size {
        Size::new(240.0, 40.0)
    }
    fn paint(&self, _cx: &mut PaintCx) {}
    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }
    fn focusable(&self) -> bool {
        true
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        let mut node = A11yNode::new(self.id, self.role, "Text", b.bounds(Size::new(240.0, 40.0)));
        node.states = States::FOCUSABLE | States::EDITABLE;
        if self.read_only {
            node.states.insert(States::READ_ONLY);
        }
        node.actions.set_text = !self.read_only;
        node.text = Some(self.info.clone());
        Some(b.add_leaf(node))
    }
    fn perform_a11y(
        &mut self,
        id: NodeId,
        action: A11yAction,
        _v: Option<A11yValue>,
    ) -> A11yResult {
        if id != self.id {
            return A11yResult::Unsupported;
        }
        match action {
            A11yAction::SetCaret(pos) => {
                self.info.caret = pos;
                self.info.selection = (pos, pos);
                self.log.borrow_mut().push(A11yAction::SetCaret(pos));
                A11yResult::Handled
            }
            A11yAction::SetSelection(s, e) => {
                self.info.selection = (s, e);
                self.info.caret = e;
                self.log.borrow_mut().push(A11yAction::SetSelection(s, e));
                A11yResult::Handled
            }
            _ => A11yResult::Unsupported,
        }
    }
    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
