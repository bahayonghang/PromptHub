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
    fn stale_desktop_response_is_rejected_at_ipc_serialization() {
        let tmp = tempfile::tempdir().unwrap();
        let state = prompthub_core::commands::startup::state_from_base(tmp.path());
        prompthub_core::commands::startup::run_startup(&state).unwrap();
        let password = "test-password";
        use prompthub_core::commands::{prompt::prompt_create, security};
        security::security_set_master_password(password.into(), &state).unwrap();
        let row = prompt_create(
            prompthub_core::services::prompt::PromptCreate {
                title: "Synthetic".into(),
                user_prompt: "hidden".into(),
                is_private: Some(true),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        let app = mock_builder()
            .manage(state)
            .build(mock_context(noop_assets()))
            .unwrap();
        let reply = prompt::prompt_get(row.id.clone(), app.state());
        security::security_lock(&app.state()).unwrap();
        security::security_unlock(password.into(), &app.state()).unwrap();
        let refused = json_body(reply);
        assert_eq!(refused["error"]["code"], "UNAUTHORIZED");
        assert!(refused.get("data").is_none());
        let fresh = json_body(prompt::prompt_get(row.id, app.state()));
        assert_eq!(fresh["data"]["userPrompt"], "hidden");
    }

    fn json_body(result: impl tauri::ipc::IpcResponse) -> serde_json::Value {
        let tauri::ipc::InvokeResponseBody::Json(raw) = result.body().unwrap() else {
            panic!("the Runtime Bridge requires a JSON envelope");
        };
        serde_json::from_str(&raw).unwrap()
    }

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
            json_body(result),
            serde_json::json!({"ok": false, "error": error})
        );
    }
}
