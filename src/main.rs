use rust_playground::{
    app,
    config::{Config, DatabaseConfig},
    db,
    state::AppState,
    telemetry,
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Load `.env` for local development. Missing file is fine; real
    // environment variables always win.
    let _ = dotenvy::dotenv();
    telemetry::init();

    let config = Config::from_env()?;
    let db_config = DatabaseConfig::from_env()?;
    tracing::info!(?config, ?db_config, "configuration loaded");

    if db_config.run_migrations {
        db::run_migrations(&db_config.url).await?;
    }
    let pool = db::connect(&db_config).await?;
    let state = AppState::postgres(pool);
    let app = app::build(state, &config);

    let listener = TcpListener::bind(config.addr()).await?;
    tracing::info!(addr = %listener.local_addr()?, "server listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    tracing::info!("server shut down cleanly");
    Ok(())
}

/// Resolves on Ctrl+C or SIGTERM (what Docker/Kubernetes send on stop).
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("shutdown signal received");
}
