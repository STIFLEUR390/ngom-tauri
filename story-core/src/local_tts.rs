use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt;
use rusqlite::Connection;

use crate::error::{ApiError, ApiResult};
use crate::kokoro_onnx;
use crate::models::LocalTtsVoice;
use crate::storage::StoragePaths;

const DEFAULT_VOICE: &str = "ff_siwis";

const KOKORO_MODEL_URL: &str =
    "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/kokoro-v1.0.onnx";
const KOKORO_VOICES_URL: &str =
    "https://github.com/thewh1teagle/kokoro-onnx/releases/download/model-files-v1.0/voices-v1.0.bin";

struct VoiceSpec {
    id: &'static str,
    label: &'static str,
    language: &'static str,
    quality: &'static str,
    license: &'static str,
    attribution: Option<&'static str>,
    default: bool,
}

const CATALOG: &[VoiceSpec] = &[
    VoiceSpec {
        id: DEFAULT_VOICE,
        label: "Siwis — Français (Kokoro ONNX, recommandée)",
        language: "fr-fr",
        quality: "high",
        license: "Apache-2.0",
        attribution: Some("Kokoro-82M v1.0 + voix SIWIS"),
        default: true,
    },
    VoiceSpec {
        id: "af_sarah",
        label: "Sarah — Anglais US (féminin)",
        language: "en-us",
        quality: "high",
        license: "Apache-2.0",
        attribution: Some("Kokoro-82M v1.0"),
        default: false,
    },
    VoiceSpec {
        id: "am_adam",
        label: "Adam — Anglais US (masculin)",
        language: "en-us",
        quality: "high",
        license: "Apache-2.0",
        attribution: Some("Kokoro-82M v1.0"),
        default: false,
    },
    VoiceSpec {
        id: "bf_emma",
        label: "Emma — Anglais UK (féminin)",
        language: "en-gb",
        quality: "high",
        license: "Apache-2.0",
        attribution: Some("Kokoro-82M v1.0"),
        default: false,
    },
    VoiceSpec {
        id: "af_sky.4+af_nicole.5",
        label: "Sky + Nicole — Mix doux Anglais US",
        language: "en-us",
        quality: "high",
        license: "Apache-2.0",
        attribution: Some("Kokoro-82M v1.0 (style blend)"),
        default: false,
    },
];

fn find_spec(voice_id: &str) -> ApiResult<&'static VoiceSpec> {
    CATALOG
        .iter()
        .find(|spec| spec.id == voice_id)
        .ok_or_else(|| ApiError::not_found(format!("Voix locale Kokoro inconnue: {voice_id}")))
}

pub fn voices_dir(paths: &StoragePaths) -> PathBuf {
    paths.app_data_dir.join("models").join("kokoro")
}

pub fn voice_model_path(paths: &StoragePaths, _voice_id: &str) -> PathBuf {
    if let Ok(env_path) = std::env::var("KOKORO_MODEL_PATH") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return p;
        }
    }
    let app_candidate = voices_dir(paths).join("kokoro-v1.0.onnx");
    if app_candidate.is_file() {
        return app_candidate;
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        let home_candidate = PathBuf::from(home)
            .join(".cache")
            .join("kokoro")
            .join("kokoro-v1.0.onnx");
        if home_candidate.is_file() {
            return home_candidate;
        }
    }
    app_candidate
}

pub fn voice_config_path(paths: &StoragePaths, _voice_id: &str) -> PathBuf {
    if let Ok(env_path) = std::env::var("KOKORO_VOICES_PATH") {
        let p = PathBuf::from(env_path.trim());
        if p.is_file() {
            return p;
        }
    }
    let app_candidate = voices_dir(paths).join("voices-v1.0.bin");
    if app_candidate.is_file() {
        return app_candidate;
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        let home_candidate = PathBuf::from(home)
            .join(".cache")
            .join("kokoro")
            .join("voices-v1.0.bin");
        if home_candidate.is_file() {
            return home_candidate;
        }
    }
    app_candidate
}

pub fn voice_installed(paths: &StoragePaths, _voice_id: &str) -> bool {
    let model = voice_model_path(paths, _voice_id);
    let voices = voice_config_path(paths, _voice_id);
    model.is_file()
        && voices.is_file()
        && std::fs::metadata(&model).map(|m| m.len() > 0).unwrap_or(false)
        && std::fs::metadata(&voices).map(|m| m.len() > 0).unwrap_or(false)
}

fn to_option(paths: &StoragePaths, spec: &VoiceSpec) -> LocalTtsVoice {
    LocalTtsVoice {
        id: spec.id.to_string(),
        label: spec.label.to_string(),
        language: spec.language.to_string(),
        quality: spec.quality.to_string(),
        license: spec.license.to_string(),
        attribution: spec.attribution.map(ToOwned::to_owned),
        bytes: 82_000_000,
        url: KOKORO_MODEL_URL.to_string(),
        sha256: String::new(),
        config_bytes: 27_000_000,
        config_url: KOKORO_VOICES_URL.to_string(),
        config_sha256: String::new(),
        downloaded: voice_installed(paths, spec.id),
        default: spec.default,
    }
}

pub fn list_voices(paths: &StoragePaths) -> Vec<LocalTtsVoice> {
    CATALOG.iter().map(|spec| to_option(paths, spec)).collect()
}

pub fn delete_voice(paths: &StoragePaths, _voice_id: &str) -> ApiResult<Vec<LocalTtsVoice>> {
    let model = voices_dir(paths).join("kokoro-v1.0.onnx");
    let voices = voices_dir(paths).join("voices-v1.0.bin");
    if model.exists() {
        let _ = std::fs::remove_file(model);
    }
    if voices.exists() {
        let _ = std::fs::remove_file(voices);
    }
    Ok(list_voices(paths))
}

pub fn download_client() -> ApiResult<reqwest::Client> {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(5))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(|error| ApiError::internal(format!("Client téléchargement: {error}")))
}

pub async fn download_file<F>(
    client: &reqwest::Client,
    url: &str,
    destination: &Path,
    _expected_sha256: &str,
    _expected_bytes: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> ApiResult<()>
where
    F: FnMut(u64),
{
    if let Some(parent) = destination.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let part = PathBuf::from(format!("{}.part", destination.display()));
    let mut file = File::create(&part)?;
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| ApiError::new("DOWNLOAD_FAILED", format!("Téléchargement Kokoro: {e}")))?;
    if !response.status().is_success() {
        return Err(ApiError::new(
            "DOWNLOAD_FAILED",
            format!("HTTP {} lors du téléchargement Kokoro", response.status()),
        ));
    }
    let mut downloaded = 0u64;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        if cancel.load(Ordering::SeqCst) {
            let _ = std::fs::remove_file(&part);
            return Err(ApiError::new(
                "DOWNLOAD_CANCELLED",
                "Téléchargement annulé",
            ));
        }
        let bytes = chunk
            .map_err(|e| ApiError::new("DOWNLOAD_FAILED", format!("Flux interrompu: {e}")))?;
        file.write_all(&bytes)?;
        downloaded += bytes.len() as u64;
        on_progress(downloaded);
    }
    file.flush()?;
    if destination.exists() {
        let _ = std::fs::remove_file(destination);
    }
    std::fs::rename(&part, destination)?;
    Ok(())
}

pub fn synthesize_wav(
    _connection: &Connection,
    paths: &StoragePaths,
    voice_id: &str,
    text: &str,
    output: &Path,
    speed: Option<f32>,
) -> ApiResult<()> {
    let resolved_voice = if voice_id.trim().is_empty() || voice_id.starts_with("fr_FR-") {
        DEFAULT_VOICE
    } else {
        voice_id.trim()
    };
    if !voice_installed(paths, resolved_voice) {
        return Err(ApiError::new(
            "LOCAL_VOICE_MISSING",
            "Le pack Kokoro ONNX (kokoro-v1.0.onnx + voices-v1.0.bin) n'est pas encore installé (Réglages → Voix locales ou pack de modèles).",
        ));
    }
    let lang = CATALOG
        .iter()
        .find(|s| s.id == resolved_voice)
        .map(|s| s.language)
        .unwrap_or("fr-fr");
    let model_path = voice_model_path(paths, resolved_voice);
    let voices_path = voice_config_path(paths, resolved_voice);
    kokoro_onnx::synthesize_kokoro_wav(
        &model_path,
        &voices_path,
        resolved_voice,
        lang,
        text,
        speed,
        output,
    )
}
