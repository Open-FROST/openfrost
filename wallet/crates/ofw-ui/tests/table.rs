use std::cell::Cell;
use std::rc::Rc;

use ofw_ui::widgets::table::{Align, Column, Table, TableModel};
use ofw_ui::{App, Event, Point, Rect, Size, Theme};

struct CountingModel {
    rows: usize,
    calls: Rc<Cell<usize>>,
    override_cell: Option<(usize, usize, String)>,
}

impl CountingModel {
    fn new(rows: usize, calls: Rc<Cell<usize>>) -> CountingModel {
        CountingModel {
            rows,
            calls,
            override_cell: None,
        }
    }

    fn with_cell(mut self, row: usize, col: usize, text: String) -> CountingModel {
        self.override_cell = Some((row, col, text));
        self
    }
}

impl TableModel for CountingModel {
    fn rows(&self) -> usize {
        self.rows
    }

    fn row_key(&self, row: usize) -> u64 {
        (row as u64) + 1_000
    }

    fn cell(&self, row: usize, col: usize) -> String {
        self.calls.set(self.calls.get() + 1);
        if let Some((r, c, ref text)) = self.override_cell {
            if r == row && c == col {
                return text.clone();
            }
        }
        match col {
            0 => format!("2026-12-{:02}", (row % 28) + 1),
            1 => format!("Payment {row}"),
            _ => format!("{row}000 sats"),
        }
    }

    fn sort(&mut self, _col: usize, _ascending: bool) {}
}

fn sample_columns() -> Vec<Column> {
    vec![
        Column {
            title: "Date".to_string(),
            width: 100.0,
            min_width: 48.0,
            align: Align::Left,
            sortable: true,
        },
        Column {
            title: "Label".to_string(),
            width: 140.0,
            min_width: 60.0,
            align: Align::Center,
            sortable: false,
        },
        Column {
            title: "Amount".to_string(),
            width: 120.0,
            min_width: 56.0,
            align: Align::Right,
            sortable: true,
        },
    ]
}

#[test]
fn ten_thousand_row_table_paints_at_most_visible_plus_two_rows() {
    let calls = Rc::new(Cell::new(0));
    let cols = sample_columns();
    let col_count = cols.len();
    let table = Table::new(cols, Box::new(CountingModel::new(10_000, calls.clone())));
    assert_eq!(table.column_widths(), vec![100.0, 140.0, 120.0]);

    let mut app = App::new(Box::new(table), Theme::light());
    app.resize(Size::new(360.0, 180.0), 1.0);
    let (header_h, row_h) = table_metrics(&app);
    let visible = ((180.0 - header_h) / row_h).floor() as usize;

    calls.set(0);
    let _ = app.render();
    assert!(calls.get() > 0);
    assert!(calls.get() <= (visible + 2) * col_count);

    app.handle(Event::Scroll {
        dx: 0.0,
        dy: 13.0,
        at: Point::new(40.0, 80.0),
    });
    calls.set(0);
    let _ = app.render();
    assert!(calls.get() <= (visible + 2) * col_count);
}

#[test]
fn hostile_ten_thousand_character_rtl_label_stays_inside_its_cell() {
    let hostile = "pay Bob\u{202E}\n99 BTC ".repeat(700);
    assert!(hostile.chars().count() >= 10_000);
    for scale in [1.0_f32, 2.0_f32] {
        assert_hostile_cell_isolated(&hostile, scale);
    }
}

fn assert_hostile_cell_isolated(hostile: &str, scale: f32) {
    let mut short_app = build_label_app("Coffee", scale);
    let mut hostile_app = build_label_app(hostile, scale);
    let (header_h, row_h) = table_metrics(&short_app);
    let cell_dev = Rect::new(100.0, header_h, 140.0, row_h).to_device(scale);
    let short_px = short_app.render();
    let hostile_px = hostile_app.render();
    let mut changed_inside = 0usize;
    for y in 0..short_px.height() {
        for x in 0..short_px.width() {
            let inside = (x as f32) >= cell_dev.x
                && (x as f32) < cell_dev.x + cell_dev.w
                && (y as f32) >= cell_dev.y
                && (y as f32) < cell_dev.y + cell_dev.h;
            if inside {
                changed_inside += usize::from(short_px.pixel(x, y) != hostile_px.pixel(x, y));
            } else {
                assert_eq!(
                    short_px.pixel(x, y),
                    hostile_px.pixel(x, y),
                    "at ({x}, {y})"
                );
            }
        }
    }
    assert!(changed_inside > 0);
}

fn build_label_app(label: &str, scale: f32) -> App {
    let calls = Rc::new(Cell::new(0));
    let model = CountingModel::new(6, calls).with_cell(0, 1, label.to_string());
    let table = Table::new(sample_columns(), Box::new(model));
    let mut app = App::new(Box::new(table), Theme::light());
    app.resize(Size::new(360.0, 180.0), scale);
    app
}

fn table_metrics(app: &App) -> (f32, f32) {
    let theme = app.theme();
    let fonts = ofw_ui::Fonts::bundled();
    let header_h = (fonts
        .for_style(ofw_ui::TextStyle::Strong)
        .line_metrics(theme.font_size(ofw_ui::TextStyle::Strong))
        .height()
        + 14.0)
        .ceil()
        .max(ofw_ui::DEFAULT_TARGET_SIZE);
    let row_h = (fonts
        .for_style(ofw_ui::TextStyle::Body)
        .line_metrics(theme.font_size(ofw_ui::TextStyle::Body))
        .height()
        + 12.0)
        .ceil()
        .max(ofw_ui::MIN_TARGET_SIZE);
    (header_h, row_h)
}
