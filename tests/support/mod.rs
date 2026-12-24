//! Test helpers: a throwaway Postgres database per test.

use diesel_async::{AsyncConnection, AsyncPgConnection, RunQueryDsl};
use rust_playground::{
    config::DatabaseConfig,
    db::{self, DbPool},
};
use uuid::Uuid;

/// A freshly created, fully migrated database, dropped when this goes out of
/// scope. Each test gets its own, so tests run in parallel without sharing rows.
///
/// The server comes from `TEST_DATABASE_URL`, falling back to `DATABASE_URL`
/// (both may be set in `.env`). Only its host and credentials are used.
pub struct TestDb {
    pub pool: DbPool,
    name: String,
    admin_url: String,
}

impl TestDb {
    pub async fn new() -> Self {
        let _ = dotenvy::dotenv();
        let base = std::env::var("TEST_DATABASE_URL")
            .or_else(|_| std::env::var("DATABASE_URL"))
            .expect("set TEST_DATABASE_URL or DATABASE_URL (e.g. in .env) to run Postgres tests");

        let name = format!("rust_playground_test_{}", Uuid::new_v4().simple());
        let admin_url = with_database(&base, "postgres");
        let url = with_database(&base, &name);

        let mut admin = AsyncPgConnection::establish(&admin_url)
            .await
            .expect("connect to the Postgres admin database");
        diesel::sql_query(format!(r#"CREATE DATABASE "{name}""#))
            .execute(&mut admin)
            .await
            .expect("create test database");

        db::run_migrations(&url).await.expect("run migrations");
        let pool = db::connect(&DatabaseConfig {
            url,
            max_connections: 5,
            acquire_timeout_secs: 5,
            run_migrations: false,
        })
        .await
        .expect("connect to test database");

        Self {
            pool,
            name,
            admin_url,
        }
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        // Drop can't be async, and we may be inside a runtime, so do the
        // cleanup on a separate thread with its own small runtime.
        let (name, admin_url) = (self.name.clone(), self.admin_url.clone());
        let result = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(async move {
                    let mut admin = AsyncPgConnection::establish(&admin_url).await?;
                    diesel::sql_query(format!(r#"DROP DATABASE IF EXISTS "{name}" WITH (FORCE)"#))
                        .execute(&mut admin)
                        .await
                        .map(|_| ())
                        .map_err(Into::<Box<dyn std::error::Error + Send + Sync>>::into)
                })
        })
        .join();
        if let Ok(Err(e)) | Err(e) = result.map_err(|_| "cleanup thread panicked".into()) {
            eprintln!("warning: could not drop test database {}: {e}", self.name);
        }
    }
}

/// Swaps the database name in a `postgres://user:pass@host:port/db?params` URL.
fn with_database(url: &str, db: &str) -> String {
    let (base, query) = match url.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (url, None),
    };
    let scheme_end = base.find("://").map_or(0, |i| i + 3);
    let host_part = match base[scheme_end..].find('/') {
        Some(i) => &base[..scheme_end + i],
        None => base,
    };
    match query {
        Some(q) => format!("{host_part}/{db}?{q}"),
        None => format!("{host_part}/{db}"),
    }
}
