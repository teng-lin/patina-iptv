//! Scores Sports matching for a local playlist and guide, printing counts only.
//! See `tools/resolvers/evaluation.md`.

mod evaluator;

fn main() -> std::process::ExitCode {
    // A panic message can quote its input. Never print one.
    std::panic::set_hook(Box::new(|_| eprintln!("sports_eval: internal error")));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    match evaluator::run(&args) {
        Ok(report) => {
            println!("{report}");
            std::process::ExitCode::SUCCESS
        }
        Err(problem) => {
            eprintln!("sports_eval: {problem}");
            std::process::ExitCode::FAILURE
        }
    }
}
