use std::{io, process::ExitCode};

fn main() -> ExitCode {
    // The Windows updater inspects the signed image without executing it.
    #[cfg(windows)]
    std::hint::black_box(&RELEASE);
    prompthub_core::helper::run(io::stdin().lock(), io::stdout().lock())
}

#[cfg(windows)]
#[unsafe(link_section = ".phid")]
static RELEASE: [u8; env!("CARGO_PKG_VERSION").len() + 7] =
    *concat!("helper:", env!("CARGO_PKG_VERSION"))
        .as_bytes()
        .first_chunk()
        .unwrap();
