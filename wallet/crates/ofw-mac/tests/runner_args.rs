//! Regression tests for the argument parser of the main-thread test runner, which `harness = false`
//! binaries share, so `cargo test` flags keep working for them.

use std::panic::catch_unwind;

#[path = "common/runner_args.rs"]
mod runner_args;

use runner_args::{matches_opts, parse_runner_args, RunnerArgs};

fn parse(args: &[&str]) -> RunnerArgs {
    let owned: Vec<String> = args.iter().map(|arg| arg.to_string()).collect();
    parse_runner_args(&owned)
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| item.to_string()).collect()
}

#[test]
fn capture_and_output_switches_change_nothing() {
    let args = [
        "--nocapture",
        "--no-capture",
        "--show-output",
        "-q",
        "--quiet",
    ];
    assert_eq!(parse(&args), RunnerArgs::default());
}

#[test]
fn valued_flags_take_their_value_in_either_form() {
    let args = [
        "--test-threads",
        "4",
        "--format=tap",
        "--color",
        "never",
        "-Z",
        "x",
    ];
    assert_eq!(parse(&args), RunnerArgs::default());
}

#[test]
fn filters_skips_and_modes_are_recorded() {
    let args = [
        "send",
        "--skip",
        "slow",
        "--skip=flaky",
        "--exact",
        "--list",
        "--ignored",
    ];
    let want = RunnerArgs {
        list: true,
        exact: true,
        ignored_only: true,
        filters: strings(&["send"]),
        skips: strings(&["slow", "flaky"]),
    };
    assert_eq!(parse(&args), want);
}

#[test]
fn arguments_after_a_double_dash_are_filters() {
    let args = ["--", "--list", "send"];
    assert_eq!(parse(&args).filters, strings(&["--list", "send"]));
}

#[test]
fn unknown_flags_and_missing_values_are_rejected() {
    for args in [
        &["--bogus"][..],
        &["--skip"],
        &["--test-threads"],
        &["--bogus=1"],
    ] {
        assert!(
            catch_unwind(|| parse(args)).is_err(),
            "{args:?} must be rejected"
        );
    }
}

#[test]
fn filters_match_by_substring_or_exact_name_and_skips_win() {
    let opts = parse(&["send", "--skip", "send_all"]);
    assert!(matches_opts("send_one", &opts));
    assert!(!matches_opts("send_all", &opts));
    assert!(!matches_opts("receive", &opts));
    let exact = parse(&["send", "--exact"]);
    assert!(matches_opts("send", &exact) && !matches_opts("send_one", &exact));
    assert!(!matches_opts("send", &parse(&["--ignored"])));
}
