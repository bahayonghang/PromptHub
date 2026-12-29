//! Maintenance operations on isolated desktop libraries only.
use prompthub_core::{
    commands::{
        data_path::{
            data_path_get_status,
            maintenance::{scan, Action, Preview},
        },
        prompt::{prompt_create, prompt_list},
        startup::{run_startup, state_from_base},
        sync::{sync_backup_create, sync_backup_list},
    },
    services::{
        data_path::{bootstrap_config_path, resolve_runtime_paths},
        prompt::PromptCreate,
    },
    state::AppState,
};
use std::{fs, path::Path};

fn start(base: &Path) -> AppState {
    let state = state_from_base(base);
    run_startup(&state).unwrap();
    state
}

fn add(state: &AppState, title: &str) {
    prompt_create(
        PromptCreate {
            title: title.into(),
            user_prompt: "fixture".into(),
            ..Default::default()
        },
        state,
    )
    .unwrap();
}

fn assert_library(state: &AppState, expected: &str) {
    let prompts = prompt_list(state).unwrap();
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].title, expected);
}

fn assert_pending(state: &AppState) {
    assert!(data_path_get_status(state).unwrap().restart_required);
    assert_eq!(
        sync_backup_create(state).unwrap_err().code_str(),
        "CONFLICT"
    );
}

#[test]
fn change_preview_and_restart_for_each_action() {
    for mode in [Action::Migrate, Action::Switch, Action::Overwrite] {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().join("app");
        let state = start(&base);
        add(&state, "original");
        let target_base = temp.path().join("other");
        let target = target_base.join("data");
        if mode != Action::Migrate {
            let other = start(&target_base);
            add(&other, "other");
        }
        let here = Preview::path(&state, &state.paths.data, false).unwrap();
        assert_eq!(here.action(), Action::Current);
        assert!(here.confirm(&state, true).is_err());
        let preview = Preview::path(&state, &target, mode == Action::Overwrite).unwrap();
        assert_eq!(preview.action(), mode);
        assert!(!state.config_path.exists());
        assert_eq!(target.exists(), mode != Action::Migrate);
        preview.confirm(&state, true).unwrap();
        assert_eq!(
            preview.confirm(&state, true).unwrap_err().code_str(),
            "VALIDATION"
        );
        assert_pending(&state);
        assert_library(&state, "original");
        drop(state);
        let next = start(&base);
        assert_eq!(
            next.paths.data.canonicalize().unwrap(),
            target.canonicalize().unwrap()
        );
        assert_library(
            &next,
            if mode == Action::Switch {
                "other"
            } else {
                "original"
            },
        );
        assert!(!data_path_get_status(&next).unwrap().restart_required);
        let fixed = resolve_runtime_paths(&base);
        assert_eq!(next.paths.backup, fixed.backup);
        assert_eq!(next.paths.media, fixed.media);
        assert_eq!(next.paths.rule, fixed.rule);
        assert_eq!(next.paths.log, fixed.log);
        assert_eq!(next.config_path, bootstrap_config_path(&base));
    }
}

#[test]
fn canceled_then_confirmed_backup_restore_and_delete_survive_restart() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();
    let state = start(base);
    add(&state, "saved");
    let missing = Preview::backup(&state, "nope", Action::Restore);
    assert_eq!(missing.err().unwrap().code_str(), "NOT_FOUND");
    assert_library(&state, "saved");
    let entry = sync_backup_create(&state).unwrap();
    add(&state, "later");
    let extra = state.paths.data.join("extra.txt");
    fs::write(&extra, "later").unwrap();
    // A restore may replace the selected directory, not arbitrary siblings.
    let siblings = [base.join("data.prev"), base.join("data.next")];
    for sibling in &siblings {
        fs::create_dir(sibling).unwrap();
        fs::write(sibling.join("keep"), "unrelated").unwrap();
    }
    drop(Preview::backup(&state, &entry.id, Action::Restore).unwrap());
    drop(Preview::backup(&state, &entry.id, Action::Delete).unwrap());
    assert_eq!(
        sync_backup_list(&state).unwrap(),
        std::slice::from_ref(&entry)
    );
    assert_eq!(prompt_list(&state).unwrap().len(), 2);
    let preview = Preview::backup(&state, &entry.id, Action::Restore).unwrap();
    let prior_library = state.authorization_snapshot().unwrap();
    preview.confirm(&state, false).unwrap();
    assert!(!state.publish_if_current(prior_library, || {}).unwrap());
    assert_pending(&state);
    assert_library(&state, "saved");
    assert!(!extra.exists());
    for sibling in siblings {
        assert_eq!(
            fs::read_to_string(sibling.join("keep")).unwrap(),
            "unrelated"
        );
    }
    drop(state);
    let next = start(base);
    assert_library(&next, "saved");
    let delete = Preview::backup(&next, &entry.id, Action::Delete).unwrap();
    delete.confirm(&next, false).unwrap();
    assert!(sync_backup_list(&next).unwrap().is_empty());
    assert_eq!(
        delete.confirm(&next, false).unwrap_err().code_str(),
        "VALIDATION"
    );
    assert_library(&next, "saved");
}

#[test]
fn recovery_requires_ready_capable_desktop_and_keeps_the_selection() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().join("app");
    let source = base.join("PromptHub");
    let candidate = start(&temp.path().join("other"));
    add(&candidate, "recovered");
    let data = candidate.paths.data.clone();
    drop(candidate);
    let state = start(&base);
    fs::rename(data, &source).unwrap();
    add(&state, "before");
    assert_eq!(
        scan(&state, false).unwrap_err().code_str(),
        "CAPABILITY_UNAVAILABLE"
    );
    assert_eq!(scan(&state, true).unwrap().len(), 1);
    assert!(Preview::recovery(&state, &source, false).is_err());
    let denied = Preview::recovery(&state, &source, true).unwrap();
    assert_eq!(
        denied.confirm(&state, false).unwrap_err().code_str(),
        "CAPABILITY_UNAVAILABLE"
    );
    assert!(denied.confirm(&state, true).is_err());
    assert_library(&state, "before");
    let preview = Preview::recovery(&state, &source, true).unwrap();
    preview.confirm(&state, true).unwrap();
    assert_pending(&state);
    assert_library(&state, "recovered");
    assert!(!state.config_path.exists());
    drop(state);
    let next = start(&base);
    assert_library(&next, "recovered");
    drop(next);
    fs::write(bootstrap_config_path(&base), b"invalid").unwrap();
    let failed = state_from_base(&base);
    assert!(scan(&failed, true).is_err());
    assert!(Preview::recovery(&failed, &source, true).is_err());
}

#[test]
fn changed_destination_cannot_turn_a_move_into_overwrite() {
    let temp = tempfile::tempdir().unwrap();
    let state = start(&temp.path().join("app"));
    let target = temp.path().join("destination");
    let preview = Preview::path(&state, &target, false).unwrap();
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), b"unchanged").unwrap();
    assert_eq!(
        preview.confirm(&state, true).unwrap_err().code_str(),
        "VALIDATION"
    );
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"unchanged");
    assert!(!state.config_path.exists());
    assert!(Preview::path(&state, &target, true).is_err());
    add(&state, "still writable");
}

#[test]
fn corrupt_recovery_source_cannot_replace_the_active_database_or_reuse_consent() {
    let temp = tempfile::tempdir().unwrap();
    let state = start(&temp.path().join("app"));
    add(&state, "keep");
    let source = start(&temp.path().join("source"));
    let candidate = source.paths.data.clone();
    drop(source);
    let preview = Preview::recovery(&state, &candidate, true).unwrap();
    fs::write(candidate.join("prompthub.db"), b"not a database").unwrap();
    assert_eq!(
        preview.confirm(&state, true).unwrap_err().code_str(),
        "VALIDATION"
    );
    assert!(Preview::recovery(&state, &candidate, true).is_err());
    assert_eq!(
        preview.confirm(&state, true).unwrap_err().code_str(),
        "VALIDATION"
    );
    assert_library(&state, "keep");
    assert!(!state.config_path.exists());
    add(&state, "still writable");
}

#[test]
fn a_preview_cannot_be_confirmed_by_another_app_or_after_the_pointer_changes() {
    let temp = tempfile::tempdir().unwrap();
    let state = start(&temp.path().join("app"));
    let other = start(&temp.path().join("other"));
    let target = temp.path().join("target");
    let preview = Preview::path(&state, &target, false).unwrap();
    assert_eq!(
        preview.confirm(&other, true).unwrap_err().code_str(),
        "UNAUTHORIZED"
    );
    assert!(preview.confirm(&state, true).is_err());
    let preview = Preview::path(&state, &target, false).unwrap();
    fs::write(&state.config_path, b"invalid").unwrap();
    assert!(preview.confirm(&state, true).is_err());
    assert_eq!(fs::read(&state.config_path).unwrap(), b"invalid");
    assert!(!target.exists());
    assert!(!other.config_path.exists());
}

#[test]
fn lost_custom_pointer_cannot_be_silently_replaced() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().join("app");
    let original = start(&base);
    add(&original, "selected");
    Preview::path(&original, &temp.path().join("selected"), false)
        .unwrap()
        .confirm(&original, true)
        .unwrap();
    drop(original);
    let state = start(&base);
    let target = temp.path().join("other");
    let preview = Preview::path(&state, &target, false).unwrap();
    fs::remove_file(&state.config_path).unwrap();
    assert_eq!(
        preview.confirm(&state, true).unwrap_err().code_str(),
        "VALIDATION"
    );
    assert!(!state.config_path.exists());
    assert!(!target.exists());
    assert_library(&state, "selected");
}

#[test]
fn startup_rejects_pointer_into_fixed_root_even_with_a_valid_library() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().join("app");
    let paths = resolve_runtime_paths(&base);
    let pointer = bootstrap_config_path(&base);
    fs::create_dir_all(&paths.data).unwrap();
    for fixed in [&paths.backup, &paths.media, &paths.rule, &paths.log] {
        let other = start(fixed);
        let selection = serde_json::to_vec(&serde_json::json!({
            "dataPath": other.paths.data,
            "updatedAt": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        drop(other);
        fs::write(&pointer, &selection).unwrap();
        let state = state_from_base(&base);
        assert_eq!(run_startup(&state).unwrap_err().code_str(), "VALIDATION");
        assert!(!state.is_ready());
        assert_eq!(fs::read(&pointer).unwrap(), selection);
        assert!(!state.paths.data.join("prompthub.db").exists());
    }
}
