//! Prints aggregate Sports coverage from an existing Linux Patina profile.

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    use std::io::{self, Write as _};
    use std::path::PathBuf;

    let run = || -> io::Result<()> {
        let mut args = std::env::args_os().skip(1).peekable();
        if args.peek().is_some_and(|arg| arg == "--help") {
            println!("Usage: sports_coverage [--profile DIRECTORY] [LEAGUE ...]");
            return Ok(());
        }
        let profile = if args.peek().is_some_and(|arg| arg == "--profile") {
            args.next();
            Some(PathBuf::from(args.next().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "--profile requires a directory",
                )
            })?))
        } else {
            None
        };
        let leagues = args
            .map(|arg| {
                arg.into_string().map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidInput, "expected a league key")
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let report = iptv_app::sports_coverage_report(profile.as_deref(), &leagues)?;
        io::stdout().lock().write_all(report.as_bytes())
    };
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("sports coverage: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("the Sports coverage report is available on Linux");
    std::process::exit(1);
}
