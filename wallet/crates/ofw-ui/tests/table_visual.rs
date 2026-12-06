mod table_support;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ofw_ui::widgets::table::Table;
use ofw_ui::{Key, Mods, MouseButton, Point, Size, Theme};
use table_support::{
    click_header, focus_table_body, key_press, make_app, mouse_down, row_node_at, sample_columns,
    TestModel, CMD_MODS, VIEWPORT,
};

const NAVY: u32 = 0xFF10_2F3B;
const WHITE: u32 = 0xFFFF_FFFF;
const GLACIER: u32 = 0xFF8D_D4DA;

fn pixel_at(canvas: &ofw_raster::Canvas, x: f32, y: f32) -> u32 {
    canvas.pixel(x as u32, y as u32)
}

fn assert_row_visible_after_sort(app: &ofw_ui::App, tbl: &Rc<RefCell<Table>>, row: usize) {
    let (hh, rh, sy) = (
        tbl.borrow().header_height(),
        tbl.borrow().row_height(),
        tbl.borrow().scroll_offset(),
    );
    let top = f64::from(hh) + row as f64 * f64::from(rh) - sy;
    let bottom = top + f64::from(rh);
    assert!(
        top >= f64::from(hh) && bottom <= f64::from(VIEWPORT.h),
        "row {row} [{top}, {bottom}] outside [{hh}, {}]",
        VIEWPORT.h
    );
    let snap = app.a11y_snapshot();
    let node = row_node_at(&snap, row);
    let clip = node.clip.expect("body clip");
    assert!(node.bounds.y >= clip.y && node.bounds.bottom() <= clip.bottom());
}

#[test]
fn sort_moving_active_row_to_end_scrolls_it_into_view() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut model = TestModel::generated(20, calls, sorts);
    // Give row 0 the largest date so an ascending sort moves it to row 19.
    for r in 0..20 {
        let day = if r == 0 { 28 } else { r };
        model.set_cell(r, 0, format!("2026-12-{day:02}"));
    }
    let table = Table::new(sample_columns(), Box::new(model));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    focus_table_body(&mut app);
    app.handle(key_press(Key::Home, Mods::NONE));
    assert_eq!(tbl.borrow().selected(), vec![0]);

    click_header(&mut app, 40.0);
    assert_eq!(tbl.borrow().selected(), vec![19]);
    assert_row_visible_after_sort(&app, &tbl, 19);
}

#[test]
fn text_scale_200_percent_after_end_keeps_active_row_in_view() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(20, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);

    focus_table_body(&mut app);
    app.handle(key_press(Key::End, Mods::NONE));
    app.set_theme(Theme::light().with_text_scale(2.0));

    let (hh, rh, sy) = (
        tbl.borrow().header_height(),
        tbl.borrow().row_height(),
        tbl.borrow().scroll_offset(),
    );
    let top = f64::from(hh) + 19.0 * f64::from(rh) - sy;
    let bottom = top + f64::from(rh);
    assert!(
        top >= f64::from(hh) && bottom <= f64::from(VIEWPORT.h),
        "row 19 [{top}, {bottom}] outside [{hh}, {}] at 200%",
        VIEWPORT.h
    );
}

#[test]
fn short_body_aligns_row_top_with_body_top_and_is_idempotent() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(10, calls, sorts)),
    );
    let short_view = Size::new(360.0, 50.0);
    let (mut app, tbl) = make_app(table, short_view, 1.0);
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());
    assert!(short_view.h - hh < rh, "body must be shorter than one row");

    focus_table_body(&mut app);
    app.handle(key_press(Key::Down, Mods::NONE));
    let first_scroll = tbl.borrow().scroll_offset();
    assert_eq!(
        first_scroll,
        f64::from(rh),
        "row 1 top must align with body top"
    );

    // Triggering scroll_row_into_view again on row 1 must not flip the scroll offset.
    app.handle(key_press(Key::Space, Mods::NONE));
    assert_eq!(tbl.borrow().scroll_offset(), first_scroll);
    app.handle(key_press(Key::Space, Mods::NONE));
    assert_eq!(tbl.borrow().scroll_offset(), first_scroll);
}

#[test]
fn focused_table_paints_focus_mark_on_unselected_active_row() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let table = Table::new(
        sample_columns(),
        Box::new(TestModel::generated(5, calls, sorts)),
    );
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());

    // Row 0 starts active and unselected. Before focus, its top edge is white.
    let before = pixel_at(app.render(), 40.0, hh);
    assert_eq!(before, WHITE);

    focus_table_body(&mut app);
    assert!(tbl.borrow().selected().is_empty());
    let canvas = app.render();
    assert_eq!(pixel_at(canvas, 40.0, hh), NAVY);
    assert_eq!(pixel_at(canvas, 40.0, hh + 1.0), NAVY);

    // Move to alternating row 1 and unselect it with Cmd+Space to verify both ring colours.
    app.handle(key_press(Key::Down, Mods::NONE));
    app.handle(key_press(Key::Space, CMD_MODS));
    assert!(tbl.borrow().selected().is_empty());
    let row1_top = hh + rh;
    let canvas = app.render();
    assert_eq!(pixel_at(canvas, 40.0, row1_top), NAVY);
    assert_eq!(pixel_at(canvas, 40.0, row1_top + 1.0), NAVY);
    assert_eq!(pixel_at(canvas, 40.0, row1_top + 2.0), WHITE);
}

fn count_check_navy_pixels(canvas: &ofw_raster::Canvas, hh: f32, rh: f32) -> usize {
    let mut check_navy = 0usize;
    for y in (hh + 3.0) as u32..(hh + rh - 3.0) as u32 {
        for x in 4..16 {
            if canvas.pixel(x, y) == NAVY {
                check_navy += 1;
            }
        }
    }
    check_navy
}

#[test]
fn selected_row_paints_glacier_fill_navy_border_and_navy_check_mark() {
    let (calls, sorts) = (Rc::new(Cell::new(0)), Rc::new(RefCell::new(Vec::new())));
    let mut model = TestModel::generated(5, calls, sorts);
    // Keep column 0 blank so every navy pixel inside the leading slot is the check mark.
    model.set_cell(0, 0, String::new());
    let table = Table::new(sample_columns(), Box::new(model));
    let (mut app, tbl) = make_app(table, VIEWPORT, 1.0);
    let (hh, rh) = (tbl.borrow().header_height(), tbl.borrow().row_height());

    app.handle(mouse_down(
        Point::new(40.0, hh + rh * 0.5),
        MouseButton::Left,
        Mods::NONE,
    ));
    let _ = app.set_focus(None);
    assert_eq!(tbl.borrow().selected(), vec![0]);

    let canvas = app.render();
    assert_eq!(pixel_at(canvas, 40.0, hh), NAVY);
    assert_eq!(pixel_at(canvas, 40.0, hh + 1.0), NAVY);
    assert_eq!(pixel_at(canvas, 40.0, hh + rh * 0.5), GLACIER);
    let check_navy = count_check_navy_pixels(canvas, hh, rh);
    assert!(
        check_navy >= 8,
        "expected navy check mark pixels in leading slot, found {check_navy}"
    );
}
