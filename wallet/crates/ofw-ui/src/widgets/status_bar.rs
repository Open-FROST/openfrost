//! This module implements [`StatusBar`], the bottom status landmark showing Bitcoin backend health,
//! signer presence indicators and queued Nostr request counts.

mod details;
mod paint;
mod summary;

use self::summary::{signer_a11y_name, signer_slot_key, unique_slots};
use crate::access::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, LiveRegion, LiveRelevant,
    NodeId, Politeness, Role,
};
use crate::event::{Event, Handled};
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

pub(super) const MAX_TEXT_CHARS: usize = 160;
const STATUS_NAME: &str = "Wallet status";

/// `BackendStatus` describes the current state of the configured Bitcoin backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackendStatus {
    /// The backend is synchronized up to `block_height`.
    Connected {
        /// This text gives the backend name.
        name: String,
        /// This count gives the latest synced block height.
        block_height: u64,
    },
    /// The backend is catching up from `current_height` toward `target_height`.
    Syncing {
        /// This text gives the backend name.
        name: String,
        /// This count gives the currently synced height.
        current_height: u64,
        /// This count gives the known target chain height.
        target_height: u64,
    },
    /// The backend is disconnected or offline.
    Offline {
        /// This text gives the backend name.
        name: String,
    },
    /// The backend failed and requires user recovery action.
    Failed {
        /// This text gives the backend name.
        name: String,
        /// This text gives a concise recovery instruction.
        recovery: String,
    },
}

/// `SignerPresence` summarizes one signer's connection state in the status bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignerPresence {
    /// The signer is present and reachable.
    Here,
    /// The wallet is awaiting a reply from this signer.
    Waiting,
    /// The signer is currently offline.
    Offline,
}

impl SignerPresence {
    /// `word` returns the accessible status word for this presence state.
    pub const fn word(self) -> &'static str {
        match self {
            SignerPresence::Here => "Here",
            SignerPresence::Waiting => "Waiting",
            SignerPresence::Offline => "Offline",
        }
    }
}

/// `SignerStatusDot` pairs a signer slot and label with its [`SignerPresence`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignerStatusDot {
    /// This number identifies the signer slot.
    pub slot: u16,
    /// This text gives the signer nickname before sanitization.
    pub name: String,
    /// This state selects both the vector shape and accessible status word.
    pub presence: SignerPresence,
}

/// `StatusBar` renders a light-surface status landmark with shape-plus-word indicators.
pub struct StatusBar {
    tab_stop: bool,
    details: Option<Box<dyn Fn()>>,
    reserve: f32,
    notice: Option<&'static str>,
    pub(super) id: NodeId,
    pub(super) backend: BackendStatus,
    pub(super) signers: Vec<SignerStatusDot>,
    pub(super) nostr_waiting: usize,
    pub(super) size: Size,
    pub(super) backend_rect: Rect,
    pub(super) backend_lines: Vec<String>,
    pub(super) signer_rects: Vec<Rect>,
    pub(super) nostr_rect: Rect,
}

impl StatusBar {
    /// `new` creates a status bar reporting `backend`.
    pub fn new(backend: BackendStatus) -> StatusBar {
        StatusBar {
            id: NodeId::next(),
            backend,
            tab_stop: false,
            details: None,
            reserve: 0.0,
            notice: None,
            signers: Vec::new(),
            nostr_waiting: 0,
            size: Size::ZERO,
            backend_rect: Rect::ZERO,
            backend_lines: Vec::new(),
            signer_rects: Vec::new(),
            nostr_rect: Rect::ZERO,
        }
    }

    /// Include the status landmark in keyboard traversal.
    pub fn tab_stop(mut self) -> Self {
        self.tab_stop = true;
        self
    }

    /// `with_id` assigns an explicit [`NodeId`] to this status landmark.
    pub fn with_id(mut self, id: NodeId) -> StatusBar {
        self.id = id;
        self
    }

    /// `signers` sets the signer status entries displayed alongside backend status. A slot names
    /// one signer, so only the first entry of each slot shows.
    pub fn signers(mut self, signers: Vec<SignerStatusDot>) -> StatusBar {
        self.signers = unique_slots(signers);
        self
    }

    /// `nostr_waiting` sets how many signer requests are currently waiting over Nostr.
    pub fn nostr_waiting(mut self, count: usize) -> StatusBar {
        self.nostr_waiting = count;
        self
    }

    /// `set_backend` updates the reported backend status.
    pub fn set_backend(&mut self, backend: BackendStatus) {
        self.backend = backend;
    }

    /// `set_signers` replaces the displayed signer status list, keeping the first entry of each
    /// slot.
    pub fn set_signers(&mut self, signers: Vec<SignerStatusDot>) {
        self.signers = unique_slots(signers);
    }

    /// `set_nostr_waiting` updates the displayed Nostr waiting request count.
    pub fn set_nostr_waiting(&mut self, count: usize) {
        self.nostr_waiting = count;
    }

    pub(super) fn nostr_text(&self) -> String {
        format!("{} waiting on Nostr", self.nostr_waiting)
    }

    fn emit_children_a11y(&self, b: &mut A11yBuilder) {
        let (_, val) = self.backend_summary();
        let bid = b.id_for_key(A11yKey::model("ofw-ui:status-backend", self.id.raw()));
        let mut bnode = A11yNode::new(
            bid,
            Role::Text,
            if self.notice.is_some() {
                "Notice"
            } else {
                "Backend status"
            },
            self.backend_rect.translate(b.origin()),
        );
        bnode.value = Some(val);
        b.add_leaf(bnode);
        for (dot, &rect) in self.signers.iter().zip(&self.signer_rects) {
            let key = signer_slot_key(self.id, dot.slot);
            let sid = b.id_for_key(key);
            let mut snode = A11yNode::new(
                sid,
                Role::Group,
                signer_a11y_name(dot),
                rect.translate(b.origin()),
            );
            snode.value = Some(A11yValue::Text(dot.presence.word().into()));
            b.add_leaf(snode);
        }
        self.emit_nostr_a11y(b);
    }

    fn emit_nostr_a11y(&self, b: &mut A11yBuilder) {
        if self.nostr_waiting == 0 {
            return;
        }
        let nid = b.id_for_key(A11yKey::model("ofw-ui:status-nostr", self.id.raw()));
        let mut nnode = A11yNode::new(
            nid,
            Role::Text,
            "Nostr requests",
            self.nostr_rect.translate(b.origin()),
        );
        let text = self.nostr_text();
        nnode.value = Some(match i64::try_from(self.nostr_waiting) {
            Ok(count) => A11yValue::int(count, text),
            Err(_) => A11yValue::Text(text.into()),
        });
        b.add_leaf(nnode);
    }
}

impl Widget for StatusBar {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        let (max_w, max_h) = (non_neg(max.w), non_neg(max.h));
        self.layout_status(cx, max_w, (max_h - self.reserve).max(0.0))
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_status(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        self.details_event(cx, ev)
    }

    fn focusable(&self) -> bool {
        self.tab_stop && !self.size.is_empty()
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut root = A11yNode::new(
            self.id,
            Role::StatusBar,
            STATUS_NAME,
            builder.bounds(self.size),
        );
        if self.focusable() {
            root.states.insert(crate::States::FOCUSABLE);
            root.actions.focus = true;
            if self.details.is_some() {
                root.actions.press = true;
                root.description = Some("Open backend and signer details".into());
            }
        }
        root.live = Some(LiveRegion {
            politeness: Politeness::Polite,
            atomic: false,
            relevant: LiveRelevant::default(),
        });
        let clip = Rect::from_origin_size(Point::ZERO, self.size);
        let live = builder.with_node(root, |b| b.with_clip(clip, |b| self.emit_children_a11y(b)));
        if let Some((current, target)) = self.backend.progress() {
            let text = summary::block_progress(current, target);
            builder.announce_change(live, crate::Announcement::polite(text));
        }
        Some(live)
    }

    fn perform_a11y(&mut self, id: NodeId, action: A11yAction, _: Option<A11yValue>) -> A11yResult {
        if self.id == id
            && self.focusable()
            && (action == A11yAction::Focus || (action == A11yAction::Press && self.open_details()))
        {
            return A11yResult::Handled;
        }
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
