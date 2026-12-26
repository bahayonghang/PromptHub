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

pub fn serve(
    state: &prompthub_core::state::AppState,
    mut activation: impl FnMut() -> bool,
    disconnect: impl Fn(),
) {
    use prompthub_core::commands::{prompt, security};
    use prompthub_core::services::prompt::PromptCreate;
    assert!(state.owns_root());
    report("owner");
    loop {
        match command().as_str() {
            "activation" => report(if activation() { "activated" } else { "quiet" }),
            "private" => {
                security::security_set_master_password("synthetic fixture".into(), state).unwrap();
                let created = prompt::prompt_create(
                    PromptCreate {
                        title: "Private fixture".into(),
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
