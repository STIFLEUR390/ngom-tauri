use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub port: u16,
    pub media_dir: PathBuf,
    pub sqlite_path: PathBuf,
    pub worker_urls: Vec<String>,
    pub max_concurrent_jobs: usize,
    pub redis_url: Option<String>,
    pub default_translation_provider: String,
    pub allow_private_urls: bool,
    pub sentry_dsn: Option<String>,
    pub sentry_environment: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let media_dir = PathBuf::from(
            env::var("MEDIA_DIR").unwrap_or_else(|_| "/data/media".to_string()),
        );
        let sqlite_path = env::var("SQLITE_PATH")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| media_dir.join("ngom.db"));
        let fallback_worker = env::var("WORKER_URL")
            .unwrap_or_else(|_| "http://localhost:8000".to_string());
        let worker_urls: Vec<String> = env::var("WORKER_URLS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().trim_end_matches('/').to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![fallback_worker.trim_end_matches('/').to_string()]);
        let max_concurrent_jobs = env::var("MAX_CONCURRENT_JOBS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|&n| n > 0)
            .unwrap_or_else(|| worker_urls.len().max(1));
        let allow_private_urls = env::var("ALLOW_PRIVATE_URLS")
            .map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no"))
            .unwrap_or(true);
        Self {
            port: env::var("PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(8080),
            media_dir,
            sqlite_path,
            worker_urls,
            max_concurrent_jobs,
            redis_url: env::var("REDIS_URL").ok().filter(|s| !s.trim().is_empty()),
            default_translation_provider: env::var("TRANSLATION_PROVIDER")
                .unwrap_or_else(|_| "local".to_string()),
            allow_private_urls,
            sentry_dsn: Some(
                env::var("SENTRY_DSN")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| {
                        "https://997458c072cf44dd812335e6545a4cca@rustrak-api.applix.fr/14"
                            .to_string()
                    }),
            ),
            sentry_environment: env::var("SENTRY_ENVIRONMENT")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "production".to_string()),
        }
    }
}
