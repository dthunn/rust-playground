use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        rejection::{JsonRejection, PathRejection, QueryRejection},
    },
    http::StatusCode,
    routing::get,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    domain::user::{CreateUser, UpdateUser, User},
    error::{AppError, AppResult},
    state::AppState,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(list_users).post(create_user))
        .route(
            "/{id}",
            get(get_user).patch(update_user).delete(delete_user),
        )
}

#[derive(Debug, Deserialize)]
pub struct Pagination {
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: usize,
    pub limit: usize,
    pub offset: usize,
}

// Extractors are taken as `Result<_, Rejection>` so malformed input comes back
// in our standard error format instead of axum's plain-text default.

async fn create_user(
    State(state): State<AppState>,
    body: Result<Json<CreateUser>, JsonRejection>,
) -> AppResult<(StatusCode, Json<User>)> {
    let Json(input) = body.map_err(|e| AppError::Validation(e.body_text()))?;
    let user = state.users.create(input).await?;
    Ok((StatusCode::CREATED, Json(user)))
}

async fn list_users(
    State(state): State<AppState>,
    query: Result<Query<Pagination>, QueryRejection>,
) -> AppResult<Json<Page<User>>> {
    let Query(p) = query.map_err(|e| AppError::Validation(e.body_text()))?;
    let (items, total, limit, offset) = state.users.list(p.limit, p.offset).await?;
    Ok(Json(Page {
        items,
        total,
        limit,
        offset,
    }))
}

async fn get_user(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> AppResult<Json<User>> {
    let id = parse_id(id)?;
    Ok(Json(state.users.get(id).await?))
}

async fn update_user(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, PathRejection>,
    body: Result<Json<UpdateUser>, JsonRejection>,
) -> AppResult<Json<User>> {
    let id = parse_id(id)?;
    let Json(input) = body.map_err(|e| AppError::Validation(e.body_text()))?;
    Ok(Json(state.users.update(id, input).await?))
}

async fn delete_user(
    State(state): State<AppState>,
    id: Result<Path<Uuid>, PathRejection>,
) -> AppResult<StatusCode> {
    let id = parse_id(id)?;
    state.users.delete(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

fn parse_id(id: Result<Path<Uuid>, PathRejection>) -> AppResult<Uuid> {
    id.map(|Path(id)| id)
        .map_err(|_| AppError::Validation("id must be a valid UUID".into()))
}
