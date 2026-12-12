//! The appservice HTTP surface — the endpoints a Matrix homeserver (e.g. tuwunel) calls on us.
//!
//! Per the Matrix application-service API the homeserver:
//! - **pushes transactions** of events we're interested in (`PUT …/transactions/{txnId}`),
//! - **queries room aliases** we might own (`GET …/rooms/{roomAlias}`) — this is where a duty-role
//!   alias like `#on-call-gp:…` is resolved lazily to whoever is on now, and
//! - **queries users** in our namespace (`GET …/users/{userId}`).
//!
//! Every call carries the `hs_token` (modern: `Authorization: Bearer`, legacy: `?access_token=`); we
//! reject anything else with `M_FORBIDDEN`. The router is generic over the resolver and the event sink
//! via trait objects, so the thin binary wires a static resolver and no sink, and a consuming app
//! wires its own.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header::AUTHORIZATION},
    response::IntoResponse,
    routing::{get, put},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::Config;
use crate::dedup::Dedup;
use crate::roles::{RoleAliasResolver, RoleKey};
use crate::transaction::TransactionBody;

/// An app may act on certain inbound room events server-side — e.g. filing an image to a record when a
/// user triggers an action in the client. The consuming app wires a concrete sink with its own domain
/// access; the standalone binary wires none. The sink must ignore events it doesn't care about and be
/// safe to call more than once per event.
#[async_trait::async_trait]
pub trait EventSink: Send + Sync {
    async fn on_event(&self, event: &crate::transaction::Event);
}

/// Shared state for the router: the appservice config, the role resolver, the transaction de-dup store
/// (so retried transactions are processed at most once), and an optional app event sink.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<Config>,
    pub resolver: Arc<dyn RoleAliasResolver>,
    pub seen: Dedup,
    pub sink: Option<Arc<dyn EventSink>>,
}

/// Build the appservice router. Mount it standalone (thin binary) or under a host app.
pub fn router(state: AppState) -> Router {
    Router::new()
        .route(
            "/_matrix/app/v1/transactions/{txn_id}",
            put(put_transaction),
        )
        .route("/_matrix/app/v1/rooms/{alias}", get(query_room_alias))
        .route("/_matrix/app/v1/users/{user_id}", get(query_user))
        .with_state(state)
}

/// Serve the router on `addr` until the process stops.
///
/// # Errors
/// Propagates bind/accept I/O errors.
pub async fn serve(state: AppState, addr: SocketAddr) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, "matrix appservice listening");
    axum::serve(listener, router(state)).await
}

/// The `hs_token`, presented either as a bearer header or the legacy query param.
#[derive(Debug, Default, Deserialize)]
pub struct TokenQuery {
    #[serde(default)]
    access_token: Option<String>,
}

/// True if the request carried the correct `hs_token`.
fn authed(config: &Config, headers: &HeaderMap, token: &TokenQuery) -> bool {
    let presented = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(str::to_owned)
        .or_else(|| token.access_token.clone());
    matches!(presented, Some(t) if config.check_hs_token(&t).is_ok())
}

/// `M_FORBIDDEN` for a bad/absent `hs_token`.
fn forbidden() -> (StatusCode, Json<Value>) {
    (
        StatusCode::FORBIDDEN,
        Json(json!({ "errcode": "M_FORBIDDEN" })),
    )
}

/// `M_NOT_FOUND` for an alias/user we don't own.
fn not_found() -> (StatusCode, Json<Value>) {
    (
        StatusCode::NOT_FOUND,
        Json(json!({ "errcode": "M_NOT_FOUND" })),
    )
}

/// Homeserver → us: a batch of events. We ACK with `{}` once accepted; the homeserver retries the same
/// `txn_id` until we 200, so handling must be idempotent (the dedup store absorbs retries).
async fn put_transaction(
    State(state): State<AppState>,
    Path(txn_id): Path<String>,
    headers: HeaderMap,
    Query(token): Query<TokenQuery>,
    body: Result<Json<TransactionBody>, axum::extract::rejection::JsonRejection>,
) -> impl IntoResponse {
    if !authed(&state.config, &headers, &token) {
        return forbidden();
    }
    let Ok(Json(body)) = body else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "errcode": "M_BAD_JSON" })),
        );
    };
    // Idempotency: the homeserver retries a txn until we 200 it, so skip dispatch on a repeat while
    // still ACKing (otherwise it would retry forever).
    if state.seen.seen_before(&txn_id) {
        tracing::debug!(%txn_id, "duplicate appservice transaction; already processed");
        return (StatusCode::OK, Json(json!({})));
    }
    tracing::debug!(%txn_id, events = body.events.len(), "appservice transaction");
    // Dispatch each event to the app sink. The sink ignores events it doesn't care about and must be
    // idempotent-friendly.
    if let Some(sink) = &state.sink {
        for ev in &body.events {
            sink.on_event(ev).await;
        }
    }
    (StatusCode::OK, Json(json!({})))
}

/// Homeserver → us: "do you own this room alias?" A duty-role alias resolves iff someone is on for it
/// right now. A 200 means we handle it; 404 means we don't.
async fn query_room_alias(
    State(state): State<AppState>,
    Path(alias): Path<String>,
    headers: HeaderMap,
    Query(token): Query<TokenQuery>,
) -> impl IntoResponse {
    if !authed(&state.config, &headers, &token) {
        return forbidden();
    }
    let Some(role) = RoleKey::from_alias(&alias, &state.config.server_name) else {
        return not_found();
    };
    if state.resolver.current_holders(&role).await.is_empty() {
        // We own the namespace but nobody is on — surface as not-found for now.
        not_found()
    } else {
        (StatusCode::OK, Json(json!({})))
    }
}

/// Homeserver → us: "do you own this user id?" True for our virtual-user namespace
/// `@<virtual_user_prefix>*` on our server.
async fn query_user(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
    headers: HeaderMap,
    Query(token): Query<TokenQuery>,
) -> impl IntoResponse {
    if !authed(&state.config, &headers, &token) {
        return forbidden();
    }
    let ours = user_id.starts_with(&format!("@{}", state.config.virtual_user_prefix))
        && user_id.ends_with(&format!(":{}", state.config.server_name));
    if ours {
        (StatusCode::OK, Json(json!({})))
    } else {
        not_found()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roles::StaticRoleResolver;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt; // oneshot

    fn state() -> AppState {
        AppState {
            config: Arc::new(Config {
                homeserver_url: "http://hs".into(),
                as_token: "as-secret".into(),
                hs_token: "hs-secret".into(),
                server_name: "example.org".into(),
                virtual_user_prefix: "app_".into(),
            }),
            resolver: Arc::new(
                StaticRoleResolver::default().with("on-call-gp", &["@drwho:example.org"]),
            ),
            seen: Dedup::new(),
            sink: None,
        }
    }

    async fn status_of(req: Request<Body>) -> StatusCode {
        router(state()).oneshot(req).await.unwrap().status()
    }

    #[tokio::test]
    async fn transaction_without_token_is_forbidden() {
        let req = Request::put("/_matrix/app/v1/transactions/1")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"events":[]}"#))
            .unwrap();
        assert_eq!(status_of(req).await, StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn transaction_with_bearer_token_is_accepted() {
        let req = Request::put("/_matrix/app/v1/transactions/1")
            .header("content-type", "application/json")
            .header(AUTHORIZATION, "Bearer hs-secret")
            .body(Body::from(r#"{"events":[]}"#))
            .unwrap();
        assert_eq!(status_of(req).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn legacy_query_param_token_is_accepted() {
        let req = Request::put("/_matrix/app/v1/transactions/1?access_token=hs-secret")
            .header("content-type", "application/json")
            .body(Body::from(r#"{"events":[]}"#))
            .unwrap();
        assert_eq!(status_of(req).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn retried_transaction_is_idempotent() {
        let app = router(state());
        let mk = || {
            Request::put("/_matrix/app/v1/transactions/same-txn")
                .header("content-type", "application/json")
                .header(AUTHORIZATION, "Bearer hs-secret")
                .body(Body::from(r#"{"events":[]}"#))
                .unwrap()
        };
        let s1 = app.clone().oneshot(mk()).await.unwrap().status();
        let s2 = app.clone().oneshot(mk()).await.unwrap().status();
        assert_eq!(s1, StatusCode::OK);
        assert_eq!(s2, StatusCode::OK);
    }

    #[tokio::test]
    async fn room_alias_resolves_when_someone_is_on() {
        let req =
            Request::get("/_matrix/app/v1/rooms/%23on-call-gp:example.org?access_token=hs-secret")
                .body(Body::empty())
                .unwrap();
        assert_eq!(status_of(req).await, StatusCode::OK);
    }

    #[tokio::test]
    async fn unknown_room_alias_is_not_found() {
        let req = Request::get(
            "/_matrix/app/v1/rooms/%23no-such-role:example.org?access_token=hs-secret",
        )
        .body(Body::empty())
        .unwrap();
        assert_eq!(status_of(req).await, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn virtual_user_in_namespace_is_owned() {
        let req = Request::get("/_matrix/app/v1/users/@app_bot:example.org?access_token=hs-secret")
            .body(Body::empty())
            .unwrap();
        assert_eq!(status_of(req).await, StatusCode::OK);
        let req = Request::get("/_matrix/app/v1/users/@someone:example.org?access_token=hs-secret")
            .body(Body::empty())
            .unwrap();
        assert_eq!(status_of(req).await, StatusCode::NOT_FOUND);
    }
}
