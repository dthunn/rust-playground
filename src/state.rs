use std::sync::Arc;

use crate::{repository::InMemoryUserRepository, service::UserService};

/// Shared state handed to every handler. Cheap to clone (it's all `Arc`s).
#[derive(Clone)]
pub struct AppState {
    pub users: UserService,
}

impl AppState {
    /// Wires the app to the in-memory store. A real database would get a
    /// sibling constructor, e.g. `AppState::postgres(pool)`.
    pub fn in_memory() -> Self {
        let repo = Arc::new(InMemoryUserRepository::new());
        Self {
            users: UserService::new(repo),
        }
    }
}
