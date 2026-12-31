use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection};
use tracing::warn;

use crate::models::DubbingJob;

#[derive(Clone)]
pub struct SqliteStore {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteStore {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            CREATE TABLE IF NOT EXISTS jobs (
                id TEXT PRIMARY KEY,
                status TEXT NOT NULL,
                title TEXT NOT NULL,
                source_lang TEXT NOT NULL,
                target_lang TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                data_json TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_jobs_created_at ON jobs(created_at DESC);
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );
            ",
        )?;
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub async fn get_settings(&self) -> Option<serde_json::Value> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let guard = conn.lock().ok()?;
            let mut stmt = guard
                .prepare("SELECT value_json FROM settings WHERE key = 'ui_preferences'")
                .ok()?;
            let raw: String = stmt.query_row([], |row| row.get(0)).ok()?;
            serde_json::from_str::<serde_json::Value>(&raw).ok()
        })
        .await
        .ok()
        .flatten()
    }

    pub async fn save_settings(&self, value: serde_json::Value) -> Result<(), String> {
        let conn = self.conn.clone();
        let raw = serde_json::to_string(&value).map_err(|e| e.to_string())?;
        let now = chrono::Utc::now().to_rfc3339();
        tokio::task::spawn_blocking(move || {
            let guard = conn.lock().map_err(|e| e.to_string())?;
            guard
                .execute(
                    "INSERT OR REPLACE INTO settings (key, value_json, updated_at) VALUES ('ui_preferences', ?1, ?2)",
                    params![raw, now],
                )
                .map_err(|e| e.to_string())?;
            Ok(())
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn load_all(&self) -> HashMap<String, DubbingJob> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || {
            let mut map = HashMap::new();
            let guard = match conn.lock() {
                Ok(g) => g,
                Err(e) => {
                    warn!("SQLite mutex poisoned: {}", e);
                    return map;
                }
            };
            let mut stmt = match guard.prepare("SELECT id, data_json FROM jobs") {
                Ok(s) => s,
                Err(e) => {
                    warn!("SQLite prepare load_all failed: {}", e);
                    return map;
                }
            };
            let rows = match stmt.query_map([], |row| {
                let id: String = row.get(0)?;
                let raw: String = row.get(1)?;
                Ok((id, raw))
            }) {
                Ok(r) => r,
                Err(e) => {
                    warn!("SQLite query_map failed: {}", e);
                    return map;
                }
            };
            for item in rows.flatten() {
                if let Ok(job) = serde_json::from_str::<DubbingJob>(&item.1) {
                    map.insert(item.0, job);
                }
            }
            map
        })
        .await
        .unwrap_or_default()
    }

    pub async fn upsert_job(&self, job: &DubbingJob, data_json: String) {
        let conn = self.conn.clone();
        let id = job.id.clone();
        let status = serde_json::to_value(&job.status)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| "unknown".to_string());
        let title = job
            .source_url
            .clone()
            .unwrap_or_else(|| job.source_type.clone());
        let source_lang = job.source_lang.clone();
        let target_lang = job.target_lang.clone();
        let created_at = job.created_at.to_rfc3339();
        let updated_at = job.updated_at.to_rfc3339();

        let _ = tokio::task::spawn_blocking(move || {
            let Ok(guard) = conn.lock() else {
                warn!("SQLite mutex poisoned on upsert");
                return;
            };
            if let Err(e) = guard.execute(
                "INSERT OR REPLACE INTO jobs (id, status, title, source_lang, target_lang, created_at, updated_at, data_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, status, title, source_lang, target_lang, created_at, updated_at, data_json],
            ) {
                warn!("SQLite upsert_job failed for {}: {}", id, e);
            }
        })
        .await;
    }

    pub async fn delete_job(&self, job_id: &str) {
        let conn = self.conn.clone();
        let id = job_id.to_string();
        let _ = tokio::task::spawn_blocking(move || {
            let Ok(guard) = conn.lock() else {
                return;
            };
            if let Err(e) = guard.execute("DELETE FROM jobs WHERE id = ?1", params![id]) {
                warn!("SQLite delete_job failed for {}: {}", id, e);
            }
        })
        .await;
    }
}
