//! Live updater plugin integration (Requirement 24).
//! ## Live runtime integration (thin glue; exercised end-to-end, not in unit tests)
//!
//! - [`check`] — builds the plugin updater with a 30-second timeout and queries
//!   the endpoint (24.2).
//! - [`download`] — streams the package through the plugin, emitting
//!   [`UpdaterStatus`] progress through an injected [`UpdaterEventSink`] (24.3).
//! - [`install`] — applies the verified package via the plugin (24.4).
//!
//! These three require the updater plugin to be registered on the Tauri builder
//! and an updater endpoint + public key configured in `tauri.conf.json` (tasks
//! 17.2 / 24.1); they are not reachable from a unit test without a live release
//! server. Every failure path maps to a structured [`AppError`] and leaves the
//! installed version unchanged (24.7).
use prompthub_core::{error::AppError, services::updater::*};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::AppHandle;
use tauri_plugin_updater::{Error as PluginError, Update, UpdaterExt};

/// Classifies a plugin [`PluginError`] into an [`UpdaterErrorKind`].
///
/// Signature-related failures (minisign verification, signature base64/UTF-8
/// decoding) classify as [`UpdaterErrorKind::Signature`] (24.5). The plugin's
/// `Error` is `#[non_exhaustive]`, so a wildcard arm covers future variants
/// and the Windows-only `Extract` variant.
///
/// `ReleaseNotFound` maps to [`UpdaterErrorKind::Network`] and
/// `AuthenticationFailed` maps to [`UpdaterErrorKind::Io`]. Those mappings
/// are locked by tests; changing them is a contract change.
fn classify(error: &PluginError) -> UpdaterErrorKind {
    match error {
        PluginError::Minisign(_) | PluginError::Base64(_) | PluginError::SignatureUtf8(_) => {
            UpdaterErrorKind::Signature
        }
        PluginError::Reqwest(e) if e.is_timeout() => UpdaterErrorKind::Timeout,
        PluginError::Reqwest(_) | PluginError::Network(_) | PluginError::Http(_) => {
            UpdaterErrorKind::Network
        }
        PluginError::ReleaseNotFound => UpdaterErrorKind::Network,
        PluginError::TargetNotFound(_) | PluginError::TargetsNotFound(_) => {
            UpdaterErrorKind::NotFound
        }
        PluginError::EmptyEndpoints
        | PluginError::InsecureTransportProtocol
        | PluginError::UrlParse(_) => UpdaterErrorKind::Validation,
        PluginError::Io(_)
        | PluginError::FailedToDetermineExtractPath
        | PluginError::TempDirNotOnSameMountPoint
        | PluginError::TempDirNotFound
        | PluginError::BinaryNotFoundInArchive
        | PluginError::InvalidUpdaterFormat
        | PluginError::DebInstallFailed
        | PluginError::PackageInstallFailed
        | PluginError::AuthenticationFailed => UpdaterErrorKind::Io,
        _ => UpdaterErrorKind::Internal,
    }
}

/// Maps a plugin [`PluginError`] to a structured [`AppError`] (24.7).
pub fn map_updater_err(context: &str, error: &PluginError) -> AppError {
    classify(error).to_app_error(format!("{context}: {error}"))
}

/// Queries the configured update endpoint with a 30-second timeout and reports
/// availability + version (24.2).
///
/// Returns the [`UpdateCheckResult`] for the Frontend together with the plugin
/// [`Update`] handle (when available) so the Command_Layer can hand it to
/// [`download`]/[`install`]. Any failure maps to a structured [`AppError`]
/// and leaves the installed version unchanged (24.7).
pub async fn check<R: tauri::Runtime>(
    app: &AppHandle<R>,
) -> Result<(UpdateCheckResult, Option<Update>), AppError> {
    prompthub_core::logging::event(prompthub_core::logging::Level::Info, "updater", "check");
    let current_version = app.package_info().version.to_string();

    let updater = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .build()
        .map_err(|e| map_updater_err("failed to build updater", &e))?;

    match updater.check().await {
        Ok(Some(update)) => {
            let result = build_check_result(
                &current_version,
                Some(DiscoveredUpdate {
                    version: update.version.clone(),
                    notes: update.body.clone(),
                }),
            );
            Ok((result, Some(update)))
        }
        Ok(None) => Ok((build_check_result(&current_version, None), None)),
        Err(e) => Err(map_updater_err("update check failed", &e)),
    }
}

/// Streams the update package, emitting `updater:status` progress events with
/// `{ downloaded, total }` followed by a terminal completion (24.3), and
/// returns the verified package bytes.
///
/// The plugin verifies the package's minisign signature at the end of the
/// download; a verification failure surfaces as a `SIGNATURE` error (24.5).
pub async fn download(update: &Update, sink: &dyn UpdaterEventSink) -> Result<Vec<u8>, AppError> {
    prompthub_core::logging::event(prompthub_core::logging::Level::Info, "updater", "download");
    let tracker = Mutex::new(ProgressTracker::new());
    let poisoned = AtomicBool::new(false);

    let bytes = update
        .download(
            |chunk_len, content_length| match prompthub_core::logging::lock_mutex(
                &tracker,
                "updater progress",
            ) {
                Ok(mut tracker) => {
                    sink.emit_status(&tracker.record(chunk_len, content_length));
                }
                Err(_) => poisoned.store(true, Ordering::Release),
            },
            || match prompthub_core::logging::lock_mutex(&tracker, "updater progress") {
                Ok(tracker) => sink.emit_status(&tracker.finish()),
                Err(_) => poisoned.store(true, Ordering::Release),
            },
        )
        .await
        .map_err(|e| map_updater_err("update download failed", &e))?;
    if poisoned.load(Ordering::Acquire) {
        return Err(AppError::internal("updater progress lock is poisoned"));
    }
    Ok(bytes)
}

/// Installs the verified package; the plugin applies it on the next restart
/// (24.4). A failure maps to a structured [`AppError`] and leaves the
/// installed version unchanged (24.5, 24.7).
pub fn install(update: &Update, bytes: &[u8]) -> Result<(), AppError> {
    prompthub_core::logging::event(prompthub_core::logging::Level::Info, "updater", "install");
    update
        .install(bytes)
        .map_err(|e| map_updater_err("update install failed", &e))
}

#[cfg(test)]
mod classify_tests {
    use super::*;

    #[test]
    fn classify_release_not_found_as_network() {
        assert_eq!(
            classify(&PluginError::ReleaseNotFound),
            UpdaterErrorKind::Network
        );
        assert_eq!(
            classify(&PluginError::ReleaseNotFound)
                .to_app_error("missing release")
                .code_str(),
            "NETWORK"
        );
    }

    #[test]
    fn classify_authentication_failed_as_io() {
        assert_eq!(
            classify(&PluginError::AuthenticationFailed),
            UpdaterErrorKind::Io
        );
        assert_eq!(
            classify(&PluginError::AuthenticationFailed)
                .to_app_error("auth failed")
                .code_str(),
            "IO"
        );
    }
}
