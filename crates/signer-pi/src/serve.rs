//! This module serves the app. It runs the session over the serial link, with prompts on the
//! screen, until the user erases the signer or something fails.

use crate::input::{Buttons, Clock};
use crate::screen::page::Page;
use crate::screen::Display;
use crate::ui::PiUi;
use signer_core::flows::Flows;
use signer_core::identity;
use signer_core::session::{Session, StepOutcome};
use signer_core::signer::Signer;
use signer_core::storage::StateDir;
use signer_core::transport::Transport;
use signer_core::ui::SignerUi;
use std::io;

/// `serve` serves the app over `link` until the user erases the signer, then returns. The signer
/// then restarts with a new state, the way Frostsnap devices restart. A screen or buttons that
/// stop working end it with their error, because the signer can't act for a user it can't show
/// or hear.
pub fn serve<T: Transport, D: Display, B: Buttons, C: Clock>(
    link: T,
    ui: &mut PiUi<D, B, C>,
    state: StateDir,
) -> io::Result<()> {
    let signer = Signer::open(state).map_err(|e| io::Error::other(e.to_string()))?;
    // Whatever startup showed last ("Unlocking", "Setting up") gives way to the ready screen.
    ui.dismiss();
    let flows = Flows::new(signer, &mut *ui);
    let mut session = Session::new(link, flows, identity::announcement());
    loop {
        let outcome = session.step()?;
        if let Some(failure) = session.ui().take_failure() {
            return Err(failure);
        }
        if outcome == StepOutcome::Erase {
            session
                .ui()
                .tell(Page::new("Erasing").say("The signer is being erased."))?;
            session.erase()?;
            return Ok(());
        }
    }
}
