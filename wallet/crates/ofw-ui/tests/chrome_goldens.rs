#![forbid(unsafe_code)]

#[path = "chrome_support/basics.rs"]
mod basics;
#[path = "chrome_support/menu_fix.rs"]
mod menu_fix;
#[path = "chrome_support/scenes.rs"]
mod scenes;

use std::path::Path;

use ofw_raster::encode_png;
use ofw_ui::{A11ySnapshot, App, NodeId, Point, Size, States, Theme};
use scenes::{
    dialog_modal_scene, menu_open_scene, shell_scene, signer_tiles_scene, tx_flow_scene,
    tx_linear_unknown_scene,
};

const SCREENS_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/screens");
const TREES_DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/trees");

fn assert_screen(name: &str, app: &mut App, size: Size) {
    for (label, scale) in [("1x", 1.0_f32), ("2x", 2.0_f32)] {
        app.resize(size, scale);
        let actual = encode_png(app.render());
        let path = format!("{SCREENS_DIR}/{name}@{label}.png");
        if std::env::var("UPDATE_SCREENS").as_deref() == Ok("1") {
            std::fs::create_dir_all(SCREENS_DIR).expect("create screens dir");
            std::fs::write(&path, &actual).expect("write screen golden");
        }
        let expected = std::fs::read(&path).unwrap_or_else(|e| panic!("missing {path}: {e}"));
        assert_eq!(actual, expected, "screen golden mismatch for {path}");
    }
}

fn assert_tree(name: &str, app: &App) {
    let snap = app.a11y_snapshot();
    snap.validate().expect("chrome golden snapshot validates");
    assert!(!app.is_locked(), "chrome golden window must stay unlocked");
    let actual = snap.to_json();
    let path = format!("{TREES_DIR}/{name}.json");
    if std::env::var("UPDATE_TREES").as_deref() == Ok("1") {
        if let Some(parent) = Path::new(&path).parent() {
            std::fs::create_dir_all(parent).expect("create trees dir");
        }
        std::fs::write(&path, &actual).expect("write tree golden");
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("missing {path}: {e}"));
    assert_eq!(actual, expected, "tree golden mismatch for {path}");
}

#[test]
fn golden_rail_header_status_matches_1x_2x_and_tree() {
    let mut app = shell_scene();
    assert_tree("chrome_shell", &app);
    assert_screen(
        "chrome-rail-header-status",
        &mut app,
        Size::new(720.0, 260.0),
    );
}

#[test]
fn golden_signer_tiles_matches_1x_2x_and_tree() {
    let mut app = signer_tiles_scene();
    assert_tree("chrome_signer_tiles", &app);
    assert_screen("chrome-signer-tiles", &mut app, Size::new(680.0, 300.0));
}

#[test]
fn golden_tx_diagram_flow_matches_1x_2x_and_tree() {
    let mut app = tx_flow_scene();
    assert_tree("chrome_tx_diagram", &app);
    assert_screen("chrome-tx-diagram-flow", &mut app, Size::new(760.0, 260.0));
}

#[test]
fn golden_tx_diagram_linear_unknown_matches_1x_2x_and_tree() {
    let mut app = tx_linear_unknown_scene();
    let snap = app.a11y_snapshot();
    for section in ["Inputs", "Transaction", "Outputs"] {
        let node = snap.nodes.iter().find(|n| n.name == section).unwrap();
        assert!(
            node.bounds.y >= 0.0 && node.bounds.bottom() <= 620.0,
            "{section} cut off: {:?}",
            node.bounds
        );
    }
    assert_tree("chrome_tx_linear_unknown", &app);
    assert_screen(
        "chrome-tx-diagram-linear-unknown",
        &mut app,
        Size::new(460.0, 620.0),
    );
}

/// `bridge_hit` finds the node the macOS bridge's hit test gives at `at`: the deepest node whose
/// bounds hold the point and, at equal depth, the smaller one, or the later one on equal area. An
/// inaccessible node, or a node whose clip leaves the point out, hides its whole subtree.
fn bridge_hit(snap: &A11ySnapshot, at: Point) -> Option<NodeId> {
    let mut best: Option<(usize, f64, NodeId)> = None;
    let mut stack: Vec<(NodeId, usize)> = snap
        .node(snap.root)?
        .children
        .iter()
        .rev()
        .map(|&c| (c, 1))
        .collect();
    while let Some((id, depth)) = stack.pop() {
        let Some(node) = snap.node(id) else { continue };
        if node.states.contains(States::INACCESSIBLE) || node.clip.is_some_and(|c| !c.contains(at))
        {
            continue;
        }
        if node.bounds.contains(at) {
            let area = f64::from(node.bounds.w) * f64::from(node.bounds.h);
            let better =
                best.is_none_or(|(d, a, _)| if depth == d { area <= a } else { depth > d });
            if better {
                best = Some((depth, area, id));
            }
        }
        stack.extend(node.children.iter().rev().map(|&c| (c, depth + 1)));
    }
    best.map(|(_, _, id)| id)
}

/// `BOX_PAD` is the padding a diagram box keeps inside its border, across and down.
const BOX_PAD: (f32, f32) = (8.0, 5.0);

/// `assert_entry_hits` checks that a point on the top line of the box of `entry` hits its node
/// `top`, and a point on its amount line hits its `Amount` node.
fn assert_entry_hits(app: &App, entry: &str, top: &str) {
    let snap = app.a11y_snapshot();
    let node = snap.nodes.iter().find(|n| n.name == entry).unwrap();
    let (b, x) = (node.bounds, node.bounds.x + BOX_PAD.0 + 2.0);
    let name_at = |y: f32| {
        let hit = bridge_hit(&snap, Point::new(x, y)).and_then(|id| snap.node(id));
        hit.filter(|n| n.parent == Some(node.id))
            .map(|n| n.name.clone())
    };
    let (top_y, amount_y) = (b.y + BOX_PAD.1 + 2.0, b.bottom() - BOX_PAD.1 - 3.0);
    assert_eq!(name_at(top_y).as_deref(), Some(top), "{entry} top line");
    assert_eq!(
        name_at(amount_y).as_deref(),
        Some("Amount"),
        "{entry} amount"
    );
}

#[test]
fn tx_diagram_hits_land_on_the_painted_identifier_and_on_the_amount() {
    for app in [tx_flow_scene(), tx_linear_unknown_scene()] {
        for (entry, top) in [
            ("Input 1", "Outpoint"),
            ("Input 2", "Outpoint"),
            ("Output 1", "Address"),
            ("Output 2", "Address"),
        ] {
            assert_entry_hits(&app, entry, top);
        }
    }
}

#[test]
fn golden_dialog_modal_matches_1x_2x_and_tree() {
    let mut app = dialog_modal_scene();
    let focused = app.focus().expect("dialog initial focus");
    let node = app.a11y_snapshot().node(focused).unwrap().clone();
    assert!(node.bounds.y >= 0.0 && node.bounds.bottom() <= 360.0);
    assert_tree("chrome_dialog_modal", &app);
    assert_screen("chrome-dialog-modal", &mut app, Size::new(640.0, 360.0));
}

#[test]
fn golden_menu_open_matches_1x_2x_and_tree() {
    let mut app = menu_open_scene();
    assert_tree("chrome_menu_open", &app);
    assert_screen("chrome-menu-open", &mut app, Size::new(420.0, 280.0));
}

#[test]
fn all_chrome_scenes_validate_across_text_scales_and_reduced_motion() {
    let builders: [fn() -> App; 6] = [
        shell_scene,
        signer_tiles_scene,
        tx_flow_scene,
        tx_linear_unknown_scene,
        dialog_modal_scene,
        menu_open_scene,
    ];
    for text_scale in [1.0_f32, 2.0_f32] {
        for reduced_motion in [false, true] {
            let theme = Theme::light()
                .with_text_scale(text_scale)
                .with_reduced_motion(reduced_motion);
            for build in builders {
                let mut app = build();
                app.set_theme(theme);
                let canvas = app.render();
                let bg = &canvas.pixels()[..4];
                assert!(canvas.width() > 0 && canvas.height() > 0);
                assert!(canvas.pixels().chunks_exact(4).any(|px| px != bg));
                app.a11y_snapshot().validate().expect("matrix validates");
                assert!(!app.is_locked());
            }
        }
    }
}
