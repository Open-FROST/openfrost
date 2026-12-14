#![forbid(unsafe_code)]

#[path = "chrome_support/basics.rs"]
mod basics;
#[path = "chrome_support/menu_fix.rs"]
mod menu_fix;
#[path = "chrome_support/scenes.rs"]
mod scenes;

use std::path::Path;

use ofw_raster::encode_png;
use ofw_ui::{App, Size, Theme};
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
