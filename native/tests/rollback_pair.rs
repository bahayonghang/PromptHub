//! Same-source handoff through native startup and the shared operations used by
//! Tauri. This does not install or qualify an archived desktop/helper pair.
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
    helper::{self, ipc::DesktopEndpoint},
    services::{
        data_path::DATABASE_FILE_NAME,
        folder::CreateFolderInput,
        prompt::{PromptCreate, PromptUpdate},
    },
    state::AppState,
    storage::schema_version,
};
use prompthub_native::startup::{Launch, Mode, open};
use rusqlite::{Connection, OpenFlags};
use serde_json::{Value, json};

const PASSWORD: &str = "synthetic rollback fixture";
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

// Check between owners, before a startup migration could mask a schema change.
fn check_v8(selected: &Path) {
    let db = Connection::open_with_flags(
        selected.join(DATABASE_FILE_NAME),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(schema_version(&db).unwrap(), 8);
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
fn selected_library_survives_native_core_native_handoff() {
    // Scope the real console entry point's root override to a child process.
    const TAG_ID: &str = "PROMPTHUB_ROLLBACK_TAG_ID";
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
            json!({"id": id, "currentVersion": 2, "tags": ["native", "helper"]})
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
        .args([
            "--exact",
            "selected_library_survives_native_core_native_handoff",
        ])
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
    check_v8(&selected);

    let claim = claim_desktop(base.clone()).unwrap().unwrap();
    let legacy = Arc::new(claim.into_state());
    let endpoint = DesktopEndpoint::start(legacy.clone()).unwrap();
    run_startup(&legacy).unwrap();
    assert!(matches!(open(&base), Err(e) if e.code == ErrorCode::Conflict));
    check_selection(&legacy, &selected);
    unlock(&legacy, &private.id);
    assert_eq!(settings_get(&legacy).unwrap(), settings);
    assert_eq!(prompt_get(id.clone(), &legacy).unwrap(), public);
    assert!(prompt_get(private.id.clone(), &legacy).unwrap() == private);
    assert_eq!(media_image_read(image.clone(), &legacy).unwrap(), IMAGE);
    assert_eq!(prompt_version_list(id.clone(), &legacy).unwrap(), history);
    assert!(prompt_version_list(private.id.clone(), &legacy).unwrap() == private_history);
    check_usage(&legacy, &id, 1);

    let folder = folder_create(
        CreateFolderInput {
            name: "Synthetic trips".into(),
            parent_id: None,
            icon: None,
        },
        &legacy,
    )
    .unwrap();
    let edit = prompt_update(
        private.id.clone(),
        PromptUpdate {
            user_prompt: Some("Synthetic second stop".into()),
            folder_id: Some(folder.id.clone()),
            ..Default::default()
        },
        &legacy,
    )
    .unwrap();
    settings_update(&json!({"language": "fr"}), &legacy).unwrap();
    record_usage(&legacy, &id, "Plan a route");
    endpoint.shutdown();
    drop(endpoint);
    drop(legacy);
    check_v8(&selected);

    let claim = claim_desktop(base.clone()).unwrap().unwrap();
    let returned = Launch::for_mode(claim, Mode::Live).open().unwrap();
    check_selection(&returned, &selected);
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
    check_v8(&selected);

    let legacy = state_from_base(&base);
    run_startup(&legacy).unwrap();
    unlock(&legacy, &private.id);
    assert_eq!(saved.current_version, 3);
    assert!(prompt_get(private.id.clone(), &legacy).unwrap() == saved);
    let versions = prompt_version_list(private.id, &legacy).unwrap();
    assert_eq!(versions.last().unwrap().version, saved.current_version);
    assert!(versions.last().unwrap().user_prompt == saved.user_prompt);
}
