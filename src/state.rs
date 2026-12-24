use std::sync::Arc;

use crate::{
    db::{self, DbPool},
    repository::{InMemoryUserRepository, PgUserRepository},
    service::UserService,
};

/// Shared state handed to every handler. Cheap to clone (it's all `Arc`s).
#[derive(Clone)]
pub struct AppState {
    pub users: UserService,
    /// `None` when running on the in-memory store.
    db: Option<DbPool>,
}

impl AppState {
    /// Production wiring: every repository talks to Postgres.
    pub fn postgres(pool: DbPool) -> Self {
        Self {
            users: UserService::new(Arc::new(PgUserRepository::new(pool.clone()))),
            db: Some(pool),
        }
    }

    /// Database-free wiring, for tests and quick local runs.
    pub fn in_memory() -> Self {
        Self {
            users: UserService::new(Arc::new(InMemoryUserRepository::new())),
            db: None,
        }
    }

    /// Whether every backing service is reachable.
    pub async fn check_ready(&self) -> Result<(), String> {
        match &self.db {
            Some(pool) => db::ping(pool).await,
            None => Ok(()),
        }
    }
}
