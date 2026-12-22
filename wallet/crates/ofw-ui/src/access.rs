//! This module defines the retained accessibility tree nodes and immutable snapshots exposed to
//! platform bridges and headless tests.

use crate::access_json::snapshot_to_json;
use crate::access_tree::dump_snapshot;
use crate::access_validate::validate_snapshot;
use crate::geometry::Rect;

pub use crate::access_action::{A11yAction, A11yResult, Actions, CustomAction};
pub use crate::access_builder::A11yBuilder;
pub use crate::access_id::{A11yKey, NodeId, NodeIdMap};
pub use crate::access_meta::{
    sanitize_live_arg, Announcement, LiveRegion, LiveRelevant, Politeness, Priority, SetInfo,
    SortDirection, TableInfo, MAX_LIVE_ARG_CHARS,
};
pub use crate::access_role::{A11yValue, Role};
pub use crate::access_state::States;
pub use crate::access_text::{Relations, TextAttributeRun, TextInfo};
pub use crate::access_tree::{A11yError, A11yEvent};

/// `A11yNode` is one semantic node inside an [`A11ySnapshot`].
#[derive(Clone, Debug, PartialEq)]
pub struct A11yNode {
    /// This field holds the stable node identifier derived from a persistent widget or model key.
    pub id: NodeId,
    /// This field holds the enclosing semantic parent, or `None` on the root node.
    pub parent: Option<NodeId>,
    /// This list holds semantic child identifiers in reading order.
    pub children: Vec<NodeId>,
    /// This field holds the semantic role drawn from the 34 toolkit roles.
    pub role: Role,
    /// This string gives the stable accessible name matching the visible label or landmark.
    pub name: crate::A11yText,
    /// This optional string carries supplemental instructions or constraints.
    pub description: Option<crate::A11yText>,
    /// This optional value carries current text, integer counts, toggles or bounded ranges.
    pub value: Option<A11yValue>,
    /// This bitset holds the active accessibility states.
    pub states: States,
    /// This set holds enabled standard and custom actions.
    pub actions: Actions,
    /// This struct links the node to other stable node identifiers.
    pub relations: Relations,
    /// This rectangle holds node bounds in logical window points.
    pub bounds: Rect,
    /// This optional rectangle holds the active clip in logical window points.
    pub clip: Option<Rect>,
    /// This optional metadata holds editable or character-navigable text in Unicode scalar units.
    pub text: Option<TextInfo>,
    /// This optional metadata holds one-based position and size within a logical set.
    pub set_info: Option<SetInfo>,
    /// This optional metadata holds logical table counts, zero-based indices, spans and sort order.
    pub table_info: Option<TableInfo>,
    /// This optional configuration controls node-level live announcements.
    pub live: Option<LiveRegion>,
}

impl A11yNode {
    /// `new` builds a node with its core fields and empty optional metadata.
    pub fn new(id: NodeId, role: Role, name: impl Into<crate::A11yText>, bounds: Rect) -> A11yNode {
        A11yNode {
            id,
            parent: None,
            children: Vec::new(),
            role,
            name: name.into(),
            description: None,
            value: None,
            states: States::EMPTY,
            actions: Actions::default(),
            relations: Relations::default(),
            bounds,
            clip: None,
            text: None,
            set_info: None,
            table_info: None,
            live: None,
        }
    }
}

/// `A11ySnapshot` is an immutable accessibility tree published by [`crate::App`] on the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct A11ySnapshot {
    /// This monotonic counter increments on any semantic change.
    pub revision: u64,
    /// This identifier names the root node in `nodes`.
    pub root: NodeId,
    /// This list holds ordered semantic nodes forming the tree.
    pub nodes: Vec<A11yNode>,
    /// This optional identifier names the keyboard-focused node.
    pub focus: Option<NodeId>,
    /// This optional identifier names the active descendant inside a focused composite container.
    pub active_descendant: Option<NodeId>,
    /// This list holds pending accessibility events emitted by this revision.
    pub events: Vec<A11yEvent>,
    /// This flag tells that the build behind this snapshot was ambiguous, so [`crate::App`] locked
    /// the window. The snapshot then holds only the window root. A platform host treats a locked
    /// snapshot like secure focus, so keys skip the input method while the lock lasts.
    pub locked: bool,
}

impl A11ySnapshot {
    /// `node` looks up a node in the snapshot by its [`NodeId`].
    pub fn node(&self, id: NodeId) -> Option<&A11yNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    /// `is_secure_focus` reports whether keys need secure handling: the focused node is a
    /// [`Role::SecureTextField`], or the snapshot is locked. [`crate::App`] counts each change of
    /// this answer as a focus change, and a platform host keeps secure input on while it holds.
    pub fn is_secure_focus(&self) -> bool {
        let focused = self.focus.and_then(|id| self.node(id));
        self.locked || focused.is_some_and(|node| node.role == Role::SecureTextField)
    }

    /// `validate` checks structural tree invariants, relations, actions, focus and ranges.
    pub fn validate(&self) -> Result<(), A11yError> {
        validate_snapshot(self)
    }

    /// `to_json` formats the canonical JSON representation for golden snapshot fixtures.
    pub fn to_json(&self) -> String {
        snapshot_to_json(self)
    }

    /// `dump` formats a concise indented tree summary for readable diffs.
    pub fn dump(&self) -> String {
        dump_snapshot(self)
    }
}
