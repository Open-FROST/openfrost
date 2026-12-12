//! This module implements [`TxDiagram`], the transaction flow diagram with automatic linear
//! reflow, exact integer satoshi accounting and bounded accessibility detail nodes.

mod a11y;
mod layout;
mod model;
mod paint;

use ofw_font::display_safe;

use self::a11y::build_diagram_a11y;
use self::layout::{compute_layout, DiagramLayout};
pub use self::model::{
    compute_fee, TxFee, TxInput, TxModel, TxOutput, MAX_A11Y_DETAIL_NODES, MAX_VISUAL_FLOW_NODES,
};
use self::paint::paint_diagram;
use crate::access::{A11yAction, A11yBuilder, A11yResult, A11yValue, NodeId};
use crate::event::{Event, Handled};
use crate::geometry::Size;
use crate::render::PaintCx;
use crate::widget::{EventCx, LayoutCx, Widget};

const DEFAULT_NAME: &str = "Transaction diagram";
const MAX_NAME_CHARS: usize = 160;

/// `TxDiagram` renders a three-column transaction flow diagram that automatically reflows into a
/// linear stack when narrow or scaled to 200 percent text size.
pub struct TxDiagram {
    id: NodeId,
    name: String,
    model: TxModel,
    force_linear: bool,
    layout: DiagramLayout,
}

impl TxDiagram {
    /// `new` creates a transaction diagram over `model`.
    pub fn new(model: TxModel) -> TxDiagram {
        TxDiagram {
            id: NodeId::next(),
            name: DEFAULT_NAME.to_string(),
            model,
            force_linear: false,
            layout: DiagramLayout::default(),
        }
    }

    /// `with_id` assigns an explicit [`NodeId`] to this diagram group.
    pub fn with_id(mut self, id: NodeId) -> TxDiagram {
        self.id = id;
        self
    }

    /// `with_name` sets the sanitized accessible name on the outer diagram group.
    pub fn with_name(mut self, name: impl Into<String>) -> TxDiagram {
        let safe = display_safe(&name.into(), MAX_NAME_CHARS);
        if !safe.trim().is_empty() {
            self.name = safe;
        }
        self
    }

    /// `force_linear` forces vertical linear layout regardless of viewport width when true.
    pub fn force_linear(mut self, linear: bool) -> TxDiagram {
        self.force_linear = linear;
        self
    }

    /// `is_linear_layout` reports whether the most recent layout used vertical linear reflow.
    pub const fn is_linear_layout(&self) -> bool {
        self.layout.linear
    }

    /// `set_model` replaces the displayed [`TxModel`].
    pub fn set_model(&mut self, model: TxModel) {
        self.model = model;
    }

    /// `fee` computes the exact integer [`TxFee`] for the current transaction model.
    pub fn fee(&self) -> TxFee {
        compute_fee(&self.model.inputs, &self.model.outputs)
    }
}

impl Widget for TxDiagram {
    fn id(&self) -> NodeId {
        self.id
    }

    fn layout(&mut self, cx: &mut LayoutCx, max: Size) -> Size {
        self.layout = compute_layout(&self.model, cx, max, self.force_linear);
        self.layout.size
    }

    fn paint(&self, cx: &mut PaintCx) {
        paint_diagram(cx, &self.model, &self.layout);
    }

    fn event(&mut self, _cx: &mut EventCx, _ev: &Event) -> Handled {
        Handled::No
    }

    fn build_a11y(&self, builder: &mut A11yBuilder) -> Option<NodeId> {
        build_diagram_a11y(self.id, &self.name, &self.model, &self.layout, builder)
    }

    fn perform_a11y(&mut self, _: NodeId, _: A11yAction, _: Option<A11yValue>) -> A11yResult {
        A11yResult::Unsupported
    }

    fn children(&self) -> Vec<&dyn Widget> {
        Vec::new()
    }

    fn children_mut(&mut self) -> Vec<&mut dyn Widget> {
        Vec::new()
    }
}
