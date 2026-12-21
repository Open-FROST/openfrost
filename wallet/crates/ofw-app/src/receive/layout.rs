use super::{read_button, Receive, ReceivingAddress, Symbol, GAP, NOTE};
use crate::Address;
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Button, Column, Label, MenuLayer, Theme};

// Reserve a row below the request headers. Larger type puts the QR,
// address and three actions on separate lines at the minimum window width.
const FORM_HEIGHT: f32 = 210.0;
const DETAIL_HEIGHT: f32 = 320.0;
const STACK_THRESHOLD: f32 = 1.2;

pub(crate) fn stack(theme: &Theme) -> bool {
    theme.text_scale > STACK_THRESHOLD
}

impl Receive {
    pub(crate) fn layer(&self, body: Column) -> MenuLayer {
        let height = if self.shown.is_some() {
            DETAIL_HEIGHT
        } else {
            FORM_HEIGHT
        };
        MenuLayer::new(ScrollPane::new(body, height))
    }
}

pub(super) fn stacked(
    mut body: Column,
    entry: &Address,
    uri: &str,
    copy: Button,
    new: Button,
) -> Column {
    if let Some(code) = Symbol::encode(uri, entry.address) {
        body = body.push(code);
    } else {
        body = body.push(Label::new("QR unavailable"));
    }
    body.gap(GAP)
        .push(copy)
        .push(Label::new(NOTE))
        .push(ReceivingAddress::new(entry.address))
        .push(read_button(entry.address))
        .push(new)
}

pub(super) fn paid(body: Column, text: &str, theme: &Theme, new: Button) -> Column {
    body.push(
        Label::new(text)
            .style(ofw_ui::TextStyle::Big)
            .color(theme.ok),
    )
    .push(Label::new("Create a new request for the next payment.").muted())
    .push(new.primary())
}
