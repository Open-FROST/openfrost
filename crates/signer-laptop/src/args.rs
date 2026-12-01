//! The command line.

use std::path::PathBuf;

pub const USAGE: &str = "\
signer-laptop [--state <dir>]

  --state <dir>  Use <dir> as the signer's state directory, in place of this laptop's app data.";

#[derive(Debug, PartialEq, Eq)]
pub enum Args {
    /// Run the signer, on `state` or the default state directory.
    Run {
        state: Option<PathBuf>,
    },
    Help,
}

impl Args {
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
