mod actions;
mod amount;
use amount::Amount;
mod broadcast;
mod compose;
mod details;
mod input;
mod marker;
use marker::Marker;
mod refresh;
mod review;
mod signing;
use super::*;
use crate::send::{Draft, Payee, Plan, Problem};
use ofw_ui::widgets::dialog::ScrollPane;
use ofw_ui::{Announcement, Button, TextField, Theme, TxDiagram};
use std::collections::{BTreeMap, BTreeSet};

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

#[derive(Copy, Clone)]
enum Act {
    Example,
    Max,
    Add,
    Remove(usize),
    Coins,
    Pick(usize),
    Unfreeze(usize),
    Auto,
    Edit,
    Review,
    Fresh(usize),
    Continue,
    Save,
    Resume(usize),
    Cancel,
    Choose,
    Toggle(u16),
    Start,
    Sign(u16),
    Broadcast,
    Details,
}

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord)]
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
    keep_landmark: bool,
    picked: Option<usize>,
    choices: BTreeSet<u16>,
    signed: BTreeSet<u16>,
    checks: BTreeMap<u16, Slot>,
    pending: Rc<Cell<Option<Act>>>,
    waiting: Option<(Field, Act, String)>,
    marked: Option<(Field, TextField)>,
    restore: Option<(Field, NodeId)>,
    fields: BTreeMap<Field, NodeId>,
    stage: Stage,
    error: Option<(Option<Field>, String)>,
    own: Option<(usize, String)>,
    previous_error: Option<(Option<Field>, String)>,
    dirty: bool,
    next: Cell<Option<NodeId>>,
    hint: Option<NodeId>,
    fresh_button: Option<NodeId>,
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
    fn button(&self, name: impl Into<String>, act: Act) -> Button {
        let pending = self.pending.clone();
        Button::new(name).on_press(move |button, cx| {
            pending.set(Some(act));
            cx.request_layout(button);
        })
    }

    fn reset(&mut self) {
        self.draft = Draft::default();
        self.edit();
    }
    fn edit(&mut self) {
        self.waiting = None;
        self.own = None;
        self.previous_error = None;
        self.marked = None;
        self.restore = None;
        self.detail = false;
        self.fields.clear();
        self.plan = None;
        self.stage = Stage::Compose;
        self.signed.clear();
        self.choices.clear();
        self.checks.clear();
    }

    fn page(&self, title: &str) -> Column {
        Column::new()
            .gap(GAP)
            .padding(Padding::xy(MARGIN, GAP))
            .push(heading(title))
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
        self.render_send(theme, false);
    }

    fn render_send(&mut self, theme: &Theme, focus: bool) {
        let f = &mut self.flow;
        if f.stage != Stage::Compose && f.marked.is_none() {
            f.fields.clear();
        }
        f.hint = None;
        f.fresh_button = None;
        let page = match f.stage {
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
        };
        let pane = ScrollPane::intrinsic(page)
            .reveal_groups()
            .overlapping_pages();
        self.layer = MenuLayer::new(pane);
        f.picked = None;
        f.dirty = false;
        if focus {
            self.focus_send();
        }
    }

    fn focus_send(&mut self) {
        let f = &self.flow;
        let root = self.layer.background_mut();
        let error = f
            .error
            .as_ref()
            .and_then(|(field, _)| f.fields.get(&(*field)?))
            .copied();
        if let Some(id) = error {
            if let Some(field) = crate::receive::find::<TextField>(root, id) {
                field.set_invalid(true);
                field.set_described_by(f.hint);
            }
        }
        self.receive.focus = error
            .or_else(|| f.next.take())
            .or_else(|| stops(root).first().copied());
    }

    pub(super) fn sync_send(&mut self, theme: &Theme) {
        if self.flow.dirty {
            // Move the field only after its queued refusal has been delivered.
            if let Some((key, id)) = self.flow.restore.take() {
                let root = self.layer.background_mut();
                if let Some(field) = crate::receive::find::<TextField>(root, id) {
                    self.flow.marked = Some((key, std::mem::take(field)));
                }
            }
            let focus = !std::mem::take(&mut self.flow.keep_landmark);
            self.render_send(theme, focus);
        }
    }

    pub(super) fn leave_send(&mut self) {
        let _ = self.flow.read(self.layer.background_mut());
        self.flow.fields.clear();
        self.flow.error = None;
        self.flow.own = None;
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
