//! `signer-laptop`: the OpenFROST laptop signer, talking to the Frostsnap app over a serial cable.

use eframe::egui;
use signer_laptop::app::{App, TITLE};
use signer_laptop::args::{Args, USAGE};
use signer_laptop::ports::SerialPorts;
use signer_laptop::state;
use std::process::ExitCode;

const WINDOW_SIZE: [f32; 2] = [600.0, 760.0];
const MIN_WINDOW_SIZE: [f32; 2] = [480.0, 520.0];

fn main() -> ExitCode {
    let state = match Args::parse(std::env::args().skip(1)) {
        Ok(Args::Help) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Ok(Args::Run { state }) => state.or_else(state::default_dir),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let Some(state) = state else {
        eprintln!("HOME isn't set. Name a state directory with --state.\n\n{USAGE}");
        return ExitCode::FAILURE;
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_min_inner_size(MIN_WINDOW_SIZE);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let started = eframe::run_native(
        TITLE,
        options,
        Box::new(|_| Ok(Box::new(App::new(SerialPorts, state)))),
    );
    match started {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Couldn't open the window: {e}");
            ExitCode::FAILURE
        }
    }
}
