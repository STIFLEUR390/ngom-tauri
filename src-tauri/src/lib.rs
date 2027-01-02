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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ModelsPackStatus {
    models_dir: String,
    kokoro_ready: bool,
    supertonic_ready: bool,
    tinyasr_ready: bool,
    separation_ready: bool,
    hf_ready: bool,
    torch_ready: bool,
    ready: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServiceCheckItem {
    id: String,
    label: String,
    ok: bool,
    detail: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemediationAction {
    id: String,
    label: String,
    description: String,
    command: String,
    cwd: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ServicesAndModelsDiagnostic {
    services: Vec<ServiceCheckItem>,
    models: ModelsPackStatus,
    remediations: Vec<RemediationAction>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShellCommandResult {
    exit_code: i32,
    stdout: String,
    stderr: String,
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

fn compute_models_status(data_dir: &Path) -> ModelsPackStatus {
    let models_dir = data_dir.join("models");
    let kokoro_model = models_dir.join("kokoro").join("kokoro-v1.0.onnx");
    let kokoro_voices = models_dir.join("kokoro").join("voices-v1.0.bin");
    let kokoro_ready = kokoro_model.is_file() && kokoro_voices.is_file();
    let supertonic_ready = models_dir.join("supertonic3").exists()
        || std::env::var_os("SUPERTONIC_CACHE_DIR")
            .map(|p| PathBuf::from(p).exists())
            .unwrap_or(false);
    let tinyasr_ready = models_dir.join("tinyasr").join("silero_vad.onnx").is_file()
        || std::env::var_os("TINYASR_MODELS_DIR")
            .map(|p| PathBuf::from(p).join("silero_vad.onnx").is_file())
            .unwrap_or(false);
    let separation_ready = models_dir
        .join("audio-separator")
        .join("Kim_Vocal_2.onnx")
        .is_file()
        || std::env::var_os("SEPARATION_MODELS_DIR")
            .map(|p| PathBuf::from(p).join("Kim_Vocal_2.onnx").is_file())
            .unwrap_or(false);
    let hf_ready = models_dir.join("huggingface").exists();
    let torch_ready = models_dir.join("torch").exists();
    ModelsPackStatus {
        models_dir: models_dir.to_string_lossy().to_string(),
        kokoro_ready,
        supertonic_ready,
        tinyasr_ready,
        separation_ready,
        hf_ready,
        torch_ready,
        ready: kokoro_ready || supertonic_ready || tinyasr_ready || separation_ready || hf_ready,
    }
}

fn apply_models_env_vars(models_dir: &Path) {
    let hf_home = models_dir.join("huggingface");
    let hf_hub_cache = hf_home.join("hub");
    let torch_home = models_dir.join("torch");
    let xdg_cache = models_dir.join("cache");
    let kokoro_model = models_dir.join("kokoro").join("kokoro-v1.0.onnx");
    let kokoro_voices = models_dir.join("kokoro").join("voices-v1.0.bin");
    let tinyasr_dir = models_dir.join("tinyasr");
    let supertonic_dir = models_dir.join("supertonic3");
    let separation_dir = models_dir.join("audio-separator");
    unsafe {
        if hf_home.exists() {
            std::env::set_var("HF_HOME", &hf_home);
        }
        if hf_hub_cache.exists() {
            std::env::set_var("HF_HUB_CACHE", &hf_hub_cache);
        }
        if torch_home.exists() {
            std::env::set_var("TORCH_HOME", &torch_home);
        }
        if xdg_cache.exists() {
            std::env::set_var("XDG_CACHE_HOME", &xdg_cache);
        }
        if kokoro_model.is_file() {
            std::env::set_var("KOKORO_MODEL_PATH", &kokoro_model);
        }
        if kokoro_voices.is_file() {
            std::env::set_var("KOKORO_VOICES_PATH", &kokoro_voices);
        }
        if tinyasr_dir.exists() {
            std::env::set_var("TINYASR_MODELS_DIR", &tinyasr_dir);
        }
        if supertonic_dir.exists() {
            std::env::set_var("SUPERTONIC_CACHE_DIR", &supertonic_dir);
        }
        if separation_dir.exists() {
            std::env::set_var("SEPARATION_MODELS_DIR", &separation_dir);
        }
    }
}

fn validate_tar_archive(archive_path: &Path) -> Result<(), String> {
    let output = Command::new("tar")
        .args(["-tzf"])
        .arg(archive_path)
        .output()
        .map_err(|e| format!("Erreur inspection archive tar: {e}"))?;
    if !output.status.success() {
        return Err("Impossible de lire le contenu de l'archive tar.gz".to_string());
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    for entry in listing.lines() {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('/') || trimmed.starts_with('\\') {
            return Err(format!("Chemin absolu interdit dans l'archive: {trimmed}"));
        }
        if Path::new(trimmed)
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(format!("Traversée de répertoire interdite dans l'archive: {trimmed}"));
        }
    }
    Ok(())
}

fn extract_models_archive(archive_path: &Path, data_dir: &Path) -> Result<(), String> {
    let models_dir = data_dir.join("models");
    std::fs::create_dir_all(&models_dir).map_err(|e| e.to_string())?;
    let name_lower = archive_path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if name_lower.ends_with(".zip") {
        let file = std::fs::File::open(archive_path).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        for idx in 0..archive.len() {
            let mut entry = archive.by_index(idx).map_err(|e| e.to_string())?;
            let Some(enclosed) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                continue;
            };
            // Normalize: if zip already has leading "models/", extract into data_dir; else into data_dir/models
            let rel = enclosed
                .strip_prefix("models")
                .unwrap_or(&enclosed)
                .to_path_buf();
            if rel.as_os_str().is_empty() {
                continue;
            }
            let out_path = models_dir.join(&rel);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = out_path.parent() {
                    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut out_file = std::fs::File::create(&out_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
            }
        }
    } else {
        validate_tar_archive(archive_path)?;
        let status = Command::new("tar")
            .args(["-xzf"])
            .arg(archive_path)
            .arg("-C")
            .arg(data_dir)
            .status()
            .map_err(|e| format!("Erreur lancement tar: {e}"))?;
        if !status.success() {
            return Err("L'extraction tar.gz du pack de modèles a échoué".to_string());
        }
        // If archive didn't contain a top-level "models/" folder, check common subdirs
        for sub in [
            "kokoro",
            "huggingface",
            "torch",
            "cache",
            "tinyasr",
            "supertonic3",
            "audio-separator",
        ] {
            let direct = data_dir.join(sub);
            let target = models_dir.join(sub);
            if direct.exists() && !target.exists() {
                let _ = std::fs::rename(&direct, &target);
            }
        }
    }

    apply_models_env_vars(&models_dir);
    Ok(())
}

#[tauri::command]
fn get_models_status(app: AppHandle) -> ModelsPackStatus {
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    compute_models_status(&data_dir)
}

async fn check_http_health(url: &str) -> (bool, String) {
    let client = match reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(2))
        .build()
    {
        Ok(c) => c,
        Err(e) => return (false, format!("Client HTTP: {e}")),
    };
    match client.get(format!("{}/health", url.trim_end_matches('/'))).send().await {
        Ok(resp) if resp.status().is_success() => (true, format!("En ligne ({})", resp.status())),
        Ok(resp) => (false, format!("Erreur HTTP {}", resp.status())),
        Err(e) => (false, format!("Hors ligne ({e})")),
    }
}

fn check_binary_in_path_or_res(app: &AppHandle, name: &str, env_override: Option<&str>) -> (bool, String) {
    if let Some(env_key) = env_override {
        if let Some(val) = std::env::var_os(env_key) {
            let p = PathBuf::from(&val);
            if p.is_file() {
                return (true, p.to_string_lossy().to_string());
            }
        }
    }
    let exe_suffix = std::env::consts::EXE_SUFFIX;
    if let Ok(res_dir) = app.path().resource_dir() {
        let candidate = res_dir.join("bin").join(format!("{name}{exe_suffix}"));
        if candidate.is_file() {
            return (true, candidate.to_string_lossy().to_string());
        }
    }
    let check_cmd = if cfg!(windows) { "where" } else { "which" };
    if let Ok(out) = Command::new(check_cmd).arg(name).output() {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().to_string();
            if !path.is_empty() {
                return (true, path);
            }
        }
    }
    (false, format!("{name} introuvable dans PATH ou resources/bin"))
}

#[tauri::command]
async fn check_services_and_models(
    app: AppHandle,
    state: tauri::State<'_, DesktopState>,
) -> Result<ServicesAndModelsDiagnostic, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    let models = compute_models_status(&data_dir);

    let (api_ok, api_detail) = check_http_health(&state.api_url).await;
    let (worker_ok, worker_detail) = check_http_health(&state.worker_url).await;
    let (ffmpeg_ok, ffmpeg_detail) =
        check_binary_in_path_or_res(&app, "ffmpeg", Some("STORY_CREATOR_FFMPEG_PATH"));
    let (ffprobe_ok, ffprobe_detail) =
        check_binary_in_path_or_res(&app, "ffprobe", Some("STORY_CREATOR_FFPROBE_PATH"));
    let (deno_ok, deno_detail) = check_binary_in_path_or_res(&app, "deno", None);

    let services = vec![
        ServiceCheckItem {
            id: "ngom-api".into(),
            label: format!("API Rust ({})", state.api_url),
            ok: api_ok,
            detail: api_detail,
        },
        ServiceCheckItem {
            id: "worker".into(),
            label: format!("Worker IA Python ({})", state.worker_url),
            ok: worker_ok,
            detail: worker_detail,
        },
        ServiceCheckItem {
            id: "ffmpeg".into(),
            label: "FFmpeg".into(),
            ok: ffmpeg_ok,
            detail: ffmpeg_detail,
        },
        ServiceCheckItem {
            id: "ffprobe".into(),
            label: "FFprobe".into(),
            ok: ffprobe_ok,
            detail: ffprobe_detail,
        },
        ServiceCheckItem {
            id: "deno".into(),
            label: "Deno (YouTube JS)".into(),
            ok: deno_ok,
            detail: deno_detail,
        },
    ];

    let mut remediations = Vec::new();
    if !worker_ok {
        let cmd = if cfg!(windows) {
            "worker\\.venv\\Scripts\\python.exe -m uvicorn app.main:app --host 127.0.0.1 --port 8000"
        } else {
            "worker/.venv/bin/uvicorn app.main:app --host 127.0.0.1 --port 8000"
        };
        remediations.push(RemediationAction {
            id: "start-worker".into(),
            label: "Démarrer le Worker IA Python".into(),
            description: "Lance manuellement le serveur FastAPI du worker IA sur le port 8000.".into(),
            command: cmd.into(),
            cwd: None,
        });
        remediations.push(RemediationAction {
            id: "install-worker-deps".into(),
            label: "Installer / réparer les dépendances du Worker".into(),
            description: "Installe audio-separator, supertonic, neutts et kokoro-onnx dans worker/.venv.".into(),
            command: "worker/.venv/bin/pip install -r worker/requirements.txt && worker/.venv/bin/pip install git+https://github.com/neuphonic/neutts.git".into(),
            cwd: None,
        });
    }
    if !ffmpeg_ok || !ffprobe_ok {
        remediations.push(RemediationAction {
            id: "fetch-ffmpeg".into(),
            label: "Télécharger FFmpeg / FFprobe".into(),
            description: "Télécharge les binaires FFmpeg et FFprobe dans src-tauri/binaries.".into(),
            command: "node scripts/fetch-ffmpeg.mjs".into(),
            cwd: None,
        });
    }
    if !models.ready || !models.supertonic_ready || !models.separation_ready || !models.tinyasr_ready {
        remediations.push(RemediationAction {
            id: "preload-models".into(),
            label: "Précharger les modèles IA locaux".into(),
            description: "Télécharge Supertonic 3, Kokoro ONNX, NeuTTS Mini et Kim_Vocal_2.onnx dans le cache local.".into(),
            command: "worker/.venv/bin/python worker/scripts/preload_models.py".into(),
            cwd: None,
        });
    }

    Ok(ServicesAndModelsDiagnostic {
        services,
        models,
        remediations,
    })
}

#[tauri::command]
async fn restart_local_worker(
    app: AppHandle,
    state: tauri::State<'_, DesktopState>,
) -> Result<bool, String> {
    if let Ok(mut guard) = state.worker_child.lock() {
        if let Some(mut child) = guard.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    let media_dir = state.media_dir.clone();
    if let Some(child) = spawn_local_worker(&app, &data_dir, &media_dir) {
        if let Ok(mut guard) = state.worker_child.lock() {
            *guard = Some(child);
        }
        if let Ok(mut spawned) = state.local_worker_spawned.lock() {
            *spawned = true;
        }
        return Ok(true);
    }
    Ok(false)
}

async fn run_direct_step(
    program: &str,
    args: &[&str],
    cwd: Option<&Path>,
) -> Result<(i32, String, String), String> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.args(args);
    if let Some(dir) = cwd {
        cmd.current_dir(dir);
    }
    let output = tokio::time::timeout(std::time::Duration::from_secs(600), cmd.output())
        .await
        .map_err(|_| format!("Délai d'exécution dépassé (600s) pour `{program}`"))?
        .map_err(|e| format!("Erreur exécution `{program}`: {e}"))?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    ))
}

#[tauri::command]
async fn run_validated_shell_command(
    _app: AppHandle,
    command: String,
    cwd: Option<String>,
) -> Result<ShellCommandResult, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Err("La commande ne peut pas être vide.".into());
    }
    let cwd_path = cwd
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);
    if let Some(ref dir) = cwd_path {
        if !dir.is_dir() {
            return Err("Répertoire de travail invalide.".into());
        }
    }
    let cwd_ref = cwd_path.as_deref();

    let steps: Vec<(&str, Vec<&str>)> = match trimmed {
        "worker\\.venv\\Scripts\\python.exe -m uvicorn app.main:app --host 127.0.0.1 --port 8000" => {
            vec![(
                "worker\\.venv\\Scripts\\python.exe",
                vec!["-m", "uvicorn", "app.main:app", "--host", "127.0.0.1", "--port", "8000"],
            )]
        }
        "worker/.venv/bin/uvicorn app.main:app --host 127.0.0.1 --port 8000" => {
            vec![(
                "worker/.venv/bin/uvicorn",
                vec!["app.main:app", "--host", "127.0.0.1", "--port", "8000"],
            )]
        }
        "worker/.venv/bin/pip install -r worker/requirements.txt && worker/.venv/bin/pip install git+https://github.com/neuphonic/neutts.git" => {
            vec![
                ("worker/.venv/bin/pip", vec!["install", "-r", "worker/requirements.txt"]),
                ("worker/.venv/bin/pip", vec!["install", "git+https://github.com/neuphonic/neutts.git"]),
            ]
        }
        "node scripts/fetch-ffmpeg.mjs" => {
            vec![("node", vec!["scripts/fetch-ffmpeg.mjs"])]
        }
        "worker/.venv/bin/python worker/scripts/preload_models.py" => {
            vec![("worker/.venv/bin/python", vec!["worker/scripts/preload_models.py"])]
        }
        _ => {
            return Err(
                "Commande refusée : seules les actions de remédiation validées sont autorisées."
                    .into(),
            );
        }
    };

    let mut all_stdout = String::new();
    let mut all_stderr = String::new();
    let mut last_code = 0;

    for (program, args) in steps {
        let (code, out, err) = run_direct_step(program, &args, cwd_ref).await?;
        if !out.is_empty() {
            all_stdout.push_str(&out);
        }
        if !err.is_empty() {
            all_stderr.push_str(&err);
        }
        last_code = code;
        if code != 0 {
            break;
        }
    }

    Ok(ShellCommandResult {
        exit_code: last_code,
        stdout: all_stdout,
        stderr: all_stderr,
    })
}

#[tauri::command]
async fn import_models_pack_from_file(
    app: AppHandle,
    archive_path: String,
) -> Result<ModelsPackStatus, String> {
    let src = PathBuf::from(archive_path.trim());
    if !src.is_file() {
        return Err("Fichier d'archive introuvable".to_string());
    }
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    let _ = app.emit(
        "models-status",
        serde_json::json!({ "status": "extracting", "archive": src.to_string_lossy() }),
    );
    let data_dir_clone = data_dir.clone();
    tokio::task::spawn_blocking(move || extract_models_archive(&src, &data_dir_clone))
        .await
        .map_err(|e| e.to_string())??;
    let _ = app.emit("models-status", serde_json::json!({ "status": "ready" }));
    Ok(compute_models_status(&data_dir))
}

#[tauri::command]
async fn download_models_pack_from_github(
    app: AppHandle,
    release_url: Option<String>,
) -> Result<ModelsPackStatus, String> {
    use futures_util::StreamExt;
    use std::io::Write;

    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;

    let client = reqwest::Client::builder()
        .user_agent("ngom-desktop")
        .timeout(std::time::Duration::from_secs(1800))
        .build()
        .map_err(|e| e.to_string())?;

    let download_url = match release_url.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(url) => url,
        None => {
            let mut found: Option<String> = None;
            for api_url in [
                "https://api.github.com/repos/STIFLEUR390/ngom-tauri/releases/latest",
                "https://api.github.com/repos/RoyalDigital16/ngom-tauri/releases/latest",
            ] {
                if let Ok(resp) = client.get(api_url).send().await {
                    if resp.status().is_success() {
                        if let Ok(json) = resp.json::<serde_json::Value>().await {
                            if let Some(assets) = json.get("assets").and_then(|v| v.as_array()) {
                                for asset in assets {
                                    let name = asset.get("name").and_then(|v| v.as_str()).unwrap_or("");
                                    if name.starts_with("ngom-models-")
                                        && (name.ends_with(".tar.gz") || name.ends_with(".zip"))
                                    {
                                        if let Some(u) = asset
                                            .get("browser_download_url")
                                            .and_then(|v| v.as_str())
                                        {
                                            found = Some(u.to_string());
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            found.ok_or_else(|| {
                "Aucun pack ngom-models-*.tar.gz / .zip trouvé sur les releases GitHub. Utilisez l'import local ou saisissez l'URL directe.".to_string()
            })?
        }
    };

    let ext = if download_url.to_lowercase().ends_with(".zip") {
        "zip"
    } else {
        "tar.gz"
    };
    let archive_dest = data_dir.join(format!("ngom-models-download.{ext}"));
    let _ = app.emit(
        "models-status",
        serde_json::json!({ "status": "downloading", "url": download_url }),
    );

    let resp = client
        .get(&download_url)
        .send()
        .await
        .map_err(|e| format!("Échec téléchargement GitHub: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} lors du téléchargement du pack", resp.status()));
    }
    let mut out = std::fs::File::create(&archive_dest).map_err(|e| e.to_string())?;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| e.to_string())?;
        out.write_all(&bytes).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())?;

    let _ = app.emit(
        "models-status",
        serde_json::json!({ "status": "extracting", "archive": archive_dest.to_string_lossy() }),
    );
    let data_dir_clone = data_dir.clone();
    let archive_clone = archive_dest.clone();
    tokio::task::spawn_blocking(move || extract_models_archive(&archive_clone, &data_dir_clone))
        .await
        .map_err(|e| e.to_string())??;
    let _ = std::fs::remove_file(&archive_dest);
    let _ = app.emit("models-status", serde_json::json!({ "status": "ready" }));
    Ok(compute_models_status(&data_dir))
}

#[tauri::command]
fn export_file_to_destination(
    app: AppHandle,
    source_path: String,
    destination_path: String,
) -> Result<String, String> {
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from("./ngom_data"));
    let src = std::fs::canonicalize(source_path.trim())
        .map_err(|_| "Fichier source introuvable".to_string())?;
    let base = std::fs::canonicalize(&data_dir).unwrap_or(data_dir);
    if !src.starts_with(&base) {
        return Err("Chemin source hors du dossier applicatif".to_string());
    }
    let dst = PathBuf::from(destination_path.trim());
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::copy(&src, &dst).map_err(|e| format!("Copie impossible: {e}"))?;
    Ok(dst.to_string_lossy().to_string())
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
        let status = match validate_tar_archive(&archive) {
            Ok(()) => Command::new("tar")
                .args(["-xzf"])
                .arg(&archive)
                .arg("-C")
                .arg(data_dir)
                .status(),
            Err(e) => {
                error!("Unsafe models archive {:?}: {}", archive, e);
                Err(std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            }
        };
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
        .env("STORY_DATA_DIR", data_dir)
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

fn configure_worker_stdio(cmd: &mut Command, data_dir: &Path) {
    use std::process::Stdio;
    let _ = std::fs::create_dir_all(data_dir);
    let log_path = data_dir.join("worker.log");
    match std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
    {
        Ok(stdout_file) => match stdout_file.try_clone() {
            Ok(stderr_file) => {
                cmd.stdout(Stdio::from(stdout_file))
                    .stderr(Stdio::from(stderr_file));
            }
            Err(_) => {
                cmd.stdout(Stdio::from(stdout_file)).stderr(Stdio::null());
            }
        },
        Err(_) => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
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
        configure_worker_stdio(&mut cmd, data_dir);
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
    configure_worker_stdio(&mut cmd, data_dir);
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

const DEFAULT_SENTRY_DSN: &str =
    "https://997458c072cf44dd812335e6545a4cca@rustrak-api.applix.fr/14";

fn resolve_sentry_dsn() -> String {
    std::env::var("SENTRY_DSN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| DEFAULT_SENTRY_DSN.to_string())
}

pub fn run() {
    let sentry_dsn = resolve_sentry_dsn();
    let sentry_env = std::env::var("SENTRY_ENVIRONMENT")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "desktop".to_string());

    let mut sentry_opts = sentry::ClientOptions::new().traces_sample_rate(0.2);
    sentry_opts.release = sentry::release_name!();
    sentry_opts.environment = Some(sentry_env.clone().into());
    let _sentry_guard = sentry::init((Some(sentry_dsn.clone()), sentry_opts));

    use tracing_subscriber::filter::LevelFilter;
    use tracing_subscriber::prelude::*;
    let env_filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info".into());
    let _ = tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer())
        .with(sentry::integrations::tracing::SpanLayer::new().with_filter(LevelFilter::INFO))
        .with(sentry::integrations::tracing::LogLayer::new().with_filter(LevelFilter::INFO))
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
    #[cfg(debug_assertions)]
    {
        builder = builder.plugin(
            tauri_plugin_mcp_bridge::Builder::new()
                .bind_address("127.0.0.1")
                .build(),
        );
    }

    let app = builder
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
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
                sentry_dsn: Some(resolve_sentry_dsn()),
                sentry_environment: sentry_env.clone(),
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
            get_models_status,
            check_services_and_models,
            restart_local_worker,
            run_validated_shell_command,
            import_models_pack_from_file,
            download_models_pack_from_github,
            export_file_to_destination,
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
            story_core::commands::render::episode_social_pack,
            story_core::commands::render::project_rendered_parts,
            story_core::commands::render::project_export_renders_zip,
            story_core::commands::render::write_social_text_file,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app_handle = window.app_handle();
                if story_core::has_running_jobs(app_handle) {
                    use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
                    let confirm = app_handle
                        .dialog()
                        .message("Un rendu ou job est actuellement en cours. Voulez-vous vraiment quitter Ngom Studio ?")
                        .title("Rendu en cours")
                        .kind(MessageDialogKind::Warning)
                        .buttons(MessageDialogButtons::OkCancel)
                        .blocking_show();
                    if !confirm {
                        api.prevent_close();
                    }
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building Ngom Desktop Tauri application");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<DesktopState>() {
                state.shutting_down.store(true, Ordering::SeqCst);
                if let Ok(mut guard) = state.worker_child.lock() {
                    if let Some(mut child) = guard.take() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                }
            }
        }
    });
}
