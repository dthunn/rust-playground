//! Postgres connection pool and migrations, built on `diesel-async` (pure Rust,
//! no libpq needed at runtime) with a `bb8` pool.

pub mod schema;

use std::time::Duration;

use diesel::Connection;
use diesel_async::{
    AsyncPgConnection,
    async_connection_wrapper::AsyncConnectionWrapper,
    pooled_connection::{AsyncDieselConnectionManager, bb8},
};
use diesel_migrations::{EmbeddedMigrations, MigrationHarness, embed_migrations};
use thiserror::Error;

use crate::config::DatabaseConfig;

pub type DbPool = bb8::Pool<AsyncPgConnection>;

/// Migrations compiled into the binary, so a deploy is a single artifact.
pub const MIGRATIONS: EmbeddedMigrations = embed_migrations!("migrations");

/// Arbitrary but fixed key for the Postgres advisory lock that stops two app
/// instances from running migrations at the same time.
const MIGRATION_LOCK_KEY: i64 = 0x7275_7374_5f70_6c79;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("could not build connection pool: {0}")]
    Pool(String),

    #[error("migration failed: {0}")]
    Migration(String),
}

/// Builds the pool and checks one connection up front, so a bad
/// `DATABASE_URL` fails at startup instead of on the first request.
pub async fn connect(config: &DatabaseConfig) -> Result<DbPool, DbError> {
    let manager = AsyncDieselConnectionManager::<AsyncPgConnection>::new(&config.url);
    let pool = bb8::Pool::builder()
        .max_size(config.max_connections)
        .min_idle(Some(1))
        .connection_timeout(Duration::from_secs(config.acquire_timeout_secs))
        // Recycle connections periodically so server-side memory and
        // failovers don't leave long-lived stale connections around.
        .max_lifetime(Some(Duration::from_secs(30 * 60)))
        .idle_timeout(Some(Duration::from_secs(10 * 60)))
        .build(manager)
        .await
        .map_err(|e| DbError::Pool(e.to_string()))?;

    ping(&pool).await.map_err(DbError::Pool)?;
    Ok(pool)
}

/// Round-trips a trivial query. Used at startup and by the readiness probe.
pub async fn ping(pool: &DbPool) -> Result<(), String> {
    use diesel_async::RunQueryDsl;

    let mut conn = pool.get().await.map_err(|e| e.to_string())?;
    diesel::sql_query("SELECT 1")
        .execute(&mut conn)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Applies any pending migrations on a dedicated connection.
///
/// Diesel's migration runner is synchronous, so it runs on a blocking thread
/// through `AsyncConnectionWrapper`. A session-level advisory lock serialises
/// concurrent runs (e.g. several replicas starting at once); it is released
/// when the connection closes, even if the process dies mid-migration.
pub async fn run_migrations(database_url: &str) -> Result<(), DbError> {
    let url = database_url.to_owned();
    tokio::task::spawn_blocking(move || -> Result<Vec<String>, DbError> {
        use diesel::RunQueryDsl;

        let err = |e: &dyn std::fmt::Display| DbError::Migration(e.to_string());

        let mut conn =
            AsyncConnectionWrapper::<AsyncPgConnection>::establish(&url).map_err(|e| err(&e))?;
        diesel::sql_query(format!("SELECT pg_advisory_lock({MIGRATION_LOCK_KEY})"))
            .execute(&mut conn)
            .map_err(|e| err(&e))?;

        let applied = conn
            .run_pending_migrations(MIGRATIONS)
            .map(|versions| versions.iter().map(ToString::to_string).collect())
            .map_err(|e| err(&e));

        // Best effort: closing the connection releases the lock anyway.
        let _ = diesel::sql_query(format!("SELECT pg_advisory_unlock({MIGRATION_LOCK_KEY})"))
            .execute(&mut conn);
        applied
    })
    .await
    .map_err(|e| DbError::Migration(format!("migration task panicked: {e}")))?
    .map(|applied| {
        if applied.is_empty() {
            tracing::info!("database schema is up to date");
        } else {
            tracing::info!(?applied, "applied database migrations");
        }
    })
}
