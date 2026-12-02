//! `signer-desktop` is the OpenFROST reference signer as a development signer on a computer. It
//! serves the app over a pseudo-terminal and asks its questions in the terminal.
//!
//! Never use it for real funds. A share on the same computer as the Frostsnap app weakens the
//! threshold, because that computer then holds a share and also draws the screen that should check
//! the app's requests.

use anyhow::{bail, Context, Result};
use nix::sys::termios::{tcgetattr, tcsetattr, LocalFlags, SetArg};
use signer_core::flows::Flows;
use signer_core::identity;
use signer_core::session::Session;
use signer_core::signer::Signer;
use signer_core::storage::{self, OpenError, StateDir};
use signer_desktop::args::{Args, Command, USAGE};
use signer_desktop::pty::Pty;
use signer_desktop::terminal_ui::{Lines, TerminalUi, BANNER};
use std::path::Path;
use std::process::ExitCode;

const PASSWORD_TRIES: usize = 3;
const PASSWORD_NOTE: &str = "The device password unlocks this signer's shares on this computer. \
It isn't part of any backup and changes no keys. If you forget it, restore the shares from their \
backup words.";

fn main() -> ExitCode {
    println!("{BANNER}");
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let home = std::env::var_os("HOME")
        .context("HOME isn't set. Set it to your home folder and start again.")?;
    let args = Args::parse(std::env::args().skip(1), Path::new(&home))?;
    let lines = Lines::stdin()?;
    match args.command {
        Command::Help => {
            println!("{USAGE}");
            Ok(())
        }
        Command::Erase => erase(&args.state, &lines),
        Command::New => serve(&args.state, create(&args.state, &lines)?, &lines),
        Command::Run => serve(&args.state, unlock(&args.state, &lines)?, &lines),
    }
}

/// `serve` serves the app until an error stops the signer. After an erase over the protocol, a new
/// signer takes the old one's place on the same port, with a new device id.
fn serve(path: &Path, mut state: StateDir, lines: &Lines) -> Result<()> {
    let mut pty = Pty::open().context("couldn't open a pseudo-terminal")?;
    println!("Serial port for the app: {}", pty.path().display());
    loop {
        let ui = TerminalUi::new(lines.clone(), std::io::stdout());
        let flows = Flows::new(Signer::open(state)?, ui);
        let session = Session::new(pty, flows, identity::announcement());
        println!("Signer {} is waiting for the app.", session.device_id());
        pty = session.run()?;
        println!("The signer is erased. Set up a new signer in its place.");
        state = create(path, lines)?;
    }
}

fn create(path: &Path, lines: &Lines) -> Result<StateDir> {
    if path.exists() {
        bail!("There is already a signer at {}. Run without --new to use it, or with --erase to erase the signer.", path.display());
    }
    say(PASSWORD_NOTE);
    let password = loop {
        let first = read_password(lines, "Choose a device password: ")?;
        let again = read_password(lines, "Type it again: ")?;
        match (first.is_empty(), first == again) {
            (true, _) => say("The device password can't be empty."),
            (false, false) => say("Those didn't match."),
            (false, true) => break first,
        }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(StateDir::create(path, &password)?)
}

fn unlock(path: &Path, lines: &Lines) -> Result<StateDir> {
    if !path.exists() {
        bail!(
            "There is no signer at {}. Run with --new to make a signer.",
            path.display()
        );
    }
    for _ in 0..PASSWORD_TRIES {
        match StateDir::open(path, &read_password(lines, "Device password: ")?) {
            Ok(state) => return Ok(state),
            Err(OpenError::WrongPassword) => say("Wrong device password."),
            Err(e @ (OpenError::InUse | OpenError::Io(_))) => bail!("{e}."),
            Err(e) => bail!("{e}. Restore the shares from their backup words onto a new signer."),
        }
    }
    bail!("Wrong device password {PASSWORD_TRIES} times.")
}

fn erase(path: &Path, lines: &Lines) -> Result<()> {
    say(&format!("Erase the signer at {}? Its shares are gone for good unless you have their backups. Type yes to erase.", path.display()));
    if lines.wait().as_deref().map(str::trim) != Some("yes") {
        bail!("Nothing was erased.");
    }
    storage::erase_dir(path).with_context(|| format!("couldn't erase {}", path.display()))?;
    println!("The signer is erased.");
    Ok(())
}

fn say(text: &str) {
    println!("\n=== {BANNER} ===\n{text}");
}

/// `read_password` reads a line with the terminal's echo off, when standard input is a terminal.
fn read_password(lines: &Lines, prompt: &str) -> Result<String> {
    use std::io::Write;
    say(prompt.trim_end());
    let _ = std::io::stdout().flush();
    let stdin = std::io::stdin();
    let saved = tcgetattr(&stdin).ok();
    if let Some(mut quiet) = saved.clone() {
        quiet.local_flags.remove(LocalFlags::ECHO);
        tcsetattr(&stdin, SetArg::TCSANOW, &quiet)?;
    }
    let line = lines.wait();
    if let Some(saved) = saved {
        tcsetattr(&stdin, SetArg::TCSANOW, &saved)?;
    }
    line.context("input ended")
}
