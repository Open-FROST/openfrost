//! `signer-pi`: the OpenFROST reference signer on a Raspberry Pi Zero 2 W with Adafruit's 1.3"
//! TFT Bonnet, serving the Frostsnap app over the USB gadget's serial port. systemd starts it
//! at boot (see `pi/` in the repository) and again whenever it ends: after an erase, it starts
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
    use signer_pi::board::{self, RaspberryPi};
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

    /// Where the signer keeps its state: systemd's `StateDirectory=openfrost`.
    const STATE_DIR: &str = "/var/lib/openfrost/signer";
    /// The USB gadget's serial port, which `openfrost-usb-gadget.service` makes.
    const SERIAL_PORT: &str = "/dev/ttyGS0";

    type Ui = PiUi<Screen, Bonnet, SystemClock>;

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
                // Shown until a button is pressed; then systemd starts the signer again.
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
        let binding = board::binding(&RaspberryPi::default())?;
        let state = startup::unlock_or_create(ui, Path::new(STATE_DIR), &binding)?;
        serve(SerialLink::new(Path::new(SERIAL_PORT)), ui, state)
    }
}
