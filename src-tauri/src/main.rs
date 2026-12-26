// Prevents an additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    prompthub_lib::run()
}

// tauri-build links the Windows Common Controls v6 manifest to binaries only.
// Keep tests that initialize a Tauri runtime on that target as well.
#[cfg(test)]
mod tests {
    use prompthub_core::{error::AppError, state::AppState};
    use prompthub_lib::commands::prompt;
    use tauri::{
        test::{mock_builder, mock_context, noop_assets},
        Manager,
    };

    #[test]
    fn legacy_search_keeps_the_original_startup_error_and_details() {
        let state = AppState::default();
        let error = AppError::io("fixture pointer unreadable")
            .with_details(serde_json::json!({"kind":"pointer"}));
        state.set_init_error(error.clone());
        let app = mock_builder()
            .manage(state)
            .build(mock_context(noop_assets()))
            .unwrap();
        let result = prompt::prompt_search(Default::default(), app.state());
        assert_eq!(
            serde_json::to_value(result).unwrap(),
            serde_json::json!({"ok": false, "error": error})
        );
    }
}
