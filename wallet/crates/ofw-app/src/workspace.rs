mod labels;
mod refresh;
mod send;
mod settings;
pub(crate) use labels::Readers;
use ofw_ui::{
    A11yAction, A11yBuilder, A11yNode, A11yResult, A11yValue, Color, Column, CrossAlign, Event,
    EventCx, Handled, Label, LayoutCx, MenuLayer, NodeId, Padding, PaintCx, Point, Rect, Role, Row,
    Size, TextStyle, Widget,
};
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use crate::actions::Actions;
use crate::addresses::Lookup;
use crate::coins::{self, Output};
use crate::grid::Records;
use crate::receive::Receive;
use crate::window::Page;
use crate::{transactions, Coin, Transaction};

const MARGIN: f32 = 16.0;
const GAP: f32 = 6.0;

pub(crate) fn page(title: &str, summary: String, color: Color) -> Column {
    let top = Row::new()
        .align(CrossAlign::Center)
        .gap(MARGIN)
        .push(heading(title))
        .push_flex(1.0, Label::new(summary).color(color));
    Column::new()
        .padding(Padding::xy(MARGIN, GAP))
        .gap(GAP)
        .push(top)
}

pub(crate) fn heading(title: &str) -> Row {
    Row::new()
        .with_a11y(Role::Heading, title)
        .push(Label::new(title).style(TextStyle::Big).decorative(true))
}

pub(crate) struct Workspace {
    id: NodeId,
    requested: Rc<Cell<Page>>,
    pub current: Option<Page>,
    history: Rc<Records<Transaction>>,
    coins: Rc<Records<Output>>,
    actions: Actions,
    lookup: Lookup,
    pub receive: Receive,
    pub signers: crate::signers::Directory,
    panel: settings::Panel,
    flow: send::Flow,
    layer: MenuLayer,
    size: Size,
    origin: Cell<Point>,
}

impl Workspace {
    pub fn new(
        requested: Rc<Cell<Page>>,
        transactions: Vec<Transaction>,
        coins: Vec<Coin>,
        receive: Receive,
        signers: crate::signers::Directory,
        info: crate::preferences::Info,
        balance: Option<u64>,
    ) -> Self {
        Self {
            id: NodeId::next(),
            requested,
            current: None,
            history: Records::new(transactions),
            coins: Records::new(coins.into_iter().map(Output::from).collect()),
            actions: Actions::default(),
            lookup: Lookup::default(),
            receive,
            signers,
            flow: send::Flow::new(info.threshold, balance),
            panel: settings::Panel::new(info),
            layer: MenuLayer::new(Column::new()),
            size: Size::ZERO,
            origin: Cell::new(Point::ZERO),
        }
    }

    fn show(&mut self, page: Page, cx: &LayoutCx) {
        if self.current == Some(Page::Send) {
            self.leave_send();
        }
        self.actions = Actions::default();
        self.lookup = Lookup::default();
        if self.current == Some(Page::Signers) {
            self.signers.leave();
        }
        self.current = Some(page);
        self.show_page(page, cx);
    }
    fn show_page(&mut self, page: Page, cx: &LayoutCx) {
        let theme = cx.theme();
        let view = match page {
            Page::Send => {
                self.start_send(theme);
                return;
            }
            Page::Signers => {
                self.layer = self.signers.layer(theme);
                return;
            }
            Page::Addresses => {
                self.layer = self.lookup.layer(&self.receive, theme);
                return;
            }
            Page::Transactions => transactions::view(&self.history, cx, &self.receive.readers),
            Page::Coins => coins::view(&self.coins, &self.actions, cx, &self.receive.readers),
            Page::Receive => {
                let view = self.receive.start(theme);
                self.layer = self.receive.layer(view);
                return;
            }
            Page::Settings => return self.start_settings(),
        };
        self.layer = MenuLayer::new(view);
    }

    pub fn payment_changed(&mut self, index: u32) {
        match self.current {
            Some(Page::Send) => self.check_send(),
            Some(Page::Receive) => self.receive.changed(index, self.layer.background_mut()),
            Some(Page::Addresses) => {
                self.lookup
                    .changed(&mut self.layer, &self.receive.book, index)
            }
            _ => {}
        }
    }

    pub fn address_sheet(&mut self) -> Option<crate::addresses::Sheet> {
        self.lookup.sheet(&mut self.layer, &self.receive.book)
    }
    pub fn copy_address(&mut self, opener: NodeId) -> Option<ofw_ui::AppEffect> {
        self.lookup
            .confirmed(&mut self.layer, &self.receive.book, opener)
    }
    pub fn inspection(&self) -> Option<(NodeId, &str)> {
        self.actions.inspection(&self.coins)
    }

    pub fn settings(&self) {
        self.requested.set(Page::Settings);
    }

    pub fn dismiss(&mut self, at: Point) -> bool {
        if !self.layer.is_open() || self.bounds().translate(self.origin.get()).contains(at) {
            return false;
        }
        self.layer.close();
        true
    }
    pub fn overlay(&mut self) -> bool {
        self.layer.is_open()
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
        if self.current != Some(page) {
            self.show(page, cx);
        } else if page == Page::Receive {
            if let Some(view) = self.receive.sync(self.layer.background_mut(), cx.theme()) {
                self.layer = self.receive.layer(view);
            }
        }
        if page == Page::Settings {
            self.sync_settings(cx.theme());
        }
        if page == Page::Send {
            self.sync_send(cx.theme());
        }
        if page == Page::Coins {
            self.actions
                .sync(&mut self.layer, &self.coins, self.origin.get());
        }
        if page == Page::Addresses {
            self.lookup
                .sync(&mut self.layer, &self.receive.book, self.origin.get());
        }
        self.size = self.layer.layout(cx, max);
        self.size
    }

    fn take_effects(&mut self) -> Vec<ofw_ui::AppEffect> {
        if self.current == Some(Page::Send) {
            self.send_command();
        } else if self.current == Some(Page::Settings) {
            self.settings_command();
        }
        // A field edit may only redraw. Clear a corrected error before
        // publishing even if this event does not trigger layout.
        if self.current == Some(Page::Receive) {
            self.receive.prepare_form(self.layer.background_mut());
        }
        if self.current == Some(Page::Addresses) {
            let book = &self.receive.book;
            self.lookup.announcement = self.lookup.command(&mut self.layer, book);
        }
        self.receive
            .announcement
            .as_ref()
            .or(self.lookup.announcement.as_ref())
            .cloned()
            .map(ofw_ui::AppEffect::Announce)
            .into_iter()
            .collect()
    }

    fn take_a11y_events(&mut self) -> Vec<ofw_ui::A11yEvent> {
        self.receive
            .announcement
            .take()
            .or_else(|| self.lookup.announcement.take())
            .map(ofw_ui::A11yEvent::Announcement)
            .into_iter()
            .collect()
    }

    fn take_focus_request(&mut self) -> Option<Option<NodeId>> {
        self.receive.focus.take().map(Some)
    }

    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(self.bounds(), &self.layer);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.move_picker(cx, ev) {
            return Handled::Yes;
        }
        cx.dispatch_child(self.bounds(), &mut self.layer, ev)
    }

    fn focusable(&self) -> bool {
        stops(self.layer.background()).is_empty()
    }

    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        self.origin.set(b.origin());
        let title = self.current?.title();
        let mut node = A11yNode::new(self.id, Role::Main, title, b.bounds(self.size));
        if self.focusable() {
            node.states.insert(ofw_ui::States::FOCUSABLE);
            node.actions.focus = true;
        }
        Some(b.with_node(node, |b| {
            b.build_child(&self.layer);
        }))
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if self.id == id && self.focusable() && action == A11yAction::Focus {
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.layer]
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.layer]
    }
}

pub(crate) fn stops(widget: &dyn Widget) -> Vec<NodeId> {
    let mut result = widget.focus_stops();
    for child in widget.children() {
        result.extend(stops(child));
    }
    result
}
