//! Test doubles for the signer: an in-memory wire to the app, a scripted user, and a signer in
//! a temporary state directory. Each test file uses a different part, hence `dead_code`.
#![allow(dead_code)]

pub mod net;
pub mod scenario;
pub mod ui;
pub mod wire;

use signer_core::flows::Flows;
use signer_core::signer::Signer;
use signer_core::storage::{Record, StateDir};
use std::path::{Path, PathBuf};
use ui::ScriptedUi;

pub const PASSWORD: &str = "device password";

/// A new signer in `parent`, with `name` already saved if given.
pub fn new_signer(parent: &Path, name: Option<&str>) -> (PathBuf, Flows<ScriptedUi>, ScriptedUi) {
    let path = parent.join("signer");
    let mut state = StateDir::create(&path, PASSWORD).unwrap();
    if let Some(name) = name {
        state.append([Record::Name(name.into())]).unwrap();
    }
    let ui = ScriptedUi::default();
    let flows = Flows::new(Signer::open(state).unwrap(), ui.clone());
    (path, flows, ui)
}

/// The signer at `path`, started again, as after a restart.
pub fn reopen_signer(path: &Path, ui: &ScriptedUi) -> Flows<ScriptedUi> {
    let state = StateDir::open(path, PASSWORD).unwrap();
    Flows::new(Signer::open(state).unwrap(), ui.clone())
}
