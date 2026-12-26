// Linked into both host test executables only. The external test releases both
// start barriers before reading either outcome. No GUI or helper test commands.
use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

pub fn report(message: &str) {
    println!("PH_TEST {message}");
    io::stdout().flush().unwrap();
}

fn command() -> String {
    let mut line = String::new();
    assert!(io::stdin().read_line(&mut line).unwrap() > 0);
    line.trim().to_owned()
}

pub fn should_start(base: &Path) -> bool {
    report("waiting");
    match command().as_str() {
        "identity" => {
            let id = prompthub_core::identity::APPLICATION_ID;
            report(&serde_json::json!([id, env!("CARGO_PKG_VERSION"), base]).to_string());
            false
        }
        "start" => {
            // Identity-only queries may resolve a default path but never open it.
            let isolated = prompthub_core::ownership::isolated_base().unwrap().unwrap();
            assert_eq!(base, isolated);
            true
        }
        _ => panic!("unexpected launch command"),
    }
}

// Only synthetic IDs and a lock flag leave the owner, never a decrypted field.
fn report_visibility(state: &prompthub_core::state::AppState) {
    use prompthub_core::commands::prompt::{prompt_get, prompt_search};
    use prompthub_core::models::SearchQuery;

    let search = |keyword: Option<&str>| {
        prompt_search(
            SearchQuery {
                keyword: keyword.map(str::to_owned),
                ..Default::default()
            },
            state,
        )
        .unwrap()
    };
    let page = search(None);
    assert_eq!((page.total, page.items.len()), (2, 2));
    let public = page.iter().find(|item| !item.is_private).unwrap();
    let hidden = page.iter().find(|item| item.is_private).unwrap();
    assert_eq!(hidden.title, "Private fixture");
    let detail = prompt_get(hidden.id.clone(), state).unwrap();
    assert_eq!(detail.is_locked, hidden.is_locked);
    if hidden.is_locked {
        assert!(hidden.description.is_none() && detail.user_prompt.is_empty());
    } else {
        assert!(hidden.description.as_deref() == Some("Synthetic description"));
        assert!(detail.user_prompt == "Synthetic");
    }
    let hit = search(Some("Writing"));
    assert_eq!((hit.total, hit.items.len()), (1, 1));
    assert_eq!(hit.items[0].id, public.id);
    for keyword in ["Synthetic", "fixture"] {
        let miss = search(Some(keyword));
        assert_eq!((miss.total, miss.items.len()), (0, 0));
    }
    report(&format!(
        "visible:{}:{}:{}",
        public.id, hidden.id, hidden.is_locked
    ));
}

// Pause after admission so the launcher can commit tags before the editor
// submits its body-only patch. The draft and save result stay in this process.
fn edit_body(state: &prompthub_core::state::AppState) {
    use prompthub_core::commands::prompt::{prompt_get, prompt_update_at};
    use prompthub_core::services::prompt::PromptUpdate;

    let id = command();
    let access = state.authorization_snapshot().unwrap();
    let draft = prompt_get(id.clone(), state).unwrap();
    assert!(!draft.is_private);
    report(&format!("draft:{}", draft.current_version));
    let mut body = draft.user_prompt;
    let action = command();
    match action.as_str() {
        "save" => body.push_str(" edited"),
        "invalid" => body.clear(),
        "unchanged" => {}
        _ => panic!("unexpected edit action"),
    }
    let patch = PromptUpdate {
        user_prompt: Some(body),
        ..Default::default()
    };
    let result = prompt_update_at(id, patch, access, state);
    if action == "invalid" {
        assert!(matches!(result, Err(error) if error.code_str() == "VALIDATION"));
        report("rejected");
    } else {
        report(&format!("saved:{}", result.unwrap().current_version));
    }
}

pub fn serve(
    state: &prompthub_core::state::AppState,
    mut activation: impl FnMut() -> bool,
    disconnect: impl Fn(),
) {
    use prompthub_core::commands::{prompt, security};
    use prompthub_core::services::prompt::PromptCreate;
    const PASSWORD: &str = "synthetic fixture";
    assert!(state.owns_root());
    report("owner");
    loop {
        match command().as_str() {
            "activation" => report(if activation() { "activated" } else { "quiet" }),
            "private" => {
                security::security_set_master_password(PASSWORD.into(), state).unwrap();
                let created = prompt::prompt_create(
                    PromptCreate {
                        title: "Private fixture".into(),
                        description: Some("Synthetic description".into()),
                        user_prompt: "Synthetic".into(),
                        is_private: Some(true),
                        ..Default::default()
                    },
                    state,
                )
                .unwrap();
                assert!(prompt::prompt_get(created.id.clone(), state).is_ok());
                report(&format!("private:{}", created.id));
            }
            "browse" => report_visibility(state),
            "edit" => edit_body(state),
            "lock" => {
                security::security_lock(state).unwrap();
                report_visibility(state);
            }
            "unlock" => {
                security::security_unlock(PASSWORD.into(), state).unwrap();
                report_visibility(state);
            }
            "disconnect" => {
                disconnect();
                report("disconnected");
            }
            "pending" => {
                state
                    .begin_handoff(Duration::from_secs(2))
                    .unwrap()
                    .pending_restart();
                report("pending");
            }
            "stop" => break,
            _ => panic!("unexpected host command"),
        }
    }
}

pub fn released() {
    report("released");
    assert_eq!(command(), "exit");
}
