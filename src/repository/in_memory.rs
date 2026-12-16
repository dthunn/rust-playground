use std::collections::HashMap;

use async_trait::async_trait;
use tokio::sync::RwLock;
use uuid::Uuid;

use super::{RepoError, RepoResult, UserRepository};
use crate::domain::user::User;

/// A stand-in for a real database: a `HashMap` behind an async `RwLock`.
/// It enforces the same unique-email rule a DB index would.
#[derive(Default)]
pub struct InMemoryUserRepository {
    inner: RwLock<Store>,
}

#[derive(Default)]
struct Store {
    /// Each row keeps an insertion sequence number, like a DB's auto-increment
    /// column, so listing order is stable even when timestamps tie.
    rows: HashMap<Uuid, (u64, User)>,
    next_seq: u64,
}

impl Store {
    fn email_taken(&self, email: &str, except: Option<Uuid>) -> bool {
        self.rows
            .values()
            .any(|(_, u)| u.email == email && Some(u.id) != except)
    }
}

impl InMemoryUserRepository {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl UserRepository for InMemoryUserRepository {
    async fn create(&self, user: User) -> RepoResult<User> {
        let mut store = self.inner.write().await;
        if store.email_taken(&user.email, None) {
            return Err(RepoError::Conflict("email already in use".into()));
        }
        let seq = store.next_seq;
        store.next_seq += 1;
        store.rows.insert(user.id, (seq, user.clone()));
        Ok(user)
    }

    async fn get(&self, id: Uuid) -> RepoResult<User> {
        self.inner
            .read()
            .await
            .rows
            .get(&id)
            .map(|(_, u)| u.clone())
            .ok_or(RepoError::NotFound)
    }

    async fn list(&self, limit: usize, offset: usize) -> RepoResult<(Vec<User>, usize)> {
        let store = self.inner.read().await;
        let total = store.rows.len();

        let mut all: Vec<&(u64, User)> = store.rows.values().collect();
        all.sort_by_key(|(seq, _)| *seq);

        let page = all
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, u)| u.clone())
            .collect();
        Ok((page, total))
    }

    async fn update(&self, user: User) -> RepoResult<User> {
        let mut store = self.inner.write().await;
        if store.email_taken(&user.email, Some(user.id)) {
            return Err(RepoError::Conflict("email already in use".into()));
        }
        let (_, row) = store.rows.get_mut(&user.id).ok_or(RepoError::NotFound)?;
        *row = user.clone();
        Ok(user)
    }

    async fn delete(&self, id: Uuid) -> RepoResult<()> {
        self.inner
            .write()
            .await
            .rows
            .remove(&id)
            .map(|_| ())
            .ok_or(RepoError::NotFound)
    }
}
