use std::{io, process::ExitCode};

fn main() -> ExitCode {
    // Package inspectors verify the pair without executing either image.
    std::hint::black_box(&RELEASE);
    prompthub_core::helper::run(io::stdin().lock(), io::stdout().lock())
}

#[cfg_attr(target_os = "macos", unsafe(link_section = "__TEXT,__phid"))]
#[cfg_attr(not(target_os = "macos"), unsafe(link_section = ".phid"))]
static RELEASE: [u8; env!("CARGO_PKG_VERSION").len() + 7] =
    *concat!("helper:", env!("CARGO_PKG_VERSION"))
        .as_bytes()
        .first_chunk()
        .unwrap();
