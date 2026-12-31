use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use ngom_api::config::AppConfig;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tracing::{error, info, warn};

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

struct DesktopState {
    api_url: String,
    worker_url: String,
    media_dir: PathBuf,
    sqlite_path: PathBuf,
    worker_child: Mutex<Option<Child>>,
    local_worker_spawned: Mutex<bool>,
    models_extracting: Mutex<bool>,
    shutting_down: AtomicBool,
}

#[derive(Serialize)]
struct DesktopInfo {
    api_url: String,
    worker_url: String,
    media_dir: String,
    sqlite_path: String,
    local_worker_spawned: bool,
    models_extracting: bool,
}

#[tauri::command]
fn get_desktop_info(state: tauri::State<DesktopState>) -> DesktopInfo {
    let local_worker_spawned = state.local_worker_spawned.lock().map(|g| *g).unwrap_or(false);
    let models_extracting = state.models_extracting.lock().map(|g| *g).unwrap_or(false);
    DesktopInfo {
        api_url: state.api_url.clone(),
        worker_url: state.worker_url.clone(),
        media_dir: state.media_dir.to_string_lossy().to_string(),
        sqlite_path: state.sqlite_path.to_string_lossy().to_string(),
        local_worker_spawned,
        models_extracting,
    }
}

fn find_bundled_worker_bin(app: &AppHandle) -> Option<PathBuf> {
    let res_dir = app.path().resource_dir().ok()?;
    let bin_name = if cfg!(target_os = "windows") {
        "ngom-worker.exe"
    } else {
        "ngom-worker"
    };
    let candidate = res_dir.join("ngom-worker").join(bin_name);
    if candidate.exists() {
        Some(candidate)
    } else {
        None
    }
}

fn find_worker_dir(app: &AppHandle) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("worker"));
        if let Some(parent) = cwd.parent() {
            candidates.push(parent.join("worker"));
        }
    }
    if let Ok(res_dir) = app.path().resource_dir() {
        candidates.push(res_dir.join("worker"));
        candidates.push(res_dir);
    }
    candidates
        .into_iter()
        .find(|p| p.join("app").join("main.py").exists())
}

fn find_python_executable(worker_dir: &Path) -> Option<PathBuf> {
    let venv_candidates = [
        worker_dir.join(".venv").join("bin").join("python3"),
        worker_dir.join(".venv").join("bin").join("python"),
        worker_dir.join(".venv").join("Scripts").join("python.exe"),
    ];
    for candidate in venv_candidates {
        if candidate.exists() {
            return Some(candidate);
        }
    }
    for bin in ["python3.12", "python3", "python"] {
        if Command::new(bin)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(PathBuf::from(bin));
        }
    }
    None
}

fn find_models_archive(app: &AppHandle) -> Option<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(res_dir) = app.path().resource_dir() {
        dirs.push(res_dir);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(p) = exe.parent() {
            dirs.push(p.to_path_buf());
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        dirs.push(PathBuf::from(home).join("Downloads"));
    }
    for dir in dirs {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("ngom-models-") && name.ends_with(".tar.gz") {
                    return Some(entry.path());
                }
            }
        }
    }
    None
}

fn ensure_models_dir(app: &AppHandle, data_dir: &Path) -> Option<PathBuf> {
    if let Ok(res_dir) = app.path().resource_dir() {
        let p = res_dir.join("models");
        if p.exists() {
            return Some(p);
        }
    }
    let data_models = data_dir.join("models");
    if data_models.exists() {
        return Some(data_models);
    }
    if let Some(archive) = find_models_archive(app) {
        if let Some(state) = app.try_state::<DesktopState>() {
            if let Ok(mut flag) = state.models_extracting.lock() {
                *flag = true;
            }
        }
        let _ = app.emit(
            "models-status",
            serde_json::json!({ "status": "extracting", "archive": archive.to_string_lossy() }),
        );
        info!("Extracting offline AI models archive {:?} into {:?}", archive, data_dir);
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(&archive)
            .arg("-C")
            .arg(data_dir)
            .status();
        if let Some(state) = app.try_state::<DesktopState>() {
            if let Ok(mut flag) = state.models_extracting.lock() {
                *flag = false;
            }
        }
        if status.is_ok_and(|s| s.success()) && data_models.exists() {
            let _ = app.emit("models-status", serde_json::json!({ "status": "ready" }));
            return Some(data_models);
        }
        let _ = app.emit("models-status", serde_json::json!({ "status": "error" }));
    }
    None
}

fn configure_worker_env(cmd: &mut Command, app: &AppHandle, data_dir: &Path, media_dir: &Path) {
    cmd.env("MEDIA_DIR", media_dir)
        .env("WORKER_HOST", "127.0.0.1")
        .env("WORKER_PORT", "8000");

    if let Some(models_dir) = ensure_models_dir(app, data_dir) {
        let hf_home = models_dir.join("huggingface");
        let hf_hub_cache = hf_home.join("hub");
        let torch_home = models_dir.join("torch");
        let xdg_cache = models_dir.join("cache");
        let kokoro_model = models_dir.join("kokoro").join("kokoro-v1.0.onnx");
        let kokoro_voices = models_dir.join("kokoro").join("voices-v1.0.bin");

        if hf_home.exists() {
            cmd.env("HF_HOME", &hf_home);
        }
        if hf_hub_cache.exists() {
            cmd.env("HF_HUB_CACHE", &hf_hub_cache);
        }
        if torch_home.exists() {
            cmd.env("TORCH_HOME", &torch_home);
        }
        if xdg_cache.exists() {
            cmd.env("XDG_CACHE_HOME", &xdg_cache);
        }
        if kokoro_model.exists() {
            cmd.env("KOKORO_MODEL_PATH", &kokoro_model);
        }
        if kokoro_voices.exists() {
            cmd.env("KOKORO_VOICES_PATH", &kokoro_voices);
        }
    }

    if let Ok(res_dir) = app.path().resource_dir() {
        let bin_dir = res_dir.join("bin");
        if bin_dir.exists() {
            let current_path = std::env::var_os("PATH").unwrap_or_default();
            let mut paths = vec![bin_dir];
            paths.extend(std::env::split_paths(&current_path));
            if let Ok(joined) = std::env::join_paths(paths) {
                cmd.env("PATH", joined);
            }
        }
    }

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

fn spawn_local_worker(app: &AppHandle, data_dir: &Path, media_dir: &Path) -> Option<Child> {
    if let Some(bundled_bin) = find_bundled_worker_bin(app) {
        info!("Starting bundled Ngom AI worker: {:?}", bundled_bin);
        let mut cmd = Command::new(&bundled_bin);
        if let Some(parent) = bundled_bin.parent() {
            cmd.current_dir(parent);
        }
        configure_worker_env(&mut cmd, app, data_dir, media_dir);
        if app
            .try_state::<DesktopState>()
            .is_some_and(|s| s.shutting_down.load(Ordering::SeqCst))
        {
            return None;
        }
        return match cmd.spawn() {
            Ok(child) => Some(child),
            Err(err) => {
                warn!("Failed to spawn bundled worker: {}", err);
                None
            }
        };
    }

    let worker_dir = find_worker_dir(app)?;
    let python = find_python_executable(&worker_dir)?;
    info!(
        "Starting local dev Ngom Python worker from {:?} using {:?}",
        worker_dir, python
    );
    let mut cmd = Command::new(&python);
    cmd.args([
        "-m",
        "uvicorn",
        "app.main:app",
        "--host",
        "127.0.0.1",
        "--port",
        "8000",
    ])
    .current_dir(&worker_dir);
    configure_worker_env(&mut cmd, app, data_dir, media_dir);
    if app
        .try_state::<DesktopState>()
        .is_some_and(|s| s.shutting_down.load(Ordering::SeqCst))
    {
        return None;
    }

    match cmd.spawn() {
        Ok(child) => Some(child),
        Err(err) => {
            warn!("Failed to spawn local Python worker: {}", err);
            None
        }
    }
}

pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .try_init();

    let mut builder = tauri::Builder::default();
    #[cfg(desktop)]
    {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }));
    }

    let app = builder
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
            let media_dir = data_dir.join("media");
            let sqlite_path = data_dir.join("ngom.db");
            let _ = std::fs::create_dir_all(&media_dir);

            // Share resources/bin ffmpeg/ffprobe with story-core if present
            if let Ok(res_dir) = app.path().resource_dir() {
                let bin_dir = res_dir.join("bin");
                let exe_suffix = std::env::consts::EXE_SUFFIX;
                let ffmpeg_res = bin_dir.join(format!("ffmpeg{exe_suffix}"));
                let ffprobe_res = bin_dir.join(format!("ffprobe{exe_suffix}"));
                if ffmpeg_res.is_file() && std::env::var_os("STORY_CREATOR_FFMPEG_PATH").is_none() {
                    unsafe {
                        std::env::set_var("STORY_CREATOR_FFMPEG_PATH", &ffmpeg_res);
                    }
                }
                if ffprobe_res.is_file() && std::env::var_os("STORY_CREATOR_FFPROBE_PATH").is_none() {
                    unsafe {
                        std::env::set_var("STORY_CREATOR_FFPROBE_PATH", &ffprobe_res);
                    }
                }
            }

            // Initialize Story Creator backend sharing the same app_data_dir
            if let Err(err) = story_core::setup_story_creator(app, data_dir.clone()) {
                error!("Failed to initialize Story Creator backend: {}", err);
                return Err(err);
            }

            let worker_url = std::env::var("NGOM_WORKER_URL")
                .or_else(|_| std::env::var("WORKER_URL"))
                .unwrap_or_else(|_| "http://127.0.0.1:8000".to_string());

            let auto_start = std::env::var("NGOM_AUTO_START_WORKER")
                .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
                .unwrap_or(true);

            let is_local_worker = worker_url.contains("127.0.0.1") || worker_url.contains("localhost");

            let api_port: u16 = std::env::var("PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8080);

            let config = AppConfig {
                port: api_port,
                media_dir: media_dir.clone(),
                sqlite_path: sqlite_path.clone(),
                worker_urls: vec![worker_url.trim_end_matches('/').to_string()],
                max_concurrent_jobs: 1,
                redis_url: std::env::var("REDIS_URL").ok().filter(|s| !s.trim().is_empty()),
                default_translation_provider: std::env::var("TRANSLATION_PROVIDER")
                    .unwrap_or_else(|_| "local".to_string()),
                allow_private_urls: true,
                sentry_dsn: std::env::var("SENTRY_DSN").ok().filter(|s| !s.trim().is_empty()),
                sentry_environment: "desktop".to_string(),
            };

            app.manage(DesktopState {
                api_url: format!("http://127.0.0.1:{}", api_port),
                worker_url,
                media_dir: media_dir.clone(),
                sqlite_path,
                worker_child: Mutex::new(None),
                local_worker_spawned: Mutex::new(false),
                models_extracting: Mutex::new(false),
                shutting_down: AtomicBool::new(false),
            });

            if auto_start && is_local_worker {
                let handle = app.handle().clone();
                let bg_data_dir = data_dir.clone();
                let bg_media_dir = media_dir.clone();
                std::thread::spawn(move || {
                    if let Some(child) = spawn_local_worker(&handle, &bg_data_dir, &bg_media_dir) {
                        if let Some(state) = handle.try_state::<DesktopState>() {
                            if state.shutting_down.load(Ordering::SeqCst) {
                                let mut c = child;
                                let _ = c.kill();
                                return;
                            }
                            if let Ok(mut guard) = state.worker_child.lock() {
                                *guard = Some(child);
                            }
                            if let Ok(mut spawned) = state.local_worker_spawned.lock() {
                                *spawned = true;
                            }
                        }
                    }
                });
            }

            tauri::async_runtime::spawn(async move {
                if let Err(err) = ngom_api::start_server(config, [127, 0, 0, 1]).await {
                    error!("Embedded Ngom API server exited with error: {}", err);
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_desktop_info,
            story_core::commands::projects::projects_list,
            story_core::commands::projects::projects_overview,
            story_core::commands::projects::project_get,
            story_core::commands::projects::project_create,
            story_core::commands::projects::project_update,
            story_core::commands::projects::project_delete,
            story_core::commands::projects::project_duplicate,
            story_core::commands::projects::project_export_zip,
            story_core::commands::projects::project_import_zip,
            story_core::commands::projects::project_cleanup_orphans,
            story_core::commands::projects::project_set_provider,
            story_core::commands::projects::project_set_archived,
            story_core::commands::security::open_external_url,
            story_core::commands::dialog::dialog_pick_file,
            story_core::commands::dialog::dialog_pick_text_file,
            story_core::commands::dialog::dialog_pick_lexicon_file,
            story_core::commands::dialog::dialog_save_file,
            story_core::commands::notifications::notification_permission,
            story_core::commands::notifications::notification_request_permission,
            story_core::commands::notifications::notification_send,
            story_core::commands::updater::update_check,
            story_core::commands::updater::update_install,
            story_core::commands::jobs::jobs_list,
            story_core::commands::jobs::job_get,
            story_core::commands::jobs::job_logs,
            story_core::commands::jobs::job_cancel,
            story_core::commands::jobs::job_retry,
            story_core::commands::settings::settings_get,
            story_core::commands::settings::settings_set,
            story_core::commands::settings::settings_delete,
            story_core::commands::settings::settings_binaries_diagnostic,
            story_core::commands::settings::settings_system_diagnostic,
            story_core::commands::settings::settings_preview_cache_file,
            story_core::commands::settings::settings_set_binary_path,
            story_core::commands::providers::providers_list,
            story_core::commands::providers::provider_get,
            story_core::commands::providers::provider_create,
            story_core::commands::providers::provider_update,
            story_core::commands::providers::provider_delete,
            story_core::commands::providers::provider_set_default,
            story_core::commands::providers::provider_set_api_key,
            story_core::commands::providers::provider_delete_api_key,
            story_core::commands::providers::provider_test_connection,
            story_core::commands::providers::provider_list_models,
            story_core::commands::providers::provider_generate_text,
            story_core::commands::styles::style_presets_list,
            story_core::commands::styles::style_preset_get,
            story_core::commands::styles::style_preset_create,
            story_core::commands::styles::style_preset_update,
            story_core::commands::styles::style_preset_delete,
            story_core::commands::styles::locations_list,
            story_core::commands::styles::location_create,
            story_core::commands::styles::location_update,
            story_core::commands::styles::location_delete,
            story_core::commands::styles::prompt_build_image,
            story_core::commands::media::voice_profiles_list,
            story_core::commands::media::voice_profile_create,
            story_core::commands::media::voice_profile_update,
            story_core::commands::media::voice_profile_delete,
            story_core::commands::media::tts_list_voices,
            story_core::commands::media::media_synthesize_speech,
            story_core::commands::media::media_generate_images,
            story_core::commands::bible::project_bible_get,
            story_core::commands::bible::project_bible_update,
            story_core::commands::bible::characters_list,
            story_core::commands::bible::character_create,
            story_core::commands::bible::character_update,
            story_core::commands::bible::character_delete,
            story_core::commands::script::script_get,
            story_core::commands::script::script_split_text,
            story_core::commands::script::episode_update,
            story_core::commands::script::episodes_reorder,
            story_core::commands::script::scene_create,
            story_core::commands::script::scene_update,
            story_core::commands::script::scene_delete,
            story_core::commands::script::scenes_reorder,
            story_core::commands::script::line_create,
            story_core::commands::script::line_update,
            story_core::commands::script::line_delete,
            story_core::commands::script::lines_reorder,
            story_core::commands::script::line_regenerate,
            story_core::commands::storyboard::storyboard_get,
            story_core::commands::storyboard::storyboard_generate,
            story_core::commands::storyboard::storyboard_update_shot,
            story_core::commands::storyboard::storyboard_regenerate_prompt,
            story_core::commands::storyboard::storyboard_regenerate_image,
            story_core::commands::library::media_list,
            story_core::commands::library::media_import_file,
            story_core::commands::library::media_delete,
            story_core::commands::library::media_set_favorite,
            story_core::commands::library::media_preview,
            story_core::commands::library::media_replace_shot_image,
            story_core::commands::library::media_replace_scene_image,
            story_core::commands::local_tts::local_tts_list_voices,
            story_core::commands::local_tts::local_tts_download_voice,
            story_core::commands::local_tts::local_tts_cancel_download,
            story_core::commands::local_tts::local_tts_delete_voice,
            story_core::commands::voice::voice_get_timings,
            story_core::commands::voice::voice_generate_episode,
            story_core::commands::voice::voice_regenerate_line,
            story_core::commands::pronunciation::pronunciation_rules_list,
            story_core::commands::pronunciation::pronunciation_rule_save,
            story_core::commands::pronunciation::pronunciation_rule_delete,
            story_core::commands::pronunciation::pronunciation_rules_seed,
            story_core::commands::pronunciation::pronunciation_preview,
            story_core::commands::pronunciation::pronunciation_synthesize_preview,
            story_core::commands::pronunciation::pronunciation_lexicon_export,
            story_core::commands::pronunciation::pronunciation_lexicon_export_file,
            story_core::commands::pronunciation::pronunciation_lexicon_import,
            story_core::commands::production::storyboard_generate_episode_images,
            story_core::commands::review::review_update_shot,
            story_core::commands::review::review_generate_contact_sheet,
            story_core::commands::soundtrack::soundtrack_get,
            story_core::commands::soundtrack::soundtrack_update,
            story_core::commands::soundtrack::soundtrack_import_music,
            story_core::commands::soundtrack::soundtrack_preview,
            story_core::commands::soundtrack::soundtrack_mix,
            story_core::commands::platform::platform_presets_list,
            story_core::commands::platform::platform_preset_get,
            story_core::commands::platform::animation_presets_list,
            story_core::commands::platform::project_animation_get,
            story_core::commands::platform::project_animation_update,
            story_core::commands::subtitles::subtitle_style_get,
            story_core::commands::subtitles::subtitle_style_update,
            story_core::commands::subtitles::subtitle_fonts_list,
            story_core::commands::subtitles::subtitles_generate,
            story_core::commands::render::render_start,
            story_core::commands::render::render_preview,
            story_core::commands::render::render_validate,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Ngom Desktop Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<DesktopState>() {
                state.shutting_down.store(true, Ordering::SeqCst);
                if let Ok(mut guard) = state.worker_child.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                    }
                }
            }
        }
    });
}
