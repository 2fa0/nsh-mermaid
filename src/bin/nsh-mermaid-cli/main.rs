//! `nsh-mermaid-cli`: Mermaid in, SVG / PNG / terminal text out, with no NSH runtime and no
//! browser. Two ways in — a JSON protocol on stdin for other languages, and a `render`
//! subcommand for people and shell scripts.
//!
//! Module layout follows the two jobs: [`args`] parses and validates the command line,
//! [`protocol`] owns the JSON/NDJSON shapes, [`mod@file`] owns conversion.

mod args;
mod file;
mod protocol;

use args::{Command, StdinMode};

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let command = match Command::parse(&argv) {
        Ok(command) => command,
        // Usage errors are the caller's mistake and exit 2, before any stdin read.
        Err(message) => args::fail_usage(&message),
    };

    match command {
        Command::Help | Command::Version => {
            let text = if matches!(command, Command::Help) {
                args::usage()
            } else {
                format!("nsh-mermaid-cli {}\n", env!("CARGO_PKG_VERSION"))
            };
            if let Err(message) = file::write_stdout(text.as_bytes()) {
                args::fail_run(&message);
            }
        }
        Command::Stdin(mode) => {
            let result = match mode {
                StdinMode::Worker => protocol::run_worker(),
                StdinMode::Oneshot => protocol::run_oneshot(),
            };
            if let Err(err) = result
                && err.kind() != std::io::ErrorKind::BrokenPipe
            {
                args::fail_run(&format!("cannot serve requests: {err}"));
            }
        }
        // Render and I/O failures exit 1: the command line was valid, the work was not.
        Command::Render(render) => {
            if let Err(message) = file::run(&render) {
                args::fail_run(&message);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::args::{Command, Format, StdinMode};

    /// The help text is the only thing a fresh download gives a user, so it must describe the
    /// modes this build actually has and stay in sync with the parser's examples.
    #[test]
    fn the_help_lists_every_mode_and_format() {
        let usage = super::args::usage();
        for needle in [
            "nsh-mermaid-cli render",
            "--worker",
            "--format",
            "svg",
            "unicode",
            "ascii",
            "--theme",
            "--version",
        ] {
            assert!(usage.contains(needle), "help mentions `{needle}`");
        }
        if cfg!(feature = "png") {
            for needle in ["png", "--scale", "--font-file"] {
                assert!(usage.contains(needle), "help mentions `{needle}`");
            }
        } else {
            for needle in ["png", "--scale", "--font-file"] {
                assert!(!usage.contains(needle), "help hides `{needle}`");
            }
        }
        assert!(Command::parse(&["--help".to_string()]).is_ok());
        assert_eq!(
            Command::parse(&["render".into(), "-".into(), "--format".into(), "svg".into()]).map(
                |command| matches!(command, Command::Render(args) if args.format == Format::Svg)
            ),
            Ok(true)
        );
        // PNG is only accepted by a build that can write it.
        let png = Command::parse(&["render".into(), "-".into(), "--format".into(), "png".into()]);
        if cfg!(feature = "png") {
            assert!(matches!(png, Ok(Command::Render(args)) if args.format == Format::Png));
        } else {
            assert!(png.is_err_and(|message| message.contains("--features cli,png")));
        }
        assert_eq!(
            Command::parse(&["--worker".to_string()]),
            Ok(Command::Stdin(StdinMode::Worker))
        );
    }
}
