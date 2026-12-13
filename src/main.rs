use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match kosu::cli::run(&args) {
        None => {
            kosu::start();
            ExitCode::SUCCESS
        }
        Some(Ok(())) => ExitCode::SUCCESS,
        Some(Err(e)) => {
            eprintln!("kosu: {e}");
            ExitCode::FAILURE
        }
    }
}
