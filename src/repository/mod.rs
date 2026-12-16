//! Storage layer. The service only talks to the `UserRepository` trait, so
//! swapping the in-memory store for Postgres (e.g. via sqlx) means writing one
//! new impl and changing one line in `AppState`. Nothing else moves.

mod in_memory;

pub use in_memory::InMemoryUserRepository;

use async_trait::async_trait;
use thiserror::Error;
use uuid::Uuid;

use crate::domain::user::User;

#[derive(Debug, Error)]
pub enum RepoError {
    #[error("record not found")]
    NotFound,

    #[error("{0}")]
    Conflict(String),

    /// The backing store failed (connection dropped, timeout, ...).
    #[error("storage unavailable: {0}")]
    Unavailable(String),
}

pub type RepoResult<T> = Result<T, RepoError>;

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn create(&self, user: User) -> RepoResult<User>;
    async fn get(&self, id: Uuid) -> RepoResult<User>;
    async fn list(&self, limit: usize, offset: usize) -> RepoResult<(Vec<User>, usize)>;
    async fn update(&self, user: User) -> RepoResult<User>;
    async fn delete(&self, id: Uuid) -> RepoResult<()>;
}
