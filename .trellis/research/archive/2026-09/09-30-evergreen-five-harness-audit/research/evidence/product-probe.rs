//! Synthetic audit probes. No production data or Tauri application is opened.
use prompthub_lib::services::{data_path, portable, prompt};
use prompthub_lib::storage::{create_memory_pool, init_schema};
use std::fs;
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(std::env::args_os().nth(1).expect("fixture root required"));
    assert!(!root.exists(), "use a new fixture root");
    fs::create_dir_all(&root).unwrap();

    let source_pool = create_memory_pool().unwrap();
    let source = source_pool.get().unwrap();
    init_schema(&source).unwrap();
    let source_media = root.join("source-media");
    fs::create_dir_all(source_media.join("blocked")).unwrap();
    fs::write(source_media.join("blocked/image.png"), b"synthetic-image").unwrap();
    prompt::create(
        &source,
        prompt::PromptCreate {
            title: "Synthetic import atomicity probe".into(),
            user_prompt: "Synthetic public content".into(),
            images: Some(vec!["blocked/image.png".into()]),
            ..Default::default()
        },
    ).unwrap();
    let bundle = root.join("public.prompthub");
    portable::export_bundle(&source, &source_media, &bundle).unwrap();

    let target_pool = create_memory_pool().unwrap();
    let target = target_pool.get().unwrap();
    init_schema(&target).unwrap();
    let data = root.join("import-data");
    let target_media = root.join("target-media");
    fs::create_dir_all(&data).unwrap();
    fs::create_dir_all(&target_media).unwrap();
    fs::write(target_media.join("blocked"), b"existing-file-must-be-preserved").unwrap();
    let before = prompt::list(&target).unwrap().len();
    let result = portable::import_bundle(
        &target, &bundle, portable::ImportConflictPolicy::Skip, &data,
        &root.join("backups"), &target_media, None,
    );
    let after = prompt::list(&target).unwrap().len();
    let error = result.expect_err("media parent is a regular file");
    let installed = target_media.join("blocked/image.png").is_file();
    println!("portable: error_code={}, error_message={:?}, prompts_before={}, prompts_after={}, media_installed={}",
        error.code_str(), error.message, before, after, installed);
    assert_eq!(before, 0);
    assert_eq!(after, 1, "current defect: import committed the prompt despite failure");
    assert!(!installed);
    assert_eq!(fs::read(target_media.join("blocked")).unwrap(), b"existing-file-must-be-preserved");

    let fake_app_base = root.join("fake-app-base");
    let paths_before = data_path::resolve_runtime_paths(&fake_app_base);
    data_path::ensure_directories(&paths_before).unwrap();
    let selected = root.join("selected-data");
    let config = paths_before.data.join("data-path.json");
    let mut tokens = data_path::ConfirmTokenRegistry::default();
    let preview = data_path::preview_change(&paths_before.data, &selected, &mut tokens).unwrap();
    let changed = data_path::apply_change(
        &paths_before.data, &config, &selected, "switch",
        &preview.confirm_token, &mut tokens,
    ).unwrap();
    // lib.rs build_app_state uses the same resolver with app_data_dir on each launch.
    let paths_after = data_path::resolve_runtime_paths(&fake_app_base);
    let status = data_path::get_status(&paths_after.data, &config).unwrap();
    println!("data_path: apply_restart_required={}, selected={:?}, resolved_after_restart_simulation={:?}, status_restart_required={}",
        changed.restart_required, selected, paths_after.data, status.restart_required);
    assert_ne!(paths_after.data, selected);
    assert_eq!(paths_after.data, paths_before.data);
    assert!(status.restart_required);
    println!("scope=synthetic public fixtures; service API and startup resolver only; no Tauri startup or user data");
    println!("fixture_root={}", root.display());
}
