use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Color, Column, CrossAlign, Event,
    EventCx, Handled, Label, LayoutCx, MenuLayer, NodeId, Padding, PaintCx, Point, Rect, Role, Row,
    Size, TextStyle, Theme, Widget,
};

use crate::actions::Actions;
use crate::coins::{self, Output};
use crate::grid::Records;
use crate::window::Page;
use crate::{transactions, Coin, Transaction};

const MARGIN: f32 = 16.0;
const GAP: f32 = 12.0;

pub(crate) fn page(title: &str, summary: String, color: Color) -> Column {
    let top = Row::new()
        .align(CrossAlign::Center)
        .push_flex(1.0, heading(title))
        .push(Label::new(summary).color(color));
    Column::new()
        .padding(Padding::all(MARGIN))
        .gap(GAP)
        .push(top)
}

fn heading(title: &str) -> Row {
    Row::new()
        .with_a11y(Role::Heading, title)
        .push(Label::new(title).style(TextStyle::Big).decorative(true))
}

fn placeholder(title: &str) -> Column {
    Column::new()
        .padding(Padding::all(MARGIN))
        .gap(GAP)
        .push(heading(title))
        .push(Label::new(format!("The {title} view comes in a later phase.")).muted())
}

pub(crate) struct Workspace {
    id: NodeId,
    requested: Rc<Cell<Page>>,
    current: Option<Page>,
    history: Rc<Records<Transaction>>,
    coins: Rc<Records<Output>>,
    actions: Actions,
    layer: MenuLayer,
    size: Size,
    origin: Cell<Point>,
}

impl Workspace {
    pub fn new(
        requested: Rc<Cell<Page>>,
        transactions: Vec<Transaction>,
        coins: Vec<Coin>,
    ) -> Self {
        Self {
            id: NodeId::next(),
            requested,
            current: None,
            history: Records::new(transactions),
            coins: Records::new(coins.into_iter().map(Output::from).collect()),
            actions: Actions::default(),
            layer: MenuLayer::new(Column::new()),
            size: Size::ZERO,
            origin: Cell::new(Point::ZERO),
        }
    }

    fn show(&mut self, page: Page, theme: &Theme) {
        self.actions = Actions::default();
        let view = match page {
            Page::Transactions => transactions::view(&self.history, theme),
            Page::Coins => coins::view(&self.coins, &self.actions, theme),
            other => placeholder(other.title()),
        };
        self.layer = MenuLayer::new(view);
        self.current = Some(page);
    }

    fn fit_label(&mut self, page: Page) {
        let Some(table) = child::<Table>(self.layer.background_mut()) else {
            return;
        };
        let label = usize::from(page == Page::Transactions);
        let widths = table.column_widths();
        let remaining = self.size.w - 2.0 * MARGIN - widths.iter().sum::<f32>();
        table.set_column_width_points(label, widths[label] + remaining);
    }

    fn bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

// A page owns one primary table. Keep it in the layout when selection or
// sorting changes, so the toolkit retains its focus, scroll and row keys.
pub(crate) fn child<T: Widget>(root: &mut dyn Widget) -> Option<&mut T> {
    if (root as &dyn Any).is::<T>() {
        return (root as &mut dyn Any).downcast_mut();
    }
    root.children_mut().into_iter().find_map(child::<T>)
}

impl Widget for Workspace {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let page = self.requested.get();
        let changed = self.current != Some(page);
        if changed {
            self.show(page, cx.theme());
        }
        if page == Page::Coins {
            self.actions
                .sync(&mut self.layer, &self.coins, self.origin.get());
        }
        let resized = self.size.w != max.w;
        self.size = self.layer.layout(cx, max);
        if changed || resized {
            self.fit_label(page);
        }
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(self.bounds(), &self.layer);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        cx.dispatch_child(self.bounds(), &mut self.layer, ev)
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.origin.set(b.origin());
        let title = self.current?.title();
        let node = A11yNode::new(self.id, Role::Main, title, b.bounds(self.size));
        Some(b.with_node(node, |b| {
            b.build_child(&self.layer);
        }))
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.layer]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.layer]
    }
}
