//! This module implements [`Header`], the top wallet banner landmark showing the wallet name,
//! threshold, network badge, exact balance and an optional primary action control.

mod paint;

use crate::access_escape::paint_label;

use crate::access::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, NodeId, Role,
};
use crate::access_escape::{a11y_label, MAX_NAME_CHARS};
use crate::event::{Event, Handled};
use crate::flex_axis::event_point;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::theme::TextStyle;
use crate::widget::{subtree_ids, EventCx, LayoutCx, Widget};
use crate::widgets::sats::{amount_text, sats_a11y_value};
use crate::widgets::whole::encloses;

const FALLBACK_WALLET: &str = "Wallet";
const HEADER_NAME: &str = "Wallet header";

/// `NetworkKind` identifies the Bitcoin network shown in [`Header`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkKind {
    /// This network is Bitcoin mainnet.
    Mainnet,
    /// This network is Bitcoin signet.
    Signet,
    /// This network is Bitcoin testnet4.
    Testnet4,
    /// This network is local regtest.
    Regtest,
}

impl NetworkKind {
    /// `label` returns the display name of this network.
    pub const fn label(self) -> &'static str {
        match self {
            NetworkKind::Mainnet => "Mainnet",
            NetworkKind::Signet => "Signet",
            NetworkKind::Testnet4 => "Testnet4",
            NetworkKind::Regtest => "Regtest",
        }
    }

    /// `is_test_network` reports whether this network is a non-mainnet test network.
    pub const fn is_test_network(self) -> bool {
        !matches!(self, NetworkKind::Mainnet)
    }
}

/// `Header` renders the wallet banner landmark with exact satoshi reporting and test-network badge.
pub struct Header {
    pub(super) id: NodeId,
    pub(super) wallet_name: String,
    heading: crate::A11yText,
    pub(super) threshold: (u16, u16),
    pub(super) network: NetworkKind,
    pub(super) developer_mode: bool,
    pub(super) balance_sats: Option<u64>,
    pub(super) action: Option<Box<dyn Widget>>,
    pub(super) size: Size,
    pub(super) title_rect: Rect,
    pub(super) threshold_rect: Rect,
    pub(super) badge_rect: Rect,
    pub(super) balance_rect: Rect,
    pub(super) action_rect: Rect,
    pub(super) threshold_lines: Vec<String>,
    pub(super) badge_lines: Vec<String>,
    pub(super) balance_lines: Vec<String>,
}

impl Header {
    /// `new` creates a header displaying `wallet_name` and signer `threshold` (`k` of `n`).
    pub fn new(wallet_name: impl Into<String>, threshold: (u16, u16)) -> Header {
        let raw = wallet_name.into();
        Header {
            id: NodeId::next(),
            wallet_name: sanitize_wallet(&raw),
            heading: a11y_label(&raw, FALLBACK_WALLET),
            threshold,
            network: NetworkKind::Mainnet,
            developer_mode: false,
            balance_sats: None,
            action: None,
            size: Size::ZERO,
            title_rect: Rect::ZERO,
            threshold_rect: Rect::ZERO,
            badge_rect: Rect::ZERO,
            balance_rect: Rect::ZERO,
            action_rect: Rect::ZERO,
            threshold_lines: Vec::new(),
            badge_lines: Vec::new(),
            balance_lines: Vec::new(),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this header landmark.
    pub fn with_id(mut self, id: NodeId) -> Header {
        self.id = id;
        self
    }

    /// `network` configures the active Bitcoin network and developer-mode badge visibility.
    pub fn network(mut self, network: NetworkKind, developer_mode: bool) -> Header {
        self.network = network;
        self.developer_mode = developer_mode;
        self
    }

    /// `balance_sats` sets the exact confirmed wallet balance in satoshis, or `None` when unknown.
    pub fn balance_sats(mut self, sats: Option<u64>) -> Header {
        self.balance_sats = sats;
        self
    }

    /// `set_balance_sats` updates the displayed balance in satoshis.
    pub fn set_balance_sats(&mut self, sats: Option<u64>) {
        self.balance_sats = sats;
    }

    /// `with_action` attaches an optional trailing action widget such as a primary button.
    pub fn with_action(mut self, action: impl Widget + 'static) -> Header {
        self.action = Some(Box::new(action));
        self
    }

    pub(super) fn show_network_badge(&self) -> bool {
        self.network.is_test_network() || self.developer_mode
    }

    pub(super) fn threshold_text(&self) -> String {
        if self.threshold == (0, 0) {
            return "No signers".into();
        }
        format!("{} of {} signers", self.threshold.0, self.threshold.1)
    }

    pub(super) fn balance_text(&self) -> String {
        amount_text(self.balance_sats, "Balance unknown")
    }

    /// `action_visible` reports whether the header shows all of its action. A control cut by the
    /// header's edge would take presses and focus while part of it stays out of sight.
    pub(super) fn action_visible(&self) -> bool {
        if self.size.is_empty() || self.action_rect.is_empty() {
            return false;
        }
        let bounds = Rect::from_origin_size(Point::ZERO, self.size);
        encloses(bounds, self.action_rect)
    }

    pub(crate) fn hidden_action_mut(&mut self) -> Option<&mut dyn Widget> {
        let hidden = !self.action_visible();
        self.action.as_deref_mut().filter(|_| hidden)
    }

    fn emit_a11y_children(&self, b: &mut A11yBuilder) {
        let tid = b.id_for_key(A11yKey::model("ofw-ui:header-title", self.id.raw()));
        b.add_leaf(A11yNode::new(
            tid,
            Role::Heading,
            &self.heading,
            self.title_rect.translate(b.origin()),
        ));
        let kid = b.id_for_key(A11yKey::model("ofw-ui:header-threshold", self.id.raw()));
        let mut tnode = A11yNode::new(
            kid,
            Role::Text,
            String::new(),
            self.threshold_rect.translate(b.origin()),
        );
        tnode.value = Some(A11yValue::Text(self.threshold_text().into()));
        b.add_leaf(tnode);
        self.emit_badge_and_balance(b);
    }

    fn emit_badge_and_balance(&self, b: &mut A11yBuilder) {
        if self.show_network_badge() {
            let nid = b.id_for_key(A11yKey::model("ofw-ui:header-network", self.id.raw()));
            let mut nnode = A11yNode::new(
                nid,
                Role::Text,
                String::new(),
                self.badge_rect.translate(b.origin()),
            );
            let badge = format!("{} network", self.network.label());
            nnode.value = Some(A11yValue::Text(badge.into()));
            b.add_leaf(nnode);
        }
        let bid = b.id_for_key(A11yKey::model("ofw-ui:header-balance", self.id.raw()));
        let mut bnode = A11yNode::new(
            bid,
            Role::Text,
            "Wallet balance",
            self.balance_rect.translate(b.origin()),
        );
        bnode.value = Some(sats_a11y_value(self.balance_sats));
        b.add_leaf(bnode);
        if self.action_visible() {
            if let Some(action) = &self.action {
                b.with_origin(self.action_rect.origin(), |b| {
                    let _ = b.build_child(action.as_ref());
                });
            }
        }
    }
}

impl Widget for Header {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
        let inner_w = (max_w - 32.0).max(0.0);
        let title = cx.measure_line(&self.wallet_name, TextStyle::Big);
        let thresh = self.measure_threshold(cx, inner_w);
        let badge = self.measure_badge(cx, inner_w);
        let bal = self.measure_balance(cx, inner_w);
        let act = self
            .action
            .as_mut()
            .map_or(Size::ZERO, |w| w.layout(cx, Size::new(inner_w, max_h)));
        let total_h = self.place_rows(max_w, [title, thresh, badge], [bal, act]);
        self.size = Size::new(max_w, total_h.min(max_h));
        self.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_header(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) || !self.action_visible() {
            return Handled::No;
        }
        let Some(at) = event_point(ev) else {
            return Handled::No;
        };
        if let Some(action) = &mut self.action {
            if self.action_rect.contains(at) {
                return cx.dispatch_child(self.action_rect, action.as_mut(), ev);
            }
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let root = A11yNode::new(
            self.id,
            Role::Header,
            HEADER_NAME,
            builder.bounds(self.size),
        );
        let clip = Rect::from_origin_size(Point::ZERO, self.size);
        Some(builder.with_node(root, |b| b.with_clip(clip, |b| self.emit_a11y_children(b))))
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    /// A hidden action keeps its ids reserved, so it can show again without a clash.
    fn published_ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::new();
        if let Some(action) = self.action.as_deref().filter(|_| !self.action_visible()) {
            subtree_ids(action, &mut ids);
        }
        ids
    }

    fn children(&self) -> Vec<&dyn Widget> {
        if self.action_visible() {
            self.action.iter().map(|w| w.as_ref()).collect()
        } else {
            Vec::new()
        }
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        if self.action_visible() {
            self.action.iter_mut().map(|w| w.as_mut()).collect()
        } else {
            Vec::new()
        }
    }
}

fn sanitize_wallet(raw: &str) -> String {
    let safe = paint_label(raw, MAX_NAME_CHARS);
    if safe.trim().is_empty() {
        FALLBACK_WALLET.to_string()
    } else {
        safe
    }
}
