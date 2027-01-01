use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::worker_client::AppState;

const TINYASR_BASE_URL: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/main/models";
const SUPPORTED_CANDIDATES: [&str; 7] = ["fr", "en", "es", "de", "ja", "zh", "hi"];

#[derive(Debug, Deserialize)]
pub struct AsrRequest {
    pub audio_path: String,
    #[serde(default = "default_auto")]
    pub source_lang: String,
}

fn default_auto() -> String {
    "auto".to_string()
}

#[derive(Debug, Serialize)]
pub struct AsrSegment {
    pub id: usize,
    pub start: f64,
    pub end: f64,
    pub speaker_id: String,
    pub original_text: String,
}

#[derive(Debug, Serialize)]
pub struct AsrResponse {
    pub language: String,
    pub model: String,
    pub segments: Vec<AsrSegment>,
}

fn models_dir(media_dir: &Path) -> PathBuf {
    if let Ok(custom) = std::env::var("TINYASR_MODELS_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    media_dir
        .parent()
        .unwrap_or(media_dir)
        .join("models")
        .join("tinyasr")
}

fn map_lang_to_model(lang: &str) -> Result<(&'static str, &'static str), String> {
    let norm = lang.trim().to_ascii_lowercase();
    let base = norm.split(['-', '_']).next().unwrap_or(norm.as_str());
    match base {
        "fr" => Ok(("fr-de", "fr")),
        "de" => Ok(("fr-de", "de")),
        "en" => Ok(("en-es-it-pt", "en")),
        "es" => Ok(("en-es-it-pt", "es")),
        "it" => Ok(("en-es-it-pt", "it")),
        "pt" => Ok(("en-es-it-pt", "pt")),
        "ja" => Ok(("ja", "ja")),
        "zh" => {
            if norm.contains("hant") || norm.contains("tw") || norm.contains("hk") {
                Ok(("zh", "zh-Hant"))
            } else {
                Ok(("zh", "zh-Hans"))
            }
        }
        "hi" => Ok(("hi-mr-ur", "hi")),
        "mr" => Ok(("hi-mr-ur", "mr")),
        "ur" => Ok(("hi-mr-ur", "ur")),
        _ => Err(format!(
            "Langue non supportée par tinyasr ({lang}). Langues configurées: fr, en, es, de, ja, zh, hi."
        )),
    }
}

async fn ensure_model_file(
    http: &reqwest::Client,
    dir: &Path,
    uncompressed_name: &str,
) -> Result<PathBuf, String> {
    tokio::fs::create_dir_all(dir)
        .await
        .map_err(|e| format!("Création dossier tinyasr impossible: {e}"))?;
    let target = dir.join(uncompressed_name);
    if tokio::fs::try_exists(&target).await.unwrap_or(false) {
        return Ok(target);
    }

    let url = format!("{TINYASR_BASE_URL}/{uncompressed_name}.gz");
    info!("Downloading tinyasr model: {}", url);
    let resp = http
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Téléchargement {url} échoué: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {} lors du téléchargement de {url}", resp.status()));
    }
    let gz_bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Lecture flux {url} échouée: {e}"))?;

    let target_clone = target.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let mut decoder = GzDecoder::new(&gz_bytes[..]);
        let mut out = Vec::new();
        decoder
            .read_to_end(&mut out)
            .map_err(|e| format!("Décompression gzip échouée: {e}"))?;
        let tmp = target_clone.with_extension("part");
        std::fs::write(&tmp, &out).map_err(|e| format!("Écriture modèle échouée: {e}"))?;
        std::fs::rename(&tmp, &target_clone)
            .map_err(|e| format!("Renommage modèle échoué: {e}"))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("Task error: {e}"))??;

    Ok(target)
}

fn load_pcm_16k_mono(audio_path: &Path) -> Result<Vec<f32>, String> {
    let ffmpeg = std::env::var("STORY_CREATOR_FFMPEG_PATH")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "ffmpeg".to_string());
    let output = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-i",
            &audio_path.to_string_lossy(),
            "-ar",
            "16000",
            "-ac",
            "1",
            "-f",
            "f32le",
            "-",
        ])
        .output()
        .map_err(|e| format!("Erreur exécution ffmpeg: {e}"))?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        return Err(format!("ffmpeg conversion 16kHz échouée: {err}"));
    }
    let bytes = output.stdout;
    let mut pcm = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        pcm.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    Ok(pcm)
}

fn format_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !w.join {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out.trim().to_string()
}

pub async fn transcribe_audio(
    http: &reqwest::Client,
    media_dir: &Path,
    audio_path: &Path,
    source_lang: &str,
) -> Result<AsrResponse, String> {
    if !audio_path.is_file() {
        return Err(format!("Fichier audio introuvable: {}", audio_path.display()));
    }

    let dir = models_dir(media_dir);
    let vad_path = ensure_model_file(http, &dir, "silero_vad.onnx").await?;
    let lid_path = ensure_model_file(http, &dir, "tinylid.bin").await?;

    let audio_clone = audio_path.to_path_buf();
    let pcm = tokio::task::spawn_blocking(move || load_pcm_16k_mono(&audio_clone))
        .await
        .map_err(|e| format!("PCM task error: {e}"))??;

    let requested = source_lang.trim().to_ascii_lowercase();
    let detected_lang = if requested.is_empty() || requested == "auto" {
        let vad_bytes = tokio::fs::read(&vad_path)
            .await
            .map_err(|e| format!("Lecture vad échouée: {e}"))?;
        let lid_bytes = tokio::fs::read(&lid_path)
            .await
            .map_err(|e| format!("Lecture tinylid échouée: {e}"))?;
        let pcm_slice_len = pcm.len().min(16_000 * 60);
        let pcm_sample = pcm[..pcm_slice_len].to_vec();
        tokio::task::spawn_blocking(move || -> Result<String, String> {
            let mut lid = tinyasr::lid::Model::from_bytes(&lid_bytes)
                .map_err(|e| format!("tinylid init error: {e}"))?;
            let _ = lid.set_vad(&vad_bytes);
            let detected = lid
                .detect(&pcm_sample, &SUPPORTED_CANDIDATES)
                .map(|(lang, _p)| lang)
                .unwrap_or_else(|| "en".to_string());
            Ok(detected)
        })
        .await
        .map_err(|e| format!("LID task error: {e}"))??
    } else {
        requested
    };

    let (model_pack, model_lang) = map_lang_to_model(&detected_lang)?;
    let tzf_name = format!("{model_pack}.tzf");
    let tzf_path = ensure_model_file(http, &dir, &tzf_name).await?;

    let model_lang_str = model_lang.to_string();
    let segments = tokio::task::spawn_blocking(move || -> Result<Vec<AsrSegment>, String> {
        let mut models = tinyasr::Models::load_file(&tzf_path, &vad_path)
            .map_err(|e| format!("Chargement modèle tinyasr échoué: {e}"))?;
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().min(4))
            .unwrap_or(2);
        models.set_threads(threads);

        let mut tx = tinyasr::Transcription::new(&models, &model_lang_str, tinyasr::DEFAULT_BEAM)
            .map_err(|e| format!("Initialisation Transcription tinyasr échouée: {e}"))?;
        tx.push(&pcm);
        tx.finish();

        let mut result = Vec::new();
        for piece in tx {
            if piece.is_empty() {
                continue;
            }
            let text = format_words(&piece);
            if text.is_empty() {
                continue;
            }
            let start = piece.first().map(|w| w.start as f64).unwrap_or(0.0);
            let end = piece.last().map(|w| w.end as f64).unwrap_or(start);
            let id = result.len();
            result.push(AsrSegment {
                id,
                start: (start * 1000.0).round() / 1000.0,
                end: (end * 1000.0).round() / 1000.0,
                speaker_id: "SPEAKER_00".to_string(),
                original_text: text,
            });
        }
        Ok(result)
    })
    .await
    .map_err(|e| format!("ASR task error: {e}"))??;

    Ok(AsrResponse {
        language: detected_lang,
        model: model_pack.to_string(),
        segments,
    })
}

pub async fn transcribe_handler(
    State(state): State<AppState>,
    Json(req): Json<AsrRequest>,
) -> Result<Json<AsrResponse>, (StatusCode, String)> {
    let raw_path = PathBuf::from(req.audio_path.trim());
    let canonical_media = tokio::fs::canonicalize(&state.config.media_dir)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Media dir error: {e}")))?;
    let canonical_audio = tokio::fs::canonicalize(&raw_path)
        .await
        .map_err(|_| (StatusCode::BAD_REQUEST, "Audio file not found".to_string()))?;
    if !canonical_audio.starts_with(&canonical_media) {
        return Err((
            StatusCode::FORBIDDEN,
            "audio_path must be inside MEDIA_DIR".to_string(),
        ));
    }
    let res = transcribe_audio(
        &state.http,
        &state.config.media_dir,
        &canonical_audio,
        &req.source_lang,
    )
    .await
    .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
    Ok(Json(res))
}
