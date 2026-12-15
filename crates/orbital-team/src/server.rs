//! The team server's HTTP layer: checks signatures, then hands the call to the `Store`.
//!
//! Every call except health, creating a team (bootstrap token) and joining (invite secret)
//! carries `X-Orbital-Member`, `X-Orbital-Time`, `X-Orbital-Nonce` and `X-Orbital-Signature`;
//! see `crypto::sign_request`. A signature is accepted once.

use crate::crypto::verify_request;
use crate::proto::*;
use crate::store::{Fail, Me, Store};
use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{header, HeaderMap, Method, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use serde::{de::DeserializeOwned, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// How far a request's time may differ from the server's clock.
pub const CLOCK_SKEW_SECS: i64 = 300;

pub struct App {
    pub store: Store,
    /// Signatures seen recently, with the time they were made.
    seen: Mutex<HashMap<String, i64>>,
}

impl App {
    pub fn new(store: Store) -> Arc<App> {
        Arc::new(App {
            store,
            seen: Mutex::new(HashMap::new()),
        })
    }
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let (status, code, message, current) = match self {
            Fail::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "unauthorized", m, None),
            Fail::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m, None),
            Fail::NotFound(m) => (StatusCode::NOT_FOUND, "not_found", m, None),
            Fail::Invalid(m) => (StatusCode::BAD_REQUEST, "invalid", m, None),
            Fail::Conflict { code, message, current } => (StatusCode::CONFLICT, code, message, current.map(|c| *c)),
            // What went wrong inside stays in the server's own output.
            Fail::Internal(m) => {
                eprintln!("orbital-team-server: {m}");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "the team server hit an error".to_string(),
                    None,
                )
            }
        };
        (
            status,
            Json(ErrorBody {
                code: code.into(),
                message,
                current,
            }),
        )
            .into_response()
    }
}

type Res = std::result::Result<Response, Fail>;

fn ok<T: Serialize>(v: T) -> Res {
    Ok(Json(v).into_response())
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> std::result::Result<T, Fail> {
    serde_json::from_slice(body).map_err(|e| Fail::Invalid(format!("the request body is not what was expected: {e}")))
}

fn header_str<'a>(h: &'a HeaderMap, name: &str) -> std::result::Result<&'a str, Fail> {
    h.get(name)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| Fail::Unauthorized(format!("the {name} header is missing")))
}

/// Who is calling? Checks the clock, the signature and that it wasn't used before.
fn auth(app: &App, team: &str, method: &Method, uri: &Uri, headers: &HeaderMap, body: &[u8]) -> std::result::Result<Me, Fail> {
    let id = header_str(headers, "x-orbital-member")?;
    let time: i64 = header_str(headers, "x-orbital-time")?
        .parse()
        .map_err(|_| Fail::Unauthorized("the time header is not a number".into()))?;
    let nonce = header_str(headers, "x-orbital-nonce")?;
    if nonce.len() < 8 || nonce.len() > 64 || !nonce.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err(Fail::Unauthorized(
            "the nonce header must be 8 to 64 letters, digits or dashes".into(),
        ));
    }
    let sig = header_str(headers, "x-orbital-signature")?;
    let t = now();
    if (t - time).abs() > CLOCK_SKEW_SECS {
        return Err(Fail::Unauthorized(
            "this computer's clock differs from the team server's by more than 5 minutes".into(),
        ));
    }
    let me = app.store.member(team, id)?;
    let target = uri.path_and_query().map_or(uri.path(), |p| p.as_str());
    verify_request(&me.sign_pub, method.as_str(), target, time, nonce, body, sig)
        .map_err(|_| Fail::Unauthorized("the signature does not match".into()))?;
    let mut seen = app.seen.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() > 1000 {
        seen.retain(|_, made| t - *made <= CLOCK_SKEW_SECS * 2);
    }
    if seen.insert(sig.to_string(), time).is_some() {
        return Err(Fail::Unauthorized("this request was already received".into()));
    }
    Ok(me)
}

fn query_i64(q: &HashMap<String, String>, key: &str, default: i64) -> std::result::Result<i64, Fail> {
    match q.get(key) {
        None => Ok(default),
        Some(v) => v.parse().map_err(|_| Fail::Invalid(format!("{key} must be a number"))),
    }
}

pub fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/v1/health", get(health))
        .route("/v1/teams", post(create_team))
        .route("/v1/teams/{team}", get(team_info))
        .route("/v1/teams/{team}/join", post(join))
        .route("/v1/teams/{team}/invites", post(new_invite).get(list_invites))
        .route("/v1/teams/{team}/invites/{invite}", delete(del_invite))
        .route("/v1/teams/{team}/members/{member}/key", put(approve))
        .route("/v1/teams/{team}/members/{member}/role", put(set_role))
        .route("/v1/teams/{team}/members/{member}", delete(remove))
        .route("/v1/teams/{team}/rotate", post(rotate))
        .route("/v1/teams/{team}/records", get(changes))
        .route("/v1/teams/{team}/records/{id}", put(put_record))
        .route("/v1/teams/{team}/audit", post(push_audit).get(list_audit))
        .with_state(app)
}

async fn health() -> Res {
    ok(serde_json::json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

async fn create_team(State(app): State<Arc<App>>, headers: HeaderMap, body: Bytes) -> Res {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if !app.store.check_bootstrap(token)? {
        return Err(Fail::Forbidden("creating a team here needs this server's setup token".into()));
    }
    ok(app.store.create_team(&parse(&body)?, now())?)
}

async fn team_info(State(app): State<Arc<App>>, Path(team): Path<String>, method: Method, uri: Uri, headers: HeaderMap) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    ok(app.store.info(&me)?)
}

async fn join(State(app): State<Arc<App>>, Path(team): Path<String>, body: Bytes) -> Res {
    ok(app.store.join(&team, &parse(&body)?, now())?)
}

async fn new_invite(
    State(app): State<Arc<App>>,
    Path(team): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    ok(app.store.create_invite(&me, &parse(&body)?, now())?)
}

async fn list_invites(State(app): State<Arc<App>>, Path(team): Path<String>, method: Method, uri: Uri, headers: HeaderMap) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    ok(app.store.list_invites(&me)?)
}

async fn del_invite(
    State(app): State<Arc<App>>,
    Path((team, invite)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    app.store.delete_invite(&me, &invite)?;
    ok(serde_json::json!({}))
}

async fn approve(
    State(app): State<Arc<App>>,
    Path((team, member)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    app.store.approve(&me, &member, &parse(&body)?)?;
    ok(serde_json::json!({}))
}

async fn set_role(
    State(app): State<Arc<App>>,
    Path((team, member)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    let r: SetRole = parse(&body)?;
    app.store.set_role(&me, &member, r.role)?;
    ok(serde_json::json!({}))
}

async fn remove(
    State(app): State<Arc<App>>,
    Path((team, member)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    ok(app.store.remove(&me, &member)?)
}

async fn rotate(State(app): State<Arc<App>>, Path(team): Path<String>, method: Method, uri: Uri, headers: HeaderMap, body: Bytes) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    app.store.rotate(&me, &parse(&body)?, now())?;
    ok(serde_json::json!({}))
}

async fn changes(
    State(app): State<Arc<App>>,
    Path(team): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    ok(app.store.changes(&me, query_i64(&q, "since", 0)?)?)
}

async fn put_record(
    State(app): State<Arc<App>>,
    Path((team, id)): Path<(String, String)>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    ok(app.store.put_record(&me, &id, &parse(&body)?, now())?)
}

async fn push_audit(
    State(app): State<Arc<App>>,
    Path(team): Path<String>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, &body)?;
    ok(app.store.push_audit(&me, &parse(&body)?, now())?)
}

async fn list_audit(
    State(app): State<Arc<App>>,
    Path(team): Path<String>,
    Query(q): Query<HashMap<String, String>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Res {
    let me = auth(&app, &team, &method, &uri, &headers, b"")?;
    ok(app.store.audit(&me, query_i64(&q, "after", 0)?, query_i64(&q, "limit", 200)?)?)
}

/// Serves the API on `listener` until the program ends.
pub async fn serve(listener: tokio::net::TcpListener, app: Arc<App>) -> std::io::Result<()> {
    axum::serve(listener, router(app)).await
}
