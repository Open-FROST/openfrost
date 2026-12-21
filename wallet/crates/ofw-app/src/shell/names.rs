use ofw_ui::widgets::label::LabelPage;
use ofw_ui::{Button, Column, Dialog, DialogKind, NodeId, Row};
use std::{cell::Cell, rc::Rc};
const GAP: f32 = 8.0;

#[derive(Clone, Copy)]
enum Action {
    Show(bool, usize),
    Close,
}

pub(crate) struct Names {
    raw: String,
    pub opener: NodeId,
    pending: Rc<Cell<Option<Action>>>,
}

impl Names {
    pub fn new(raw: String) -> Self {
        Self {
            raw,
            opener: NodeId::next(),
            pending: Default::default(),
        }
    }

    pub fn opener(&self) -> Button {
        self.button("Name", Action::Show(false, 0))
            .with_id(self.opener)
    }

    fn button(&self, name: &str, action: Action) -> Button {
        let pending = self.pending.clone();
        Button::new(name).on_press(move |button, cx| {
            pending.set(Some(action));
            cx.request_layout(button);
        })
    }

    pub fn run(&self, host: &mut Dialog) {
        let Some(action) = self.pending.take() else {
            return;
        };
        let Action::Show(points, index) = action else {
            host.close();
            return;
        };
        let page = LabelPage::new(&self.raw, points, index);
        let pages = page.pages();
        let nav = self.navigation(points, index, pages);
        let position = format!("Page {} of {pages}", index + 1);
        host.set_header(DialogKind::Standard, "Wallet name", position, true);
        host.set_content(Column::new().gap(GAP).push(nav).push(page));
        host.open_from(Some(self.opener));
    }
    fn navigation(&self, points: bool, index: usize, pages: usize) -> Row {
        let mode = if points {
            "Sanitized text"
        } else {
            "Code points"
        };
        Row::new()
            .gap(GAP)
            .push(
                self.button("Previous", Action::Show(points, index.saturating_sub(1)))
                    .disabled(index == 0),
            )
            .push(
                self.button("Next", Action::Show(points, index + 1))
                    .disabled(index + 1 == pages),
            )
            .push(self.button(mode, Action::Show(!points, 0)))
            .push(self.button("Done", Action::Close))
    }
}
