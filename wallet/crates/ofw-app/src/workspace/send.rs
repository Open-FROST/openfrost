mod actions;
mod amount;
use amount::Amount;
mod broadcast;
mod coin_controls;
mod compose;
mod details;
mod focus;
use focus::Part;
mod input;
mod marker;
use marker::Marker;
mod pointer;
use pointer::{Pointer, SendButton};
mod refresh;
mod review;
mod signing;
mod warning;
use super::*;
use crate::send::{Draft, ItemId, Payee, Plan, Problem};
use input::editor;
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Announcement, Button, TextField, Theme, TxDiagram};
use std::collections::{BTreeMap, BTreeSet};
use warning::Check;
use warning::{Answer, Warning};

pub(super) const NOTICE: &str = "Demo: no signer was asked";
const EXAMPLE: &str = "tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c";
// Keep one extra scalar so an oversized pasted URI always reaches the parser as invalid.
const FIELD_LIMIT: usize = ofw_wallet::MAX_BIP21_LEN + 1;
const EXAMPLE_SATS: &str = "30000";

#[derive(Default, Copy, Clone, PartialEq, Eq)]
enum Stage {
    #[default]
    Compose,
    Coins,
    Warning,
    Review,
    Pick,
    Signing,
    Ready,
    Done,
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Act {
    Example,
    Max,
    Add,
    Remove(ItemId),
    Coins,
    Pick(usize),
    UnfreezeAndPick(usize),
    Unfreeze(usize),
    Auto,
    Edit,
    Review,
    Fresh(ItemId),
    Continue,
    Save,
    Resume(ItemId),
    Cancel,
    Choose,
    Toggle(u16),
    Start,
    Sign(u16),
    Broadcast,
    Details,
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Field {
    Address(usize),
    Amount(usize),
    Rate,
    Label,
    Note(usize),
}

struct Slot {
    group: NodeId,
    check: NodeId,
    action: NodeId,
    response: NodeId,
}
impl Slot {
    fn new() -> Self {
        Self {
            group: NodeId::next(),
            check: NodeId::next(),
            action: NodeId::next(),
            response: NodeId::next(),
        }
    }
}

#[derive(Default)]
pub(super) struct Flow {
    pub(super) readers: Readers,
    detail: bool,
    draft: Draft,
    saved: Vec<Draft>,
    plan: Option<Plan>,
    // A command ran since the last render, so that render may move focus.
    pressed: bool,
    picked: Option<usize>,
    controls: Option<coin_controls::Controls>,
    choices: BTreeSet<u16>,
    signed: BTreeSet<u16>,
    checks: BTreeMap<u16, Slot>,
    pointer: Rc<Cell<Pointer>>,
    pending: Rc<Cell<Option<Act>>>,
    // The pressed button, if it had focus. A stop that returns to the page can
    // be published under another ID, but the button always knows its own.
    origin: Rc<Cell<Option<NodeId>>>,
    asked: bool,
    answer: Option<Answer>,
    ids: BTreeMap<Part, NodeId>,
    diagram: Option<TxDiagram>,
    retained: BTreeMap<NodeId, TextField>,
    fields: BTreeMap<Field, NodeId>,
    stage: Stage,
    error: Option<Warning>,
    dirty: bool,
    next: Cell<Option<NodeId>>,
    hint: Option<NodeId>,
    pub(super) threshold: (u16, u16),
    pub(super) balance: Option<u64>,
    pub(super) posted: bool,
}

impl Flow {
    pub(super) fn new(threshold: (u16, u16), balance: Option<u64>) -> Self {
        Self {
            threshold,
            balance,
            ..Self::default()
        }
    }
    fn button(&mut self, name: impl Into<String>, act: Act) -> SendButton {
        let (pending, origin) = (self.pending.clone(), self.origin.clone());
        let id = self.id(Part::Button(act));
        let button = Button::new(name).with_id(id).on_press(move |button, cx| {
            pending.set(Some(act));
            origin.set(Some(button.id()).filter(|&id| cx.is_focused(button, id)));
            cx.request_layout(button);
        });
        let guard = (act != Act::Cancel).then(|| self.pointer.clone());
        SendButton::new(button, guard)
    }

    fn reset(&mut self) {
        // Other saved drafts stay on the page.
        self.ids
            .retain(|part, _| matches!(part, Part::Button(Act::Resume(_))));
        self.discard();
    }
    // Keep the button IDs. A refresh can end a signed payment while focus is
    // on a button that the form also has.
    fn discard(&mut self) {
        self.asked = false;
        self.answer = None;
        self.draft = Draft::default();
        self.edit();
    }
    fn edit(&mut self) {
        self.retained.clear();
        // The next review has its own heading and diagram.
        self.ids.retain(|part, _| matches!(part, Part::Button(_)));
        self.detail = false;
        self.fields.clear();
        self.plan = None;
        self.stage = Stage::Compose;
        self.signed.clear();
        self.choices.clear();
        self.checks.clear();
        self.controls = None;
    }

    fn page(&mut self, title: &'static str) -> Column {
        Column::new()
            .gap(GAP)
            .padding(Padding::xy(MARGIN, GAP))
            .push(self.heading(title))
    }
}

impl Workspace {
    pub(super) fn start_send(&mut self, theme: &Theme) {
        if !self.receive.signet {
            self.layer = MenuLayer::new(page(
                "Send",
                "Only available on signet in this demo.".into(),
                theme.wait,
            ));
            return;
        }
        self.render_send(theme);
    }

    fn render_send(&mut self, theme: &Theme) {
        let old = stops(self.layer.background());
        let held = self.receive.focused.filter(|id| old.contains(id));
        let marked = self.flow.first_mark(self.layer.background_mut());
        self.flow.error = self.send_warning(marked);
        let f = &mut self.flow;
        f.retain_fields(self.layer.background_mut());
        f.retain_diagram(self.layer.background_mut());
        f.hint = None;
        let page = self.send_page(theme);
        let pressed = std::mem::take(&mut self.flow.pressed);
        self.place_send(page, pressed);
        self.flow.retained.clear();
        self.flow.retire_ids();
        self.flow.picked = None;
        self.flow.dirty = false;
        let warned = self
            .flow
            .link(self.layer.background_mut(), self.flow.error.as_ref());
        self.receive.focus = self.send_focus(pressed, held, warned);
    }

    fn send_page(&mut self, theme: &Theme) -> Column {
        let f = &mut self.flow;
        match f.stage {
            _ if f.detail => f.details(),
            Stage::Compose => f.compose(theme),
            Stage::Coins => f.coins(&self.coins, theme),
            Stage::Warning => f.warning(theme),
            Stage::Review => f.review(theme),
            Stage::Pick | Stage::Signing | Stage::Ready => f.signing(&self.signers.signers, theme),
            Stage::Done => f
                .page("Payment recorded")
                .push(Label::new("Demo only. Nothing was broadcast.").style(TextStyle::Strong))
                .push(Label::new("See the waiting payment in Transactions."))
                .push(f.button("New payment", Act::Cancel).primary()),
        }
    }

    pub(super) fn sync_send(&mut self, theme: &Theme) {
        if self.settle_send(Check::Layout) {
            self.render_send(theme);
        }
    }

    pub(super) fn leave_send(&mut self) {
        let read = self.flow.read(self.layer.background_mut());
        let changed = read.map_or(true, |(changed, _)| changed);
        // The fields go with the page, so no mark can outlive it.
        self.flow.answer = self.flow.answer.filter(|a| !a.expired(changed, None));
        if self.flow.signed.is_empty() {
            self.flow.edit();
        } else {
            self.flow.reset();
        }
    }

    pub fn take_post(&mut self) -> Option<(Option<u64>, usize)> {
        std::mem::take(&mut self.flow.posted).then(|| {
            (
                self.flow.balance,
                self.coins
                    .rows
                    .iter()
                    .filter(|o| coins::missing(&o.coin))
                    .count(),
            )
        })
    }
    pub fn send_notice(&self) -> Option<&'static str> {
        (self.current == Some(Page::Send) && self.receive.signet).then_some(NOTICE)
    }
}

#[cfg(test)]
mod stale;
