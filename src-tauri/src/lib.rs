// MSVC link.exe prints a localized "Creating library" progress line when
// linking the Tauri `cdylib`. rustc 1.97+ only filters the English text
// and re-emits the rest as `linker_messages`.
#![cfg_attr(
    all(windows, target_env = "msvc"),
    allow(unknown_lints, linker_messages)
)]

#[cfg(target_os = "linux")]
mod appimage_install;
pub mod commands;
mod updater;

use prompthub_core::{
    commands::{self as operations, startup},
    error::AppError,
    helper, identity, ownership,
};

use tauri::{Emitter, Manager};

use prompthub_core::services::window::{
    self, CapabilityDegradation, CloseDecision, PlatformFeature,
};
use prompthub_core::state::AppState;

struct DesktopHost<R: tauri::Runtime>(tauri::AppHandle<R>);

impl<R: tauri::Runtime> AsRef<AppState> for DesktopHost<R> {
    fn as_ref(&self) -> &AppState {
        self.0.state::<AppState>().inner()
    }
}

/// Tauri event emitted to the Frontend when the startup sequence fails fatally,
/// carrying the human-readable reason so the Frontend can show a fatal error
/// surface (Requirements 4.7, 23.3).
const EVENT_INIT_FAILED: &str = "app:init-failed";

/// Tauri event emitted to the Frontend for each platform-integration feature that
/// is unsupported on the current Target_Platform and was skipped. This is the
/// **non-fatal** capability-degradation channel: the application keeps running and
/// the Frontend can surface an indication identifying the unsupported feature
/// (Requirement 23.5).
const EVENT_CAPABILITY_DEGRADED: &str = "app:capability-degraded";

fn claim_desktop(
    context: &mut tauri::Context<tauri::Wry>,
) -> Result<Option<startup::DesktopClaim>, AppError> {
    let base = ownership::app_base(select_desktop_root(context)?)?;
    startup::claim_desktop(base)
}

/// Probes the current Target_Platform for platform-integration feature
/// availability and emits a non-fatal [`EVENT_CAPABILITY_DEGRADED`] event for each
/// unsupported feature, so the Window_Manager skips it while the application keeps
/// running (Requirement 23.4, 23.5).
///
/// Supported features need no action here — the Command_Layer applies their
/// Requirement 20 handling on demand. Returns the resolved capability descriptor
/// for any caller that wants to record it.
fn announce_capability_degradations<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> window::PlatformCapabilities {
    let capabilities = window::probe_capabilities();
    for degradation in capabilities.degradations() {
        eprintln!(
            "PromptHub platform feature unavailable: {}",
            degradation.message
        );
        let _ = app.emit::<CapabilityDegradation>(EVENT_CAPABILITY_DEGRADED, degradation);
    }
    capabilities
}

// The native single-instance plugin registers before setup on every OS.
// Select its identity first, so an isolated launch never focuses another root.
fn select_desktop_root(
    context: &mut tauri::Context<tauri::Wry>,
) -> Result<Option<std::path::PathBuf>, AppError> {
    if !identity::matches(
        &context.config().identifier,
        &context.package_info().version.to_string(),
    ) {
        return Err(AppError::validation(
            "desktop and helper release identity differ",
        ));
    }
    let isolated = ownership::isolated_base()?;
    if let Some(root) = &isolated {
        context.config_mut().identifier = ownership::isolated_instance_id(root)?;
    }
    Ok(isolated)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    let claim = match claim_desktop(&mut context) {
        Ok(Some(claim)) => claim,
        Ok(None) => return,
        Err(error) => {
            eprintln!("PromptHub startup failed: {error}");
            return;
        }
    };
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            commands::window::show_main_window(app);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .plugin(tauri_plugin_notification::init())
        // Updater (Requirement 24): register `tauri-plugin-updater` so the
        // Updater service's `app.updater_builder()` calls resolve, picking up the
        // `endpoints` + `pubkey` configured under `plugins.updater` in
        // `tauri.conf.json` (task 24.1). The plugin owns the signed
        // check/download/install transport (24.2–24.5).
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            // Startup sequence (task 17.2): resolve data path -> ensure dirs ->
            // open pool + schema -> set ready -> (window is created from the
            // tauri.conf.json config). On failure the `ready` gate stays closed,
            // the fatal error is recorded on the state, and an `app:init-failed`
            // event is emitted so the Frontend can show a fatal error surface
            // (Requirements 4.6, 4.7, 23.1, 23.3).
            let state = claim.into_state();
            #[cfg(target_os = "linux")]
            if let Err(error) = appimage_install::register() {
                eprintln!("PromptHub AppImage helper registration failed: {error}");
            }
            if state.paths.log.is_absolute() {
                prompthub_core::logging::init(&state.paths.log);
            }
            app.manage(state);
            app.manage(commands::DesktopRuntime::default());
            app.manage(operations::CommandRuntimeState::default());
            if app.state::<AppState>().owns_root() {
                match helper::ipc::DesktopEndpoint::start(DesktopHost(app.handle().clone())) {
                    Ok(endpoint) => {
                        let mut activations = endpoint.activations();
                        let handle = app.handle().clone();
                        tauri::async_runtime::spawn(async move {
                            while activations.changed().await.is_ok() {
                                commands::window::show_main_window(&handle);
                            }
                        });
                        app.manage(endpoint);
                    }
                    Err(error) => eprintln!("PromptHub local helper unavailable: {error}"),
                }
            }

            let mut tray_language = String::from("en");
            let mut stored_close_action: Option<String> = None;
            {
                let state = app.state::<AppState>();
                if let Err(error) = startup::run_startup(&state) {
                    eprintln!("PromptHub startup failed: {error}");
                    let _ = app.emit(EVENT_INIT_FAILED, error.to_string());
                } else if let Ok(settings) = operations::settings::settings_get(&state) {
                    tray_language = settings.language;
                    stored_close_action = settings.close_action;
                }
            }
            {
                let runtime = app.state::<commands::DesktopRuntime>();
                commands::window::seed_close_action_from_settings(
                    &runtime,
                    stored_close_action.as_deref(),
                );
            }

            // Probe platform-integration features and surface a non-fatal
            // indication for any unsupported on this Target_Platform; the app
            // keeps running and the supported features are applied on demand by
            // the Command_Layer (Requirements 23.4, 23.5).
            let capabilities = announce_capability_degradations(app.handle());
            if capabilities.tray {
                if let Err(error) = commands::window::setup_tray(app.handle(), &tray_language) {
                    eprintln!("PromptHub tray setup failed: {error}");
                    let _ = app.emit::<CapabilityDegradation>(
                        EVENT_CAPABILITY_DEGRADED,
                        CapabilityDegradation::new(PlatformFeature::Tray),
                    );
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            let tauri::WindowEvent::CloseRequested { api, .. } = event else {
                return;
            };
            let app = window.app_handle();
            let runtime = app.state::<commands::DesktopRuntime>();
            match commands::window::apply_close(app, &runtime) {
                Ok(CloseDecision::Terminate) => {}
                _ => api.prevent_close(),
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_status,
            commands::dashboard::dashboard_stats,
            commands::prompt::prompt_list,
            commands::prompt::prompt_get,
            commands::prompt::prompt_search,
            commands::prompt::prompt_counts,
            commands::prompt::prompt_create,
            commands::prompt::prompt_update,
            commands::prompt::prompt_delete,
            commands::prompt::prompt_duplicate,
            commands::prompt::prompt_batch_move,
            commands::prompt::prompt_batch_tag,
            commands::prompt::prompt_batch_delete,
            commands::prompt::prompt_copy,
            commands::prompt::prompt_increment_usage,
            commands::prompt::reference_list,
            commands::prompt::prompt_tag_list,
            commands::prompt::prompt_tag_rename,
            commands::prompt::prompt_tag_delete,
            commands::prompt_type::prompt_type_list,
            commands::prompt_type::prompt_type_create,
            commands::portable::prompt_bundle_export,
            commands::portable::prompt_bundle_preview,
            commands::portable::prompt_bundle_import,
            commands::folder::folder_list,
            commands::folder::folder_create,
            commands::folder::folder_update,
            commands::folder::folder_delete,
            commands::folder::folder_reorder,
            commands::version::prompt_version_list,
            commands::version::prompt_version_create,
            commands::version::prompt_version_rollback,
            commands::evaluation::profile_list,
            commands::evaluation::profile_save,
            commands::evaluation::render,
            commands::evaluation::run,
            commands::evaluation::run_list,
            commands::evaluation::run_get,
            commands::evaluation::cancel,
            commands::evaluation::test_set_list,
            commands::evaluation::test_set_save,
            commands::evaluation::test_set_export,
            commands::evaluation::test_set_import,
            commands::evaluation::evaluator_list,
            commands::evaluation::evaluator_create,
            commands::evaluation::matrix_run,
            commands::evaluation::matrix_retry,
            commands::evaluation::matrix_list,
            commands::evaluation::matrix_get,
            commands::evaluation::manual_result,
            commands::evaluation::label_list,
            commands::evaluation::label_move,
            commands::evaluation::label_rollback,
            commands::evaluation::label_history,
            commands::settings::settings_get,
            commands::settings::settings_update,
            commands::settings::settings_list_system_fonts,
            commands::security::security_status,
            commands::security::security_set_master_password,
            commands::security::security_change_master_password,
            commands::security::security_unlock,
            commands::security::security_lock,
            commands::data_path::data_path_get_path,
            commands::data_path::data_path_get_status,
            commands::data_path::data_path_preview_change,
            commands::data_path::data_path_apply_change,
            commands::data_path::data_path_recovery_scan,
            commands::data_path::data_path_recovery_preview,
            commands::data_path::data_path_recovery_apply,
            commands::sync::sync_webdav_test,
            commands::sync::sync_s3_test,
            commands::sync::sync_export_zip,
            commands::sync::sync_export_cancel,
            commands::sync::sync_backup_create,
            commands::sync::sync_backup_list,
            commands::sync::sync_backup_restore,
            commands::sync::sync_backup_delete,
            commands::rules::rules_list,
            commands::rules::rules_scan,
            commands::rules::rules_read,
            commands::rules::rules_save,
            commands::rules::rules_add_project,
            commands::rules::rules_remove_project,
            commands::rules::rules_delete_version,
            commands::media::media_select_paths,
            commands::media::media_image_save,
            commands::media::media_image_save_buffer,
            commands::media::media_image_save_base64,
            commands::media::media_image_download,
            commands::media::media_image_list,
            commands::media::media_image_read,
            commands::media::media_image_exists,
            commands::media::media_image_get_size,
            commands::media::media_image_delete,
            commands::media::media_image_clear,
            commands::media::media_video_save,
            commands::media::media_video_save_buffer,
            commands::media::media_video_save_base64,
            commands::media::media_video_list,
            commands::media::media_video_read,
            commands::media::media_video_exists,
            commands::media::media_video_get_size,
            commands::media::media_video_delete,
            commands::media::media_video_clear,
            commands::window::window_minimize,
            commands::window::window_maximize,
            commands::window::window_restore,
            commands::window::window_close,
            commands::window::window_quit,
            commands::window::window_hide,
            commands::window::window_toggle_visibility,
            commands::window::window_enter_fullscreen,
            commands::window::window_exit_fullscreen,
            commands::window::window_toggle_fullscreen,
            commands::window::window_set_close_action,
            commands::window::window_set_auto_launch,
            commands::window::window_shortcut_register,
            commands::window::window_show_notification,
            commands::window::window_get_cache_size,
            commands::window::window_clear_cache,
            commands::window::window_get_runtime_paths,
            commands::window::window_open_path,
            commands::window::window_reveal_path,
            commands::updater::app_get_version,
            commands::updater::app_get_platform,
            commands::updater::updater_check,
            commands::updater::updater_download,
            commands::updater::updater_install
        ])
        .build(context)
        .expect("error while building tauri application")
        .run(|app, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                if let Some(endpoint) = app.try_state::<helper::ipc::DesktopEndpoint>() {
                    endpoint.shutdown();
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{env, fs, path::Path, process::Command};

    mod probe {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../scripts/tests/desktop_probe.rs"
        ));
    }

    #[test]
    #[ignore = "driven by desktop_pair.py with an isolated application root"]
    fn desktop_probe() {
        let mut context = tauri::generate_context!();
        let base = ownership::app_base(select_desktop_root(&mut context).unwrap()).unwrap();
        if !probe::should_start(&base) {
            return;
        }
        let Some(claim) = startup::claim_desktop(base).unwrap() else {
            return probe::report("activated");
        };
        let state = std::sync::Arc::new(claim.into_state());
        let endpoint = helper::ipc::DesktopEndpoint::start(state.clone()).unwrap();
        startup::run_startup(&state).unwrap();
        let mut events = endpoint.activations();
        probe::serve(
            &state,
            || {
                let changed = events.has_changed().unwrap();
                events.borrow_and_update();
                changed
            },
            || endpoint.shutdown(),
        );
        endpoint.shutdown();
        assert!(events.has_changed().is_err());
        drop(state);
        probe::released();
    }

    #[test]
    fn desktop_root_override() {
        const CASE: &str = "PROMPTHUB_DESKTOP_ROOT_CASE";
        if let Ok(case) = env::var(CASE) {
            check_desktop_root(&case);
            println!("desktop root checked");
            return;
        }

        // Only the child sees the override. A relative path points to an
        // existing directory, so rejecting it cannot rely on a missing path.
        let fixture = tempfile::tempdir().unwrap();
        let library = fixture.path().join("library");
        fs::create_dir(&library).unwrap();
        let missing = fixture.path().join("missing");
        let alias = library.join("..").join("library");
        for (case, root) in [
            ("valid", alias.as_path()),
            ("relative", Path::new("library")),
            ("missing", &missing),
            ("mixed", &library),
        ] {
            let output = Command::new(env::current_exe().unwrap())
                .args(["--exact", "tests::desktop_root_override", "--nocapture"])
                .current_dir(fixture.path())
                .env(CASE, case)
                .env("PROMPTHUB_TEST_APP_DATA_ROOT", root)
                .output()
                .unwrap();
            assert!(
                output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains("desktop root checked"),
                "{case}: {output:?}"
            );
        }
        assert!(!missing.exists());
    }

    fn check_desktop_root(case: &str) {
        let mut context = tauri::generate_context!();
        let expected = Path::new("library");
        let identifier = if case == "mixed" {
            let other = "com.prompthub.preview";
            context.config_mut().identifier = other.into();
            other
        } else {
            identity::APPLICATION_ID
        };
        let selected = select_desktop_root(&mut context);
        if case != "valid" {
            assert_eq!(selected.unwrap_err().code_str(), "VALIDATION");
            assert_eq!(context.config().identifier, identifier);
            return;
        }

        let root = selected.unwrap().unwrap();
        assert_eq!(root, ownership::isolated_base().unwrap().unwrap());
        assert_eq!(
            root.canonicalize().unwrap(),
            expected.canonicalize().unwrap()
        );
        assert_eq!(
            context.config().identifier,
            ownership::isolated_instance_id(expected).unwrap()
        );
        let data = root.join("data");
        let state = startup::claim_desktop(root).unwrap().unwrap().into_state();
        assert!(state.owns_root());
        assert_eq!(state.paths.data, data);
    }
}
