//! Exercise the same typed commands used by the desktop, without a window.
use prompthub_core::commands::{media, startup};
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
            prompt_duplicate_at(id.clone(), None, snapshot, &state).map(drop),
            prompt_duplicate_at(id.clone(), Some("   ".into()), snapshot, &state).map(drop),
            prompt_duplicate_at(id.clone(), Some("Custom".into()), snapshot, &state).map(drop),
            prompt_trash_at(id.clone(), snapshot, &state),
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
    let copy = prompt_duplicate_at(id, None, current, &state).unwrap();
    assert!(copy.is_private);
    assert_eq!(copy.user_prompt, "Unchanged");
    assert_eq!(
        prompt_delete_permanent_at(copy.id.clone(), current, &state)
            .unwrap_err()
            .code_str(),
        "CONFLICT"
    );
    prompt_trash_at(copy.id, current, &state).unwrap();
}

#[test]
fn duplicate_with_title_validates_inherits_and_preserves_references() {
    use prompthub_core::commands::{
        folder::folder_create, prompt::*, prompt_type::prompt_type_create, security::*,
        version::prompt_version_list,
    };
    use prompthub_core::models::{PromptMessage, PromptType, Variable};
    use prompthub_core::services::folder::CreateFolderInput;
    use prompthub_core::services::prompt::{PromptCreate, PromptUpdate};
    use prompthub_core::services::prompt_type::PromptTypeCreate;

    let root = TempDir::new().unwrap();
    let state = startup::state_from_base(root.path());
    startup::run_startup(&state).unwrap();
    let password = "test-only duplicate passphrase";
    security_set_master_password(password.into(), &state).unwrap();

    let folder = folder_create(
        CreateFolderInput {
            name: "Inherited".into(),
            parent_id: None,
            icon: None,
        },
        &state,
    )
    .unwrap();
    let definition = prompt_type_create(
        PromptTypeCreate {
            name: "Storyboard".into(),
            base_kind: "image".into(),
        },
        &state,
    )
    .unwrap();
    let target = prompt_create(
        PromptCreate {
            title: "Target".into(),
            user_prompt: "Target body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let source = prompt_create(
        PromptCreate {
            title: "Source".into(),
            description: Some("Summary".into()),
            prompt_type: Some("image".into()),
            type_definition_id: Some(definition.id.clone()),
            system_prompt: Some("System".into()),
            user_prompt: "Call @@Target@@ with {{who}}".into(),
            messages: Some(vec![PromptMessage {
                role: "user".into(),
                content: "Call @@Target@@ with {{who}}".into(),
            }]),
            variables: Some(vec![Variable {
                name: "who".into(),
                label: Some("Who".into()),
                r#type: "text".into(),
                required: true,
                default_value: Some("Ada".into()),
                options: None,
            }]),
            tags: Some(vec!["alpha".into()]),
            folder_id: Some(folder.id.clone()),
            images: Some(vec!["ref.png".into()]),
            videos: Some(vec!["ref.mp4".into()]),
            is_favorite: Some(true),
            is_pinned: Some(true),
            is_private: Some(false),
            source: Some("manual".into()),
            notes: Some("Keep notes".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    prompt_increment_usage(source.id.clone(), &state).unwrap();
    prompt_update(
        target.id.clone(),
        PromptUpdate {
            title: Some("Renamed Target".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let current = state.authorization_snapshot().unwrap();
    for blank in ["", "   ", "\t\n"] {
        let err = prompt_duplicate_at(source.id.clone(), Some(blank.into()), current, &state)
            .unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }
    assert_eq!(prompt_list(&state).unwrap().len(), 2);

    // Custom title trims whitespace and collides with the original token title,
    // yet the duplicate keeps the outgoing reference bound to `target.id`.
    let copy = prompt_duplicate_at(
        source.id.clone(),
        Some("  Target  ".into()),
        current,
        &state,
    )
    .unwrap();
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.title, "Target");
    assert_eq!(copy.description.as_deref(), Some("Summary"));
    assert_eq!(copy.prompt_type, PromptType::Image);
    assert_eq!(
        copy.type_definition_id.as_deref(),
        Some(definition.id.as_str())
    );
    assert_eq!(copy.system_prompt.as_deref(), Some("System"));
    assert_eq!(copy.user_prompt, "Call @@Target@@ with {{who}}");
    assert_eq!(copy.messages.len(), 1);
    assert_eq!(copy.variables.len(), 1);
    assert_eq!(copy.tags, ["alpha"]);
    assert_eq!(copy.folder_id.as_deref(), Some(folder.id.as_str()));
    assert_eq!(copy.images, ["ref.png"]);
    assert_eq!(copy.videos, ["ref.mp4"]);
    assert!(copy.is_favorite);
    assert!(copy.is_pinned);
    assert!(!copy.is_private);
    assert_eq!(copy.source.as_deref(), Some("manual"));
    assert_eq!(copy.notes.as_deref(), Some("Keep notes"));
    assert_eq!(copy.usage_count, 0);
    assert_eq!(copy.current_version, 1);

    let revisions = prompt_version_list(copy.id.clone(), &state).unwrap();
    assert_eq!(revisions.len(), 1);
    assert_eq!(
        revisions[0].note.as_deref(),
        Some(format!("Duplicated from {}", source.id).as_str())
    );
    let refs = reference_list(copy.id.clone(), &state).unwrap();
    assert_eq!(refs.outgoing.len(), 1);
    assert_eq!(refs.outgoing[0].token_title, "Target");
    assert_eq!(refs.outgoing[0].resolution, "resolved");
    assert_eq!(
        refs.outgoing[0].target_prompt_id.as_deref(),
        Some(target.id.as_str())
    );

    let default_copy = prompt_duplicate_at(source.id.clone(), None, current, &state).unwrap();
    assert_eq!(default_copy.title, "Source copy");

    let private_source = prompt_create(
        PromptCreate {
            title: "Private Source".into(),
            user_prompt: "Private @@Renamed Target".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let private_copy = prompt_duplicate_at(
        private_source.id.clone(),
        Some("  Renamed Target  ".into()),
        current,
        &state,
    )
    .unwrap();
    assert!(private_copy.is_private);
    assert_eq!(private_copy.title, "Renamed Target");
    assert_eq!(private_copy.user_prompt, "Private @@Renamed Target");
    let private_refs = reference_list(private_copy.id.clone(), &state).unwrap();
    assert_eq!(private_refs.outgoing.len(), 1);
    assert_eq!(private_refs.outgoing[0].resolution, "resolved");
    assert_eq!(
        private_refs.outgoing[0].target_prompt_id.as_deref(),
        Some(target.id.as_str())
    );
    security_lock(&state).unwrap();
    let locked_copy = prompt_get(private_copy.id, &state).unwrap();
    assert!(locked_copy.is_locked && locked_copy.user_prompt.is_empty());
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

#[test]
fn trash_commands_enforce_authorization_snapshots() {
    use prompthub_core::commands::{prompt::*, security::*};
    use prompthub_core::models::TrashSearchQuery;
    use prompthub_core::services::prompt::PromptCreate;

    let root = TempDir::new().unwrap();
    let state = startup::state_from_base(root.path());
    startup::run_startup(&state).unwrap();
    let password = "trash-snapshot-passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let secret = prompt_create(
        PromptCreate {
            title: "Secret".into(),
            user_prompt: "body".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let stale = state.authorization_snapshot().unwrap();
    security_lock(&state).unwrap();
    let locked = state.authorization_snapshot().unwrap();

    assert_eq!(
        prompt_trash_at(secret.id.clone(), stale, &state)
            .unwrap_err()
            .code_str(),
        "UNAUTHORIZED"
    );
    assert_eq!(
        prompt_trash_at(secret.id.clone(), locked, &state)
            .unwrap_err()
            .code_str(),
        "UNAUTHORIZED"
    );

    security_unlock(password.into(), &state).unwrap();
    let unlocked = state.authorization_snapshot().unwrap();
    prompt_trash_at(secret.id.clone(), unlocked, &state).unwrap();
    let page = prompt_trash_search(TrashSearchQuery::default(), &state).unwrap();
    assert_eq!(page.total, 1);
    assert!(page.items[0].deleted_at.is_some());
    let detail = prompt_trash_get_at(secret.id.clone(), unlocked, &state).unwrap();
    assert!(!detail.prompt.is_locked);
    assert_eq!(detail.prompt.user_prompt, "body");

    assert_eq!(
        prompt_restore_at(secret.id.clone(), locked, &state)
            .unwrap_err()
            .code_str(),
        "UNAUTHORIZED"
    );
    assert_eq!(
        prompt_delete_permanent_at(secret.id.clone(), locked, &state)
            .unwrap_err()
            .code_str(),
        "UNAUTHORIZED"
    );
    assert_eq!(
        prompt_empty_trash_at(locked, &state)
            .unwrap_err()
            .code_str(),
        "UNAUTHORIZED"
    );
    assert_eq!(prompt_empty_trash_at(unlocked, &state).unwrap(), 1);
}
