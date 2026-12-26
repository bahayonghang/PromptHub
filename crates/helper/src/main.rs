use std::{io, process::ExitCode};

fn main() -> ExitCode {
    prompthub_core::helper::run(io::stdin().lock(), io::stdout().lock())
}
