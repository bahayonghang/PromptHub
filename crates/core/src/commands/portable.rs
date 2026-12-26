use std::path::PathBuf;
use std::sync::Arc;

use crate::error::AppError;
use crate::services::portable::{
    self, BundlePreview, ImportConflictPolicy, PortableExportResult, PortableImportResult,
};
use crate::state::{AppState, AuthorizationSnapshot};

use super::{conn, read_conn, Publication};

/// A key-free snapshot of the selected bundle. Only summary counts cross the
/// UI boundary; confirmation never reopens a potentially replaced file.
#[derive(Clone)]
pub struct PreparedBundle {
    pub preview: BundlePreview,
    pub type_definitions: usize,
    pub private_revisions: usize,
    import: Arc<portable::BundleImport>,
    admitted: AuthorizationSnapshot,
}

pub fn prepare_bundle(path: PathBuf, state: &AppState) -> Result<PreparedBundle, AppError> {
    let publication = Publication::capture(state)?;
    let connection = read_conn(state)?;
    let import = portable::inspect_bundle(&connection, &path)?;
    publication.finish(PreparedBundle {
        preview: import.preview(),
        type_definitions: import.type_definitions(),
        private_revisions: import.private_revisions(),
        import: Arc::new(import),
        admitted: publication.admitted,
    })
}

pub fn apply_bundle(
    prepared: PreparedBundle,
    policy: ImportConflictPolicy,
    state: &AppState,
) -> Result<PortableImportResult, AppError> {
    let connection = conn(state)?;
    state.with_admitted_key(prepared.admitted, |key| {
        prepared.import.authorize(policy, key)
    })?;
    // Never hold the encryption mutex over the safety snapshot or staging.
    let staged = prepared
        .import
        .stage_for(&connection, policy, &state.paths)?;
    state.with_admitted_key(prepared.admitted, |_| staged.commit())
}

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
    Ok(prepare_bundle(file_path.into(), state)?.preview)
}

pub fn prompt_bundle_import(
    file_path: String,
    policy: ImportConflictPolicy,
    state: &AppState,
) -> Result<PortableImportResult, AppError> {
    apply_bundle(prepare_bundle(file_path.into(), state)?, policy, state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{media, prompt, startup};
    use crate::services::prompt::{PromptCreate, PromptUpdate};

    #[test]
    fn confirmation_is_bound_to_the_previewed_library_generation_and_conflicts() {
        use crate::services::{security, sync};
        let root = tempfile::tempdir().unwrap();
        let state = startup::state_from_base(root.path());
        startup::run_startup(&state).unwrap();
        let unlock = || {
            state
                .encryption
                .lock()
                .unwrap()
                .replace_key(Some(vec![42; 32]))
        };
        unlock();
        let original = prompt::prompt_create(
            PromptCreate {
                title: "Private".into(),
                user_prompt: "initial".into(),
                is_private: Some(true),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        let path = PathBuf::from(prompt_bundle_export(None, &state).unwrap().file_path);
        let plan = prepare_bundle(path.clone(), &state).unwrap();
        assert_eq!((plan.preview.conflicts, plan.private_revisions), (1, 1));
        security::lock(&state.encryption).unwrap();
        unlock();
        let replace = |plan| apply_bundle(plan, ImportConflictPolicy::Replace, &state);
        assert_eq!(replace(plan).unwrap_err().code_str(), "UNAUTHORIZED");
        let plan = prepare_bundle(path.clone(), &state).unwrap();
        let changed = prompt::prompt_update(
            original.id.clone(),
            PromptUpdate {
                user_prompt: Some("newer".into()),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        assert_eq!(replace(plan).unwrap_err().code_str(), "CONFLICT");
        assert_eq!(prompt::prompt_list(&state).unwrap(), [changed]);
        assert!(sync::backup_list(&state.paths.backup).unwrap().is_empty());

        let fresh = prepare_bundle(path.clone(), &state).unwrap();
        std::fs::write(path, b"changed after preview").unwrap();
        assert_eq!(replace(fresh).unwrap().replaced, 1);
        let imported = prompt::prompt_get(original.id, &state).unwrap();
        assert_eq!(imported.user_prompt, "initial");
        assert_eq!(imported.current_version, 3);
    }

    #[test]
    fn legacy_bare_image_import_is_readable_and_preserves_managed_collisions() {
        let source_dir = tempfile::tempdir().unwrap();
        let source = startup::state_from_base(source_dir.path());
        startup::run_startup(&source).unwrap();
        let name = "fixture.png";
        let bytes = b"\x89PNG\r\n\x1a\nlegacy";
        std::fs::write(source.paths.media.join(name), bytes).unwrap();
        prompt::prompt_create(
            PromptCreate {
                title: "Legacy".into(),
                user_prompt: "body".into(),
                images: Some(vec![name.into()]),
                ..Default::default()
            },
            &source,
        )
        .unwrap();
        let path = prompt_bundle_export(None, &source).unwrap().file_path;
        let target_dir = tempfile::tempdir().unwrap();
        let target = startup::state_from_base(target_dir.path());
        startup::run_startup(&target).unwrap();
        let managed = crate::services::media::images_dir(&target.paths.media).join(name);
        std::fs::create_dir_all(managed.parent().unwrap()).unwrap();
        std::fs::write(&managed, b"existing").unwrap();
        let apply = || prompt_bundle_import(path.clone(), ImportConflictPolicy::Skip, &target);
        assert_eq!(apply().unwrap_err().code_str(), "VALIDATION");
        assert!(prompt::prompt_list(&target).unwrap().is_empty());
        assert_eq!(std::fs::read(&managed).unwrap(), b"existing");
        std::fs::remove_file(managed).unwrap();
        assert_eq!(apply().unwrap().added, 1);
        assert_eq!(
            media::media_image_read(name.into(), &target).unwrap(),
            bytes
        );
    }

    #[test]
    fn desktop_roundtrip_includes_managed_media_from_history() {
        let source_dir = tempfile::tempdir().unwrap();
        let source = startup::state_from_base(source_dir.path());
        startup::run_startup(&source).unwrap();
        let bytes = b"\x89PNG\r\n\x1a\nrevision";
        let image = media::media_image_save_buffer(bytes.to_vec(), &source).unwrap();
        let video =
            media::media_video_save_buffer("mp4".into(), b"video".to_vec(), &source).unwrap();
        let original = prompt::prompt_create(
            PromptCreate {
                title: "星空".into(),
                user_prompt: "night".into(),
                images: Some(vec![image.clone()]),
                ..Default::default()
            },
            &source,
        )
        .unwrap();
        prompt::prompt_update(
            original.id,
            PromptUpdate {
                images: Some(vec![]),
                videos: Some(vec![video.clone()]),
                ..Default::default()
            },
            &source,
        )
        .unwrap();

        let exported = prompt_bundle_export(None, &source).unwrap();
        assert_eq!(exported.media_files, 2);
        let target_dir = tempfile::tempdir().unwrap();
        let target = startup::state_from_base(target_dir.path());
        startup::run_startup(&target).unwrap();
        prompt_bundle_import(exported.file_path, ImportConflictPolicy::Skip, &target).unwrap();
        assert_eq!(media::media_image_read(image, &target).unwrap(), bytes);
        assert_eq!(media::media_video_read(video, &target).unwrap(), b"video");
    }
}
