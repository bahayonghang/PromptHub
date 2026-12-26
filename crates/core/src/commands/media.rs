use std::path::PathBuf;

use crate::error::AppError;
use crate::services::media as service;
use crate::state::AppState;

use super::{ensure_ready, read_operation, write_operation, CommandRuntimeState};

fn images(state: &AppState) -> PathBuf {
    service::images_dir(&state.paths.media)
}

fn videos(state: &AppState) -> PathBuf {
    service::videos_dir(&state.paths.media)
}

pub fn media_select_paths(
    paths: Vec<String>,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<(), AppError> {
    ensure_ready(state).and_then(|_| {
        let mut selected = runtime
            .selected_media_paths
            .lock()
            .map_err(|_| crate::error::AppError::internal("selected media lock is poisoned"))?;
        selected.clear();
        for path in paths {
            let path = PathBuf::from(path);
            selected.insert(path.canonicalize().unwrap_or(path));
        }
        Ok(())
    })
}

pub fn media_image_save(
    paths: Vec<String>,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<Vec<String>, AppError> {
    write_operation(state).and_then(|_lease| {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let selected = runtime.selected_media_paths.lock().map_err(|_lease| {
            crate::error::AppError::internal("selected media lock is poisoned")
        })?;
        service::save_images(&images(state), &selected, &paths)
    })
}

pub fn media_image_save_buffer(bytes: Vec<u8>, state: &AppState) -> Result<String, AppError> {
    write_operation(state).and_then(|_lease| service::save_image_buffer(&images(state), &bytes))
}

pub fn media_image_save_base64(data: String, state: &AppState) -> Result<String, AppError> {
    write_operation(state).and_then(|_lease| service::save_image_base64(&images(state), &data))
}

pub async fn media_image_download(url: String, state: &AppState) -> Result<String, AppError> {
    let _lease = write_operation(state)?;
    service::download_image(&images(state), &url).await
}

pub fn media_image_list(state: &AppState) -> Result<Vec<String>, AppError> {
    read_operation(state)
        .and_then(|_lease| service::list(&images(state), service::IMAGE_EXTENSIONS))
}

pub fn media_image_read(name: String, state: &AppState) -> Result<Vec<u8>, AppError> {
    read_operation(state).and_then(|_lease| service::read(&images(state), &name))
}

pub fn media_image_exists(name: String, state: &AppState) -> Result<bool, AppError> {
    read_operation(state).map(|_lease| service::exists(&images(state), &name))
}

pub fn media_image_get_size(name: String, state: &AppState) -> Result<u64, AppError> {
    read_operation(state).and_then(|_lease| service::get_size(&images(state), &name))
}

pub fn media_image_delete(name: String, state: &AppState) -> Result<(), AppError> {
    write_operation(state).and_then(|_lease| service::delete(&images(state), &name))
}

pub fn media_image_clear(state: &AppState) -> Result<(), AppError> {
    write_operation(state).and_then(|_lease| service::clear(&images(state)))
}

pub fn media_video_save(
    paths: Vec<String>,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<Vec<String>, AppError> {
    write_operation(state).and_then(|_lease| {
        let paths: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
        let selected = runtime.selected_media_paths.lock().map_err(|_lease| {
            crate::error::AppError::internal("selected media lock is poisoned")
        })?;
        service::save_videos(&videos(state), &selected, &paths)
    })
}

pub fn media_video_save_buffer(
    ext: String,
    bytes: Vec<u8>,
    state: &AppState,
) -> Result<String, AppError> {
    write_operation(state)
        .and_then(|_lease| service::save_video_buffer(&videos(state), &ext, &bytes))
}

pub fn media_video_save_base64(
    ext: String,
    data: String,
    state: &AppState,
) -> Result<String, AppError> {
    write_operation(state)
        .and_then(|_lease| service::save_video_base64(&videos(state), &ext, &data))
}

pub fn media_video_list(state: &AppState) -> Result<Vec<String>, AppError> {
    read_operation(state)
        .and_then(|_lease| service::list(&videos(state), service::VIDEO_EXTENSIONS))
}

pub fn media_video_read(name: String, state: &AppState) -> Result<Vec<u8>, AppError> {
    read_operation(state).and_then(|_lease| service::read(&videos(state), &name))
}

pub fn media_video_exists(name: String, state: &AppState) -> Result<bool, AppError> {
    read_operation(state).map(|_lease| service::exists(&videos(state), &name))
}

pub fn media_video_get_size(name: String, state: &AppState) -> Result<u64, AppError> {
    read_operation(state).and_then(|_lease| service::get_size(&videos(state), &name))
}

pub fn media_video_delete(name: String, state: &AppState) -> Result<(), AppError> {
    write_operation(state).and_then(|_lease| service::delete(&videos(state), &name))
}

pub fn media_video_clear(state: &AppState) -> Result<(), AppError> {
    write_operation(state).and_then(|_lease| service::clear(&videos(state)))
}
