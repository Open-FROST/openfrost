#![forbid(unsafe_code)]

//! A real window can be as tall as the space a dialog gives its scrollable content.

#[path = "chrome_support/table_fix.rs"]
mod table_fix;

use ofw_ui::widgets::table::Table;
use ofw_ui::{
    App, Button, Dialog, MenuEntry, MenuLayer, MenuSpec, Point, RailItem, Role, SideRail, Size,
    Theme, Widget,
};
use table_fix::{two_cols, SmallModel};

const OLD_THRESHOLD: f32 = 8_192.0;
const SHEET_LIMIT: f32 = 16_384.0;
const HEIGHTS: [f32; 4] = [
    OLD_THRESHOLD - 1.0,
    OLD_THRESHOLD,
    OLD_THRESHOLD + 1.0,
    SHEET_LIMIT,
];
const WIDTH: f32 = 400.0;

fn height(app: &mut App, role: Role, h: f32) -> f32 {
    app.resize(Size::new(WIDTH, h), 0.5);
    let snap = app.a11y_snapshot();
    snap.validate().unwrap();
    snap.nodes.iter().find(|n| n.role == role).unwrap().bounds.h
}

fn assert_fills(widget: impl Widget + 'static, role: Role) {
    let mut app = App::new(Box::new(widget), Theme::light());
    let heights = HEIGHTS.map(|h| height(&mut app, role, h));
    assert_eq!(heights, HEIGHTS);
}

fn table() -> Table {
    Table::new(two_cols(), Box::new(SmallModel))
}

#[test]
fn table_fills_the_viewport_across_the_old_threshold() {
    assert_fills(table(), Role::Table);
}

#[test]
fn rail_fills_the_viewport_across_the_old_threshold() {
    assert_fills(SideRail::new(vec![RailItem::new("Home")]), Role::Navigation);
}

#[test]
fn a_menu_keeps_its_window_anchor_in_a_tall_layer() {
    let mut layer = MenuLayer::new(Button::new("Open"));
    let items = vec![MenuEntry::Item {
        id: 1,
        title: "Copy".into(),
        key: None,
        enabled: true,
    }];
    let anchor = Point::new(0.0, OLD_THRESHOLD / 2.0);
    let _ = layer.open_at("Actions", MenuSpec { items }, anchor, None);
    let mut app = App::new(Box::new(layer), Theme::light());
    app.resize(Size::new(WIDTH, OLD_THRESHOLD), 0.5);
    let snap = app.a11y_snapshot();
    let menu = snap.nodes.iter().find(|n| n.role == Role::Menu).unwrap();
    assert_eq!(menu.bounds.y, anchor.y);
}

#[test]
fn only_the_sheet_content_takes_the_height_of_its_rows() {
    let mut dialog = Dialog::new(table(), MenuLayer::new(table())).title("Entries");
    let _ = dialog.open_from(None);
    let mut app = App::new(Box::new(dialog), Theme::light());
    app.resize(Size::new(WIDTH, SHEET_LIMIT), 0.5);
    let snap = app.a11y_snapshot();
    let tables: Vec<_> = snap
        .nodes
        .iter()
        .filter(|n| n.role == Role::Table)
        .collect();
    assert_eq!(tables.len(), 2);
    assert_eq!(tables[0].bounds.h, SHEET_LIMIT);
    let content = tables[1];
    let rows: Vec<_> = content
        .children
        .iter()
        .filter_map(|id| snap.node(*id))
        .collect();
    assert_eq!(
        content.bounds.bottom(),
        rows.last().unwrap().bounds.bottom()
    );
}
