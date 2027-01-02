//! Reopen a disposable custom library under both desktop startup policies.
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::Arc;

use prompthub_core::{
    commands::{
        dashboard::dashboard_stats,
        data_path::{data_path_get_status, maintenance::Preview},
        folder::{folder_create, folder_list},
        media::{media_image_read, media_image_save_buffer},
        prompt::{prompt_copy, prompt_create, prompt_get, prompt_increment_usage, prompt_update},
        security::{security_set_master_password, security_unlock},
        settings::{settings_get, settings_update},
        startup::{claim_desktop, run_startup, state_from_base},
        version::prompt_version_list,
    },
    error::ErrorCode,
    helper,
    services::{
        data_path::DATABASE_FILE_NAME,
        folder::CreateFolderInput,
        prompt::{PromptCreate, PromptUpdate},
    },
    state::AppState,
    storage::{CURRENT_SCHEMA_VERSION, schema_version},
};
use prompthub_native::startup::{Desktop, Launch, Mode, open};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

const PASSWORD: &str = "synthetic restart fixture";
// A complete one-pixel GIF, not just its file signature.
const IMAGE: &[u8] =
    b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0\x3b";

fn helper_request(action: &str, input: Value) -> Value {
    let request = json!({"protocolVersion": 1, "action": action, "input": input});
    let mut reply = Vec::new();
    let code = helper::run(request.to_string().as_bytes(), &mut reply);
    let mut response: Value = serde_json::from_slice(&reply).unwrap();
    assert_eq!(code, ExitCode::SUCCESS, "{response}");
    response["data"].take()
}

fn check_selection(state: &AppState, selected: &Path) {
    let status = data_path_get_status(state).unwrap();
    assert!(!status.restart_required);
    assert_eq!(
        Path::new(&status.active_path).canonicalize().unwrap(),
        selected
    );
}

// Inspect the closed library before another startup can change the stored rows.
fn check_storage(selected: &Path, private_id: &str, revisions: u32) {
    let db = Connection::open_with_flags(
        selected.join(DATABASE_FILE_NAME),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(schema_version(&db).unwrap(), CURRENT_SCHEMA_VERSION);
    let encrypted: u32 = db
        .query_row(
            "SELECT count(*) FROM (
                SELECT user_prompt FROM prompts WHERE id = ?1 AND is_private = 1
                UNION ALL
                SELECT user_prompt FROM prompt_versions WHERE prompt_id = ?1 AND is_private = 1
            ) WHERE user_prompt GLOB 'ENC::?*'",
            [private_id],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(encrypted, revisions + 1);
}

fn reopen(base: &Path, selected: &Path) -> Arc<Desktop> {
    let claim = claim_desktop(base.to_owned()).unwrap().unwrap();
    let launch = Launch::for_mode(claim, Mode::ExistingLibrary);
    let desktop = launch.open().unwrap();
    check_selection(&desktop, selected);
    desktop
}

fn unlock(state: &AppState, id: &str) {
    let locked = prompt_get(id.into(), state).unwrap();
    assert!(locked.is_private && locked.is_locked && locked.user_prompt.is_empty());
    security_unlock(PASSWORD.into(), state).unwrap();
}

fn record_usage(state: &AppState, id: &str, body: &str) {
    let copy = prompt_copy(id.into(), Default::default(), state).unwrap();
    assert_eq!(copy.user_prompt, body);
    // Exercise usage accounting separately; no clipboard transfer is claimed.
    prompt_increment_usage(id.into(), state).unwrap();
}

fn check_usage(state: &AppState, id: &str, count: u64) {
    let stats = dashboard_stats(state).unwrap();
    assert_eq!(stats.totals.prompts, 2);
    assert_eq!(stats.totals.total_usage, count);
    assert_eq!(stats.usage_top[0].prompt_id, id);
    assert_eq!(stats.usage_top[0].recent_daily.iter().sum::<u64>(), count);
    assert_eq!(
        stats.usage_trend.iter().map(|day| day.count).sum::<u64>(),
        count
    );
}

#[test]
fn custom_library_survives_desktop_restarts() {
    // Scope the real console entry point's root override to a child process.
    const TAG_ID: &str = "PROMPTHUB_RESTART_TAG_ID";
    if let Ok(id) = std::env::var(TAG_ID) {
        let base = prompthub_core::ownership::isolated_base().unwrap().unwrap();
        assert_eq!(
            base.canonicalize().unwrap(),
            Path::new(".").canonicalize().unwrap()
        );
        assert_eq!(helper_request("status", json!({}))["mode"], "online");
        let receipt = helper_request("tags.add", json!({"id": id, "tags": ["helper"]}));
        assert_eq!(
            receipt,
            json!({
                "id": id,
                "currentVersion": 2,
                "tags": ["native", "helper"],
                "agents": [],
                "models": []
            })
        );
        return;
    }

    let root = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    }
    let base = root.path().join("application");
    let selected = root.path().join("custom library");
    let empty = open(&base).unwrap();
    Preview::path(&empty, &selected, false)
        .unwrap()
        .confirm(&empty, false)
        .unwrap();
    empty.shutdown();
    drop(empty);
    let selected = selected.canonicalize().unwrap();

    let native = open(&base).unwrap();
    check_selection(&native, &selected);
    security_set_master_password(PASSWORD.into(), &native).unwrap();
    let settings = settings_update(&json!({"theme": "dark", "language": "ja"}), &native).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Public itinerary".into(),
            user_prompt: "Plan a route".into(),
            tags: Some(vec!["native".into()]),
            ..Default::default()
        },
        &native,
    )
    .unwrap()
    .id;
    let image = media_image_save_buffer(IMAGE.to_vec(), &native).unwrap();
    let private = prompt_create(
        PromptCreate {
            title: "Private itinerary".into(),
            user_prompt: "Synthetic first stop".into(),
            is_private: Some(true),
            images: Some(vec![image.clone()]),
            ..Default::default()
        },
        &native,
    )
    .unwrap();
    assert!(
        private.is_private && !private.is_locked && private.user_prompt == "Synthetic first stop"
    );
    record_usage(&native, &id, "Plan a route");
    let child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "custom_library_survives_desktop_restarts"])
        .env_remove("PROMPTHUB_TEST_INSTALL_ROOT")
        .env("PROMPTHUB_TEST_APP_DATA_ROOT", &base)
        .env(TAG_ID, &id)
        .current_dir(&base)
        .output()
        .unwrap();
    assert!(child.status.success(), "{child:?}");

    let contender = state_from_base(&base);
    assert_eq!(
        run_startup(&contender).unwrap_err().code,
        ErrorCode::Conflict
    );
    let denied = prompt_increment_usage(id.clone(), &contender);
    assert!(matches!(denied, Err(e) if e.code == ErrorCode::Conflict));
    drop(contender);
    check_usage(&native, &id, 1);
    let mut public = prompt_get(id.clone(), &native).unwrap();
    assert_eq!(public.tags, ["native", "helper"]);
    assert_eq!(public.usage_count, 1);
    let history = prompt_version_list(id.clone(), &native).unwrap();
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].tags, ["native"]);
    assert_eq!(history[1].tags, public.tags);
    let private_history = prompt_version_list(private.id.clone(), &native).unwrap();
    assert_eq!(private_history.len(), 1);
    assert!(private_history[0].user_prompt == "Synthetic first stop");
    assert_eq!(private_history[0].images, [image.as_str()]);
    native.shutdown();
    drop(native);
    check_storage(&selected, &private.id, 1);

    let existing = reopen(&base, &selected);
    assert!(matches!(open(&base), Err(e) if e.code == ErrorCode::Conflict));
    unlock(&existing, &private.id);
    assert_eq!(settings_get(&existing).unwrap(), settings);
    assert_eq!(prompt_get(id.clone(), &existing).unwrap(), public);
    assert!(prompt_get(private.id.clone(), &existing).unwrap() == private);
    assert_eq!(media_image_read(image.clone(), &existing).unwrap(), IMAGE);
    assert_eq!(prompt_version_list(id.clone(), &existing).unwrap(), history);
    assert!(prompt_version_list(private.id.clone(), &existing).unwrap() == private_history);
    check_usage(&existing, &id, 1);

    let folder = folder_create(
        CreateFolderInput {
            name: "Synthetic trips".into(),
            parent_id: None,
            icon: None,
        },
        &existing,
    )
    .unwrap();
    let edit = prompt_update(
        private.id.clone(),
        PromptUpdate {
            user_prompt: Some("Synthetic second stop".into()),
            folder_id: Some(folder.id.clone()),
            ..Default::default()
        },
        &existing,
    )
    .unwrap();
    settings_update(&json!({"language": "fr"}), &existing).unwrap();
    record_usage(&existing, &id, "Plan a route");
    existing.shutdown();
    drop(existing);
    check_storage(&selected, &private.id, 2);

    let returned = reopen(&base, &selected);
    assert!(folder_list(&returned).unwrap().contains(&folder));
    unlock(&returned, &private.id);
    let settings = settings_get(&returned).unwrap();
    assert_eq!(settings.theme, "dark");
    assert_eq!(settings.language, "fr");
    public.usage_count = 2;
    assert_eq!(prompt_get(id.clone(), &returned).unwrap(), public);
    assert_eq!(prompt_version_list(id.clone(), &returned).unwrap(), history);
    check_usage(&returned, &id, 2);
    let updated = prompt_get(private.id.clone(), &returned).unwrap();
    assert!(updated == edit && updated.user_prompt == "Synthetic second stop");
    assert_eq!(updated.images, [image.as_str()]);
    assert_eq!(media_image_read(image, &returned).unwrap(), IMAGE);
    assert_eq!(updated.folder_id.as_deref(), Some(folder.id.as_str()));
    let revisions = prompt_version_list(private.id.clone(), &returned).unwrap();
    assert_eq!(revisions.len(), 2);
    assert!(revisions[0] == private_history[0]);
    assert_eq!(updated.current_version, 2);
    assert_eq!(revisions[1].version, updated.current_version);
    assert!(revisions[1].user_prompt == updated.user_prompt);
    assert_eq!(revisions[1].images, updated.images);
    let saved = prompt_update(
        private.id.clone(),
        PromptUpdate {
            user_prompt: Some("Synthetic final stop".into()),
            ..Default::default()
        },
        &returned,
    )
    .unwrap();
    returned.shutdown();
    drop(returned);
    check_storage(&selected, &private.id, 3);

    let ordinary = open(&base).unwrap();
    check_selection(&ordinary, &selected);
    unlock(&ordinary, &private.id);
    assert_eq!(saved.current_version, 3);
    assert!(prompt_get(private.id.clone(), &ordinary).unwrap() == saved);
    let versions = prompt_version_list(private.id, &ordinary).unwrap();
    assert_eq!(versions.last().unwrap().version, saved.current_version);
    assert!(versions.last().unwrap().user_prompt == saved.user_prompt);
    ordinary.shutdown();
}
