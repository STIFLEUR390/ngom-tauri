use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use axum::body::Body;
use axum::extract::{Multipart, Path, Request, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::Utc;
use futures_util::stream::{self, Stream};
use futures_util::StreamExt;
use tokio::fs;
use tokio::io::AsyncWriteExt;
use tokio_stream::wrappers::BroadcastStream;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::models::{
    DubbingJob, JobStatus, UpdateSegmentsRequest, WorkerAnalyzeRequest,
    WorkerRegenerateSegmentRequest, WorkerRegenerateSegmentResponse, WorkerSynthesizeRequest,
};
use crate::worker_client::{run_analyze_pipeline, run_synthesize_pipeline, AppState};

pub async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "status": "ok", "service": "ngom-api" }))
}

const COOKIE_TTL_SECS: u64 = 7 * 24 * 60 * 60;

fn cookie_store_path(media_dir: &std::path::Path) -> PathBuf {
    media_dir.join(".youtube_cookies.txt")
}

async fn persist_cookie(media_dir: &std::path::Path, data: &[u8]) -> Result<PathBuf, (StatusCode, String)> {
    let dest = cookie_store_path(media_dir);
    let mut file = fs::File::create(&dest)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    file.write_all(data)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(dest)
}

async fn load_persisted_cookie(media_dir: &std::path::Path) -> Option<PathBuf> {
    let dest = cookie_store_path(media_dir);
    let meta = fs::metadata(&dest).await.ok()?;
    let modified = meta.modified().ok()?;
    let age = SystemTime::now().duration_since(modified).ok()?;
    if age.as_secs() > COOKIE_TTL_SECS {
        let _ = fs::remove_file(&dest).await;
        return None;
    }
    if meta.len() == 0 {
        return None;
    }
    Some(dest)
}

pub async fn create_job(
    State(state): State<AppState>,
    mut multipart: Multipart,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let job_id = Uuid::new_v4().to_string();
    let job_dir = state.config.media_dir.join(&job_id);
    fs::create_dir_all(&job_dir)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let mut source_url: Option<String> = None;
    let mut video_path: Option<String> = None;
    let mut subtitle_path: Option<String> = None;
    let mut cookies_path: Option<String> = None;
    let mut user_agent: Option<String> = None;
    let mut source_lang = "auto".to_string();
    let mut target_lang = "fr".to_string();
    let mut translation_provider = state.config.default_translation_provider.clone();
    let mut auto_render = false;
    let mut subtitles_already_translated = false;
    let mut tts_engine: Option<String> = None;
    let mut neutts_model: Option<String> = None;
    let mut kokoro_voice: Option<String> = None;
    let mut supertonic_voice: Option<String> = None;
    let mut skip_separation = false;
    let mut burn_subtitles = false;
    let mut max_speedup_ratio: Option<f64> = None;
    let mut ducking_db: Option<f64> = None;
    let mut llm_base_url: Option<String> = None;
    let mut llm_model: Option<String> = None;
    let mut api_key: Option<String> = None;
    let mut hf_token: Option<String> = None;
    let mut pronunciation_lexicon: Option<HashMap<String, String>> = None;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?
    {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "source_url" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    source_url = Some(val);
                }
            }
            "source_lang" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    source_lang = val;
                }
            }
            "target_lang" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    target_lang = val;
                }
            }
            "translation_provider" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    translation_provider = val;
                }
            }
            "auto_render" => {
                let val = field.text().await.unwrap_or_default().trim().to_lowercase();
                auto_render = val == "true" || val == "1";
            }
            "subtitles_already_translated" => {
                let val = field.text().await.unwrap_or_default().trim().to_lowercase();
                subtitles_already_translated = val == "true" || val == "1";
            }
            "tts_engine" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    tts_engine = Some(val);
                }
            }
            "neutts_model" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    neutts_model = Some(val);
                }
            }
            "kokoro_voice" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    kokoro_voice = Some(val);
                }
            }
            "supertonic_voice" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    supertonic_voice = Some(val);
                }
            }
            "skip_separation" => {
                let val = field.text().await.unwrap_or_default().trim().to_lowercase();
                skip_separation = val == "true" || val == "1";
            }
            "burn_subtitles" => {
                let val = field.text().await.unwrap_or_default().trim().to_lowercase();
                burn_subtitles = val == "true" || val == "1";
            }
            "llm_base_url" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    llm_base_url = Some(val);
                }
            }
            "llm_model" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    llm_model = Some(val);
                }
            }
            "api_key" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    api_key = Some(val);
                }
            }
            "hf_token" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    hf_token = Some(val);
                }
            }
            "max_speedup_ratio" => {
                if let Ok(v) = field.text().await.unwrap_or_default().trim().parse::<f64>() {
                    max_speedup_ratio = Some(v.clamp(1.0, 2.0));
                }
            }
            "ducking_db" => {
                if let Ok(v) = field.text().await.unwrap_or_default().trim().parse::<f64>() {
                    ducking_db = Some(v.clamp(-24.0, 0.0));
                }
            }
            "pronunciation_lexicon" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    if let Ok(map) = serde_json::from_str::<HashMap<String, String>>(&val) {
                        if !map.is_empty() {
                            pronunciation_lexicon = Some(map);
                        }
                    }
                }
            }
            "video" => {
                let file_name = field
                    .file_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "input.mp4".to_string());
                let safe_name = file_name.replace(['/', '\\'], "_");
                let dest = job_dir.join(format!("upload_{}", safe_name));
                let mut file = fs::File::create(&dest)
                    .await
                    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                let mut total_bytes: usize = 0;
                let mut field = field;
                while let Some(chunk) = field
                    .chunk()
                    .await
                    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?
                {
                    total_bytes += chunk.len();
                    file.write_all(&chunk)
                        .await
                        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                }
                if total_bytes > 0 {
                    video_path = Some(dest.to_string_lossy().to_string());
                } else {
                    let _ = fs::remove_file(&dest).await;
                }
            }
            "subtitle" => {
                let file_name = field
                    .file_name()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| "subtitles.srt".to_string());
                let safe_name = file_name.replace(['/', '\\'], "_");
                let dest = job_dir.join(format!("sub_{}", safe_name));
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
                if !data.is_empty() {
                    let mut file = fs::File::create(&dest)
                        .await
                        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                    file.write_all(&data)
                        .await
                        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
                    subtitle_path = Some(dest.to_string_lossy().to_string());
                }
            }
            "user_agent" => {
                let val = field.text().await.unwrap_or_default().trim().to_string();
                if !val.is_empty() {
                    user_agent = Some(val);
                }
            }
            "cookies" => {
                let data = field
                    .bytes()
                    .await
                    .map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
                if !data.is_empty() {
                    let dest = persist_cookie(&state.config.media_dir, &data).await?;
                    cookies_path = Some(dest.to_string_lossy().to_string());
                }
            }
            _ => {}
        }
    }

    if source_url.is_none() && video_path.is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Veuillez fournir un fichier vidéo ou une URL (YouTube / lien direct).".to_string(),
        ));
    }

    if let Some(ref u) = source_url {
        validate_outbound_url(u, state.config.allow_private_urls)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("source_url invalide: {}", e)))?;
    }
    if let Some(ref u) = llm_base_url {
        validate_outbound_url(u, state.config.allow_private_urls)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("llm_base_url invalide: {}", e)))?;
    }

    // Reuse a persisted YouTube cookie (valid for 7 days) unless a new one was uploaded.
    if cookies_path.is_none() {
        if let Some(p) = load_persisted_cookie(&state.config.media_dir).await {
            cookies_path = Some(p.to_string_lossy().to_string());
        }
    }

    let source_type = if video_path.is_some() {
        "upload".to_string()
    } else {
        "url".to_string()
    };

    let now = Utc::now();
    let job = DubbingJob {
        id: job_id.clone(),
        status: JobStatus::Queued,
        progress: 0,
        current_step: "Initialisation de la tâche...".to_string(),
        source_type,
        source_url: source_url.clone(),
        source_lang: source_lang.clone(),
        target_lang: target_lang.clone(),
        translation_provider: translation_provider.clone(),
        auto_render,
        speakers: Vec::new(),
        segments: Vec::new(),
        original_video_url: None,
        dubbed_video_url: None,
        audio_wav_url: None,
        subtitle_srt_url: None,
        subtitles_already_translated,
        tts_engine: tts_engine.clone(),
        neutts_model: neutts_model.clone(),
        kokoro_voice: kokoro_voice.clone(),
        supertonic_voice: supertonic_voice.clone(),
        skip_separation,
        burn_subtitles,
        max_speedup_ratio,
        ducking_db,
        pronunciation_lexicon,
        error: None,
        created_at: now,
        updated_at: now,
    };

    state.insert_job(job.clone()).await;

    let analyze_req = WorkerAnalyzeRequest {
        job_id: job_id.clone(),
        source_url,
        video_path,
        subtitle_path,
        cookies_path,
        user_agent,
        source_lang,
        target_lang,
        translation_provider,
        subtitles_already_translated,
        llm_base_url,
        llm_model,
        api_key,
        hf_token,
        skip_separation,
    };

    let state_clone = state.clone();
    let job_id_clone = job_id.clone();
    tokio::spawn(async move {
        run_analyze_pipeline(state_clone, job_id_clone, analyze_req, auto_render).await;
    });

    Ok((StatusCode::ACCEPTED, Json(job)))
}

pub async fn list_jobs(State(state): State<AppState>) -> impl IntoResponse {
    let jobs = state.jobs.read().await;
    let mut list: Vec<DubbingJob> = jobs.values().cloned().collect();
    list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Json(list)
}

pub async fn get_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let jobs = state.jobs.read().await;
    jobs.get(&job_id)
        .cloned()
        .map(Json)
        .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))
}

pub async fn delete_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let removed = {
        let mut jobs = state.jobs.write().await;
        jobs.remove(&job_id)
    };
    if removed.is_none() {
        return Err((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()));
    }
    state.mark_cancelled(&job_id).await;
    state.remove_job_from_storage(&job_id).await;
    let job_dir = state.config.media_dir.join(&job_id);
    let _ = fs::remove_dir_all(job_dir).await;
    Ok((StatusCode::OK, Json(serde_json::json!({ "deleted": job_id }))))
}

pub async fn update_segments(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
    Json(payload): Json<UpdateSegmentsRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let updated = {
        let mut jobs = state.jobs.write().await;
        let job = jobs
            .get_mut(&job_id)
            .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?;

        if let Some(speakers) = payload.speakers {
            job.speakers = speakers;
        }
        if let Some(lexicon) = payload.pronunciation_lexicon {
            job.pronunciation_lexicon = Some(lexicon);
        }
        job.segments = payload.segments;
        job.updated_at = Utc::now();
        job.clone()
    };

    state.persist_job(&updated).await;
    Ok(Json(updated))
}

pub async fn trigger_render(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let job = {
        let jobs = state.jobs.read().await;
        jobs.get(&job_id)
            .cloned()
            .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?
    };

    if matches!(
        job.status,
        JobStatus::Queued
            | JobStatus::Ingesting
            | JobStatus::SeparatingAudio
            | JobStatus::Transcribing
            | JobStatus::Translating
            | JobStatus::Synthesizing
            | JobStatus::Mixing
    ) {
        return Err((
            StatusCode::CONFLICT,
            "Un traitement est déjà en cours pour cette tâche.".to_string(),
        ));
    }

    if job.segments.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Aucun segment à synthétiser pour cette tâche.".to_string(),
        ));
    }

    state.clear_cancelled(&job.id).await;

    let synth_req = WorkerSynthesizeRequest {
        job_id: job.id.clone(),
        target_lang: job.target_lang.clone(),
        speakers: job.speakers.clone(),
        segments: job.segments.clone(),
        tts_engine: job.tts_engine.clone(),
        neutts_model: job.neutts_model.clone(),
        kokoro_voice: job.kokoro_voice.clone(),
        supertonic_voice: job.supertonic_voice.clone(),
        max_speedup_ratio: job.max_speedup_ratio,
        ducking_db: job.ducking_db,
        burn_subtitles: job.burn_subtitles,
        pronunciation_lexicon: job.pronunciation_lexicon.clone(),
    };

    let state_clone = state.clone();
    let job_id_clone = job.id.clone();
    tokio::spawn(async move {
        run_synthesize_pipeline(state_clone, job_id_clone, synth_req).await;
    });

    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "status": "rendering_started" }))))
}

pub async fn regenerate_segment(
    State(state): State<AppState>,
    Path((job_id, seg_id)): Path<(String, usize)>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let job = {
        let jobs = state.jobs.read().await;
        jobs.get(&job_id)
            .cloned()
            .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?
    };

    let segment = job
        .segments
        .iter()
        .find(|s| s.id == seg_id)
        .cloned()
        .ok_or((StatusCode::NOT_FOUND, "Segment introuvable".to_string()))?;

    let req = WorkerRegenerateSegmentRequest {
        job_id: job_id.clone(),
        target_lang: job.target_lang.clone(),
        speakers: job.speakers.clone(),
        segment,
        tts_engine: job.tts_engine.clone(),
        neutts_model: job.neutts_model.clone(),
        kokoro_voice: job.kokoro_voice.clone(),
        supertonic_voice: job.supertonic_voice.clone(),
        pronunciation_lexicon: job.pronunciation_lexicon.clone(),
    };

    let url = format!("{}/regenerate_segment", state.next_worker_url());
    let resp = state
        .http
        .post(&url)
        .json(&req)
        .send()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("Worker inaccessible: {}", e)))?;

    if !resp.status().is_success() {
        let body = resp.text().await.unwrap_or_default();
        return Err((StatusCode::INTERNAL_SERVER_ERROR, body));
    }

    let data = resp
        .json::<WorkerRegenerateSegmentResponse>()
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(serde_json::json!({
        "segment_id": data.segment_id,
        "audio_url": format!("/api/jobs/{}/media/{}", job_id, data.audio_rel),
    })))
}

pub async fn job_events(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, (StatusCode, String)> {
    let initial = {
        let jobs = state.jobs.read().await;
        jobs.get(&job_id)
            .cloned()
            .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?
    };

    let rx = state.events_tx.subscribe();
    let initial_stream = stream::once(async move {
        let evt = Event::default()
            .event("job_update")
            .json_data(&initial)
            .unwrap_or_else(|_| Event::default().data("{}"));
        Ok::<Event, Infallible>(evt)
    });

    let updates_stream = BroadcastStream::new(rx).filter_map(move |msg| {
        let target_id = job_id.clone();
        async move {
            match msg {
                Ok(job) if job.id == target_id => {
                    let evt = Event::default()
                        .event("job_update")
                        .json_data(&job)
                        .ok()?;
                    Some(Ok::<Event, Infallible>(evt))
                }
                _ => None,
            }
        }
    });

    let combined = initial_stream.chain(updates_stream);
    Ok(Sse::new(combined).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("keep-alive"),
    ))
}

pub async fn serve_media(
    State(state): State<AppState>,
    Path((job_id, rel_path)): Path<(String, String)>,
    req: Request,
) -> Result<Response, (StatusCode, String)> {
    let rel_trimmed = rel_path.trim_start_matches('/');
    if job_id.is_empty()
        || job_id.contains('/')
        || job_id.contains('\\')
        || job_id.contains("..")
        || rel_trimmed.is_empty()
    {
        return Err((StatusCode::BAD_REQUEST, "Chemin invalide".to_string()));
    }

    let rel = std::path::Path::new(rel_trimmed);
    if !rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
    {
        return Err((StatusCode::BAD_REQUEST, "Chemin invalide".to_string()));
    }

    let job_dir = state.config.media_dir.join(&job_id);
    let canonical_job_dir = tokio::fs::canonicalize(&job_dir)
        .await
        .map_err(|_| (StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?;
    let file_path = job_dir.join(rel);
    let canonical_file = tokio::fs::canonicalize(&file_path)
        .await
        .map_err(|_| (StatusCode::NOT_FOUND, "Fichier média introuvable".to_string()))?;

    if !canonical_file.starts_with(&canonical_job_dir) {
        return Err((StatusCode::FORBIDDEN, "Accès refusé".to_string()));
    }

    let want_download = req
        .uri()
        .query()
        .is_some_and(|q| q.split('&').any(|kv| kv == "download=1" || kv == "download=true"));
    let filename = canonical_file
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "media".to_string());

    let mut res = ServeFile::new(&canonical_file)
        .try_call(req)
        .await
        .map(|res| res.map(Body::new))
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if want_download {
        if let Ok(val) = axum::http::HeaderValue::from_str(&format!(
            "attachment; filename=\"{}\"",
            filename.replace('"', "")
        )) {
            res.headers_mut()
                .insert(axum::http::header::CONTENT_DISPOSITION, val);
        }
    }
    Ok(res)
}


pub async fn warmup(
    State(state): State<AppState>,
    body: Option<Json<serde_json::Value>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let url = format!("{}/warmup", state.next_worker_url());
    let mut req = state.http.post(&url).timeout(Duration::from_secs(600));
    if let Some(Json(payload)) = body {
        req = req.json(&payload);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e.to_string()))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err((StatusCode::BAD_GATEWAY, text));
    }
    Ok((StatusCode::OK, text))
}

pub async fn get_settings(State(state): State<AppState>) -> impl IntoResponse {
    let settings = if let Some(ref store) = state.sqlite {
        store.get_settings().await.unwrap_or_else(|| serde_json::json!({}))
    } else {
        serde_json::json!({})
    };
    Json(settings)
}

pub async fn save_settings(
    State(state): State<AppState>,
    Json(mut payload): Json<serde_json::Value>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    if let Some(obj) = payload.as_object_mut() {
        obj.remove("translationApiKey");
        obj.remove("hfToken");
        obj.remove("api_key");
        obj.remove("hf_token");
    }
    if let Some(ref store) = state.sqlite {
        store
            .save_settings(payload.clone())
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e))?;
        Ok(Json(payload))
    } else {
        Err((
            StatusCode::SERVICE_UNAVAILABLE,
            "Persistance SQLite indisponible".to_string(),
        ))
    }
}

fn validate_outbound_url(raw: &str, allow_private: bool) -> Result<(), String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "le schéma doit être http:// ou https://".to_string())?;

    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        return Err("hôte manquant".to_string());
    }
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port
            .trim_start_matches('[')
            .split(']')
            .next()
            .unwrap_or("")
    } else {
        host_port.split(':').next().unwrap_or("")
    }
    .trim()
    .to_ascii_lowercase();

    if host.is_empty() {
        return Err("hôte vide".to_string());
    }
    if allow_private {
        return Ok(());
    }
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".internal") {
        return Err("hôte privé/local interdit (ALLOW_PRIVATE_URLS=false)".to_string());
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        let is_forbidden_v4 = |v4: std::net::Ipv4Addr| {
            let octets = v4.octets();
            let is_cgnat = octets[0] == 100 && (octets[1] & 0xc0) == 64;
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || is_cgnat
        };
        let forbidden = match ip {
            std::net::IpAddr::V4(v4) => is_forbidden_v4(v4),
            std::net::IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || (v6.segments()[0] & 0xfe00) == 0xfc00
                    || (v6.segments()[0] & 0xffc0) == 0xfe80
                    || v6.to_ipv4_mapped().is_some_and(is_forbidden_v4)
            }
        };
        if forbidden {
            return Err("adresse IP privée/loopback interdite (ALLOW_PRIVATE_URLS=false)".to_string());
        }
    }
    Ok(())
}

pub async fn cancel_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    {
        let jobs = state.jobs.read().await;
        if !jobs.contains_key(&job_id) {
            return Err((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()));
        }
    }
    state.mark_cancelled(&job_id).await;
    state
        .update_job(&job_id, |job| {
            job.status = JobStatus::Failed;
            job.current_step = "Annulée".to_string();
            job.error = Some("Tâche annulée par l'utilisateur.".to_string());
        })
        .await;

    Ok((StatusCode::OK, Json(serde_json::json!({ "cancelled": job_id }))))
}

async fn find_job_source_files(job_dir: &std::path::Path) -> (Option<String>, Option<String>) {
    let mut video_path: Option<String> = None;
    let mut subtitle_path: Option<String> = None;
    if let Ok(mut entries) = fs::read_dir(job_dir).await {
        while let Ok(Some(entry)) = entries.next_entry().await {
            let name = entry.file_name().to_string_lossy().to_string();
            if video_path.is_none()
                && (name.starts_with("upload_")
                    || name.starts_with("input_")
                    || name.starts_with("original."))
            {
                video_path = Some(entry.path().to_string_lossy().to_string());
            } else if subtitle_path.is_none() && name.starts_with("sub_") {
                subtitle_path = Some(entry.path().to_string_lossy().to_string());
            }
            if video_path.is_some() && subtitle_path.is_some() {
                break;
            }
        }
    }
    (video_path, subtitle_path)
}

pub async fn retry_job(
    State(state): State<AppState>,
    Path(job_id): Path<String>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let job = {
        let jobs = state.jobs.read().await;
        jobs.get(&job_id)
            .cloned()
            .ok_or((StatusCode::NOT_FOUND, "Tâche introuvable".to_string()))?
    };

    if matches!(
        job.status,
        JobStatus::Queued
            | JobStatus::Ingesting
            | JobStatus::SeparatingAudio
            | JobStatus::Transcribing
            | JobStatus::Translating
            | JobStatus::Synthesizing
            | JobStatus::Mixing
    ) {
        return Err((
            StatusCode::CONFLICT,
            "La tâche est déjà en cours d'exécution.".to_string(),
        ));
    }

    state.clear_cancelled(&job_id).await;
    state
        .update_job(&job_id, |j| {
            j.status = JobStatus::Queued;
            j.progress = 0;
            j.error = None;
            j.current_step = "Relance de la tâche...".to_string();
        })
        .await;

    if !job.segments.is_empty() {
        let synth_req = WorkerSynthesizeRequest {
            job_id: job.id.clone(),
            target_lang: job.target_lang.clone(),
            speakers: job.speakers.clone(),
            segments: job.segments.clone(),
            tts_engine: job.tts_engine.clone(),
            neutts_model: job.neutts_model.clone(),
            kokoro_voice: job.kokoro_voice.clone(),
            supertonic_voice: job.supertonic_voice.clone(),
            max_speedup_ratio: job.max_speedup_ratio,
            ducking_db: job.ducking_db,
            burn_subtitles: job.burn_subtitles,
            pronunciation_lexicon: job.pronunciation_lexicon.clone(),
        };
        let state_clone = state.clone();
        let job_id_clone = job.id.clone();
        tokio::spawn(async move {
            run_synthesize_pipeline(state_clone, job_id_clone, synth_req).await;
        });
    } else {
        let job_dir = state.config.media_dir.join(&job.id);
        let (video_path, subtitle_path) = find_job_source_files(&job_dir).await;
        if job.source_url.is_none() && video_path.is_none() {
            return Err((
                StatusCode::BAD_REQUEST,
                "Impossible de relancer : aucune source vidéo ou URL disponible.".to_string(),
            ));
        }
        let cookies_path = load_persisted_cookie(&state.config.media_dir)
            .await
            .map(|p| p.to_string_lossy().to_string());
        let analyze_req = WorkerAnalyzeRequest {
            job_id: job.id.clone(),
            source_url: job.source_url.clone(),
            video_path,
            subtitle_path,
            cookies_path,
            user_agent: None,
            source_lang: job.source_lang.clone(),
            target_lang: job.target_lang.clone(),
            translation_provider: job.translation_provider.clone(),
            subtitles_already_translated: job.subtitles_already_translated,
            llm_base_url: None,
            llm_model: None,
            api_key: None,
            hf_token: None,
            skip_separation: job.skip_separation,
        };
        let state_clone = state.clone();
        let job_id_clone = job.id.clone();
        let auto_render = job.auto_render;
        tokio::spawn(async move {
            run_analyze_pipeline(state_clone, job_id_clone, analyze_req, auto_render).await;
        });
    }

    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "status": "retrying", "job_id": job_id }))))
}

pub async fn get_cookies_status(State(state): State<AppState>) -> impl IntoResponse {
    let path = cookie_store_path(&state.config.media_dir);
    if let Ok(meta) = fs::metadata(&path).await {
        if let Ok(modified) = meta.modified() {
            if let Ok(elapsed) = modified.elapsed() {
                if elapsed.as_secs() <= COOKIE_TTL_SECS {
                    let remaining = COOKIE_TTL_SECS.saturating_sub(elapsed.as_secs());
                    let dt: chrono::DateTime<Utc> = modified.into();
                    return Json(serde_json::json!({
                        "has_cookies": true,
                        "expires_in_secs": remaining,
                        "updated_at": dt.to_rfc3339(),
                    }));
                }
            }
        }
        let _ = fs::remove_file(&path).await;
    }
    Json(serde_json::json!({
        "has_cookies": false,
        "expires_in_secs": serde_json::Value::Null,
        "updated_at": serde_json::Value::Null,
    }))
}

pub async fn delete_cookies(
    State(state): State<AppState>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let path = cookie_store_path(&state.config.media_dir);
    if fs::try_exists(&path).await.unwrap_or(false) {
        fs::remove_file(&path)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    }
    Ok(Json(serde_json::json!({ "deleted": true })))
}

#[derive(serde::Deserialize)]
pub struct UploadCookiesRequest {
    pub cookies_txt: String,
}

pub async fn upload_cookies(
    State(state): State<AppState>,
    Json(payload): Json<UploadCookiesRequest>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let content = payload.cookies_txt.trim();
    if content.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            "Le contenu des cookies est vide.".to_string(),
        ));
    }
    if content.len() > 512 * 1024 {
        return Err((
            StatusCode::PAYLOAD_TOO_LARGE,
            "Fichier cookies trop volumineux (max 512 Ko).".to_string(),
        ));
    }
    let has_cookie_line = content
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#') && line.contains('\t'));
    if !has_cookie_line {
        return Err((
            StatusCode::BAD_REQUEST,
            "Format Netscape invalide (aucune ligne de cookie détectée).".to_string(),
        ));
    }

    let path = cookie_store_path(&state.config.media_dir);
    fs::create_dir_all(&state.config.media_dir)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    let mut file = fs::File::create(&path)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    file.write_all(content.as_bytes())
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    file.write_all(b"\n")
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(serde_json::json!({
        "saved": true,
        "has_cookies": true,
        "expires_in_secs": COOKIE_TTL_SECS,
        "updated_at": Utc::now().to_rfc3339(),
    })))
}

#[derive(serde::Deserialize, Default)]
pub struct AutoClipApiRequest {
    pub max_clips: Option<u32>,
    pub min_duration_sec: Option<f64>,
    pub max_duration_sec: Option<f64>,
    pub burn_subtitles: Option<bool>,
    pub llm_base_url: Option<String>,
    pub llm_model: Option<String>,
    pub api_key: Option<String>,
}

pub async fn autoclip_job(
    State(state): State<AppState>,
    Path(id): Path<String>,
    body: Option<Json<AutoClipApiRequest>>,
) -> Result<impl IntoResponse, (StatusCode, String)> {
    let job = {
        let jobs = state.jobs.read().await;
        jobs.get(&id)
            .cloned()
            .ok_or((StatusCode::NOT_FOUND, "Job not found".to_string()))?
    };
    let req = body.map(|b| b.0).unwrap_or_default();
    if let Some(ref base) = req.llm_base_url {
        let trimmed = base.trim();
        if !trimmed.is_empty() {
            validate_outbound_url(trimmed, state.config.allow_private_urls).map_err(|reason| {
                (
                    StatusCode::BAD_REQUEST,
                    format!("llm_base_url invalide: {reason}"),
                )
            })?;
        }
    }
    let worker_url = state.next_worker_url();
    let payload = serde_json::json!({
        "job_id": id,
        "segments": job.segments,
        "max_clips": req.max_clips.unwrap_or(3),
        "min_duration_sec": req.min_duration_sec.unwrap_or(15.0),
        "max_duration_sec": req.max_duration_sec.unwrap_or(60.0),
        "burn_subtitles": req.burn_subtitles.unwrap_or(true),
        "llm_base_url": req.llm_base_url,
        "llm_model": req.llm_model,
        "api_key": req.api_key,
    });
    let resp = state
        .http
        .post(format!("{worker_url}/autoclip"))
        .json(&payload)
        .send()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("Worker request failed: {e}")))?;
    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err((StatusCode::BAD_GATEWAY, txt));
    }
    let mut data: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, format!("Invalid worker response: {e}")))?;
    if let Some(clips) = data.get_mut("clips").and_then(|v| v.as_array_mut()) {
        for clip in clips {
            if let Some(rel) = clip.get("media_url").and_then(|v| v.as_str()) {
                let normalized = rel.trim_start_matches("/media/");
                clip["media_url"] = serde_json::json!(format!("/api/jobs/{id}/media/{normalized}"));
            }
        }
    }
    Ok(Json(data))
}

#[cfg(test)]
mod tests {
    use super::{find_job_source_files, validate_outbound_url};

    #[test]
    fn validate_outbound_url_blocks_private_and_cgnat_when_disallowed() {
        assert!(validate_outbound_url("http://127.0.0.1:8080/test", false).is_err());
        assert!(validate_outbound_url("http://localhost:11434/v1", false).is_err());
        assert!(validate_outbound_url("http://10.0.0.1/api", false).is_err());
        assert!(validate_outbound_url("http://100.64.0.1/api", false).is_err());
        assert!(validate_outbound_url("http://[::ffff:127.0.0.1]/api", false).is_err());
        assert!(validate_outbound_url("ftp://example.com/file", false).is_err());
        assert!(validate_outbound_url("https://www.youtube.com/watch?v=123", false).is_ok());
    }

    #[test]
    fn validate_outbound_url_allows_private_when_configured() {
        assert!(validate_outbound_url("http://ollama:11434/v1", true).is_ok());
        assert!(validate_outbound_url("http://127.0.0.1:11434/v1", true).is_ok());
    }

    #[tokio::test]
    async fn find_job_source_files_detects_upload_and_sub_files() {
        let dir = std::env::temp_dir().join(format!("ngom_test_{}", uuid::Uuid::new_v4()));
        tokio::fs::create_dir_all(&dir).await.unwrap();
        tokio::fs::write(dir.join("upload_video.mp4"), b"dummy").await.unwrap();
        tokio::fs::write(dir.join("sub_fr.srt"), b"1\n00:00:00,000 --> 00:00:01,000\nhi\n")
            .await
            .unwrap();

        let (video, sub) = find_job_source_files(&dir).await;
        assert!(video.as_deref().is_some_and(|p| p.ends_with("upload_video.mp4")));
        assert!(sub.as_deref().is_some_and(|p| p.ends_with("sub_fr.srt")));

        let _ = tokio::fs::remove_dir_all(&dir).await;
    }
}
