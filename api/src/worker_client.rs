use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use redis::aio::MultiplexedConnection;
use tokio::fs;
use tokio::sync::{broadcast, RwLock, Semaphore};
use tracing::{error, info, warn};

use crate::config::AppConfig;
use crate::db::SqliteStore;
use crate::models::{
    DubbingJob, JobStatus, WorkerAnalyzeRequest, WorkerAnalyzeResponse, WorkerSynthesizeRequest,
    WorkerSynthesizeResponse,
};

const REDIS_JOBS_HASH: &str = "ngom:jobs";

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub jobs: Arc<RwLock<HashMap<String, DubbingJob>>>,
    pub http: reqwest::Client,
    pub events_tx: broadcast::Sender<DubbingJob>,
    pub redis_conn: Option<MultiplexedConnection>,
    pub sqlite: Option<SqliteStore>,
    pub job_semaphore: Arc<Semaphore>,
    pub worker_rr: Arc<AtomicUsize>,
    pub cancelled_jobs: Arc<RwLock<HashSet<String>>>,
}

impl AppState {
    pub async fn new(config: AppConfig) -> Self {
        let sqlite = match SqliteStore::open(&config.sqlite_path) {
            Ok(store) => {
                info!("SQLite persistence ready at {:?}", config.sqlite_path);
                Some(store)
            }
            Err(e) => {
                warn!("SQLite init failed ({}); falling back to job.json/Redis.", e);
                None
            }
        };

        let mut jobs = if let Some(ref store) = sqlite {
            store.load_all().await
        } else {
            HashMap::new()
        };

        let disk_jobs = Self::load_jobs_from_disk(&config.media_dir).await;
        for (id, job) in disk_jobs {
            if !jobs.contains_key(&id) {
                if let Some(ref store) = sqlite {
                    if let Ok(json) = serde_json::to_string(&job) {
                        store.upsert_job(&job, json).await;
                    }
                }
                jobs.insert(id, job);
            }
        }

        let redis_conn = if let Some(ref url) = config.redis_url {
            match redis::Client::open(url.as_str()) {
                Ok(client) => match client.get_multiplexed_async_connection().await {
                    Ok(mut con) => {
                        info!("Connected to Redis at {}", url);
                        if let Ok(entries) = redis::cmd("HGETALL")
                            .arg(REDIS_JOBS_HASH)
                            .query_async::<HashMap<String, String>>(&mut con)
                            .await
                        {
                            for (id, raw) in entries {
                                if let Ok(job) = serde_json::from_str::<DubbingJob>(&raw) {
                                    jobs.entry(id).or_insert(job);
                                }
                            }
                        }
                        Some(con)
                    }
                    Err(e) => {
                        warn!("Redis connection failed ({}); using SQLite/disk persistence.", e);
                        None
                    }
                },
                Err(e) => {
                    warn!("Invalid REDIS_URL ({}); using SQLite/disk persistence.", e);
                    None
                }
            }
        } else {
            None
        };

        let mut recovered = 0usize;
        for job in jobs.values_mut() {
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
                job.status = JobStatus::Failed;
                job.error = Some("Tâche interrompue par un redémarrage du serveur.".to_string());
                job.current_step = "Interrompu (redémarrage)".to_string();
                job.updated_at = Utc::now();
                if let Some(ref store) = sqlite {
                    if let Ok(json) = serde_json::to_string(job) {
                        store.upsert_job(job, json).await;
                    }
                }
                recovered += 1;
            }
        }
        if recovered > 0 {
            warn!("Marked {} interrupted in-flight job(s) as failed on startup", recovered);
        }

        info!(
            "Loaded {} existing dubbing job(s); max_concurrent_jobs={}, workers={:?}",
            jobs.len(),
            config.max_concurrent_jobs,
            config.worker_urls
        );
        let (events_tx, _) = broadcast::channel(128);
        let max_concurrent = config.max_concurrent_jobs.max(1);
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(7200))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            config,
            jobs: Arc::new(RwLock::new(jobs)),
            http,
            events_tx,
            redis_conn,
            sqlite,
            job_semaphore: Arc::new(Semaphore::new(max_concurrent)),
            worker_rr: Arc::new(AtomicUsize::new(0)),
            cancelled_jobs: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    pub async fn mark_cancelled(&self, job_id: &str) {
        self.cancelled_jobs.write().await.insert(job_id.to_string());
    }

    pub async fn clear_cancelled(&self, job_id: &str) {
        self.cancelled_jobs.write().await.remove(job_id);
    }

    pub async fn is_cancelled(&self, job_id: &str) -> bool {
        self.cancelled_jobs.read().await.contains(job_id)
    }

    pub fn next_worker_url(&self) -> &str {
        let idx = self.worker_rr.fetch_add(1, Ordering::Relaxed);
        &self.config.worker_urls[idx % self.config.worker_urls.len()]
    }

    async fn load_jobs_from_disk(media_dir: &Path) -> HashMap<String, DubbingJob> {
        let mut map = HashMap::new();
        let Ok(mut entries) = fs::read_dir(media_dir).await else {
            return map;
        };
        while let Ok(Some(entry)) = entries.next_entry().await {
            let job_file = entry.path().join("job.json");
            if let Ok(content) = fs::read_to_string(&job_file).await {
                match serde_json::from_str::<DubbingJob>(&content) {
                    Ok(job) => {
                        map.insert(job.id.clone(), job);
                    }
                    Err(e) => {
                        warn!("Ignoring invalid job file {:?}: {}", job_file, e);
                    }
                }
            }
        }
        map
    }

    pub async fn persist_job(&self, job: &DubbingJob) {
        let job_dir = self.config.media_dir.join(&job.id);
        if let Err(e) = fs::create_dir_all(&job_dir).await {
            warn!("Failed to create job dir {:?}: {}", job_dir, e);
            return;
        }
        let job_file = job_dir.join("job.json");
        if let Ok(json) = serde_json::to_string_pretty(job) {
            if let Err(e) = fs::write(&job_file, &json).await {
                warn!("Failed to persist {:?}: {}", job_file, e);
            }
            if let Some(ref store) = self.sqlite {
                store.upsert_job(job, json.clone()).await;
            }
            if let Some(ref con) = self.redis_conn {
                let mut con = con.clone();
                if let Err(e) = redis::cmd("HSET")
                    .arg(REDIS_JOBS_HASH)
                    .arg(&job.id)
                    .arg(&json)
                    .exec_async(&mut con)
                    .await
                {
                    warn!("Failed to persist job {} to Redis: {}", job.id, e);
                }
            }
        }
    }

    pub async fn remove_job_from_storage(&self, job_id: &str) {
        if let Some(ref store) = self.sqlite {
            store.delete_job(job_id).await;
        }
        if let Some(ref con) = self.redis_conn {
            let mut con = con.clone();
            let _ = redis::cmd("HDEL")
                .arg(REDIS_JOBS_HASH)
                .arg(job_id)
                .exec_async(&mut con)
                .await;
        }
    }

    pub async fn insert_job(&self, job: DubbingJob) {
        self.persist_job(&job).await;
        let mut jobs = self.jobs.write().await;
        jobs.insert(job.id.clone(), job.clone());
        let _ = self.events_tx.send(job);
    }

    pub async fn update_job<F>(&self, job_id: &str, f: F)
    where
        F: FnOnce(&mut DubbingJob),
    {
        if self.is_cancelled(job_id).await {
            return;
        }
        let updated = {
            let mut jobs = self.jobs.write().await;
            if let Some(job) = jobs.get_mut(job_id) {
                f(job);
                job.updated_at = Utc::now();
                Some(job.clone())
            } else {
                None
            }
        };
        if let Some(job) = updated {
            self.persist_job(&job).await;
            let _ = self.events_tx.send(job);
        }
    }
}

pub async fn run_analyze_pipeline(
    state: AppState,
    job_id: String,
    req: WorkerAnalyzeRequest,
    auto_render: bool,
) {
    if state.is_cancelled(&job_id).await {
        return;
    }
    if state.job_semaphore.available_permits() == 0 {
        state
            .update_job(&job_id, |job| {
                job.status = JobStatus::Queued;
                job.progress = 5;
                job.current_step =
                    "En file d'attente (autre transcription en cours)...".to_string();
            })
            .await;
    }

    let permit = state.job_semaphore.clone().acquire_owned().await.ok();
    if state.is_cancelled(&job_id).await {
        drop(permit);
        return;
    }

    state
        .update_job(&job_id, |job| {
            job.status = JobStatus::Ingesting;
            job.progress = 15;
            job.current_step =
                "Extraction vidéo/audio, séparation Demucs et transcription...".to_string();
        })
        .await;

    let worker_base = state.next_worker_url().to_string();
    let analyze_url = format!("{}/analyze", worker_base);
    info!("Dispatching analyze request for job {} to {}", job_id, analyze_url);

    let res = state.http.post(&analyze_url).json(&req).send().await;
    drop(permit);

    match res {
        Ok(resp) if resp.status().is_success() => {
            match resp.json::<WorkerAnalyzeResponse>().await {
                Ok(data) => {
                    let speakers = data.speakers.clone();
                    let segments = data.segments.clone();
                    let (
                        target_lang,
                        tts_engine,
                        neutts_model,
                        kokoro_voice,
                        supertonic_voice,
                        max_speedup_ratio,
                        ducking_db,
                        burn_subtitles,
                        pronunciation_lexicon,
                    ) = {
                        let jobs = state.jobs.read().await;
                        jobs.get(&job_id)
                            .map(|j| {
                                (
                                    j.target_lang.clone(),
                                    j.tts_engine.clone(),
                                    j.neutts_model.clone(),
                                    j.kokoro_voice.clone(),
                                    j.supertonic_voice.clone(),
                                    j.max_speedup_ratio,
                                    j.ducking_db,
                                    j.burn_subtitles,
                                    j.pronunciation_lexicon.clone(),
                                )
                            })
                            .unwrap_or_else(|| ("fr".to_string(), None, None, None, None, None, None, false, None))
                    };

                    state
                        .update_job(&job_id, |job| {
                            job.speakers = data.speakers;
                            job.segments = data.segments;
                            job.original_video_url =
                                Some(format!("/api/jobs/{}/media/{}", job_id, data.original_video_rel));
                            job.status = JobStatus::ReadyForReview;
                            job.progress = 60;
                            job.current_step =
                                "Analyse terminée. Prêt pour validation ou rendu final.".to_string();
                        })
                        .await;

                    if auto_render {
                        let synth_req = WorkerSynthesizeRequest {
                            job_id: job_id.clone(),
                            target_lang,
                            speakers,
                            segments,
                            tts_engine,
                            neutts_model,
                            kokoro_voice,
                            supertonic_voice,
                            max_speedup_ratio,
                            ducking_db,
                            burn_subtitles,
                            pronunciation_lexicon,
                        };
                        run_synthesize_pipeline(state, job_id, synth_req).await;
                    }
                }
                Err(e) => {
                    error!("Failed to parse worker analyze response: {}", e);
                    state
                        .update_job(&job_id, |job| {
                            job.status = JobStatus::Failed;
                            job.error = Some(format!("Erreur de décodage worker: {}", e));
                        })
                        .await;
                }
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            error!("Worker analyze returned {}: {}", status, body);
            state
                .update_job(&job_id, |job| {
                    job.status = JobStatus::Failed;
                    job.error = Some(format!("Erreur worker ({}): {}", status, body));
                })
                .await;
        }
        Err(e) => {
            error!("Failed to reach worker: {}", e);
            state
                .update_job(&job_id, |job| {
                    job.status = JobStatus::Failed;
                    job.error = Some(format!("Worker IA inaccessible: {}", e));
                })
                .await;
        }
    }
}

pub async fn run_synthesize_pipeline(
    state: AppState,
    job_id: String,
    req: WorkerSynthesizeRequest,
) {
    let permit = state.job_semaphore.clone().acquire_owned().await.ok();

    if state.is_cancelled(&job_id).await {
        return;
    }

    state
        .update_job(&job_id, |job| {
            job.status = JobStatus::Synthesizing;
            job.progress = 75;
            job.current_step = "Synthèse vocale et mixage audio/vidéo...".to_string();
        })
        .await;

    let worker_base = state.next_worker_url().to_string();
    let synth_url = format!("{}/synthesize", worker_base);
    info!("Dispatching synthesize request for job {} to {}", job_id, synth_url);

    let res = state.http.post(&synth_url).json(&req).send().await;
    drop(permit);

    if state.is_cancelled(&job_id).await {
        return;
    }

    match res {
        Ok(resp) if resp.status().is_success() => {
            match resp.json::<WorkerSynthesizeResponse>().await {
                Ok(data) => {
                    state
                        .update_job(&job_id, |job| {
                            job.segments = data.segments;
                            job.dubbed_video_url =
                                Some(format!("/api/jobs/{}/media/{}", job_id, data.dubbed_video_rel));
                            job.audio_wav_url =
                                Some(format!("/api/jobs/{}/media/{}", job_id, data.audio_wav_rel));
                            job.subtitle_srt_url =
                                Some(format!("/api/jobs/{}/media/{}", job_id, data.subtitle_srt_rel));
                            job.status = JobStatus::Completed;
                            job.progress = 100;
                            job.current_step = "Doublage vidéo terminé !".to_string();
                        })
                        .await;
                }
                Err(e) => {
                    error!("Failed to parse worker synthesize response: {}", e);
                    state
                        .update_job(&job_id, |job| {
                            job.status = JobStatus::Failed;
                            job.error = Some(format!("Erreur de décodage rendu: {}", e));
                        })
                        .await;
                }
            }
        }
        Ok(resp) => {
            let status = resp.status();
            let body = resp.text().await.unwrap_or_default();
            error!("Worker synthesize returned {}: {}", status, body);
            state
                .update_job(&job_id, |job| {
                    job.status = JobStatus::Failed;
                    job.error = Some(format!("Erreur rendu ({}): {}", status, body));
                })
                .await;
        }
        Err(e) => {
            error!("Failed to reach worker for synthesize: {}", e);
            state
                .update_job(&job_id, |job| {
                    job.status = JobStatus::Failed;
                    job.error = Some(format!("Worker IA inaccessible: {}", e));
                })
                .await;
        }
    }
}
