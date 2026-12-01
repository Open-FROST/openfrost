//! This module draws the pickers. They take a backup's share number, its words and their
//! review, and the device password.

use super::draw::{self, Footer, Grid, BODY_LINES, LINE_PITCH, ON_HIGHLIGHT, PLAIN, STRONG, WARN};
use super::frame::{Frame, WIDTH};
use super::page::COLUMNS;
use super::text::{inert, wrap_exact};
use crate::entry::password::{self, PasswordEntry, CHARSET};
use crate::entry::words::{columns, BackupEntry, Choice, Stage, LETTER_COLUMNS, REVIEW_LINES};
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;
use frost_backup::NUM_WORDS;

/// This is where the choices start, under the line of what is typed.
const CHOICES_TOP: i32 = 62;
const LETTER_CELL: Size = Size::new(38, 29);
const WORD_CELL: Size = Size::new(228, 24);
const PASSWORD_CELL: Size = Size::new(28, 28);
const PASSWORD_ROWS: usize = 5;
/// This is how many lines a key's name may take above the share number.
const KEY_NAME_LINES: usize = 2;

/// `backup` draws a backup being entered. `about` names the key whose backup it is, when the app
/// gives a name.
pub fn backup(frame: &mut Frame, title: &str, about: Option<&str>, entry: &BackupEntry) {
    match entry.stage() {
        Stage::Index => index(frame, title, about, entry.index()),
        Stage::Word(i) => word(frame, i, entry),
        Stage::Review => review(frame, entry),
    }
}

fn index(frame: &mut Frame, title: &str, about: Option<&str>, index: u32) {
    draw::start(frame, title);
    if let Some(key_name) = about {
        draw::text(frame, "The backup of", draw::body_line(0), PLAIN);
        let name = wrap_exact(&inert(key_name), COLUMNS);
        for (row, line) in name.iter().take(KEY_NAME_LINES).enumerate() {
            draw::text(frame, line, draw::body_line(1 + row), STRONG);
        }
    }
    draw::text(frame, "Share number", draw::body_line(3), PLAIN);
    draw::centred(
        frame,
        &format!("#{index}"),
        Point::new(WIDTH as i32 / 2, 140),
        STRONG,
    );
    draw::text(frame, "Up or down changes it.", draw::body_line(7), PLAIN);
    let hint = "Press in for OK, B to go back";
    draw::footer(
        frame,
        &Footer {
            hint,
            progress: None,
        },
    );
}

fn word(frame: &mut Frame, i: usize, entry: &BackupEntry) {
    draw::start(frame, &format!("Word {} of {NUM_WORDS}", i + 1));
    draw::text(
        frame,
        &format!("{}_", entry.prefix()),
        draw::body_line(0),
        STRONG,
    );
    let choices = entry.choices();
    let labels: Vec<String> = choices.iter().map(label).collect();
    let columns = columns(&choices);
    let cell = if columns == LETTER_COLUMNS {
        LETTER_CELL
    } else {
        WORD_CELL
    };
    let grid = Grid {
        labels: &labels,
        columns,
        cursor: entry.cursor(),
        top: CHOICES_TOP,
        cell,
        first_row: 0,
        rows: labels.len().div_ceil(columns),
    };
    draw::grid(frame, &grid);
    let hint = "Press in to pick, B to go back";
    draw::footer(
        frame,
        &Footer {
            hint,
            progress: None,
        },
    );
}

fn label(choice: &Choice) -> String {
    match choice {
        Choice::Letter(letter) => letter.to_string(),
        Choice::Word(word) => word.to_string(),
    }
}

/// `review` draws every line entered, and keeps the highlighted one on screen.
fn review(frame: &mut Frame, entry: &BackupEntry) {
    draw::start(frame, "Review");
    let mut first_row = 0;
    if entry.invalid() {
        draw::text(frame, "The backup is invalid.", draw::body_line(0), WARN);
        first_row = 1;
    }
    let rows = BODY_LINES - first_row;
    let top = entry
        .review_line()
        .saturating_sub(rows / 2)
        .min(REVIEW_LINES - rows);
    for (row, line) in (top..REVIEW_LINES).take(rows).enumerate() {
        let at = draw::body_line(first_row + row);
        let color = if line == entry.review_line() {
            let band = Rectangle::new(
                at - Point::new(draw::MARGIN, 1),
                Size::new(WIDTH, LINE_PITCH as u32),
            );
            draw::fill(frame, band, draw::HIGHLIGHT);
            ON_HIGHLIGHT
        } else {
            PLAIN
        };
        draw::text(frame, &review_line(entry, line), at, color);
    }
    let hint = "A to use them, press in to edit";
    draw::footer(
        frame,
        &Footer {
            hint,
            progress: None,
        },
    );
}

fn review_line(entry: &BackupEntry, line: usize) -> String {
    match line {
        0 => format!("Share #{}", entry.index()),
        n => format!("{n:>2}. {}", entry.words()[n - 1].unwrap_or("?")),
    }
}

/// `password` draws the device password typed so far, masked, over the grid of characters.
pub fn password(frame: &mut Frame, title: &str, entry: &PasswordEntry) {
    draw::start(frame, title);
    draw::text(
        frame,
        &format!("{}_", entry.masked()),
        draw::body_line(0),
        STRONG,
    );
    let labels: Vec<String> = CHARSET.chars().map(String::from).collect();
    let rows = labels.len().div_ceil(password::COLUMNS);
    let cursor_row = entry.cursor() / password::COLUMNS;
    let first_row = cursor_row
        .saturating_sub(PASSWORD_ROWS / 2)
        .min(rows - PASSWORD_ROWS);
    let grid = Grid {
        labels: &labels,
        columns: password::COLUMNS,
        cursor: entry.cursor(),
        top: CHOICES_TOP,
        cell: PASSWORD_CELL,
        first_row,
        rows: PASSWORD_ROWS,
    };
    draw::grid(frame, &grid);
    let hint = "Press to type, B deletes, A done";
    draw::footer(
        frame,
        &Footer {
            hint,
            progress: None,
        },
    );
}
