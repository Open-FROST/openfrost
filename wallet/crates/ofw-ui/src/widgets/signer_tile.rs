//! This module implements [`SignerTile`] and re-exports signer metadata and the Decision 31
//! assurance warning helper.

mod check;
mod info;
mod overview;
pub use overview::SignerOverview;
mod paint;
mod paint_icons;

use self::check::SignerCheckBox;
use self::info::{
    check_box_label, meta_summary, qr_button, state_description, state_value_text, status_summary,
    tile_a11y_name,
};
pub use self::info::{
    standard_assurance_warning, Assurance, SignerInfo, SignerTileState, SignerTransport,
};
use crate::access::{
    A11yAction, A11yBuilder, A11yKey, A11yNode, A11yResult, A11yValue, NodeId, Role, States,
};
use crate::event::{Event, Handled};
use crate::flex_axis::event_point;
use crate::geometry::{non_neg, Point, Rect, Size};
use crate::render::PaintCx;
use crate::widget::{subtree_ids, EventCx, LayoutCx, Widget};
use crate::widgets::Button;

#[derive(Default)]
pub(super) struct TileGeom {
    pub(super) size: Size,
    pub(super) check_rect: Rect,
    pub(super) title_rect: Rect,
    pub(super) meta_rect: Rect,
    pub(super) assurance_rect: Rect,
    pub(super) status_rect: Rect,
    pub(super) action_rect: Rect,
}

/// `SignerTile` renders a `Role::Group` signer card containing a `Role::CheckBox`, sanitized
/// metadata and status text, and an optional `Show QR` [`Button`].
pub struct SignerTile {
    id: NodeId,
    // The check box holds the selection. `info.selected` only seeds it, so no copy goes stale.
    info: SignerInfo,
    disabled: bool,
    checkbox: SignerCheckBox,
    action_btn: Option<Button>,
    geom: TileGeom,
    assurance_lines: Vec<String>,
    status_lines: Vec<String>,
}

impl SignerTile {
    /// `new` creates a signer tile for `info`, exposing a `Show QR` button only for
    /// [`SignerTileState::ShowQr`].
    pub fn new(info: SignerInfo) -> SignerTile {
        let checkbox = SignerCheckBox::new(check_box_label(&info), info.selected);
        let action_btn = matches!(info.state, SignerTileState::ShowQr).then(|| qr_button(&info));
        SignerTile {
            id: NodeId::next(),
            info,
            disabled: false,
            checkbox,
            action_btn,
            geom: TileGeom::default(),
            assurance_lines: Vec::new(),
            status_lines: Vec::new(),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to the tile group node.
    pub fn with_id(mut self, id: NodeId) -> SignerTile {
        self.id = id;
        self
    }

    /// `check_id` assigns an explicit [`NodeId`] to the child selection check box.
    pub fn check_id(mut self, id: NodeId) -> SignerTile {
        self.checkbox = self.checkbox.with_id(id);
        self
    }

    /// `action_button_id` assigns an explicit [`NodeId`] to the `Show QR` button, when present.
    pub fn action_button_id(mut self, id: NodeId) -> SignerTile {
        if let Some(btn) = self.action_btn.take() {
            self.action_btn = Some(btn.with_id(id));
        }
        self
    }

    /// `disabled` configures whether this tile and its interactive children reject input.
    pub fn disabled(mut self, disabled: bool) -> SignerTile {
        self.disabled = disabled;
        self.checkbox.set_disabled(disabled);
        if let Some(btn) = &mut self.action_btn {
            btn.set_disabled(disabled);
        }
        self
    }

    /// `on_toggle` registers the callback invoked when the selection check box toggles.
    pub fn on_toggle(
        mut self,
        handler: impl FnMut(&dyn Widget, bool, &mut EventCx) + 'static,
    ) -> SignerTile {
        self.checkbox = self.checkbox.on_toggle(handler);
        self
    }

    /// `on_action` registers the callback invoked when the `Show QR` button activates.
    pub fn on_action(mut self, handler: impl FnMut(&Button, &mut EventCx) + 'static) -> SignerTile {
        if let Some(btn) = self.action_btn.take() {
            self.action_btn = Some(btn.on_press(handler));
        }
        self
    }

    /// `is_selected` reports whether the signer check box is currently checked.
    pub fn is_selected(&self) -> bool {
        self.checkbox.is_checked()
    }

    /// `set_selected` checks or clears the signer check box.
    pub fn set_selected(&mut self, selected: bool) {
        self.checkbox.set_checked(selected);
    }

    /// `info` returns the signer metadata with the live selection of the check box.
    pub fn info(&self) -> SignerInfo {
        SignerInfo {
            selected: self.is_selected(),
            ..self.info.clone()
        }
    }

    pub(super) fn action_visible(&self) -> bool {
        self.action_btn.is_some() && !self.geom.action_rect.is_empty()
    }

    fn emit_tile_children(&self, b: &mut A11yBuilder) {
        b.with_origin(self.geom.check_rect.origin(), |b| {
            let _ = b.build_child(&self.checkbox);
        });
        let meta_bounds = self.geom.meta_rect.union(self.geom.assurance_rect);
        self.emit_text_leaf(
            b,
            "ofw-ui:signer-meta",
            meta_bounds,
            meta_summary(&self.info),
        );
        self.emit_text_leaf(
            b,
            "ofw-ui:signer-status",
            self.geom.status_rect,
            status_summary(&self.info).into(),
        );
        if self.action_visible() {
            if let Some(btn) = &self.action_btn {
                b.with_origin(self.geom.action_rect.origin(), |b| {
                    let _ = b.build_child(btn);
                });
            }
        }
    }

    fn emit_text_leaf(
        &self,
        b: &mut A11yBuilder,
        tag: &'static str,
        rect: Rect,
        text: crate::A11yText,
    ) {
        let id = b.id_for_key(A11yKey::model(tag, self.id.raw()));
        let mut node = A11yNode::new(id, Role::Text, String::new(), rect.translate(b.origin()));
        node.value = Some(A11yValue::Text(text));
        b.add_leaf(node);
    }
}

impl Widget for SignerTile {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout_tile(cx, Size::new(non_neg(max.w), non_neg(max.h)))
    }

    fn paint(&self, cx: &mut PaintCx) {
        self.paint_tile(cx);
    }

    fn event(&mut self, cx: &mut EventCx, ev: &Event) -> Handled {
        if !cx.runs_for(self) {
            return Handled::No;
        }
        let Some(at) = event_point(ev) else {
            return Handled::No;
        };
        if self.geom.check_rect.contains(at) {
            let handled = cx.dispatch_child(self.geom.check_rect, &mut self.checkbox, ev);
            if handled.is_handled() {
                return Handled::Yes;
            }
        }
        if self.action_visible() {
            if let Some(btn) = &mut self.action_btn {
                if self.geom.action_rect.contains(at) {
                    return cx.dispatch_child(self.geom.action_rect, btn, ev);
                }
            }
        }
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        let mut group = A11yNode::new(
            self.id,
            Role::Group,
            tile_a11y_name(&self.info),
            builder.bounds(self.geom.size),
        );
        group.value = Some(A11yValue::Text(state_value_text(&self.info.state).into()));
        group.description = Some(state_description(&self.info.state));
        if self.disabled {
            group.states.insert(States::DISABLED);
        }
        let clip = Rect::from_origin_size(Point::ZERO, self.geom.size);
        Some(builder.with_node(group, |b| b.with_clip(clip, |b| self.emit_tile_children(b))))
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    /// A hidden `Show QR` button keeps its id reserved, so it can show again without a clash.
    fn published_ids(&self) -> Vec<NodeId> {
        let mut ids = Vec::new();
        if let Some(btn) = self.action_btn.as_ref().filter(|_| !self.action_visible()) {
            subtree_ids(btn, &mut ids);
        }
        ids
    }

    fn children(&self) -> Vec<&dyn Widget> {
        let mut kids: Vec<&dyn Widget> = vec![&self.checkbox];
        if self.action_visible() {
            if let Some(btn) = &self.action_btn {
                kids.push(btn);
            }
        }
        kids
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        let visible = self.action_visible();
        let mut kids: Vec<&mut dyn Widget> = vec![&mut self.checkbox];
        if visible {
            if let Some(btn) = &mut self.action_btn {
                kids.push(btn);
            }
        }
        kids
    }
}
