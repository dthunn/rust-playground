//! Storage layer. The service only talks to the `UserRepository` trait;
//! `PgUserRepository` is the production impl and `InMemoryUserRepository`
//! is a dependency-free stand-in for tests.

mod in_memory;
mod postgres;

pub use in_memory::InMemoryUserRepository;
pub use postgres::PgUserRepository;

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
