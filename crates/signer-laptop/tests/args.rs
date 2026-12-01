//! The command line.

use signer_laptop::args::Args;
use std::path::PathBuf;

fn parse(args: &[&str]) -> Result<Args, String> {
    Args::parse(args.iter().map(|arg| arg.to_string()))
}

#[test]
fn runs_on_the_default_state_directory() {
    assert_eq!(parse(&[]), Ok(Args::Run { state: None }));
}

#[test]
fn takes_another_state_directory() {
    assert_eq!(
        parse(&["--state", "/tmp/signer"]),
        Ok(Args::Run {
            state: Some(PathBuf::from("/tmp/signer"))
        })
    );
    assert!(parse(&["--state"]).is_err());
}

#[test]
fn help_and_unknown_arguments() {
    assert_eq!(parse(&["--help"]), Ok(Args::Help));
    assert_eq!(parse(&["-h"]), Ok(Args::Help));
    let refused = parse(&["--dev"]).unwrap_err();
    assert!(refused.contains("--dev"), "{refused}");
}
