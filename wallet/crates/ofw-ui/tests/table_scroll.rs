mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::{Table, TableModel};
use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, App, Event, EventCx, Handled, Key, LayoutCx,
    Mods, NodeId, PaintCx, Point, Rect, Size, Theme, Widget,
};
use table_support::{
    focus_table_body, key_press, make_app, sample_columns, SharedTable, TestModel, VIEWPORT,
};

struct MaxRowsModel;

impl TableModel for MaxRowsModel {
    fn rows(&self) -> usize {
        usize::MAX
    }

    fn revision(&self) -> u64 {
        0
    }

    fn row_key(&self, row: usize) -> u64 {
        row as u64
    }

    fn row_for_key(&self, key: u64) -> Option<usize> {
        usize::try_from(key).ok().filter(|&row| row < usize::MAX)
    }

    fn cell(&self, row: usize, col: usize) -> String {
        format!("{row}:{col}")
    }

    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

struct ScrollParent {
    id: NodeId,
    size: Size,
    unhandled_dy: Rc<RefCell<Vec<f32>>>,
    child: Box<dyn Widget>,
}

impl Widget for ScrollParent {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.size = self.child.layout(cx, max);
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(
            Rect::from_origin_size(Point::ZERO, self.size),
            self.child.as_ref(),
        );
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        let rect = Rect::from_origin_size(Point::ZERO, self.size);
        let handled = cx.dispatch_child(rect, self.child.as_mut(), ev);
        if !handled.is_handled() {
            if let Event::Scroll { dy, .. } = *ev {
                self.unhandled_dy.borrow_mut().push(dy);
                return Handled::Yes;
            }
        }
        handled
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(self.child.as_ref())
    }

    fn perform_a11y(&mut self, id: NodeId, a: A11yAction, v: Option<A11yValue>) -> A11yResult {
        self.child.perform_a11y(id, a, v)
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![self.child.as_ref()]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![self.child.as_mut()]
    }
}

#[test]
fn page_down_and_down_at_usize_max_last_row_saturate_without_overflow() {
    let table = Table::new(sample_columns(), Box::new(MaxRowsModel));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    focus_table_body(&mut app);
    app.handle(key_press(Key::End, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![usize::MAX - 1]);

    app.handle(key_press(Key::PageDown, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![usize::MAX - 1]);

    app.handle(key_press(Key::Down, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![usize::MAX - 1]);
}

#[test]
fn scroll_returns_unhandled_when_offset_cannot_move() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, calls, sorts)),
    );
    let tbl = Rc::new(RefCell::new(table));
    let unhandled_dy = Rc::new(RefCell::new(Vec::new()));
    let parent = ScrollParent {
        id: NodeId::next(),
        size: Size::ZERO,
        unhandled_dy: unhandled_dy.clone(),
        child: Box::new(SharedTable(tbl.clone())),
    };
    let mut app = App::new(Box::new(parent), Theme::light());
    app.resize(VIEWPORT, 1.0);

    let scroll = |dy| Event::Scroll {
        dx: 0.0,
        dy,
        at: Point::new(40.0, 80.0),
    };

    // At the top edge, scrolling upward cannot move so the parent scroller receives the event.
    app.handle(scroll(-20.0));
    assert_eq!(*unhandled_dy.borrow(), vec![-20.0]);

    // Scrolling downward consumes the event when the table scrolls.
    app.handle(scroll(20.0));
    assert_eq!(tbl.borrow().scroll_offset(), 20.0);
    assert_eq!(*unhandled_dy.borrow(), vec![-20.0]);

    // Reach the bottom, then scroll downward again so the parent scroller receives the event.
    app.handle(scroll(10_000.0));
    app.handle(scroll(20.0));
    assert_eq!(*unhandled_dy.borrow(), vec![-20.0, 20.0]);
}
