use std::path::PathBuf;

use crate::error::AppError;
use crate::services::portable::{
    self, BundlePreview, ImportConflictPolicy, PortableExportResult, PortableImportResult,
};
use crate::state::AppState;

use super::{conn, read_conn};

pub fn prompt_bundle_export(
    destination: Option<String>,
    state: &AppState,
) -> Result<PortableExportResult, AppError> {
    conn(state).and_then(|conn| {
        let destination =
            portable::resolve_bundle_destination(destination.as_deref(), &state.paths)?;
        portable::export_bundle(&conn, &state.paths.media, &destination)
    })
}

pub fn prompt_bundle_preview(
    file_path: String,
    state: &AppState,
) -> Result<BundlePreview, AppError> {
    read_conn(state)
        .and_then(|conn| portable::preview_bundle(&conn, PathBuf::from(file_path).as_path()))
}

pub fn prompt_bundle_import(
    file_path: String,
    policy: ImportConflictPolicy,
    state: &AppState,
) -> Result<PortableImportResult, AppError> {
    conn(state).and_then(|conn| {
        let key = crate::services::security::unlocked_key(&state.encryption)?;
        portable::import_bundle(
            &conn,
            PathBuf::from(file_path).as_path(),
            policy,
            &state.paths.data,
            &state.paths.backup,
            &state.paths.media,
            key.as_deref(),
        )
    })
}
