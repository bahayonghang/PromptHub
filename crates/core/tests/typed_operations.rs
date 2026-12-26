//! Exercise the same typed commands used by the desktop, without a window.
use prompthub_core::commands::{media, rules, startup};
use prompthub_core::services::rules::AddProjectInput;
use tempfile::TempDir;

#[test]
fn editor_mutations_cannot_borrow_a_later_unlock_or_modify_locked_content() {
    use prompthub_core::commands::{prompt::*, security::*};
    use prompthub_core::services::prompt::{PromptCreate, PromptUpdate};

    let root = TempDir::new().unwrap();
    let state = startup::state_from_base(root.path());
    startup::run_startup(&state).unwrap();
    let password = "test-only draft passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let original = prompt_create(
        PromptCreate {
            title: "Original".into(),
            user_prompt: "Unchanged".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let id = original.id.clone();
    let submitted = state.authorization_snapshot().unwrap();
    let reject_changes = |snapshot| {
        let edit = PromptUpdate {
            title: Some("Stale edit".into()),
            ..Default::default()
        };
        for result in [
            prompt_update_at(id.clone(), edit, snapshot, &state).map(drop),
            prompt_duplicate_at(id.clone(), snapshot, &state).map(drop),
            prompt_delete_at(id.clone(), snapshot, &state),
        ] {
            assert_eq!(result.unwrap_err().code_str(), "UNAUTHORIZED");
        }
    };
    security_lock(&state).unwrap();
    reject_changes(state.authorization_snapshot().unwrap());
    security_unlock(password.into(), &state).unwrap();
    reject_changes(submitted);
    assert_eq!(prompt_list(&state).unwrap(), [original]);
    let current = state.authorization_snapshot().unwrap();
    let copy = prompt_duplicate_at(id, current, &state).unwrap();
    assert!(copy.is_private);
    assert_eq!(copy.user_prompt, "Unchanged");
    prompt_delete_at(copy.id, current, &state).unwrap();
}

#[test]
fn managed_rules_keep_history_through_scan_and_remove_only_the_selected_project() {
    let root = TempDir::new().unwrap();
    let state = startup::state_from_base(root.path());
    startup::run_startup(&state).unwrap();
    let project = TempDir::new().unwrap();
    let add = || {
        rules::rules_add_project(
            AddProjectInput {
                name: "Project".into(),
                project_root_path: project.path().to_str().unwrap().into(),
                initial_content: Some("initial".into()),
                description: None,
                id: None,
            },
            &state,
        )
    };
    let first = add().unwrap();
    assert_eq!(add().unwrap_err().code_str(), "CONFLICT");
    let id = first.id;
    let saved = rules::rules_save(id.clone(), "next".into(), None, &state).unwrap();
    assert_eq!(saved.versions.len(), 2);
    assert!(rules::rules_scan(&state)
        .unwrap()
        .iter()
        .any(|row| row.id == id));
    assert_eq!(
        rules::rules_read(id.clone(), &state).unwrap().content,
        "next"
    );
    let remaining =
        rules::rules_delete_version(id.clone(), first.versions[0].id.clone(), &state).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].content, "next");
    rules::rules_remove_project(id.clone(), &state).unwrap();
    assert_eq!(
        rules::rules_read(id, &state).unwrap_err().code_str(),
        "NOT_FOUND"
    );
}

#[test]
fn media_is_bounded_and_rejects_writes_after_handoff() {
    let root = TempDir::new().unwrap();
    let state = startup::state_from_base(root.path());
    startup::run_startup(&state).unwrap();
    let data = b"\x89PNG\r\n\x1a\nfixture";
    let name = media::media_image_save_buffer(data.to_vec(), &state).unwrap();
    assert_eq!(media::media_image_read(name.clone(), &state).unwrap(), data);
    assert_eq!(
        media::media_image_read("../other.png".into(), &state)
            .unwrap_err()
            .code_str(),
        "VALIDATION"
    );
    state
        .begin_handoff(std::time::Duration::ZERO)
        .unwrap()
        .pending_restart();
    assert_eq!(
        media::media_image_delete(name.clone(), &state)
            .unwrap_err()
            .code_str(),
        "CONFLICT"
    );
    assert_eq!(media::media_image_read(name, &state).unwrap(), data);
}
