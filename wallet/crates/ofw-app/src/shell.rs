mod commands;
mod names;
pub(crate) use names::Names;
mod width;

use ofw_ui::{
    A11yAction, A11yBuilder, A11yResult, A11yValue, Column, Dialog, Event, EventCx, Handled,
    LayoutCx, NodeId, PaintCx, Point, Rect, Size, Widget,
};

pub(crate) struct Shell {
    id: NodeId,
    dialog: Dialog,
    size: Size,
    names: Names,
    close: std::rc::Rc<std::cell::Cell<bool>>,
    resume: Option<NodeId>,
    widths: width::Widths,
}

impl Shell {
    pub fn new(window: impl Widget + 'static, names: Names) -> Self {
        Self {
            id: NodeId::next(),
            names,
            dialog: Dialog::new(window, Column::new()),
            size: Size::ZERO,
            close: Default::default(),
            resume: None,
            widths: Default::default(),
        }
    }
    fn bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.size)
    }
}

impl Widget for Shell {
    fn id(&self) -> NodeId {
        self.id
    }
    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.inspect();
        self.names.run(&mut self.dialog);
        self.widths.run(&mut self.dialog);
        self.size = self.dialog.layout(cx, max);
        self.widths.bind(self.dialog.background_mut());
        self.size
    }
    fn root_focus_changed(&mut self, focused: Option<NodeId>) {
        use crate::workspace::{child, stops, Workspace};
        if let Some(page) = child::<Workspace>(self.dialog.background_mut()) {
            if let Some(id) = focused.filter(|id| stops(page).contains(id)) {
                self.resume = Some(id);
            }
        }
    }
    fn paint(&self, cx: &mut PaintCx) {
        cx.paint_child(self.bounds(), &self.dialog);
    }
    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if self.command(cx, ev) {
            return Handled::Yes;
        }
        cx.dispatch_child(self.bounds(), &mut self.dialog, ev)
    }
    fn build_a11y(&self, b: &mut A11yBuilder) -> Option<NodeId> {
        b.build_child(&self.dialog)
    }
    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }
    fn children(&self) -> Vec<&dyn Widget> {
        vec![&self.dialog]
    }
    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.dialog]
    }
}

impl Shell {
    fn inspect(&mut self) {
        if self.close.replace(false) {
            self.dialog.close();
        }
        let Some(body) =
            crate::workspace::child::<crate::workspace::Workspace>(self.dialog.background_mut())
        else {
            return;
        };
        let Some((opener, raw)) = body.inspection() else {
            return;
        };
        let page = ofw_ui::widgets::label::LabelPage::new(raw, false, 0);
        let close = self.close.clone();
        let done = ofw_ui::Button::new("Done").on_press(move |button, cx| {
            close.set(true);
            cx.request_layout(button);
        });
        self.dialog
            .set_header(ofw_ui::DialogKind::Standard, "Selected outpoint", "", true);
        self.dialog.set_content(Column::new().push(page).push(done));
        self.dialog.open_from(Some(opener));
    }
}
