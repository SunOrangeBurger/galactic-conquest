//! The HTTP endpoints.

use crate::Match;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRef, FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use contract::{parse_choice, parse_message, MessageError};
use serde::Deserialize;
use serde_json::json;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tower_http::compression::{CompressionLayer, CompressionLevel};

const MAX_BODY: usize = 256 * 1024;
const REQUESTS_PER_SECOND: f64 = 10.0;

#[derive(Clone)]
struct App {
    game: Arc<Match>,
    limits: Arc<Vec<Mutex<Allowance>>>,
}

impl FromRef<App> for Arc<Match> {
    fn from_ref(app: &App) -> Self {
        app.game.clone()
    }
}

/// Refills steadily, so short bursts are fine.
struct Allowance {
    requests: f64,
    updated: Instant,
}

impl Allowance {
    fn take(&mut self) -> bool {
        let now = Instant::now();
        let refill = (now - self.updated).as_secs_f64() * REQUESTS_PER_SECOND;
        self.requests = (self.requests + refill).min(REQUESTS_PER_SECOND);
        self.updated = now;
        let allowed = self.requests >= 1.0;
        if allowed {
            self.requests -= 1.0;
        }
        allowed
    }
}

pub fn router(game: Arc<Match>) -> Router {
    let allowance = || Allowance { requests: REQUESTS_PER_SECOND, updated: Instant::now() };
    let limits = game.teams.iter().map(|_| Mutex::new(allowance())).collect();
    let v1 = Router::new()
        .route("/rules", get(rules))
        .route("/match", get(match_info))
        .route("/civ_type", post(civ_type))
        .route("/state", get(state))
        .route("/actions", post(actions))
        .route("/report", get(report))
        .route("/admin/pause", post(pause))
        .route("/admin/resume", post(resume))
        .route("/spectate/map", get(spectate_map))
        .route("/spectate/tick", get(spectate_tick))
        .layer(DefaultBodyLimit::max(MAX_BODY))
        // Only for clients that ask for it. Every bot downloads its state at the same
        // moment, so the quickest level is worth more than the smallest answer.
        .layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
        .with_state(App { game, limits: Arc::new(limits) });
    Router::new().nest("/api/v1", v1)
}

fn error(status: StatusCode, code: impl serde::Serialize) -> Response {
    (status, Json(json!({ "error": code }))).into_response()
}

/// The token that was sent. Tokens are never empty, so none matches "".
fn token(parts: &Parts) -> &str {
    let value = parts.headers.get(header::AUTHORIZATION).and_then(|value| value.to_str().ok());
    value.and_then(|value| value.strip_prefix("Bearer ")).unwrap_or_default()
}

/// The civ that a team's token belongs to.
struct Agent(usize);

#[axum::async_trait]
impl FromRequestParts<App> for Agent {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Response> {
        let token = token(parts);
        let teams = &app.game.access.teams;
        let civ = app
            .game
            .teams
            .iter()
            .position(|team| teams.get(team).is_some_and(|t| t == token))
            .ok_or_else(|| error(StatusCode::UNAUTHORIZED, "unauthorized"))?;
        let allowed = app.game.options.fast || app.limits[civ].lock().unwrap().take();
        match allowed {
            true => Ok(Agent(civ)),
            false => Err(error(StatusCode::TOO_MANY_REQUESTS, "rate_limited")),
        }
    }
}

struct Organizer;

#[axum::async_trait]
impl FromRequestParts<App> for Organizer {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Response> {
        match token(parts) == app.game.access.admin_token {
            true => Ok(Organizer),
            false => Err(error(StatusCode::UNAUTHORIZED, "unauthorized")),
        }
    }
}

/// Someone who may see the whole galaxy. Only organizers see it live.
struct Spectator {
    live: bool,
}

#[axum::async_trait]
impl FromRequestParts<App> for Spectator {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, app: &App) -> Result<Self, Response> {
        let token = token(parts);
        let live = token == app.game.access.admin_token;
        match live || token == app.game.access.spectator_token {
            true => Ok(Spectator { live }),
            false => Err(error(StatusCode::UNAUTHORIZED, "unauthorized")),
        }
    }
}

async fn rules(_: Agent, State(game): State<Arc<Match>>) -> Response {
    Json(&game.rules).into_response()
}

async fn match_info(_: Agent, State(game): State<Arc<Match>>) -> Response {
    Json(game.info()).into_response()
}

#[derive(Deserialize)]
struct After {
    after: Option<u32>,
}

async fn state(
    Agent(civ): Agent,
    State(game): State<Arc<Match>>,
    Query(query): Query<After>,
) -> Response {
    match game.state(civ, query.after.unwrap_or(0)).await {
        Some(state) => ([(header::CONTENT_TYPE, "application/json")], state).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}

async fn actions(Agent(civ): Agent, State(game): State<Arc<Match>>, body: Bytes) -> Response {
    let result = parse_message(&body)
        .and_then(|(tick, actions)| game.submit(civ, tick, actions).map(|orders| (tick, orders)));
    match result {
        Ok((tick, orders)) => Json(json!({ "tick": tick, "orders": orders })).into_response(),
        Err(code) => refuse(code),
    }
}

fn refuse(code: MessageError) -> Response {
    use MessageError::*;
    let status = match code {
        MalformedJson | SchemaViolation | UnknownType => StatusCode::BAD_REQUEST,
        WrongTick | LateSubmission | CivFallen | MatchStarted => StatusCode::CONFLICT,
    };
    error(status, code)
}

async fn civ_type(Agent(civ): Agent, State(game): State<Arc<Match>>, body: Bytes) -> Response {
    let chosen = parse_choice(&body).and_then(|name| {
        game.choose_type(civ, &name)?;
        Ok(name)
    });
    match chosen {
        Ok(name) => Json(json!({ "type": name })).into_response(),
        Err(code) => refuse(code),
    }
}

#[derive(Deserialize)]
struct AtTick {
    tick: u32,
}

async fn report(
    Agent(civ): Agent,
    State(game): State<Arc<Match>>,
    Query(query): Query<AtTick>,
) -> Response {
    match game.report(civ, query.tick) {
        Some(report) => Json(report).into_response(),
        None => error(StatusCode::NOT_FOUND, "no_such_tick"),
    }
}

async fn pause(_: Organizer, State(game): State<Arc<Match>>) -> Response {
    Json(json!({ "state": game.set_running(false) })).into_response()
}

async fn resume(_: Organizer, State(game): State<Arc<Match>>) -> Response {
    Json(json!({ "state": game.set_running(true) })).into_response()
}

async fn spectate_map(_: Spectator, State(game): State<Arc<Match>>) -> Response {
    Json(game.map()).into_response()
}

async fn spectate_tick(
    spectator: Spectator,
    State(game): State<Arc<Match>>,
    Query(query): Query<After>,
) -> Response {
    match game.watch(query.after, spectator.live).await {
        Some(frame) => Json(frame).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    }
}
