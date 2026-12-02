//! This module runs before the signer serves the app. It unlocks the signer's state with the
//! device password, or sets up a new signer. A card that won't open (another board's, a damaged
//! one, or one whose password is forgotten) can be erased here, after a long hold, to start
//! again.

use crate::input::{Buttons, Clock};
use crate::screen::page::Page;
use crate::screen::Display;
use crate::ui::{PiUi, ERASE_HOLD};
use signer_core::storage::{self, Binding, OpenError, StateDir};
use std::io;
use std::path::Path;

const ERASE_HINT: &str = "Hold A 6 s to erase, B goes back";

/// `unlock_or_create` gives the signer's state, unlocked with the device password the user types.
/// If there is no signer at `path`, it sets up a new signer.
pub fn unlock_or_create<D: Display, B: Buttons, C: Clock>(
    ui: &mut PiUi<D, B, C>,
    path: &Path,
    binding: &Binding,
) -> io::Result<StateDir> {
    if !path.exists() {
        return create(ui, path, binding);
    }
    loop {
        let Some(password) = ui.read_password("Device password")? else {
            if offer_erase(ui, path, forgotten())? {
                return create(ui, path, binding);
            }
            continue;
        };
        ui.tell(Page::new("Unlocking").say("This takes a moment."))?;
        let refused = match StateDir::open_bound(path, &password, binding) {
            Ok(state) => return Ok(state),
            Err(OpenError::WrongPassword) => {
                ui.acknowledge(
                    Page::new("Wrong password").warn("That isn't this signer's device password."),
                )?;
                continue;
            }
            Err(OpenError::OtherBoard) => other_board(),
            Err(OpenError::Corrupt { file }) => damaged(&file),
            Err(OpenError::InUse) => return Err(io::Error::other(OpenError::InUse.to_string())),
            Err(OpenError::Io(e)) => return Err(e),
        };
        if offer_erase(ui, path, refused)? {
            return create(ui, path, binding);
        }
    }
}

/// `create` makes a new signer, with a new device id, under a device password the user types
/// twice.
fn create<D: Display, B: Buttons, C: Clock>(
    ui: &mut PiUi<D, B, C>,
    path: &Path,
    binding: &Binding,
) -> io::Result<StateDir> {
    ui.acknowledge(new_signer())?;
    let password = loop {
        let Some(first) = ui.read_password("New device password")? else {
            continue;
        };
        let Some(again) = ui.read_password("Type it again")? else {
            continue;
        };
        if first == again {
            break first;
        }
        ui.acknowledge(Page::new("Mismatch").warn("The two weren't the same. Try again."))?;
    };
    ui.tell(Page::new("Setting up").say("This takes a moment."))?;
    StateDir::create_bound(path, &password, binding)
}

/// `offer_erase` erases the state at `path` if the user holds A through `page`. It returns true if
/// it erased the state.
fn offer_erase<D: Display, B: Buttons, C: Clock>(
    ui: &mut PiUi<D, B, C>,
    path: &Path,
    page: Page,
) -> io::Result<bool> {
    if !ui.confirm(page, ERASE_HINT, ERASE_HOLD)? {
        return Ok(false);
    }
    ui.tell(Page::new("Erasing").say("The signer is being erased."))?;
    storage::erase_dir(path)?;
    Ok(true)
}

fn new_signer() -> Page {
    Page::new("New signer")
        .say("Choose a device password. It unlocks this signer's shares on this card.")
        .gap()
        .note("It isn't part of any backup and changes no keys. If you forget it, restore the shares from their backup words.")
}

fn forgotten() -> Page {
    Page::new("Forgotten")
        .say("Without its device password, this signer can't be opened. Erase it, then restore its shares from their backup words.")
}

fn other_board() -> Page {
    Page::new("Wrong board")
        .warn("This SD card belongs to another signer board.")
        .say("Put it back in its own board. Or erase it, then restore its shares from their backup words.")
}

fn damaged(file: &str) -> Page {
    Page::new("Damaged")
        .warn(&format!(
            "This signer's state is damaged (the {file} file)."
        ))
        .say("Erase it, then restore its shares from their backup words.")
}
