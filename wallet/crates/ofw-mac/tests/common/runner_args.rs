//! Libtest-style argument parsing for the main-thread `harness = false` test runner.

/// `VALUED_FLAGS` lists libtest options that take one value this runner accepts and ignores.
const VALUED_FLAGS: &[&str] = &["--test-threads", "--format", "--color", "--logfile", "-Z"];
/// `PLAIN_FLAGS` lists libtest switches that change nothing for serial main-thread tests.
const PLAIN_FLAGS: &[&str] = &[
    "--nocapture",
    "--no-capture",
    "--show-output",
    "--include-ignored",
    "-q",
    "--quiet",
];

/// `RunnerArgs` holds the libtest options a main-thread runner honors.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunnerArgs {
    pub list: bool,
    pub exact: bool,
    pub ignored_only: bool,
    pub filters: Vec<String>,
    pub skips: Vec<String>,
}

/// `parse_runner_args` reads libtest-style arguments and panics on an option it does not know.
pub fn parse_runner_args(args: &[String]) -> RunnerArgs {
    let mut out = RunnerArgs::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--" => out.filters.extend(rest.by_ref().cloned()),
            "--list" => out.list = true,
            "--exact" => out.exact = true,
            "--ignored" => out.ignored_only = true,
            "--skip" => out.skips.push(take_value(&mut rest, arg)),
            flag if VALUED_FLAGS.contains(&flag) => {
                let _ = take_value(&mut rest, flag);
            }
            flag if PLAIN_FLAGS.contains(&flag) => {}
            other => apply_other_arg(other, &mut out),
        }
    }
    out
}

fn take_value(rest: &mut std::slice::Iter<'_, String>, flag: &str) -> String {
    rest.next()
        .cloned()
        .unwrap_or_else(|| panic!("test runner option {flag} needs a value"))
}

fn apply_other_arg(arg: &str, out: &mut RunnerArgs) {
    if let Some(name) = arg.strip_prefix("--skip=") {
        out.skips.push(name.to_string());
    } else if arg.starts_with('-') {
        let valued = arg
            .split_once('=')
            .is_some_and(|(flag, _)| VALUED_FLAGS.contains(&flag));
        assert!(valued, "unsupported test runner argument {arg}");
    } else {
        out.filters.push(arg.to_string());
    }
}

/// `matches_opts` reports whether the test `name` runs under `opts`.
pub fn matches_opts(name: &str, opts: &RunnerArgs) -> bool {
    let hit = |pattern: &String| {
        if opts.exact {
            name == pattern
        } else {
            name.contains(pattern.as_str())
        }
    };
    let included = opts.filters.is_empty() || opts.filters.iter().any(hit);
    !opts.ignored_only && included && !opts.skips.iter().any(hit)
}
