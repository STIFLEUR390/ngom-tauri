mod ai_http;
mod bible;
mod binaries;
pub mod commands;
mod db;
mod error;
mod images;
mod jobs;
mod kokoro_onnx;
mod library;
mod local_tts;
mod models;
mod platform;
mod presets;
mod production;
mod prompts;
mod pronunciation;
mod providers;
mod qa;
mod render;
mod review;
mod script;
mod secrets;
pub mod security;
mod seed;
mod social;
mod soundtrack;
mod state;
mod storage;
mod storyboard;
mod subtitles;
mod tts;
mod voice;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Manager};

use crate::jobs::{EventEmitter, JobManager};
use crate::state::AppState;
use crate::storage::StoragePaths;

pub fn setup_story_creator(
    app: &tauri::App,
    data_dir: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let paths = StoragePaths::new(data_dir);
    let connection = db::open_database(&paths.db_path)?;
    let db = Arc::new(Mutex::new(connection));

    let handle = app.handle().clone();
    let emitter: EventEmitter = Arc::new(move |event, payload| {
        if let Err(error) = handle.emit(event, payload) {
            log::error!("failed to emit {event}: {error}");
        }
    });
    let jobs = Arc::new(JobManager::new(Arc::clone(&db), emitter));
    let render_paths = paths.clone();
    jobs.register_handler("render", move |context| {
        render::run_render_job(&context, &render_paths)
    })?;
    if let Err(error) = jobs.recover() {
        log::error!("failed to recover jobs: {error}");
    }

    let http = ai_http::ai_http_client()?;
    app.manage(AppState {
        db,
        paths,
        jobs,
        http,
        downloads: Arc::new(Mutex::new(std::collections::HashMap::new())),
    });
    Ok(())
}

pub fn has_running_jobs(app: &tauri::AppHandle) -> bool {
    let Some(state) = app.try_state::<AppState>() else {
        return false;
    };
    let Ok(conn) = state.db.lock() else {
        return false;
    };
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE status IN ('running', 'queued'))",
        [],
        |row| row.get::<_, i64>(0),
    )
    .map(|v| v != 0)
    .unwrap_or(false)
}
