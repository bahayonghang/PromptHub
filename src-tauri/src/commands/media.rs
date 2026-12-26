use prompthub_core::{
    commands::media as operations, commands::CommandRuntimeState, error::CommandResult,
    state::AppState,
};
use tauri::Manager;

#[tauri::command(rename = "media.select")]
pub fn media_select_paths(
    paths: Vec<String>,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<()> {
    operations::media_select_paths(paths, &state, &runtime).into()
}

#[tauri::command(rename = "image.save")]
pub fn media_image_save(
    paths: Vec<String>,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<Vec<String>> {
    operations::media_image_save(paths, &state, &runtime).into()
}

#[tauri::command(rename = "image.saveBuffer")]
pub fn media_image_save_buffer(
    bytes: Vec<u8>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    operations::media_image_save_buffer(bytes, &state).into()
}

#[tauri::command(rename = "image.saveBase64")]
pub fn media_image_save_base64(
    data: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    operations::media_image_save_base64(data, &state).into()
}

#[tauri::command(rename = "image.download")]
pub async fn media_image_download<R: tauri::Runtime>(
    url: String,
    app: tauri::AppHandle<R>,
) -> CommandResult<String> {
    operations::media_image_download(url, &app.state::<AppState>())
        .await
        .into()
}

#[tauri::command(rename = "image.list")]
pub fn media_image_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<String>> {
    operations::media_image_list(&state).into()
}

#[tauri::command(rename = "image.read")]
pub fn media_image_read(name: String, state: tauri::State<'_, AppState>) -> CommandResult<Vec<u8>> {
    operations::media_image_read(name, &state).into()
}

#[tauri::command(rename = "image.exists")]
pub fn media_image_exists(name: String, state: tauri::State<'_, AppState>) -> CommandResult<bool> {
    operations::media_image_exists(name, &state).into()
}

#[tauri::command(rename = "image.getSize")]
pub fn media_image_get_size(name: String, state: tauri::State<'_, AppState>) -> CommandResult<u64> {
    operations::media_image_get_size(name, &state).into()
}

#[tauri::command(rename = "image.delete")]
pub fn media_image_delete(name: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::media_image_delete(name, &state).into()
}

#[tauri::command(rename = "image.clear")]
pub fn media_image_clear(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::media_image_clear(&state).into()
}

#[tauri::command(rename = "video.save")]
pub fn media_video_save(
    paths: Vec<String>,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<Vec<String>> {
    operations::media_video_save(paths, &state, &runtime).into()
}

#[tauri::command(rename = "video.saveBuffer")]
pub fn media_video_save_buffer(
    ext: String,
    bytes: Vec<u8>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    operations::media_video_save_buffer(ext, bytes, &state).into()
}

#[tauri::command(rename = "video.saveBase64")]
pub fn media_video_save_base64(
    ext: String,
    data: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<String> {
    operations::media_video_save_base64(ext, data, &state).into()
}

#[tauri::command(rename = "video.list")]
pub fn media_video_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<String>> {
    operations::media_video_list(&state).into()
}

#[tauri::command(rename = "video.read")]
pub fn media_video_read(name: String, state: tauri::State<'_, AppState>) -> CommandResult<Vec<u8>> {
    operations::media_video_read(name, &state).into()
}

#[tauri::command(rename = "video.exists")]
pub fn media_video_exists(name: String, state: tauri::State<'_, AppState>) -> CommandResult<bool> {
    operations::media_video_exists(name, &state).into()
}

#[tauri::command(rename = "video.getSize")]
pub fn media_video_get_size(name: String, state: tauri::State<'_, AppState>) -> CommandResult<u64> {
    operations::media_video_get_size(name, &state).into()
}

#[tauri::command(rename = "video.delete")]
pub fn media_video_delete(name: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::media_video_delete(name, &state).into()
}

#[tauri::command(rename = "video.clear")]
pub fn media_video_clear(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::media_video_clear(&state).into()
}
