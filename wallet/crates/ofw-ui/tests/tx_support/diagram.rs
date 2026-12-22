//! This module builds transaction diagram fixtures and reads their pages, nodes and pixels.

use std::any::Any;

use ofw_ui::{
    A11yKey, App, Canvas, Event, Key, Mods, MouseButton, NodeId, NodeIdMap, Point, Rect, Size,
    Theme, TxDiagram, TxInput, TxModel, TxOutput,
};

pub const FLOW: Size = Size::new(760.0, 320.0);

pub fn input(i: usize) -> TxInput {
    TxInput {
        outpoint: format!("aa:{i}"),
        value_sats: Some(10_000),
        address_or_script: "tb1pinput".into(),
        label: None,
        sequence: 0xFFFF_FFFD,
        sighash_type: None,
    }
}

pub fn output(index: usize) -> TxOutput {
    TxOutput {
        index,
        value_sats: 1_000,
        address: Some(format!("tb1pout{index}")),
        script_hex: "5120aa".into(),
        is_inferred_change: false,
        label: None,
    }
}

pub fn model(inputs: usize, outputs: usize, warnings: &[&str]) -> TxModel {
    TxModel {
        version: 2,
        lock_time: 0,
        rbf_signaled: true,
        weight_wu: Some(800),
        inputs: (0..inputs).map(input).collect(),
        outputs: (0..outputs).map(output).collect(),
        warnings: warnings.iter().map(|w| (*w).to_string()).collect(),
    }
}

pub fn diagram_app(diagram: TxDiagram, theme: Theme, size: Size) -> (App, NodeId) {
    let mut ids = NodeIdMap::new();
    let id = ids.id_for_key(A11yKey::widget("pages-tx"));
    let mut app = App::with_id_map(Box::new(diagram.with_id(id)), theme, ids);
    app.resize(size, 1.0);
    let _ = app.set_focus(Some(id));
    (app, id)
}

pub fn press(app: &mut App, key: Key) {
    let _ = app.handle(Event::Key {
        key,
        mods: Mods::NONE,
        down: true,
    });
}

pub fn click(app: &mut App, at: Point) {
    let _ = app.handle(Event::MouseDown {
        at,
        button: MouseButton::Left,
        clicks: 1,
        mods: Mods::NONE,
    });
}

pub fn page_of(app: &App) -> usize {
    (app.root() as &dyn Any)
        .downcast_ref::<TxDiagram>()
        .unwrap()
        .visual_page()
}

pub fn node_bounds(app: &App, name: &str) -> Option<Rect> {
    let snap = app.a11y_snapshot();
    snap.nodes.iter().find(|n| n.name == name).map(|n| n.bounds)
}

/// `detail_entries` names each input and output entry of `Linear details` with its bounds.
pub fn detail_entries(app: &App) -> Vec<(String, Rect)> {
    let snap = app.a11y_snapshot();
    let details = snap.nodes.iter().find(|n| n.name == "Linear details");
    let kids = details.map(|d| d.children.clone()).unwrap_or_default();
    kids.iter()
        .filter_map(|&k| snap.node(k))
        .filter(|n| n.name.starts_with("Input ") || n.name.starts_with("Output "))
        .map(|n| (n.name.to_string(), n.bounds))
        .collect()
}

pub fn frame(app: &mut App) -> Vec<u32> {
    let canvas: &Canvas = app.render();
    let (w, h) = (canvas.width(), canvas.height());
    (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| canvas.pixel(x, y))
        .collect()
}
