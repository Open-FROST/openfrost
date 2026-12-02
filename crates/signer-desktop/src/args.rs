//! This module parses the command line.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};

/// This is where the signer keeps its state, under the home directory, unless `--state` names
/// another directory.
const DEFAULT_STATE: &str = ".openfrost-dev/default";

/// This is the usage text that `--help` prints.
pub const USAGE: &str = "\
Usage: signer-desktop [--state <dir>] [--new | --erase]

  --state <dir>  Use <dir> as the signer's state directory, in place of ~/.openfrost-dev/default.
  --new          Make a new signer in the state directory.
  --erase        Erase the signer in the state directory, without its device password.";

/// A `Command` is the action the user asked the program to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// The program unlocks the signer and serves the app.
    Run,
    /// The program makes a new signer, then serves the app.
    New,
    /// The program erases the signer without its device password.
    Erase,
    /// The program prints the usage text.
    Help,
}

/// `Args` is the parsed command line.
#[derive(Debug)]
pub struct Args {
    /// This is the signer's state directory.
    pub state: PathBuf,
    /// This is the command to run.
    pub command: Command,
}

impl Args {
    /// `parse` reads the arguments after the program's name. The state directory defaults to
    /// `.openfrost-dev/default` under `home`. An unknown argument, a second command flag such as
    /// `--new` with `--erase` or `--help`, and a `--state` with no directory are errors.
    pub fn parse(args: impl IntoIterator<Item = String>, home: &Path) -> Result<Self> {
        let mut state = home.join(DEFAULT_STATE);
        let mut command = Command::Run;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let chosen = match arg.as_str() {
                "--state" => {
                    state = args.next().context("--state needs a directory")?.into();
                    continue;
                }
                "--new" => Command::New,
                "--erase" => Command::Erase,
                "--help" | "-h" => Command::Help,
                other => bail!("unknown argument {other:?}\n\n{USAGE}"),
            };
            if command != Command::Run {
                bail!("choose one of --new and --erase\n\n{USAGE}");
            }
            command = chosen;
        }
        Ok(Args { state, command })
    }
}
