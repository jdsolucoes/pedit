use std::env;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match pedit::run_default_cli(&args) {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("pedit: {err}");
            ExitCode::FAILURE
        }
    }
}
