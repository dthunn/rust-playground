use std::sync::Arc;

use chrono::Utc;
use uuid::Uuid;

use crate::{
    domain::user::{CreateUser, UpdateUser, User, validate_email, validate_name},
    error::{AppError, AppResult},
    repository::UserRepository,
};

/// Business logic for users. Handlers stay thin (parse HTTP, call this),
/// and this layer knows nothing about HTTP.
#[derive(Clone)]
pub struct UserService {
    repo: Arc<dyn UserRepository>,
}

pub const DEFAULT_PAGE_SIZE: usize = 20;
pub const MAX_PAGE_SIZE: usize = 100;

impl UserService {
    pub fn new(repo: Arc<dyn UserRepository>) -> Self {
        Self { repo }
    }

    pub async fn create(&self, input: CreateUser) -> AppResult<User> {
        let now = Utc::now();
        let user = User {
            // v7 ids are time-ordered: friendlier to B-tree indexes than random v4.
            id: Uuid::now_v7(),
            name: validate_name(&input.name)?,
            email: validate_email(&input.email)?,
            created_at: now,
            updated_at: now,
        };
        let user = self.repo.create(user).await?;
        tracing::info!(user_id = %user.id, "user created");
        Ok(user)
    }

    pub async fn get(&self, id: Uuid) -> AppResult<User> {
        Ok(self.repo.get(id).await?)
    }

    pub async fn list(
        &self,
        limit: Option<usize>,
        offset: Option<usize>,
    ) -> AppResult<(Vec<User>, usize, usize, usize)> {
        let limit = limit.unwrap_or(DEFAULT_PAGE_SIZE);
        if limit == 0 || limit > MAX_PAGE_SIZE {
            return Err(AppError::Validation(format!(
                "limit must be between 1 and {MAX_PAGE_SIZE}"
            )));
        }
        let offset = offset.unwrap_or(0);
        let (items, total) = self.repo.list(limit, offset).await?;
        Ok((items, total, limit, offset))
    }

    pub async fn update(&self, id: Uuid, input: UpdateUser) -> AppResult<User> {
        if input.name.is_none() && input.email.is_none() {
            return Err(AppError::Validation(
                "provide at least one of: name, email".into(),
            ));
        }

        let mut user = self.repo.get(id).await?;
        if let Some(name) = input.name {
            user.name = validate_name(&name)?;
        }
        if let Some(email) = input.email {
            user.email = validate_email(&email)?;
        }
        user.updated_at = Utc::now();

        let user = self.repo.update(user).await?;
        tracing::info!(user_id = %user.id, "user updated");
        Ok(user)
    }

    pub async fn delete(&self, id: Uuid) -> AppResult<()> {
        self.repo.delete(id).await?;
        tracing::info!(user_id = %id, "user deleted");
        Ok(())
    }
}
