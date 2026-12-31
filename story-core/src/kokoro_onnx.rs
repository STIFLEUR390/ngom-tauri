use std::borrow::Cow;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{LazyLock, Mutex};

use ndarray::Array3;
use ndarray_npy::NpzReader;
use ort::session::{Session, SessionInputValue, SessionInputs};
use ort::value::{Tensor, Value};

use crate::error::{ApiError, ApiResult};

const SAMPLE_RATE: u32 = 24_000;
const MAX_TOKENS_PER_CHUNK: usize = 510;

static ESPEAK_MUTEX: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
static SESSION_CACHE: LazyLock<Mutex<Option<(PathBuf, Session)>>> =
    LazyLock::new(|| Mutex::new(None));
static VOCAB: LazyLock<HashMap<char, i64>> = LazyLock::new(|| {
    let pad = "$";
    let punctuation = ";:,.!?¡¿—…\"«»“” ";
    let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let letters_ipa = "ɑɐɒæɓʙβɔɕçɗɖðʤəɘɚɛɜɝɞɟʄɡɠɢʛɦɧħɥʜɨɪʝɭɬɫɮʟɱɯɰŋɳɲɴøɵɸθœɶʘɹɺɾɻʀʁɽʂʃʈʧʉʊʋⱱʌɣɤʍχʎʏʑʐʒʔʡʕʢǀǁǂǃˈˌːˑʼʴʰʱʲʷˠˤ˞↓↑→↗↘'̩'ᵻ";
    let symbols = format!("{pad}{punctuation}{letters}{letters_ipa}");
    symbols
        .chars()
        .enumerate()
        .map(|(idx, ch)| (ch, idx as i64))
        .collect()
});

fn tokenize_phonemes(phonemes: &str) -> Vec<i64> {
    phonemes
        .chars()
        .filter_map(|c| VOCAB.get(&c).copied())
        .collect()
}

fn espeak_lang(lang: &str) -> &str {
    match lang.trim().to_ascii_lowercase().as_str() {
        "fr" | "fr-fr" | "fr_fr" => "fr-fr",
        "en" | "en-us" | "en_us" => "en-us",
        "en-gb" | "en_gb" => "en-gb",
        "es" | "es-es" => "es",
        "it" => "it",
        "pt" | "pt-br" => "pt-br",
        _ => "fr-fr",
    }
}

fn phonemize_espeak(text: &str, lang: &str) -> ApiResult<String> {
    let _guard = ESPEAK_MUTEX
        .lock()
        .map_err(|_| ApiError::internal("eSpeak mutex poisoned"))?;
    let bin = std::env::var("ESPEAK_NG_PATH").unwrap_or_else(|_| "espeak-ng".to_string());
    let output = Command::new(&bin)
        .args(["--ipa=3", "-q", "-v", espeak_lang(lang), text])
        .output()
        .map_err(|err| {
            ApiError::new(
                "KOKORO_ESPEAK_MISSING",
                format!("espeak-ng introuvable ({err}). Installez espeak-ng pour Kokoro local."),
            )
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ApiError::new(
            "KOKORO_ESPEAK_ERROR",
            format!("espeak-ng a échoué: {}", stderr.trim()),
        ));
    }
    let ipa = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(ipa)
}

fn load_voice_embedding(voices_path: &Path, voice_expr: &str) -> ApiResult<Array3<f32>> {
    let file = File::open(voices_path).map_err(|err| {
        ApiError::new(
            "KOKORO_VOICES_ERROR",
            format!("Impossible d'ouvrir {}: {err}", voices_path.display()),
        )
    })?;
    let mut npz = NpzReader::new(file).map_err(|err| {
        ApiError::new(
            "KOKORO_VOICES_ERROR",
            format!("Format voices-v1.0.bin invalide: {err}"),
        )
    })?;

    // Support voice style mixing like "af_sky.4+af_nicole.5" (inspired by Kokoros)
    if voice_expr.contains('+') {
        let mut blended: Option<Array3<f32>> = None;
        let mut total_weight = 0.0f32;
        for part in voice_expr.split('+') {
            let (name, weight) = if let Some((n, w)) = part.split_once('.') {
                let parsed = format!("0.{w}").parse::<f32>().unwrap_or(0.5);
                (n.trim(), parsed)
            } else {
                (part.trim(), 1.0)
            };
            let arr: Array3<f32> = npz.by_name(&format!("{name}.npy")).map_err(|err| {
                ApiError::not_found(format!("Voix Kokoro '{name}' introuvable: {err}"))
            })?;
            total_weight += weight;
            blended = Some(match blended {
                None => arr * weight,
                Some(acc) => acc + (arr * weight),
            });
        }
        if let Some(acc) = blended {
            return Ok(if total_weight > 0.0 {
                acc / total_weight
            } else {
                acc
            });
        }
    }

    let key = voice_expr.trim();
    let arr: Array3<f32> = npz
        .by_name(&format!("{key}.npy"))
        .or_else(|_| npz.by_name(key))
        .map_err(|err| ApiError::not_found(format!("Voix Kokoro '{key}' introuvable: {err}")))?;
    Ok(arr)
}

fn split_sentences(text: &str, max_chars: usize) -> Vec<String> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max_chars {
        return if normalized.is_empty() {
            Vec::new()
        } else {
            vec![normalized]
        };
    }
    let mut chunks = Vec::new();
    let mut current = String::new();
    for part in normalized.split_inclusive(['.', '!', '?', ';', '\n']) {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !current.is_empty() && current.chars().count() + 1 + trimmed.chars().count() > max_chars
        {
            chunks.push(current.trim().to_string());
            current.clear();
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(trimmed);
    }
    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }
    chunks
}

fn resolve_inline_phonetics(input: &str) -> (String, bool) {
    let trimmed = input.trim();
    if let Some(rest) = trimmed.strip_prefix("ipa:") {
        return (rest.trim().to_string(), true);
    }
    let mut out = String::with_capacity(trimmed.len());
    let mut rest = trimmed;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        if let Some(end) = after_start.find("]]") {
            let inner = &after_start[..end];
            if let Some((_, phonetic)) = inner.split_once('|') {
                out.push_str(phonetic.trim());
            } else {
                out.push_str(inner.trim());
            }
            rest = &after_start[end + 2..];
        } else {
            out.push_str("[[");
            rest = after_start;
        }
    }
    out.push_str(rest);
    (out, false)
}

pub fn synthesize_kokoro_wav(
    model_path: &Path,
    voices_path: &Path,
    voice_id: &str,
    language: &str,
    text: &str,
    speed: Option<f32>,
    output_wav: &Path,
) -> ApiResult<()> {
    let style_pack = load_voice_embedding(voices_path, voice_id)?;
    let max_style_idx = style_pack.shape()[0].saturating_sub(1);
    let speed_val = speed.unwrap_or(1.0).clamp(0.5, 2.0);

    let mut session_guard = SESSION_CACHE
        .lock()
        .map_err(|_| ApiError::internal("Kokoro session lock poisoned"))?;
    let needs_reload = match session_guard.as_ref() {
        Some((cached_path, _)) => cached_path != model_path,
        None => true,
    };
    if needs_reload {
        let env = ort::init()
            .with_name("ngom")
            .build()
            .map_err(|e| ApiError::internal(format!("ORT init: {e}")))?;
        let sess = Session::builder(&env)
            .map_err(|e| ApiError::internal(format!("ORT builder: {e}")))?
            .commit_from_file(model_path)
            .map_err(|e| {
                ApiError::new(
                    "KOKORO_MODEL_ERROR",
                    format!("Chargement {}: {e}", model_path.display()),
                )
            })?;
        *session_guard = Some((model_path.to_path_buf(), sess));
    }
    let (_, sess) = session_guard
        .as_mut()
        .ok_or_else(|| ApiError::internal("Kokoro session missing"))?;

    let is_timestamped = sess.outputs().len() > 1;
    let tokens_key = if is_timestamped { "input_ids" } else { "tokens" };
    let audio_key = if is_timestamped { "waveform" } else { "audio" };

    let (resolved_text, is_direct_ipa) = resolve_inline_phonetics(text);
    let chunks = if is_direct_ipa {
        vec![resolved_text]
    } else {
        split_sentences(&resolved_text, 220)
    };

    let mut full_audio: Vec<f32> = Vec::new();
    for chunk_text in chunks {
        let ipa = if is_direct_ipa {
            chunk_text
        } else {
            phonemize_espeak(&chunk_text, language)?
        };
        let mut tokens = tokenize_phonemes(&ipa);
        if tokens.is_empty() {
            continue;
        }
        if tokens.len() > MAX_TOKENS_PER_CHUNK {
            tokens.truncate(MAX_TOKENS_PER_CHUNK);
        }
        let style_idx = tokens.len().min(max_style_idx);
        let style_row: Vec<f32> = style_pack
            .slice(ndarray::s![style_idx, 0, ..])
            .iter()
            .copied()
            .collect();

        let mut padded_tokens = Vec::with_capacity(tokens.len() + 2);
        padded_tokens.push(0i64);
        padded_tokens.extend_from_slice(&tokens);
        padded_tokens.push(0i64);

        let tokens_tensor = Tensor::from_array(([1, padded_tokens.len()], padded_tokens))
            .map_err(|e| ApiError::internal(format!("ORT tokens tensor: {e}")))?;
        let style_tensor = Tensor::from_array(([1, style_row.len()], style_row))
            .map_err(|e| ApiError::internal(format!("ORT style tensor: {e}")))?;
        let speed_tensor = Tensor::from_array(([1], vec![speed_val]))
            .map_err(|e| ApiError::internal(format!("ORT speed tensor: {e}")))?;

        let inputs: Vec<(Cow<'static, str>, SessionInputValue<'static>)> = vec![
            (
                Cow::Borrowed(tokens_key),
                SessionInputValue::Owned(Value::from(tokens_tensor)),
            ),
            (
                Cow::Borrowed("style"),
                SessionInputValue::Owned(Value::from(style_tensor)),
            ),
            (
                Cow::Borrowed("speed"),
                SessionInputValue::Owned(Value::from(speed_tensor)),
            ),
        ];

        let outputs = sess
            .run(SessionInputs::from(inputs))
            .map_err(|e| ApiError::new("KOKORO_INFER_ERROR", format!("Kokoro ONNX: {e}")))?;

        let (_, data) = outputs[audio_key]
            .try_extract_tensor::<f32>()
            .or_else(|_| outputs["waveforms"].try_extract_tensor::<f32>())
            .or_else(|_| outputs["audio"].try_extract_tensor::<f32>())
            .map_err(|e| ApiError::new("KOKORO_INFER_ERROR", format!("Sortie audio: {e}")))?;
        full_audio.extend_from_slice(data);
    }

    if full_audio.is_empty() {
        return Err(ApiError::new(
            "KOKORO_EMPTY_AUDIO",
            "Kokoro ONNX n'a produit aucun échantillon audio",
        ));
    }

    if let Some(parent) = output_wav.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut writer = hound::WavWriter::create(output_wav, spec)
        .map_err(|e| ApiError::internal(format!("Création WAV: {e}")))?;
    for sample in full_audio {
        let clamped = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        writer
            .write_sample(clamped)
            .map_err(|e| ApiError::internal(format!("Écriture WAV: {e}")))?;
    }
    writer
        .finalize()
        .map_err(|e| ApiError::internal(format!("Finalisation WAV: {e}")))?;
    Ok(())
}
