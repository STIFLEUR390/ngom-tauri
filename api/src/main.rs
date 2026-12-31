use ngom_api::config::AppConfig;
use sentry::integrations::tracing::{LogLayer, SpanLayer};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::prelude::*;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = AppConfig::from_env();

    let mut sentry_opts = sentry::ClientOptions::new().traces_sample_rate(0.2);
    sentry_opts.release = sentry::release_name!();
    sentry_opts.environment = Some(config.sentry_environment.clone().into());
    let _sentry_guard = sentry::init((config.sentry_dsn.clone(), sentry_opts));

    let env_filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::registry()
        .with(env_filter)
        .with(tracing_subscriber::fmt::layer())
        .with(SpanLayer::new().with_filter(LevelFilter::INFO))
        .with(LogLayer::new().with_filter(LevelFilter::INFO))
        .init();

    ngom_api::start_server(config, [0, 0, 0, 0]).await
}
