//! End-to-end tests: real router, real middleware, in-memory store.
//! Requests go through `tower::ServiceExt::oneshot`, so no port is opened.

use axum::{
    Router,
    body::Body,
    http::{Method, Request, StatusCode},
};
use http_body_util::BodyExt;
use rust_playground::{app, config::Config, state::AppState};
use serde_json::{Value, json};
use tower::ServiceExt;

fn test_app() -> Router {
    app::build(AppState::in_memory(), &Config::default())
}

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

#[tokio::test]
async fn health_check() {
    let (status, body) = send(&test_app(), Method::GET, "/health", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn full_crud_lifecycle() {
    let app = test_app();

    // Create
    let user = create(&app, "  Ada Lovelace ", "ADA@example.com").await;
    let id = user["id"].as_str().unwrap();
    assert_eq!(user["name"], "Ada Lovelace");
    assert_eq!(user["email"], "ada@example.com");

    // Read
    let (status, fetched) = send(&app, Method::GET, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched, user);

    // Update (partial)
    let (status, updated) = send(
        &app,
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
    let (status, _) = send(&app, Method::DELETE, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Gone
    let (status, body) = send(&app, Method::GET, &format!("/api/v1/users/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn list_is_paginated_in_creation_order() {
    let app = test_app();
    for i in 0..5 {
        create(&app, &format!("User {i}"), &format!("user{i}@example.com")).await;
    }

    let (status, page) = send(&app, Method::GET, "/api/v1/users?limit=2&offset=1", None).await;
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

#[tokio::test]
async fn duplicate_email_is_conflict() {
    let app = test_app();
    create(&app, "Ada", "ada@example.com").await;
    let (status, body) = send(
        &app,
        Method::POST,
        "/api/v1/users",
        Some(json!({ "name": "Other", "email": "Ada@Example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "conflict");
}

#[tokio::test]
async fn updating_to_taken_email_is_conflict() {
    let app = test_app();
    create(&app, "Ada", "ada@example.com").await;
    let grace = create(&app, "Grace", "grace@example.com").await;
    let (status, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/v1/users/{}", grace["id"].as_str().unwrap()),
        Some(json!({ "email": "ada@example.com" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn bad_input_gets_consistent_validation_errors() {
    let app = test_app();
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
        let (status, res) = send(&app, method.clone(), uri, body.clone()).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{method} {uri} {body:?} -> {res}"
        );
        assert_eq!(res["error"]["code"], "validation_error");
    }
}

#[tokio::test]
async fn empty_patch_is_rejected() {
    let app = test_app();
    let user = create(&app, "Ada", "ada@example.com").await;
    let (status, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/v1/users/{}", user["id"].as_str().unwrap()),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn missing_user_is_404_for_every_verb() {
    let app = test_app();
    let uri = "/api/v1/users/00000000-0000-0000-0000-000000000000";
    for (method, body) in [
        (Method::GET, None),
        (Method::PATCH, Some(json!({ "name": "x" }))),
        (Method::DELETE, None),
    ] {
        let (status, _) = send(&app, method.clone(), uri, body).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method}");
    }
}
