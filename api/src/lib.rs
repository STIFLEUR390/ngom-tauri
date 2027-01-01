pub mod asr;
pub mod config;
pub mod db;
pub mod models;
pub mod routes;
pub mod worker_client;

use std::net::SocketAddr;

use axum::extract::{DefaultBodyLimit, Request};
use axum::routing::{get, patch, post};
use axum::Router;
use sentry::integrations::tower::{NewSentryLayer, SentryHttpLayer};
use tower_http::cors::CorsLayer;
use tower_http::trace::TraceLayer;
use tracing::info;

use crate::config::AppConfig;
use crate::worker_client::AppState;

pub async fn start_server(config: AppConfig, bind_ip: [u8; 4]) -> anyhow::Result<()> {
    tokio::fs::create_dir_all(&config.media_dir).await?;

    let port = config.port;
    let state = AppState::new(config).await;

    let cors = {
        use axum::http::header::{AUTHORIZATION, CONTENT_TYPE};
        use axum::http::{HeaderValue, Method};
        use tower_http::cors::AllowOrigin;

        let extra_origins: Vec<String> = std::env::var("CORS_ALLOWED_ORIGINS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();

        CorsLayer::new()
            .allow_origin(AllowOrigin::predicate(move |origin: &HeaderValue, _| {
                let Ok(s) = origin.to_str() else {
                    return false;
                };
                if extra_origins.iter().any(|allowed| allowed == s) {
                    return true;
                }
                s == "tauri://localhost"
                    || s == "http://tauri.localhost"
                    || s == "https://tauri.localhost"
                    || s.starts_with("http://localhost:")
                    || s == "http://localhost"
                    || s.starts_with("http://127.0.0.1:")
                    || s == "http://127.0.0.1"
            }))
            .allow_methods([
                Method::GET,
                Method::POST,
                Method::PUT,
                Method::PATCH,
                Method::DELETE,
                Method::OPTIONS,
            ])
            .allow_headers([CONTENT_TYPE, AUTHORIZATION])
    };

    let app = Router::new()
        .route("/health", get(routes::health))
        .route("/internal/asr", post(asr::transcribe_handler))
        .route("/api/jobs", get(routes::list_jobs).post(routes::create_job))
        .route(
            "/api/jobs/:id",
            get(routes::get_job).delete(routes::delete_job),
        )
        .route("/api/jobs/:id/events", get(routes::job_events))
        .route("/api/jobs/:id/segments", patch(routes::update_segments))
        .route(
            "/api/jobs/:id/segments/:seg_id/regenerate",
            post(routes::regenerate_segment),
        )
        .route("/api/jobs/:id/render", post(routes::trigger_render))
        .route("/api/jobs/:id/autoclip", post(routes::autoclip_job))
        .route("/api/jobs/:id/cancel", post(routes::cancel_job))
        .route("/api/jobs/:id/retry", post(routes::retry_job))
        .route("/api/jobs/:id/media/*path", get(routes::serve_media))
        .route("/api/setup/warmup", post(routes::warmup))
        .route(
            "/api/cookies",
            get(routes::get_cookies_status)
                .post(routes::upload_cookies)
                .delete(routes::delete_cookies),
        )
        .route(
            "/api/settings",
            get(routes::get_settings).put(routes::save_settings),
        )
        // Allow large video uploads (up to 2 GB)
        .layer(DefaultBodyLimit::max(2 * 1024 * 1024 * 1024))
        .layer(cors)
        .layer(TraceLayer::new_for_http())
        .layer(SentryHttpLayer::new().enable_transaction())
        .layer(NewSentryLayer::<Request>::new_from_top())
        .with_state(state);

    let addr = SocketAddr::from((bind_ip, port));
    info!("Ngom Rust API listening on {}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
