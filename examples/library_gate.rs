//! Run an installed engine against candidate data without opening hardware.
use batteryhub::{hid::custom::library_report, library_files};
use std::{env, path::Path, process::ExitCode};

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let source = args.next().ok_or("library_gate PATH [--strict]")?;
    let path = Path::new(&source);
    let bytes = if path.is_dir() {
        library_files::source(path)?
    } else {
        std::fs::read(path)?
    };
    let report = library_report(&bytes)?;
    println!("{report}");
    if report["effective"].as_u64().unwrap_or_default() == 0
        || args.any(|s| s == "--strict") && !report["issues"].as_object().unwrap().is_empty()
    {
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
