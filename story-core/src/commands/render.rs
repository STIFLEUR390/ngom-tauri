use tauri::State;

use crate::error::{ApiError, ApiResult};
use crate::models::{Job, RenderInput, RenderPreview, RenderQaReport};
use crate::render;
use crate::state::AppState;
use crate::{platform, qa, storage, subtitles};

fn lock_db(state: &AppState) -> ApiResult<std::sync::MutexGuard<'_, rusqlite::Connection>> {
    state
        .db
        .lock()
        .map_err(|_| ApiError::internal("Database lock poisoned"))
}

#[tauri::command]
pub fn render_start(input: RenderInput, state: State<'_, AppState>) -> ApiResult<Job> {
    let project_id = {
        let connection = lock_db(&state)?;
        render::episode_project_id(&connection, &input.episode_id)?
    };
    render::render_start(&state.jobs, project_id, input)
}

#[tauri::command]
pub fn render_preview(
    episode_id: String,
    platform_preset_id: String,
    state: State<'_, AppState>,
) -> ApiResult<RenderPreview> {
    let connection = lock_db(&state)?;
    render::render_preview(&connection, &state.paths, &episode_id, &platform_preset_id)
}

#[tauri::command]
pub fn render_validate(
    episode_id: String,
    platform_preset_id: String,
    state: State<'_, AppState>,
) -> ApiResult<RenderQaReport> {
    let connection = lock_db(&state)?;
    let (project_id, episode_number): (String, i64) = connection
        .query_row(
            "SELECT project_id, number FROM episodes WHERE id = ?1",
            rusqlite::params![episode_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(|_| ApiError::not_found("Épisode introuvable"))?;
    let platform = platform::get_platform(&connection, &platform_preset_id)?;
    let relative = format!("out/{episode_number:02}-{}.mp4", platform.slug);
    let video_path =
        crate::security::resolve_inside_project(&state.paths, &project_id, &relative, &["out"])?;
    if !video_path.is_file() {
        return Err(ApiError::not_found(format!(
            "Rendu introuvable: {relative}"
        )));
    }
    let subtitle = subtitles::generate_subtitles(
        &connection,
        &state.paths,
        &episode_id,
        Some(&platform_preset_id),
    )
    .ok();
    storage::get_project(&connection, &project_id)?;
    qa::validate_render(
        &connection,
        &state.paths,
        &episode_id,
        &platform_preset_id,
        &video_path,
        subtitle.as_ref(),
    )
}

#[tauri::command]
pub fn episode_social_pack(
    episode_id: String,
    state: State<'_, AppState>,
) -> ApiResult<Vec<crate::social::SocialPostPack>> {
    let connection = lock_db(&state)?;
    crate::social::build_episode_social_packs(&connection, &episode_id)
}

#[tauri::command]
pub fn project_rendered_parts(
    project_id: String,
    state: State<'_, AppState>,
) -> ApiResult<Vec<crate::social::RenderedPartInfo>> {
    let connection = lock_db(&state)?;
    crate::social::list_project_rendered_parts(&connection, &state.paths, &project_id)
}

#[tauri::command]
pub fn project_export_renders_zip(
    project_id: String,
    destination: String,
    custom_texts: Option<Vec<crate::social::CustomSocialOverride>>,
    state: State<'_, AppState>,
) -> ApiResult<String> {
    let connection = lock_db(&state)?;
    crate::social::export_project_renders_zip(
        &connection,
        &state.paths,
        &project_id,
        &destination,
        custom_texts,
    )
}

#[tauri::command]
pub fn write_social_text_file(destination: String, content: String) -> ApiResult<String> {
    let trimmed = destination.trim();
    if trimmed.is_empty() {
        return Err(crate::error::ApiError::validation(
            "Destination path cannot be empty",
        ));
    }
    let dest = std::path::PathBuf::from(trimmed);
    if dest
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(crate::error::ApiError::validation(
            "Path traversal ('..') is not allowed in destination",
        ));
    }
    let is_txt = dest
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("txt"));
    if !is_txt {
        return Err(crate::error::ApiError::validation(
            "Social text export destination must have a .txt extension",
        ));
    }
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(&dest, content.as_bytes())?;
    Ok(dest.to_string_lossy().to_string())
}
