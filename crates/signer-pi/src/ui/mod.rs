//! `PiUi` is the signer's screen and buttons, in the shape that `signer-core` expects.
//!
//! Each prompt replaces what is on screen. The buttons are read on every `poll`, which the
//! session calls between reads from the app, so the signer keeps hearing the app while a
//! prompt waits. A button already down when a screen appears is ignored until it is let go, so a
//! press meant for one screen never answers the next screen.

mod blocking;
mod view;

use crate::input::{Button, Buttons, Clock, Event, Keypad, Pressed};
use crate::screen::frame::Frame;
use crate::screen::{content, Display};
use signer_core::ui::{
    AddressSummary, Answer, BackupWords, KeygenSummary, RestoredSummary, SignSummary, SignerUi,
};
use std::io;
use std::time::Duration;
use view::{Reply, View};

/// This is how long A is held to confirm, Frostsnap's normal hold.
pub const CONFIRM_HOLD: Duration = Duration::from_secs(2);
/// This is how long A is held to erase, Frostsnap's long hold.
pub const ERASE_HOLD: Duration = Duration::from_secs(6);

/// `PiUi` is the [`SignerUi`] for the bonnet's screen and buttons, with a clock for holds and
/// debouncing.
pub struct PiUi<D, B, C> {
    display: D,
    buttons: B,
    clock: C,
    keypad: Keypad,
    view: View,
    idle: bool,
    /// These are the buttons that were down, or on their way down, when the view appeared.
    stale: Pressed,
    /// This is when the buttons were last read.
    last_read: Option<Duration>,
    frame: Frame,
    /// This is the progress step the screen was last drawn at, or `None` if it must be drawn.
    drawn: Option<Option<u32>>,
    /// This is why the screen or buttons stopped working. Once it is set, nothing is answered.
    failure: Option<io::Error>,
}

impl<D: Display, B: Buttons, C: Clock> PiUi<D, B, C> {
    /// `new` starts on the idle screen, with `display`, `buttons` and `clock`.
    pub fn new(display: D, buttons: B, clock: C) -> Self {
        PiUi {
            display,
            buttons,
            clock,
            keypad: Keypad::default(),
            view: View::read(content::idle(), false),
            idle: true,
            stale: Pressed::NONE,
            last_read: None,
            frame: Frame::default(),
            drawn: None,
            failure: None,
        }
    }

    /// `take_failure` gives the reason the screen or buttons failed, if they failed. A signer
    /// that can't show its user what it is doing, or hear their answer, must stop.
    pub fn take_failure(&mut self) -> Option<io::Error> {
        self.failure.take()
    }

    fn set_view(&mut self, view: View) {
        self.view = view;
        self.idle = false;
        self.stale = self.keypad.down();
        self.drawn = None;
    }

    fn ask(&mut self, page: crate::screen::page::Page, hint: &'static str, hold: Duration) {
        self.set_view(View::ask(page, hint, hold));
    }

    /// `step` reads the buttons, acts on what changed, and redraws if anything changed.
    fn step(&mut self) -> io::Result<Option<Reply>> {
        let now = self.clock.now();
        let raw = self.buttons.read()?;
        let unread = now.saturating_sub(self.last_read.unwrap_or(now));
        self.last_read = Some(now);
        let mut reply = None;
        for event in self.keypad.update(raw, now) {
            if self.is_stale(event) || reply.is_some() {
                continue;
            }
            self.drawn = None;
            reply = self.view.on(event, now);
        }
        // A stale button that is all the way up again is fresh.
        self.stale = self.stale.and(self.keypad.down());
        let a_down = raw.contains(Button::A) && !self.stale.contains(Button::A);
        self.view.watch_hold(a_down, unread, now);
        let reply = reply.or_else(|| self.view.on_time(now));
        if reply.is_some() {
            // Answered: nothing more can come from this screen.
            self.set_view(View::read(content::working(), false));
        }
        self.redraw()?;
        Ok(reply)
    }

    /// `is_stale` says whether `event` comes from a stale button, which the view mustn't see.
    /// Letting a stale button go makes it fresh.
    fn is_stale(&mut self, event: Event) -> bool {
        match event {
            Event::Down(button) => self.stale.contains(button),
            Event::Up(button) => {
                let stale = self.stale.contains(button);
                self.stale = self.stale.with(button, false);
                stale
            }
        }
    }

    fn redraw(&mut self) -> io::Result<()> {
        let now = self.clock.now();
        let step = self.view.progress_step(now);
        if self.drawn == Some(step) {
            return Ok(());
        }
        self.view.draw(&mut self.frame, now);
        self.display.show(&self.frame)?;
        self.drawn = Some(step);
        Ok(())
    }
}

impl<D: Display, B: Buttons, C: Clock> SignerUi for PiUi<D, B, C> {
    fn name_preview(&mut self, name: &str) {
        self.set_view(View::read(content::name_preview(name), false));
    }

    fn keygen_check(&mut self, check: &KeygenSummary) {
        let hint = "Hold A on a match, B to refuse";
        self.ask(content::keygen(check), hint, CONFIRM_HOLD);
    }

    fn sign(&mut self, task: &SignSummary) {
        self.ask(
            content::sign(task),
            "Hold A to sign, B to refuse",
            CONFIRM_HOLD,
        );
    }

    fn verify_address(&mut self, address: &AddressSummary) {
        self.set_view(View::read(content::verify_address(address), true));
    }

    fn reveal_backup(&mut self, key_name: &str) {
        let hint = "Hold A to show, B to refuse";
        self.ask(content::reveal_backup(key_name), hint, CONFIRM_HOLD);
    }

    fn show_backup(&mut self, backup: &BackupWords) {
        let hint = "Hold A once written, B to stop";
        self.ask(content::show_backup(backup), hint, CONFIRM_HOLD);
    }

    fn check_backup(&mut self, key_name: &str) {
        self.set_view(View::Backup {
            title: "Check",
            about: Some(key_name.into()),
            entry: Default::default(),
        });
    }

    fn backup_checked(&mut self, matches: bool) {
        self.set_view(View::read(content::backup_checked(matches), false));
    }

    fn enter_backup(&mut self) {
        self.set_view(View::Backup {
            title: "Restore",
            about: None,
            entry: Default::default(),
        });
    }

    fn backup_saved(&mut self, restored: &RestoredSummary) {
        self.set_view(View::read(content::backup_saved(restored), false));
    }

    fn confirm_erase(&mut self) {
        let hint = "Hold A 6 s to erase, B to keep";
        self.ask(content::confirm_erase(), hint, ERASE_HOLD);
    }

    fn dismiss(&mut self) {
        if !self.idle {
            self.set_view(View::read(content::idle(), false));
            self.idle = true;
        }
    }

    fn app_too_old(&mut self) {
        self.set_view(View::read(content::app_too_old(), false));
    }

    fn poll(&mut self) -> Option<Answer> {
        if self.failure.is_some() {
            return None;
        }
        match self.step() {
            Ok(Some(Reply::Confirm)) => Some(Answer::Confirm),
            Ok(Some(Reply::Cancel)) => Some(Answer::Cancel),
            Ok(Some(Reply::Words(backup))) => Some(Answer::Words(backup)),
            Ok(Some(Reply::Password(_)) | None) => None,
            Err(e) => {
                self.failure = Some(e);
                None
            }
        }
    }
}
