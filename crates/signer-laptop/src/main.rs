//! `signer-laptop` is the OpenFROST laptop signer. It talks to the Frostsnap app over a serial
//! cable.

use eframe::egui;
use signer_laptop::app::{App, TITLE};
use signer_laptop::args::{Args, USAGE};
use signer_laptop::ports::SerialPorts;
use signer_laptop::state;
use std::path::PathBuf;
use std::process::ExitCode;

const WINDOW_SIZE: [f32; 2] = [600.0, 760.0];
const MIN_WINDOW_SIZE: [f32; 2] = [480.0, 520.0];

fn main() -> ExitCode {
    let state = match chosen_state_dir() {
        Ok(Some(state)) => state,
        Ok(None) => return ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let app =
        Box::new(|_: &eframe::CreationContext| Ok(Box::new(App::new(SerialPorts, state)) as _));
    match eframe::run_native(TITLE, options(), app) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("The window didn't open ({e}).");
            ExitCode::FAILURE
        }
    }
}

/// `chosen_state_dir` returns the state directory to run on, or `None` once the usage is printed.
fn chosen_state_dir() -> Result<Option<PathBuf>, String> {
    let state = match Args::parse(std::env::args().skip(1))? {
        Args::Help => {
            println!("{USAGE}");
            return Ok(None);
        }
        Args::Run { state } => state.or_else(state::default_dir),
    };
    let state = state.ok_or(format!(
        "HOME isn't set. Name a state directory with --state.\n\n{USAGE}"
    ))?;
    state::resolve(&state).map(Some)
}

fn options() -> eframe::NativeOptions {
    let viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_min_inner_size(MIN_WINDOW_SIZE);
    eframe::NativeOptions {
        viewport,
        ..Default::default()
    }
}
