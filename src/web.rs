use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use axum::extract::{ConnectInfo, Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use shared::{Change, ChangeError, Login, Measure, Remove, Rename, Settings, Snapshot, Unlock};
use tokio::sync::{oneshot, watch};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::WatchStream;

use crate::access::{Access, Visitor};
use crate::monitor::{Answer, Command, now};
use crate::store::Store;
use crate::{notify, report};

const PAGE: &str = include_str!("page.html");
const STYLE: &str = include_str!("../ui/style.css");
const START: &str = "import init from './ui.js'; init({ module_or_path: './ui_bg.wasm' });";
const SCRIPT: &str = include_str!(concat!(env!("OUT_DIR"), "/ui/ui.js"));
const WASM: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ui/ui_bg.wasm"));
const POLICY: &str = "default-src 'self'; img-src 'self' data:; script-src 'self' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; form-action 'none'; base-uri 'none'";
// this computer only, the lan side is not encrypted
const OWNER_ONLY: &[&str] = &[
    "/api/login",
    "/api/change",
    "/api/keep",
    "/api/revert",
    "/api/undo",
    "/api/restart",
    "/api/messages",
];
const MAX_MINUTES: i64 = 90 * 1440;

#[derive(Clone)]
pub struct App {
    pub live: watch::Sender<Snapshot>,
    pub commands: Sender<Command>,
    pub store: Arc<Store>,
    pub tests: Sender<()>,
    pub access: Arc<Access>,
}

#[derive(Deserialize)]
struct Span {
    minutes: i64,
}

impl Span {
    fn minutes(&self) -> i64 {
        self.minutes.clamp(1, MAX_MINUTES)
    }
}

type Failure = (StatusCode, String);

pub fn routes(app: App) -> Router {
    let asset = |kind: &'static str, body: &'static [u8]| {
        get(move || async move { ([(header::CONTENT_TYPE, kind)], body) })
    };
    Router::new()
        .route("/", asset("text/html; charset=utf-8", PAGE.as_bytes()))
        .route("/style.css", asset("text/css; charset=utf-8", STYLE.as_bytes()))
        .route(
            "/start.js",
            asset("text/javascript; charset=utf-8", START.as_bytes()),
        )
        .route(
            "/ui.js",
            asset("text/javascript; charset=utf-8", SCRIPT.as_bytes()),
        )
        .route("/ui_bg.wasm", asset("application/wasm", WASM))
        .route("/api/live", get(live))
        .route("/api/history", get(history))
        .route("/api/history.csv", get(csv))
        .route("/api/events", get(events))
        .route("/api/login", post(login))
        .route("/api/retry", post(retry))
        .route("/api/rename", post(rename))
        .route("/api/unlock", post(unlock))
        .route("/api/allowed", get(allowed))
        .route("/api/hours", get(hours))
        .route("/api/spots", get(spots))
        .route("/api/spots/remove", post(remove_spot))
        .route("/api/measure", post(measure))
        .route("/api/measure/cancel", post(cancel_measure))
        .route("/api/speeds", get(speeds))
        .route("/api/speed", post(speed))
        .route("/api/settings", post(settings))
        .route("/api/notify", post(try_notice))
        .route("/api/change", post(change))
        .route("/api/keep", post(|app| ask(app, Command::Keep)))
        .route("/api/revert", post(|app| ask(app, Command::Revert)))
        .route("/api/undo", post(|app| ask(app, Command::Undo)))
        .route("/api/restart", post(|app| ask(app, Command::Restart)))
        .route("/api/messages", get(|app| ask(app, Command::Messages)))
        .route("/api/report", get(diagnostics))
        .layer(from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

fn is_open(path: &str) -> bool {
    !path.starts_with("/api/") || path == "/api/unlock"
}

fn refusal(visitor: Visitor, path: &str, unlocked: bool) -> Option<StatusCode> {
    match visitor {
        Visitor::Stranger => Some(StatusCode::FORBIDDEN),
        Visitor::Owner => None,
        Visitor::Guest if is_open(path) => None,
        Visitor::Guest if !unlocked => Some(StatusCode::UNAUTHORIZED),
        Visitor::Guest if OWNER_ONLY.contains(&path) => Some(StatusCode::FORBIDDEN),
        Visitor::Guest => None,
    }
}

async fn guard(
    State(app): State<App>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    let visitor = app.access.visitor(peer.ip(), request.headers(), request.method());
    let unlocked = app.access.is_unlocked(request.headers());
    if let Some(status) = refusal(visitor, path, unlocked) {
        return status.into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(POLICY));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

async fn live(State(app): State<App>) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let stream = WatchStream::new(app.live.subscribe())
        .filter_map(|snapshot| Event::default().json_data(snapshot).ok().map(Ok));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn blocking<R: Send + 'static>(
    app: App,
    work: impl FnOnce(&Store) -> Result<R, String> + Send + 'static,
) -> Result<R, Failure> {
    tokio::task::spawn_blocking(move || work(&app.store))
        .await
        .map_err(|e| e.to_string())
        .flatten()
        .map_err(|error| (StatusCode::INTERNAL_SERVER_ERROR, error))
}

async fn history(State(app): State<App>, Query(span): Query<Span>) -> Result<impl IntoResponse, Failure> {
    blocking(app, move |store| store.history(now(), span.minutes()))
        .await
        .map(Json)
}

async fn csv(State(app): State<App>, Query(span): Query<Span>) -> Result<impl IntoResponse, Failure> {
    let body = blocking(app, move |store| store.csv(now(), span.minutes())).await?;
    let headers = [
        (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
        (header::CONTENT_DISPOSITION, "attachment; filename=\"signal.csv\""),
    ];
    Ok((headers, body))
}

async fn events(State(app): State<App>) -> Result<impl IntoResponse, Failure> {
    blocking(app, |store| store.events(0, 300)).await.map(Json)
}

fn send(app: &App, command: Command) -> StatusCode {
    match app.commands.send(command) {
        Ok(()) => StatusCode::ACCEPTED,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn ask<T>(
    State(app): State<App>,
    command: impl FnOnce(Answer<T>) -> Command,
) -> Result<Json<Result<T, ChangeError>>, StatusCode> {
    let (reply, answer) = oneshot::channel();
    app.commands
        .send(command(reply))
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
    answer
        .await
        .map(Json)
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)
}

async fn change(
    app: State<App>,
    Json(change): Json<Change>,
) -> Result<Json<Result<(), ChangeError>>, StatusCode> {
    ask(app, |reply| Command::Change { change, reply }).await
}

async fn login(State(app): State<App>, Json(form): Json<Login>) -> StatusCode {
    send(
        &app,
        Command::Login {
            user: form.user,
            password: form.password,
        },
    )
}

async fn retry(State(app): State<App>) -> StatusCode {
    send(&app, Command::Retry)
}

async fn rename(State(app): State<App>, Json(form): Json<Rename>) -> StatusCode {
    if form.name.chars().count() > 40 {
        return StatusCode::BAD_REQUEST;
    }
    send(
        &app,
        Command::Rename {
            mac: form.mac,
            name: form.name,
        },
    )
}

async fn unlock(State(app): State<App>, Json(form): Json<Unlock>) -> Response {
    let access = app.access.clone();
    let opened = tokio::task::spawn_blocking(move || access.unlock(&form.password, now())).await;
    match opened {
        Ok(Some(cookie)) => ([(header::SET_COOKIE, cookie)], StatusCode::NO_CONTENT).into_response(),
        _ => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn allowed() -> StatusCode {
    StatusCode::NO_CONTENT
}

async fn hours(State(app): State<App>, Query(span): Query<Span>) -> Result<impl IntoResponse, Failure> {
    blocking(app, move |store| store.hours(now() - span.minutes() * 60))
        .await
        .map(Json)
}

async fn spots(State(app): State<App>) -> Result<impl IntoResponse, Failure> {
    blocking(app, |store| store.spots()).await.map(Json)
}

async fn remove_spot(State(app): State<App>, Json(form): Json<Remove>) -> Result<StatusCode, Failure> {
    let removed = blocking(app, move |store| store.remove_spot(form.id)).await?;
    Ok(if removed {
        StatusCode::NO_CONTENT
    } else {
        StatusCode::NOT_FOUND
    })
}

async fn measure(State(app): State<App>, Json(form): Json<Measure>) -> StatusCode {
    let name = form.name.trim();
    if name.is_empty() || name.chars().count() > 40 {
        return StatusCode::BAD_REQUEST;
    }
    send(
        &app,
        Command::Measure {
            name: name.into(),
            antenna: form.antenna,
        },
    )
}

async fn cancel_measure(State(app): State<App>) -> StatusCode {
    send(&app, Command::CancelMeasure)
}

async fn speeds(State(app): State<App>) -> Result<impl IntoResponse, Failure> {
    blocking(app, |store| store.speeds(50)).await.map(Json)
}

async fn speed(State(app): State<App>) -> StatusCode {
    if app.live.borrow().testing.is_some() {
        return StatusCode::CONFLICT;
    }
    match app.tests.send(()) {
        Ok(()) => StatusCode::ACCEPTED,
        Err(_) => StatusCode::SERVICE_UNAVAILABLE,
    }
}

async fn settings(State(app): State<App>, Json(form): Json<Settings>) -> StatusCode {
    if !(1..=100_000).contains(&form.quota_gb) || form.speed_hours > 168 {
        return StatusCode::BAD_REQUEST;
    }
    send(&app, Command::Settings(form))
}

async fn try_notice(State(app): State<App>) -> Result<StatusCode, Failure> {
    let english = app.live.borrow().settings.english;
    let text = if english {
        "Notifications work"
    } else {
        "Bildirimler çalışıyor"
    };
    blocking(app, move |_| notify::show(text)).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn diagnostics(State(app): State<App>) -> Result<impl IntoResponse, Failure> {
    let live = app.live.borrow().clone();
    let body = blocking(app, move |store| report::build(store, &live)).await?;
    let headers = [
        (header::CONTENT_TYPE, "application/json"),
        (
            header::CONTENT_DISPOSITION,
            "attachment; filename=\"superbox-report.json\"",
        ),
    ];
    Ok((headers, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_cannot_write_to_the_router() {
        for path in OWNER_ONLY {
            assert_eq!(refusal(Visitor::Guest, path, true), Some(StatusCode::FORBIDDEN));
            assert_eq!(
                refusal(Visitor::Guest, path, false),
                Some(StatusCode::UNAUTHORIZED)
            );
            assert_eq!(refusal(Visitor::Owner, path, false), None);
        }
        assert_eq!(refusal(Visitor::Guest, "/api/live", true), None);
    }
}
