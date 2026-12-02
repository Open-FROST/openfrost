//! This module parses the command line.

use std::path::PathBuf;

/// This is the usage text that `--help` prints.
pub const USAGE: &str = "\
signer-laptop [--state <dir>]

  --state <dir>  Use <dir> as the signer's state directory, in place of this laptop's app data.";

/// `Args` is the parsed command line.
#[derive(Debug, PartialEq, Eq)]
pub enum Args {
    /// The program runs the signer, on `state` or the default state directory.
    Run {
        /// This is the state directory `--state` named, if the flag was given.
        state: Option<PathBuf>,
    },
    /// The program prints the usage text.
    Help,
}

impl Args {
    /// `parse` reads the arguments after the program's name. An unknown argument is an error,
    /// with the usage text.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut state = None;
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--state" => state = Some(args.next().ok_or("--state needs a directory")?.into()),
                "--help" | "-h" => return Ok(Args::Help),
                other => {
                    return Err(format!(
                        "{other:?} isn't an argument this signer takes.\n\n{USAGE}"
                    ))
                }
            }
        }
        Ok(Args::Run { state })
    }
}
