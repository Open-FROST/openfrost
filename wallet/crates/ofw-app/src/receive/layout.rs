use super::{Receive, ReceivingAddress, Symbol, GAP, NOTE};
use crate::Address;
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Button, Column, CrossAlign, Label, MenuLayer, NodeId, Row, TextStyle, Theme};

// Allow one table row beneath the form controls.
const FORM_HEIGHT: f32 = 210.0;
const STACK_THRESHOLD: f32 = 1.2;

pub(crate) fn stack(theme: &Theme) -> bool {
    theme.text_scale > STACK_THRESHOLD
}

// A control keeps its identity only for the lifetime of this detail.
pub(super) struct Controls {
    pub label: NodeId,
    pub copy: NodeId,
    pub read: NodeId,
    pub new: NodeId,
}
impl Controls {
    pub fn new() -> Self {
        Self {
            label: NodeId::next(),
            copy: NodeId::next(),
            read: NodeId::next(),
            new: NodeId::next(),
        }
    }
}
impl Receive {
    pub(crate) fn layer(&self, body: Column) -> MenuLayer {
        let pane = if self.shown.is_some() {
            ScrollPane::intrinsic(body)
        } else {
            ScrollPane::new(body, FORM_HEIGHT)
        };
        MenuLayer::new(pane)
    }
}

pub(super) fn stacked(
    body: Column,
    entry: &Address,
    uri: &str,
    copy: Button,
    read: Button,
    new: Button,
) -> Column {
    // Revealing the first action also reveals the whole code and its warning.
    let top = Row::new().gap(GAP).align(CrossAlign::End);
    let top = match Symbol::encode(uri, entry.address) {
        Some(code) => top.push(code),
        None => top.push(Label::new("QR unavailable")),
    };
    let actions = Column::new()
        .gap(GAP)
        .push(Label::new(NOTE).style(TextStyle::Small))
        .push(copy);
    body.gap(GAP)
        .push(top.push_flex(1.0, actions))
        .push(ReceivingAddress::new(entry.address))
        .push(read)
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
