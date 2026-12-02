//! These screens wait for the user before the signer serves the app. They ask for the device
//! password and its related questions. Nothing else is listening then, so they can block.

use super::view::{Reply, View};
use super::PiUi;
use crate::input::{Buttons, Clock};
use crate::screen::page::Page;
use crate::screen::Display;
use std::io;
use std::time::Duration;
use zeroize::Zeroizing;

/// This is how often a waiting screen reads the buttons.
const TICK: Duration = Duration::from_millis(10);

impl<D: Display, B: Buttons, C: Clock> PiUi<D, B, C> {
    /// `tell` shows `page` until something else is shown.
    pub fn tell(&mut self, page: Page) -> io::Result<()> {
        self.set_view(View::read(page, false));
        self.redraw()
    }

    /// `acknowledge` shows `page` until the user presses A or B.
    pub fn acknowledge(&mut self, page: Page) -> io::Result<()> {
        self.set_view(View::read(page, true));
        self.wait().map(drop)
    }

    /// `confirm` asks the user to hold A to go on, or to press B to stop. It returns true if they
    /// held A.
    pub fn confirm(&mut self, page: Page, hint: &'static str, hold: Duration) -> io::Result<bool> {
        self.set_view(View::ask(page, hint, hold));
        Ok(matches!(self.wait()?, Reply::Confirm))
    }

    /// `read_password` asks for a device password. It returns `None` if the user presses B
    /// with nothing typed.
    pub fn read_password(&mut self, title: &'static str) -> io::Result<Option<Zeroizing<String>>> {
        let entry = Default::default();
        self.set_view(View::Password { title, entry });
        match self.wait()? {
            Reply::Password(password) => Ok(Some(password)),
            _ => Ok(None),
        }
    }

    fn wait(&mut self) -> io::Result<Reply> {
        loop {
            if let Some(reply) = self.step()? {
                return Ok(reply);
            }
            self.clock.sleep(TICK);
        }
    }
}
