#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    match prompthub_native::update::supervise() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("PromptHub launch failed: {error:?}");
            std::process::ExitCode::FAILURE
        }
    }
}
