//! End to end tests: real router, real middleware. Every test runs twice,
//! once on the in-memory store and once on a throwaway Postgres database, so
//! both `UserRepository` impls are held to the same behaviour.
//! Requests go through `tower::ServiceExt::oneshot`, so no port is opened.

mod support;

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use rust_playground::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

/// The app under test, plus whatever must outlive it (the test database).
struct Backend {
    app: Router,
    _db: Option<support::TestDb>,
}

impl Backend {
    async fn in_memory() -> Self {
        Self {
            app: app::build(AppState::in_memory(), &Config::default()),
            _db: None,
        }
    }

    async fn postgres() -> Self {
        let db = support::TestDb::new().await;
        Self {
            app: app::build(AppState::postgres(db.pool.clone()), &Config::default()),
            _db: Some(db),
        }
    }
}

/// Generates `in_memory::<name>` and `postgres::<name>` tests for each case.
macro_rules! backend_tests {
    ($($name:ident),* $(,)?) => {
        mod in_memory {
            $(
                #[tokio::test]
                async fn $name() {
                    let backend = super::Backend::in_memory().await;
                    super::$name(&backend.app).await;
                }
            )*
        }

        mod postgres {
            $(
                #[tokio::test]
                async fn $name() {
                    let backend = super::Backend::postgres().await;
                    super::$name(&backend.app).await;
                }
            )*
        }
    };
}

backend_tests!(
    health_check,
    readiness_check,
    full_crud_lifecycle,
    list_is_paginated_in_creation_order,
    duplicate_email_is_conflict,
    updating_to_taken_email_is_conflict,
    bad_input_gets_consistent_validation_errors,
    empty_patch_is_rejected,
    missing_user_is_404_for_every_verb,
);

async fn send(app: &Router, method: Method, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(json) => {
            req = req.header("content-type", "application/json");
            Body::from(json.to_string())
        }
        None => Body::empty(),
    };
    let res = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).expect("response should be JSON")
    };
    (status, json)
}

async fn create(app: &Router, name: &str, email: &str) -> Value {
    let (status, body) = send(
        app,
        Method::POST,
        "/api/v1/users",
        Some(json!({ "name": name, "email": email })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn health_check(app: &Router) {
    let (status, body) = send(app, Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

async fn readiness_check(app: &Router) {
    let (status, body) = send(app, Method::GET, "/health/ready", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ready");
}

async fn full_crud_lifecycle(app: &Router) {
    // Create
    let user = create(app, "  Ada Lovelace ", "ADA@example.com").await;
    let id = user["id"].as_str().unwrap();
    assert_eq!(user["name"], "Ada Lovelace");
    assert_eq!(user["email"], "ada@example.com");

    // Read
    let (status, fetched) = send(app, Method::GET, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched, user);

    // Update (partial)
    let (status, updated) = send(
        app,
        Method::PATCH,
        &format!("/api/v1/users/{id}"),
        Some(json!({ "name": "Countess Lovelace" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(updated["name"], "Countess Lovelace");
    assert_eq!(updated["email"], "ada@example.com");
    assert_eq!(updated["created_at"], user["created_at"]);

    // Delete
    let (status, _) = send(app, Method::DELETE, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Gone
    let (status, body) = send(app, Method::GET, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
}

async fn list_is_paginated_in_creation_order(app: &Router) {
    for i in 0..5 {
        create(app, &format!("User {i}"), &format!("user{i}@example.com")).await;
    }

    let (status, page) = send(app, Method::GET, "/api/v1/users?limit=2&offset=1", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page["total"], 5);
    assert_eq!(page["limit"], 2);
    assert_eq!(page["offset"], 1);
    let names: Vec<_> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["name"].clone())
        .collect();
    assert_eq!(names, vec![json!("User 1"), json!("User 2")]);
}

async fn duplicate_email_is_conflict(app: &Router) {
    create(app, "Ada", "ada@example.com").await;
    let (status, body) = send(
        app,
        Method::POST,
        "/api/v1/users",
        Some(json!({ "name": "Other", "email": "Ada@Example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "conflict");
}

async fn updating_to_taken_email_is_conflict(app: &Router) {
    create(app, "Ada", "ada@example.com").await;
    let grace = create(app, "Grace", "grace@example.com").await;
    let (status, _) = send(
        app,
        Method::PATCH,
        &format!("/api/v1/users/{}", grace["id"].as_str().unwrap()),
        Some(json!({ "email": "ada@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

async fn bad_input_gets_consistent_validation_errors(app: &Router) {
    let cases = [
        (
            Method::POST,
            "/api/v1/users",
            Some(json!({ "name": "", "email": "a@b.com" })),
        ),
        (
            Method::POST,
            "/api/v1/users",
            Some(json!({ "name": "Ada", "email": "nope" })),
        ),
        (
            Method::POST,
            "/api/v1/users",
            Some(json!({ "name": "Ada" })),
        ),
        (
            Method::POST,
            "/api/v1/users",
            Some(json!({ "name": "Ada", "email": "a@b.com", "admin": true })),
        ),
        (Method::GET, "/api/v1/users/not-a-uuid", None),
        (Method::GET, "/api/v1/users?limit=0", None),
        (Method::GET, "/api/v1/users?limit=abc", None),
    ];
    for (method, uri, body) in cases {
        let (status, res) = send(app, method.clone(), uri, body.clone()).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{method} {uri} {body:?} -> {res}"
        );
        assert_eq!(res["error"]["code"], "validation_error");
    }
}

async fn empty_patch_is_rejected(app: &Router) {
    let user = create(app, "Ada", "ada@example.com").await;
    let (status, _) = send(
        app,
        Method::PATCH,
        &format!("/api/v1/users/{}", user["id"].as_str().unwrap()),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

async fn missing_user_is_404_for_every_verb(app: &Router) {
    let uri = "/api/v1/users/00000000-0000-0000-0000-000000000000";
    for (method, body) in [
        (Method::GET, None),
        (Method::PATCH, Some(json!({ "name": "x" }))),
        (Method::DELETE, None),
    ] {
        let (status, _) = send(app, method.clone(), uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method}");
    }
}
