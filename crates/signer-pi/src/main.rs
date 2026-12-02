//! `signer-pi` is the OpenFROST reference signer on a Raspberry Pi Zero 2 W with Adafruit's 1.3"
//! TFT Bonnet. It serves the Frostsnap app over the USB gadget's serial port. systemd starts it
//! at boot (see `pi/` in the repository) and again whenever it ends, so after an erase it starts
//! as a new signer.

use std::process::ExitCode;

#[cfg(target_os = "linux")]
fn main() -> ExitCode {
    pi::main()
}

#[cfg(not(target_os = "linux"))]
fn main() -> ExitCode {
    eprintln!("signer-pi runs on a Raspberry Pi. For development, use signer-desktop.");
    ExitCode::FAILURE
}

#[cfg(target_os = "linux")]
mod pi {
    use nix::sys::mman::{mlockall, MlockAllFlags};
    use nix::sys::prctl;
    use signer_pi::board::{self, RaspberryPi};
    use signer_pi::bonnet::{SERIAL_PORT, STATE_DIR};
    use signer_pi::hardware::{Bonnet, Screen};
    use signer_pi::input::SystemClock;
    use signer_pi::screen::page::Page;
    use signer_pi::serial::SerialLink;
    use signer_pi::serve::serve;
    use signer_pi::startup;
    use signer_pi::ui::PiUi;
    use std::io;
    use std::path::Path;
    use std::process::ExitCode;

    type Ui = PiUi<Screen, Bonnet, SystemClock>;

    /// `guard_memory` keeps every secret the signer holds (the device password, its keys, a backup
    /// on screen) off the SD card. It locks the signer's memory, so none of it is swapped out, and
    /// disables core dumps.
    fn guard_memory() -> io::Result<()> {
        mlockall(MlockAllFlags::MCL_CURRENT | MlockAllFlags::MCL_FUTURE).map_err(|e| {
            io::Error::other(format!(
                "couldn't lock the signer's memory ({e}). Start it with openfrost-signer.service, which allows the lock."
            ))
        })?;
        prctl::set_dumpable(false)?;
        Ok(())
    }

    pub fn main() -> ExitCode {
        let ui = Screen::open().and_then(|screen| {
            let bonnet = Bonnet::open()?;
            Ok(PiUi::new(screen, bonnet, SystemClock::default()))
        });
        let mut ui = match ui {
            Ok(ui) => ui,
            Err(e) => {
                eprintln!("signer-pi: the bonnet didn't start: {e}");
                return ExitCode::FAILURE;
            }
        };
        match run(&mut ui) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("signer-pi: {e}");
                // The page stays until a button is pressed, and then systemd starts the signer
                // again.
                let stopped = Page::new("Stopped")
                    .warn(&e.to_string())
                    .gap()
                    .say("Press A or B to start again.");
                let _ = ui.acknowledge(stopped);
                ExitCode::FAILURE
            }
        }
    }

    fn run(ui: &mut Ui) -> io::Result<()> {
        guard_memory()?;
        let binding = board::binding(&RaspberryPi::default())?;
        let state = startup::unlock_or_create(ui, Path::new(STATE_DIR), &binding)?;
        serve(SerialLink::new(Path::new(SERIAL_PORT)), ui, state)
    }
}
