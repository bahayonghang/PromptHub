use std::{io, process::ExitCode};

fn main() -> ExitCode {
    prompthub_lib::helper::run(io::stdin().lock(), io::stdout().lock())
}
