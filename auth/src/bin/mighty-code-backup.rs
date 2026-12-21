use mighty_code_auth::snapshot::{snapshot, Action};
use std::{env, path::Path, process::ExitCode};

fn usage() -> ExitCode {
    eprintln!("Usage: mighty-code-backup backup|restore SOURCE NEW_FILE");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag == "--version") {
        println!("mighty-code-backup {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let [verb, source, destination] = args.as_slice() else {
        return usage();
    };
    let action = match verb.to_str() {
        Some("backup") => Action::Backup,
        Some("restore") => Action::Restore,
        _ => return usage(),
    };
    match snapshot(action, Path::new(source), Path::new(destination)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => {
            eprintln!("Could not create a verified account database copy. Use a valid source and a new path without journals.");
            ExitCode::FAILURE
        }
    }
}
