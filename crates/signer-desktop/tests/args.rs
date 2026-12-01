use signer_desktop::args::{Args, Command};
use std::path::{Path, PathBuf};

fn parse(args: &[&str]) -> anyhow::Result<Args> {
    Args::parse(
        args.iter().map(|arg| arg.to_string()),
        Path::new("/home/me"),
    )
}

#[test]
fn defaults_to_running_the_default_signer() {
    let args = parse(&[]).unwrap();
    assert_eq!(args.command, Command::Run);
    assert_eq!(args.state, PathBuf::from("/home/me/.openfrost-dev/default"));
}

#[test]
fn takes_a_state_directory_and_one_command() {
    let args = parse(&["--state", "/tmp/s", "--new"]).unwrap();
    assert_eq!((args.command, args.state), (Command::New, "/tmp/s".into()));
    assert_eq!(parse(&["--erase"]).unwrap().command, Command::Erase);
    assert_eq!(parse(&["--help"]).unwrap().command, Command::Help);
}

#[test]
fn refuses_what_it_doesnt_understand() {
    assert!(parse(&["--new", "--erase"]).is_err());
    assert!(parse(&["--state"]).is_err());
    assert!(parse(&["--passphrase"]).is_err());
}
