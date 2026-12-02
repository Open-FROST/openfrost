//! This module holds what is on screen, and how the buttons change the screen.

use crate::entry::password::{PasswordEntry, PasswordOutcome};
use crate::entry::words::{BackupEntry, Outcome};
use crate::input::{Button, Event};
use crate::screen::draw::{self, Footer, BODY_LINES};
use crate::screen::frame::Frame;
use crate::screen::page::Page;
use crate::screen::pickers;
use signer_core::ui::BackupWords;
use std::time::Duration;
use zeroize::Zeroizing;

/// This is the longest the buttons may go unread during a hold. The session reads them every
/// 10 ms or so, and a longer gap, such as a slow write, restarts the hold.
const MAX_UNREAD: Duration = Duration::from_millis(100);
/// This is how many steps a hold's progress bar is drawn in, which is enough to look smooth and
/// few enough to redraw.
const PROGRESS_STEPS: u32 = 30;
/// This is the footer of a page that must be read to the end before it can be confirmed.
const READ_ON: &str = "Push down to keep reading";
/// This is the footer of a page either button closes.
const CLOSE: &str = "Press A or B to close";

/// A `Reply` is the user's action that answers what is on screen.
#[derive(Debug)]
pub enum Reply {
    Confirm,
    Cancel,
    Words(BackupWords),
    Password(Zeroizing<String>),
}

pub enum View {
    /// The view is a page to read. If `closes` is true, A or B closes the page.
    Read {
        page: Page,
        scroll: usize,
        closes: bool,
    },
    Ask(Ask),
    Backup {
        title: &'static str,
        /// This is the key whose backup it is, from the app.
        about: Option<String>,
        entry: Box<BackupEntry>,
    },
    Password {
        title: &'static str,
        entry: PasswordEntry,
    },
}

/// An `Ask` is a page the user confirms by holding A, once they have read it all, or refuses with
/// B.
pub struct Ask {
    page: Page,
    scroll: usize,
    seen_end: bool,
    hint: &'static str,
    hold: Duration,
    held_since: Option<Duration>,
    /// This is true once A went down on this page after it had been read. A hold is then under
    /// way, timed from `held_since` while A reads as pressed.
    armed: bool,
}

impl View {
    pub fn read(page: Page, closes: bool) -> Self {
        View::Read {
            page,
            scroll: 0,
            closes,
        }
    }

    pub fn ask(page: Page, hint: &'static str, hold: Duration) -> Self {
        let seen_end = page.lines.len() <= BODY_LINES;
        View::Ask(Ask {
            page,
            scroll: 0,
            seen_end,
            hint,
            hold,
            held_since: None,
            armed: false,
        })
    }

    pub fn on(&mut self, event: Event, now: Duration) -> Option<Reply> {
        match (self, event) {
            (View::Ask(ask), event) => ask.on(event, now),
            (View::Read { closes: true, .. }, Event::Down(Button::A | Button::B)) => {
                Some(Reply::Confirm)
            }
            (View::Read { page, scroll, .. }, Event::Down(button)) => {
                *scroll = scrolled(*scroll, page, button);
                None
            }
            (View::Backup { entry, .. }, Event::Down(button)) => match entry.on(button) {
                Outcome::Continue => None,
                Outcome::Done(backup) => Some(Reply::Words(backup)),
                Outcome::Cancel => Some(Reply::Cancel),
            },
            (View::Password { entry, .. }, Event::Down(button)) => match entry.on(button) {
                PasswordOutcome::Continue => None,
                PasswordOutcome::Done(password) => Some(Reply::Password(password)),
                PasswordOutcome::Back => Some(Reply::Cancel),
            },
            (_, Event::Up(_)) => None,
        }
    }

    /// `watch_hold` keeps a hold of A honest. The hold stops the moment A reads up, before any
    /// debounce, and starts over when A reads down again, or after the buttons went unread for
    /// `unread`, because time nobody watched isn't a hold.
    pub fn watch_hold(&mut self, a_down: bool, unread: Duration, now: Duration) {
        let View::Ask(ask) = self else {
            return;
        };
        if !a_down {
            ask.held_since = None;
        } else if ask.armed && (ask.held_since.is_none() || unread > MAX_UNREAD) {
            // Down again after a bounce, or after time nobody watched: time it from now.
            ask.held_since = Some(now);
        }
    }

    /// `on_time` returns the reply once a hold has gone on long enough.
    pub fn on_time(&self, now: Duration) -> Option<Reply> {
        match self {
            View::Ask(ask) => ask
                .progress(now)
                .filter(|p| *p >= 1.0)
                .map(|_| Reply::Confirm),
            _ => None,
        }
    }

    /// `progress_step` returns the step a hold's progress bar is on, if A is held. The screen is
    /// redrawn when the step moves.
    pub fn progress_step(&self, now: Duration) -> Option<u32> {
        match self {
            View::Ask(ask) => ask
                .progress(now)
                .map(|p| (p * PROGRESS_STEPS as f32) as u32),
            _ => None,
        }
    }

    pub fn draw(&self, frame: &mut Frame, now: Duration) {
        match self {
            View::Read {
                page,
                scroll,
                closes,
            } => {
                let hint = if *closes { CLOSE } else { "" };
                let footer = Footer {
                    hint,
                    progress: None,
                };
                draw::page(frame, page, *scroll, &footer)
            }
            View::Ask(ask) => {
                let hint = if ask.seen_end { ask.hint } else { READ_ON };
                let progress = ask.progress(now);
                draw::page(frame, &ask.page, ask.scroll, &Footer { hint, progress })
            }
            View::Backup {
                title,
                about,
                entry,
            } => pickers::backup(frame, title, about.as_deref(), entry),
            View::Password { title, entry } => pickers::password(frame, title, entry),
        }
    }
}

impl Ask {
    fn on(&mut self, event: Event, now: Duration) -> Option<Reply> {
        match event {
            Event::Down(Button::B) => return Some(Reply::Cancel),
            Event::Down(Button::A) if self.seen_end => {
                self.armed = true;
                self.held_since = Some(now);
            }
            Event::Up(Button::A) => {
                self.armed = false;
                self.held_since = None;
            }
            Event::Down(button) => {
                self.scroll = scrolled(self.scroll, &self.page, button);
                self.seen_end |= self.scroll + BODY_LINES >= self.page.lines.len();
            }
            Event::Up(_) => {}
        }
        None
    }

    /// `progress` says how far through the hold A is, from 0 to 1, while it is held.
    fn progress(&self, now: Duration) -> Option<f32> {
        let held = now.saturating_sub(self.held_since?);
        Some((held.as_secs_f32() / self.hold.as_secs_f32()).min(1.0))
    }
}

/// `scrolled` returns the scroll after the joystick moves up or down a line.
fn scrolled(scroll: usize, page: &Page, button: Button) -> usize {
    let last = page.lines.len().saturating_sub(BODY_LINES);
    match button {
        Button::Up => scroll.saturating_sub(1),
        Button::Down => (scroll + 1).min(last),
        _ => scroll,
    }
}
