//! axum on a tokio runtime, on its own thread. Every `/api` route but `POST /api/pair` needs a
//! paired token, checked before the body is read, and the `GET` routes a page loads by URL also
//! take the session cookie, so no token sits in a URL. Snapshots are pushed over `/api/ws`, and
//! every error the page can show is a sentence with the cause and the fix.

use crate::auth::{PairingInfo, TokenStore};
use crate::{reads_as_sentence, CompanionActions, CompanionError, LayoutPatch};
use lounge_words::{mark, t, tr};
use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequest, Path as AxPath, Query, Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode, Uri};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use rust_embed::RustEmbed;
use serde::Deserialize;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tower::ServiceExt;
use tower_http::timeout::RequestBodyTimeoutLayer;

#[derive(RustEmbed)]
#[folder = "$CARGO_MANIFEST_DIR/../../companion/dist/"]
struct Assets;

struct App {
    actions: Arc<dyn CompanionActions>,
    tokens: Arc<TokenStore>,
    revision: tokio::sync::watch::Sender<u64>,
    /// One upload at a time. An upload reads its body only once it holds this, so a bundle or a
    /// backup waiting its turn is not yet in memory.
    uploads: tokio::sync::Semaphore,
}

const SESSION_COOKIE: &str = "lounge_session";
/// The live socket's close code for a phone the TV has forgotten; the page unpairs on it.
const CLOSE_UNPAIRED: u16 = 4401;
/// A notification's key carries its app's own tag, which may be long.
const NOTIFICATION_KEY_LIMIT: usize = 4096;
/// A setting's value is a word or a style's id.
const SETTING_VALUE_LIMIT: usize = 200;
/// An alert is a line or two of text and an address.
const ALERT_LIMIT: usize = 8 * 1024;
/// A question for Ask AI is a sentence or two.
const ASK_LIMIT: usize = 2 * 1024;
/// Request bodies are small JSON except on the two upload routes.
const BODY_LIMIT: usize = 64 * 1024;
/// A setting may hold a pasted list, such as another podcast app's OPML export.
const SETTING_LIMIT: usize = 512 * 1024;
const BUNDLE_LIMIT: usize = 16 * 1024 * 1024;
const BACKUP_LIMIT: usize = 2 * 1024 * 1024;
/// Most connections at once, and from one address, live sockets included; a phone's browser
/// opens a handful.
const MAX_CONNECTIONS: usize = 48;
const MAX_PER_ADDRESS: usize = 12;
/// A request's head must arrive within this, and a connection idle for this long is closed.
const HEAD_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a request's body may stop arriving, which is time for a phone to come back from a
/// gap in its Wi-Fi.
const BODY_STALL: Duration = Duration::from_secs(30);
/// What one connection may hold while its request's head is still arriving.
const MAX_BUFFER: usize = 16 * 1024;
/// How long an upload's body may take to arrive, so a stalled one gives up its turn.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// How long open connections get to finish once the server is told to stop.
const GRACE: Duration = Duration::from_secs(2);
/// How often the live socket says the TV is still there. A page cannot see protocol pings, so
/// this is a text message, and it is not JSON so a page that expects only snapshots skips it.
const HEARTBEAT: Duration = Duration::from_secs(5);
const HEARTBEAT_TEXT: &str = "ping";

type Shared = Arc<App>;

/// A running server. Dropping it stops the runtime.
pub struct Companion {
    pub port: u16,
    tokens: Arc<TokenStore>,
    revision: tokio::sync::watch::Sender<u64>,
    counter: AtomicU64,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    /// Set while the port is held, so stopping can wait for it to be free and no longer.
    listening: Arc<AtomicBool>,
}

impl Companion {
    pub fn start(port: u16, data_dir: &std::path::Path, actions: Arc<dyn CompanionActions>) -> Result<Companion, CompanionError> {
        let tokens = Arc::new(TokenStore::open(data_dir));
        let (revision, _) = tokio::sync::watch::channel(0u64);
        let app = Arc::new(App { actions, tokens: Arc::clone(&tokens), revision: revision.clone(), uploads: tokio::sync::Semaphore::new(1) });
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let bound = Arc::new(parking_lot::Mutex::new(None));
        let bound_for_thread = Arc::clone(&bound);
        let listening = Arc::new(AtomicBool::new(false));
        let listening_for_thread = Arc::clone(&listening);
        std::thread::Builder::new()
            .name("lounge-companion".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        *bound_for_thread.lock() = Some(Err(e.to_string()));
                        return;
                    }
                };
                rt.block_on(async move {
                    let listener = match tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port))).await {
                        Ok(l) => l,
                        Err(e) => {
                            *bound_for_thread.lock() = Some(Err(e.to_string()));
                            return;
                        }
                    };
                    let actual = listener.local_addr().map(|a| a.port()).unwrap_or(port);
                    listening_for_thread.store(true, Ordering::Release);
                    *bound_for_thread.lock() = Some(Ok(actual));
                    serve(listener, routes(app), shutdown_rx, &listening_for_thread).await;
                });
                // A handler may still be inside a call into the launcher; leave it rather than wait.
                rt.shutdown_timeout(Duration::from_secs(1));
            })?;
        // Wait briefly for the bind result so a port clash is reported to the caller.
        let started = std::time::Instant::now();
        let actual = loop {
            if let Some(r) = bound.lock().clone() {
                break r;
            }
            if started.elapsed() > std::time::Duration::from_secs(5) {
                break Err("timed out starting".to_string());
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        let actual = actual.map_err(CompanionError::Other)?;
        Ok(Companion { port: actual, tokens, revision, counter: AtomicU64::new(0), shutdown: Some(shutdown_tx), listening })
    }

    /// Tell connected phones the snapshot changed.
    pub fn notify(&self) {
        let n = self.counter.fetch_add(1, Ordering::Relaxed) + 1;
        let _ = self.revision.send(n);
    }

    pub fn new_pairing(&self, base_url: &str, now_ms: i64) -> Result<PairingInfo, String> {
        self.tokens.new_pairing(base_url, now_ms)
    }

    /// The code that pairs a phone now; a used one has already been replaced.
    pub fn live_pairing(&self, now_ms: i64) -> Option<PairingInfo> {
        self.tokens.live_pairing(now_ms)
    }

    pub fn paired_devices(&self) -> usize {
        self.tokens.count()
    }

    /// Forgets every paired phone at once; an error means the change is not yet saved.
    pub fn forget_all(&self) -> Result<(), String> {
        self.tokens.revoke_all()
    }
}

impl Drop for Companion {
    /// Stops accepting and waits only until the port is free, so a stop never blocks the caller
    /// on a connection that will not finish; the server's thread winds down on its own.
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        let started = std::time::Instant::now();
        while self.listening.load(Ordering::Acquire) && started.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Accepts connections until told to stop, within the limits above, then gives open ones the
/// grace period to finish. Past a limit, another one makes way for a new one.
async fn serve(listener: tokio::net::TcpListener, router: Router, mut shutdown: tokio::sync::oneshot::Receiver<()>, listening: &AtomicBool) {
    let open = AllOpen::default();
    let (stop, stopped) = tokio::sync::watch::channel(false);
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let (stream, peer) = tokio::select! {
            _ = &mut shutdown => break,
            accepted = listener.accept() => match accepted {
                Ok(accepted) => accepted,
                // Out of file descriptors and the like: wait rather than spin.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            },
        };
        while connections.try_join_next().is_some() {}
        // With no room to be made, the connection is dropped unanswered.
        let Some(slot) = Slot::take(&open, peer.ip()) else { continue };
        let own = Arc::clone(&slot.own);
        let router = router.clone();
        let mut stopped = stopped.clone();
        connections.spawn(async move {
            let service = hyper::service::service_fn(move |mut req: Request<hyper::body::Incoming>| {
                req.extensions_mut().insert(ConnectInfo(peer));
                req.extensions_mut().insert(Arc::clone(&slot));
                router.clone().oneshot(req)
            });
            let conn = hyper::server::conn::http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(HEAD_TIMEOUT)
                .max_buf_size(MAX_BUFFER)
                .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                .with_upgrades();
            tokio::pin!(conn);
            tokio::select! {
                _ = conn.as_mut() => {}
                _ = own.give_up.notified() => {}
                _ = stopped.changed() => {
                    conn.as_mut().graceful_shutdown();
                    let _ = conn.await;
                }
            }
        });
    }
    drop(listener);
    listening.store(false, Ordering::Release);
    let _ = stop.send(true);
    let _ = tokio::time::timeout(GRACE, async { while connections.join_next().await.is_some() {} }).await;
}

/// An open connection.
struct Open {
    ip: IpAddr,
    /// Whether the last request on it came from a paired phone.
    paired: AtomicBool,
    /// Whether it has become a live socket.
    live: AtomicBool,
    /// Told when the connection has to close, to make way for another.
    give_up: tokio::sync::Notify,
}

/// Every open connection, the oldest first.
type AllOpen = Arc<parking_lot::Mutex<Vec<Arc<Open>>>>;

/// One connection's place among those open, given back when the connection and any live socket
/// on it have ended.
struct Slot {
    all: AllOpen,
    own: Arc<Open>,
}

impl Slot {
    /// Takes a place for a connection from `ip`. Past a limit another one makes way for it, and
    /// there is no place when none can.
    fn take(all: &AllOpen, ip: IpAddr) -> Option<Arc<Slot>> {
        let mut open = all.lock();
        let share_taken = open.iter().filter(|o| o.ip == ip).count() >= MAX_PER_ADDRESS;
        if share_taken || open.len() >= MAX_CONNECTIONS {
            let at = makes_way(&open, share_taken.then_some(ip))?;
            open.remove(at).give_up.notify_one();
        }
        let own = Arc::new(Open { ip, paired: AtomicBool::new(false), live: AtomicBool::new(false), give_up: tokio::sync::Notify::new() });
        open.push(Arc::clone(&own));
        Some(Arc::new(Slot { all: Arc::clone(all), own }))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.all.lock().retain(|o| !Arc::ptr_eq(o, &self.own));
    }
}

/// Which connection closes for a new one, of `only` one address when its share is taken. It is
/// the oldest that no paired phone uses, from the address with the most of those, so a device
/// that opens many loses its own. After those, a phone past its share loses its oldest live
/// socket, which may be one it left behind when its Wi-Fi went.
fn makes_way(open: &[Arc<Open>], only: Option<IpAddr>) -> Option<usize> {
    let mut unpaired: HashMap<IpAddr, (usize, usize)> = HashMap::new();
    for (at, o) in open.iter().enumerate().filter(|(_, o)| !o.paired.load(Ordering::Relaxed) && only.is_none_or(|ip| o.ip == ip)) {
        unpaired.entry(o.ip).or_insert((0, at)).0 += 1;
    }
    let most = unpaired.into_values().max_by_key(|&(count, oldest)| (count, std::cmp::Reverse(oldest)));
    most.map(|(_, oldest)| oldest).or_else(|| open.iter().position(|o| Some(o.ip) == only && o.live.load(Ordering::Relaxed)))
}

/// What every route is behind: its body's size and how long it may stall, and who may ask.
fn within_limits<S: Clone + Send + Sync + 'static>(routes: Router<S>) -> Router<S> {
    routes.layer(DefaultBodyLimit::max(BODY_LIMIT)).layer(RequestBodyTimeoutLayer::new(BODY_STALL)).layer(middleware::from_fn(local_only))
}

fn routes(app: Shared) -> Router {
    let paired = Router::new()
        .route("/api/session", post(session))
        .route("/api/state", get(state))
        .route("/api/ws", get(ws))
        .route("/api/key", post(key))
        .route("/api/text", post(text))
        .route("/api/open", post(open))
        .route("/api/launch", post(launch))
        .route("/api/search", post(search))
        .route("/api/ask", post(ask).layer(DefaultBodyLimit::max(ASK_LIMIT)))
        .route("/api/kids", get(kids).put(set_kids))
        .route("/api/tell", get(tell).put(set_tell))
        .route("/api/tell/test", post(test_tell))
        .route("/api/layout", get(layout).put(set_layout))
        .route("/api/plugins", get(plugins))
        .route("/api/plugins/install", post(install_plugin).layer(DefaultBodyLimit::max(BUNDLE_LIMIT)))
        .route("/api/plugins/install-url", post(install_plugin_url))
        .route("/api/plugins/{id}/settings", put(plugin_setting).layer(DefaultBodyLimit::max(SETTING_LIMIT)))
        .route("/api/plugins/{id}/log", get(plugin_log))
        .route("/api/plugins/{id}/sheet", get(plugin_sheet).post(plugin_sheet_press))
        .route("/api/plugins/{id}/picture", get(plugin_picture))
        .route("/api/plugins/{id}/live", post(plugin_live))
        .route("/api/tv", get(tv_controls).post(tv_control))
        .route("/api/plugins/{id}/{command}", post(plugin_command))
        .route("/api/diagnostics", get(diagnostics))
        .route("/api/devices", get(devices))
        .route("/api/devices/{id}", delete(revoke_device))
        .route("/api/backup", get(backup))
        .route("/api/restore", post(restore).layer(DefaultBodyLimit::max(BACKUP_LIMIT)))
        .route("/api/backups", get(kept_backups))
        .route("/api/backups/{at}/restore", post(restore_kept_backup))
        .route("/api/art", get(art))
        .route("/api/settings", get(settings).put(set_setting))
        .route("/api/notifications", get(notifications))
        .route("/api/notifications/dismiss", post(dismiss_notification))
        .route("/api/message", post(message).layer(DefaultBodyLimit::max(ALERT_LIMIT)))
        .route("/api/alerts", get(alerts))
        .route("/api/alerts/key", post(new_alert_key).delete(clear_alert_key))
        .route("/api/alerts/test", post(test_alert))
        .route_layer(middleware::from_fn_with_state(Arc::clone(&app), require_token));
    let all = Router::new()
        .route("/api/pair", post(pair).layer(DefaultBodyLimit::max(1024)))
        .route("/api/alert", post(alert).layer(DefaultBodyLimit::max(ALERT_LIMIT)))
        .route("/signin/{plugin}/{key}", get(signed_in))
        .merge(paired)
        .fallback(get(static_file));
    within_limits(all).with_state(app)
}

// ---------------------------------------------------------------------------

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// The id of the paired device a request comes from, found by `require_token`.
#[derive(Clone)]
struct Paired(String);

fn bearer(headers: &HeaderMap) -> Option<String> {
    let (scheme, token) = headers.get(header::AUTHORIZATION)?.to_str().ok()?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("Bearer").then(|| token.trim().to_string())
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.trim().to_string())
}

/// Routes a page loads by URL, which cannot carry a header; read-only, so a cookie suffices.
fn cookie_route(method: &Method, path: &str) -> bool {
    method == Method::GET && matches!(path, "/api/art" | "/api/ws" | "/api/backup")
}

/// Every paired route: the token is checked here, before the handler reads the body. The session
/// cookie stands in for it on the cookie routes only. The connection is marked as a paired phone's.
async fn require_token(State(app): State<Shared>, mut req: Request, next: Next) -> Response {
    let headers = req.headers();
    let device = if let Some(token) = bearer(headers) {
        app.tokens.authenticate(&token, now_ms())
    } else if let Some(session) = cookie_route(req.method(), req.uri().path()).then(|| cookie(headers, SESSION_COOKIE)).flatten() {
        app.tokens.authenticate_session(&session, now_ms())
    } else {
        return ApiError(StatusCode::UNAUTHORIZED, t!("Pair this phone with the TV first.")).into_response();
    };
    if let Some(slot) = req.extensions().get::<Arc<Slot>>() {
        slot.own.paired.store(device.is_some(), Ordering::Relaxed);
    }
    let Some(device) = device else {
        return ApiError(StatusCode::UNAUTHORIZED, t!("The TV has forgotten this phone. Pair it again to carry on.")).into_response();
    };
    req.extensions_mut().insert(Paired(device));
    next.run(req).await
}

/// Answer only to devices on the TV's own network, and only to names a person would type or scan
/// for a device there, so a web page cannot rebind its own domain to the TV and talk to it.
async fn local_only(req: Request, next: Next) -> Response {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0.ip());
    if !peer.is_some_and(local_peer) {
        return (StatusCode::FORBIDDEN, t!("The TV answers only phones on its own network. Join the TV's Wi-Fi, then try again.")).into_response();
    }
    let host = req.headers().get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if !local_name(host) {
        return (StatusCode::MISDIRECTED_REQUEST, t!("Open the phone companion at the address the TV shows. In Settings on the TV, open Phone companion to find it.")).into_response();
    }
    next.run(req).await
}

/// Loopback, private, link-local or unique local: the TV itself or a device on its network.
fn local_peer(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local() || v6.is_unicast_link_local(),
    }
}

fn local_name(host_header: &str) -> bool {
    let host = if let Some(rest) = host_header.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host_header.rsplit_once(':').map(|(h, _)| h).unwrap_or(host_header)
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    host.parse::<std::net::IpAddr>().is_ok()
        || !host.contains('.')
        || [".local", ".lan", ".home", ".home.arpa", ".internal", ".localhost"].iter().any(|s| host.ends_with(s))
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(serde_json::json!({ "error": self.1 }))).into_response()
    }
}

fn bad(e: String) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, e)
}

/// A failure the launcher reported. It words its own, so a sentence passes as it is; anything
/// else goes to the log and the page reads `fallback` in the language in use.
fn refused(fallback: &'static str) -> impl FnOnce(String) -> ApiError {
    move |e| {
        if reads_as_sentence(&e) {
            return bad(e);
        }
        tracing::warn!("companion: {e}");
        bad(tr(fallback))
    }
}

// Translators: "New code" is a button on the TV's Phone companion screen.
const USED_CODE: &str = mark!("That code has been used or has expired. Choose New code on the TV and try again.");

fn json_raw(s: String) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], s).into_response()
}

/// A typed code, or the key from a QR link.
#[derive(Deserialize)]
struct PairBody {
    code: Option<String>,
    link: Option<String>,
}

async fn pair(State(app): State<Shared>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(body): Json<PairBody>) -> Result<Response, ApiError> {
    let name = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(device_name)
        .unwrap_or_else(|| t!("Phone"));
    let token = match (body.link, body.code) {
        (Some(link), _) => app.tokens.redeem_link(link.trim(), &name, now_ms()).map_err(|e| match e {
            crate::auth::RedeemError::NotSaved(e) => not_saved(e),
            _ => {
                tracing::warn!("companion: expired pairing link from {name}");
                ApiError(StatusCode::FORBIDDEN, tr(USED_CODE))
            }
        }),
        (None, Some(code)) => app.tokens.redeem(code.trim(), &name, peer.ip(), now_ms()).map_err(|e| match e {
            crate::auth::RedeemError::LockedOut => {
                tracing::warn!("companion: pairing locked out for {} after repeated wrong codes", peer.ip());
                ApiError(StatusCode::TOO_MANY_REQUESTS, t!("Too many wrong codes. Scan the QR code on the TV instead, or wait a few minutes and try again."))
            }
            crate::auth::RedeemError::Wrong => {
                tracing::warn!("companion: wrong pairing code from {name}");
                ApiError(StatusCode::FORBIDDEN, tr(USED_CODE))
            }
            crate::auth::RedeemError::NotSaved(e) => not_saved(e),
        }),
        (None, None) => Err(bad(t!("Type the six digits the TV shows."))),
    }?;
    Ok(Json(serde_json::json!({ "token": token, "device": app.actions.device_info().name })).into_response())
}

fn not_saved(e: String) -> ApiError {
    tracing::warn!("companion: a paired phone could not be saved ({e})");
    ApiError(StatusCode::SERVICE_UNAVAILABLE, t!("The TV couldn't save this phone, so it isn't paired. Check the TV has free space, then try again."))
}

/// Hands the page a cookie for the routes it loads by URL. It holds a value of its own, not the
/// token, because a browser sends it to every port on the TV's address. Strict same-site, never
/// readable by script, scoped to the API.
async fn session(State(app): State<Shared>, Extension(Paired(device)): Extension<Paired>) -> Result<Response, ApiError> {
    let session = app.tokens.new_session(&device).ok_or_else(|| ApiError(StatusCode::SERVICE_UNAVAILABLE, t!("The TV couldn't start a session for this phone. Try again in a moment.")))?;
    let cookie = format!("{SESSION_COOKIE}={session}; Path=/api; HttpOnly; SameSite=Strict; Max-Age=31536000");
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

/// "Chrome on Pixel 8" from a user agent, roughly.
fn device_name(ua: &str) -> String {
    let device = if ua.contains("iPhone") {
        "iPhone".to_string()
    } else if ua.contains("iPad") {
        "iPad".to_string()
    } else if ua.contains("Android") {
        let model = ua.split(';').nth(2).map(|s| s.split(')').next().unwrap_or("").split(" Build").next().unwrap_or("").trim());
        // Browsers that keep the model to themselves send "K" there, or their own version.
        let model = model.filter(|s| !s.is_empty() && *s != "K" && !s.starts_with("rv:"));
        model.map(str::to_string).unwrap_or_else(|| t!("Android phone"))
    } else if ua.contains("Macintosh") {
        "Mac".to_string()
    } else if ua.contains("Windows") {
        t!("Windows PC")
    } else if ua.contains("Linux") {
        "Linux".to_string()
    } else {
        t!("Phone")
    };
    let browser = if ua.contains("lgp-tool") {
        "lgp-tool"
    } else if ua.contains("Firefox") {
        "Firefox"
    } else if ua.contains("Edg/") {
        "Edge"
    } else if ua.contains("Chrome") {
        "Chrome"
    } else if ua.contains("Safari") {
        "Safari"
    } else {
        // Translators: names a paired device whose browser is not known. {device} is what it is, such as "iPhone" or "Phone".
        return t!("A browser on {device}", device = device);
    };
    // Translators: names a paired device by its browser and what it is, as in "Chrome on Pixel 8".
    t!("{browser} on {device}", browser = browser, device = device)
}

async fn state(State(app): State<Shared>) -> Response {
    json_raw(state_json(&app))
}

fn state_json(app: &App) -> String {
    format!(
        "{{\"device\":{},\"snapshot\":{}}}",
        serde_json::to_string(&app.actions.device_info()).unwrap_or_else(|_| "{}".into()),
        app.actions.snapshot_json()
    )
}

async fn ws(State(app): State<Shared>, Extension(Paired(device)): Extension<Paired>, Extension(slot): Extension<Arc<Slot>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Result<Response, ApiError> {
    // A socket opened by some other site's page is refused even with the cookie.
    let origin_host = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(|o| o.split_once("://").map(|(_, h)| h).unwrap_or(o).to_string());
    let host = headers.get(header::HOST).and_then(|v| v.to_str().ok()).unwrap_or("");
    if origin_host.is_some_and(|o| !o.eq_ignore_ascii_case(host)) {
        return Err(ApiError(StatusCode::FORBIDDEN, "cross-site socket".into()));
    }
    // The phone only ever sends pings here, so a large message is refused before it is read.
    Ok(upgrade.max_message_size(4096).max_frame_size(4096).on_upgrade(move |socket| async move {
        // The connection's place is held for as long as the socket is open.
        slot.own.live.store(true, Ordering::Relaxed);
        tokio::select! {
            _ = ws_loop(app, socket, device) => {}
            _ = slot.own.give_up.notified() => {}
        }
    }))
}

/// Pushes each new snapshot for as long as the device stays paired, and a heartbeat between
/// them so the page can tell a quiet TV from a gone one. Once the device is forgotten the socket
/// closes with `CLOSE_UNPAIRED`.
async fn ws_loop(app: Shared, mut socket: WebSocket, device: String) {
    let mut rx = app.revision.subscribe();
    let mut revoked = app.tokens.revocations();
    if socket.send(Message::Text(state_json(&app).into())).await.is_err() {
        return;
    }
    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + HEARTBEAT, HEARTBEAT);
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            changed = rx.changed() => {
                if changed.is_err() { return; }
                if !app.tokens.is_paired(&device) { break; }
                if socket.send(Message::Text(state_json(&app).into())).await.is_err() { return; }
            }
            changed = revoked.changed() => {
                if changed.is_err() { return; }
                if !app.tokens.is_paired(&device) { break; }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Ping(p))) => { let _ = socket.send(Message::Pong(p)).await; }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => return,
                    _ => {}
                }
            }
            _ = heartbeat.tick() => {
                if socket.send(Message::Text(HEARTBEAT_TEXT.into())).await.is_err() { return; }
            }
        }
    }
    let _ = socket.send(Message::Close(Some(CloseFrame { code: CLOSE_UNPAIRED, reason: "this phone is no longer paired".into() }))).await;
}

/// Runs a call into the launcher on tokio's blocking threads. The server has two workers, and a
/// resolve, an install or a store write waiting behind a big ingest would otherwise hold them.
async fn on_core<T: Send + 'static>(app: &Shared, f: impl FnOnce(&dyn CompanionActions) -> T + Send + 'static) -> Result<T, ApiError> {
    let actions = Arc::clone(&app.actions);
    tokio::task::spawn_blocking(move || f(actions.as_ref())).await.map_err(|e| {
        tracing::warn!("companion: a call into the launcher failed ({e})");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, t!("Lounge on the TV ran into a problem. Try again in a moment."))
    })
}

#[derive(Deserialize)]
struct KeyBody {
    key: String,
}
async fn key(State(app): State<Shared>, Json(b): Json<KeyBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.send_key(&b.key)).await?.map_err(refused(mark!("The TV didn't take that key. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct TextBody {
    text: String,
}
async fn text(State(app): State<Shared>, Json(b): Json<TextBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.type_text(&b.text)).await?.map_err(refused(mark!("The TV didn't take the text. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct ActionBody {
    action: String,
    /// The phone shows a sheet or a live picture itself, so the TV is left as it is.
    #[serde(default)]
    here: bool,
}
const NOT_OPENED: &str = mark!("The TV couldn't open that. Try it from the TV.");
/// Answers with what the press said, when it said anything.
async fn open(State(app): State<Shared>, Json(b): Json<ActionBody>) -> Result<Response, ApiError> {
    if b.here {
        let pressed = on_core(&app, move |a| a.perform_here(&b.action)).await?.map_err(refused(NOT_OPENED))?;
        return Ok(Json(pressed).into_response());
    }
    let say = on_core(&app, move |a| a.perform(&b.action)).await?.map_err(refused(mark!("The TV couldn't open that. Try it from the TV.")))?;
    Ok(match say {
        Some(say) => Json(serde_json::json!({ "say": say })).into_response(),
        None => StatusCode::NO_CONTENT.into_response(),
    })
}

#[derive(Deserialize)]
struct LaunchBody {
    package: String,
}
async fn launch(State(app): State<Shared>, Json(b): Json<LaunchBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.launch(&b.package)).await?.map_err(refused(mark!("The TV couldn't open that app. Is it still installed?")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct SearchBody {
    query: String,
}
async fn search(State(app): State<Shared>, Json(b): Json<SearchBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.search(&b.query)).await?.map_err(refused(mark!("The TV couldn't start the search. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AskBody {
    question: String,
}
/// Answers once the TV has, with its answer and a note beside it, either of which may be
/// missing. The wait is the launcher's: it lets one question wait at a time and holds no lock.
async fn ask(State(app): State<Shared>, Json(b): Json<AskBody>) -> Result<Response, ApiError> {
    let asked = on_core(&app, move |a| a.ask(&b.question)).await?.map_err(refused(mark!("The TV couldn't take the question. Try again.")))?;
    // An answer that is not JSON is passed on as none.
    let answer = asked.answer.and_then(|answer| serde_json::from_str::<serde_json::Value>(&answer).ok());
    Ok(Json(serde_json::json!({ "answer": answer, "note": asked.note })).into_response())
}

async fn kids(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.kids()).await?))
}

async fn set_kids(State(app): State<Shared>, Json(change): Json<crate::KidsChange>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, move |a| a.set_kids(change)).await?.map_err(refused(mark!("The TV couldn't change Kids mode. Try again.")))?))
}

#[derive(Deserialize)]
struct TellBody {
    /// Where the home is told. Left out or empty, nothing is told any more.
    #[serde(default)]
    address: Option<String>,
}

async fn tell(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.tell()).await?))
}

async fn set_tell(State(app): State<Shared>, Json(b): Json<TellBody>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, move |a| a.set_tell(b.address)).await?.map_err(refused(mark!("The TV couldn't keep that address. Try again.")))?))
}

async fn test_tell(State(app): State<Shared>) -> Result<StatusCode, ApiError> {
    on_core(&app, |a| a.test_tell()).await?.map_err(refused(mark!("The address didn't take the test. Check it and try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn layout(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(Json(on_core(&app, |a| a.layout()).await?).into_response())
}

async fn set_layout(State(app): State<Shared>, Json(patch): Json<LayoutPatch>) -> Result<Response, ApiError> {
    Ok(Json(on_core(&app, move |a| a.set_layout(patch)).await?.map_err(refused(mark!("The TV couldn't save that change. Try again.")))?).into_response())
}

async fn plugins(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.plugins_json()).await?))
}

/// The body of an upload that holds its turn, within the route's body limit and time.
async fn upload_body(req: Request) -> Result<Bytes, ApiError> {
    match tokio::time::timeout(UPLOAD_TIMEOUT, Bytes::from_request(req, &())).await {
        Ok(body) => body.map_err(|e| {
            tracing::warn!("companion: upload refused ({})", e.body_text());
            let said = if e.status() == StatusCode::PAYLOAD_TOO_LARGE { t!("That file is too big for the TV.") } else { t!("The file didn't arrive in full. Try again.") };
            ApiError(e.status(), said)
        }),
        Err(_) => Err(ApiError(StatusCode::REQUEST_TIMEOUT, t!("The file stopped arriving. Check this phone's Wi-Fi, then try again."))),
    }
}

/// The TV could not keep an upload long enough to read it.
fn not_stored(e: std::io::Error) -> ApiError {
    tracing::warn!("companion: an upload could not be stored ({e})");
    ApiError(StatusCode::INSUFFICIENT_STORAGE, t!("The TV couldn't store the file. Check it has free space, then try again."))
}

/// Waits for the one upload turn.
async fn upload_turn(app: &Shared) -> Result<tokio::sync::SemaphorePermit<'_>, ApiError> {
    app.uploads.acquire().await.map_err(|_| ApiError(StatusCode::SERVICE_UNAVAILABLE, t!("Lounge on the TV is stopping. Try again in a moment.")))
}

async fn install_plugin(State(app): State<Shared>, req: Request) -> Result<Response, ApiError> {
    let _turn = upload_turn(&app).await?;
    let body = upload_body(req).await?;
    if body.is_empty() {
        return Err(bad(t!("That file is empty. Choose the plugin's .lgp file.")));
    }
    let path = app.actions.temp_dir().join(format!("upload-{}.lgp", now_ms()));
    tokio::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new("."))).await.map_err(not_stored)?;
    tokio::fs::write(&path, &body).await.map_err(not_stored)?;
    let p = path.clone();
    let result = on_core(&app, move |a| a.install_plugin(&p)).await;
    let _ = tokio::fs::remove_file(&path).await;
    Ok(json_raw(result?.map_err(refused(mark!("The TV couldn't install that plugin. Check it is a Lounge plugin, then try again.")))?))
}

#[derive(Deserialize)]
struct UrlBody {
    url: String,
}
async fn install_plugin_url(State(app): State<Shared>, Json(b): Json<UrlBody>) -> Result<Response, ApiError> {
    let _turn = upload_turn(&app).await?;
    let path = app.actions.temp_dir().join(format!("download-{}.lgp", now_ms()));
    let p = path.clone();
    let result = on_core(&app, move |a| a.download(&b.url, &p).and_then(|()| a.install_plugin(&p))).await;
    let _ = tokio::fs::remove_file(&path).await;
    Ok(json_raw(result?.map_err(refused(mark!("The TV couldn't install from that link. Check the address, then try again.")))?))
}

#[derive(Deserialize)]
struct SettingBody {
    key: String,
    value: Option<String>,
}
async fn plugin_setting(State(app): State<Shared>, AxPath(id): AxPath<String>, Json(b): Json<SettingBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.set_plugin_setting(&id, &b.key, b.value)).await?.map_err(refused(mark!("The TV couldn't save that setting. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn plugin_log(State(app): State<Shared>, AxPath(id): AxPath<String>) -> Result<Response, ApiError> {
    Ok(Json(on_core(&app, move |a| a.plugin_log(&id)).await?).into_response())
}

#[derive(Deserialize)]
struct SheetQuery {
    id: String,
}
const NO_SHEET: &str = mark!("The TV couldn't read that from the plugin. Try again.");
async fn plugin_sheet(State(app): State<Shared>, AxPath(plugin): AxPath<String>, Query(q): Query<SheetQuery>) -> Result<Response, ApiError> {
    let json = on_core(&app, move |a| a.sheet_json(&plugin, &q.id)).await?.map_err(refused(NO_SHEET))?;
    Ok(([(header::CONTENT_TYPE, "application/json")], json).into_response())
}

#[derive(Deserialize)]
struct SheetPressBody {
    sheet: String,
    row: String,
    which: String,
    /// The mark of the row as the page was shown it. An empty one comes with a plain press.
    #[serde(default)]
    mark: Option<String>,
}
async fn plugin_sheet_press(State(app): State<Shared>, AxPath(plugin): AxPath<String>, Json(b): Json<SheetPressBody>) -> Result<Response, ApiError> {
    let pressed = on_core(&app, move |a| a.sheet_press(&plugin, &b.sheet, &b.row, &b.which, b.mark.as_deref())).await?.map_err(refused(mark!("The TV couldn't do that. Try again.")))?;
    Ok(Json(pressed).into_response())
}

#[derive(Deserialize)]
struct PictureQuery {
    url: String,
}
/// A live picture's frame. It is never kept, so each request shows what the camera sees now.
async fn plugin_picture(State(app): State<Shared>, AxPath(plugin): AxPath<String>, Query(q): Query<PictureQuery>) -> Result<Response, ApiError> {
    let bytes = on_core(&app, move |a| a.live_picture(&plugin, &q.url)).await?.map_err(|e| {
        tracing::debug!("companion: no live picture ({e})");
        ApiError(StatusCode::BAD_GATEWAY, t!("The picture isn't arriving."))
    })?;
    Ok(([(header::CONTENT_TYPE, picture_mime(&bytes)), (header::CACHE_CONTROL, "no-store")], bytes).into_response())
}

#[derive(Deserialize)]
struct LiveBody {
    url: String,
    #[serde(default)]
    title: String,
    /// Open the picture on the TV, where the phone would otherwise ask for a new address.
    #[serde(default)]
    tv: bool,
}
async fn plugin_live(State(app): State<Shared>, AxPath(plugin): AxPath<String>, Json(b): Json<LiveBody>) -> Result<Response, ApiError> {
    if b.tv {
        on_core(&app, move |a| a.live_on_tv(&plugin, &b.url, &b.title)).await?.map_err(refused(NOT_OPENED))?;
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    let url = on_core(&app, move |a| a.live_again(&plugin, &b.url)).await?.map_err(refused(mark!("The picture has no address now.")))?;
    Ok(Json(serde_json::json!({ "url": url })).into_response())
}

async fn tv_controls(State(app): State<Shared>) -> Result<Response, ApiError> {
    let json = on_core(&app, |a| a.tv_controls_json()).await?.map_err(refused(mark!("The TV couldn't list its controls. Try again.")))?;
    Ok(([(header::CONTENT_TYPE, "application/json")], json).into_response())
}

#[derive(Deserialize)]
struct TvControlBody {
    id: String,
}
async fn tv_control(State(app): State<Shared>, Json(b): Json<TvControlBody>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.tv_control(&b.id)).await?.map_err(refused(mark!("The TV didn't answer. Check that HDMI-CEC is on in the TV's settings, then try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct AlertBody {
    title: String,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default, alias = "duration")]
    seconds: Option<u32>,
    /// A chime with the pop-up: only `true` asks for one, and anything else leaves it quiet.
    #[serde(default, deserialize_with = "only_true")]
    sound: bool,
}

/// True for a JSON `true` alone, so a hint an automation got wrong costs the chime and not the pop-up.
fn only_true<'de, D: serde::Deserializer<'de>>(d: D) -> Result<bool, D::Error> {
    Ok(matches!(serde::Deserialize::deserialize(d)?, serde_json::Value::Bool(true)))
}

/// A pop-up from the home. It is let in by its own key and not by a phone's, so what rings the
/// bell can do nothing else on the TV.
async fn alert(State(app): State<Shared>, headers: HeaderMap, Json(b): Json<AlertBody>) -> Result<StatusCode, ApiError> {
    if !bearer(&headers).is_some_and(|key| app.tokens.alert_allowed(&key)) {
        return Err(ApiError(StatusCode::UNAUTHORIZED, t!("That isn't the key the TV made for pop-ups. Make a new one in the phone companion, under More.")));
    }
    let Some(alert) = crate::Alert::tidy(&b.title, b.message.as_deref(), b.image.as_deref(), b.seconds) else {
        return Err(bad(t!("A pop-up needs a title to show.")));
    };
    let alert = crate::Alert { sound: b.sound, ..alert };
    on_core(&app, move |a| a.alert(alert)).await?.map_err(refused(mark!("The TV couldn't show that pop-up. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

/// The TV's settings as it words them, in groups, each with what it can be set to.
async fn settings(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.phone_view("settings")).await?.map_err(refused(mark!("The TV couldn't list its settings. Try again.")))?))
}

#[derive(Deserialize)]
struct TvSettingBody {
    key: String,
    value: String,
}

async fn set_setting(State(app): State<Shared>, Json(b): Json<TvSettingBody>) -> Result<StatusCode, ApiError> {
    // A setting's name is a word, and its value one short line.
    let named = !b.key.is_empty() && b.key.len() <= 40 && b.key.bytes().all(|c| c.is_ascii_lowercase() || c == b'_');
    if !named || b.value.len() > SETTING_VALUE_LIMIT || b.value.chars().any(char::is_control) {
        return Err(bad(t!("The TV doesn't have that setting.")));
    }
    on_core(&app, move |a| a.phone_command(&format!("setting:{}={}", b.key, b.value))).await?.map_err(refused(mark!("The TV couldn't change that setting. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

/// What apps on the TV have posted, as the TV shows them.
async fn notifications(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.phone_view("notifications")).await?.map_err(refused(mark!("The TV couldn't list its notifications. Try again.")))?))
}

#[derive(Deserialize)]
struct DismissBody {
    /// The notification to dismiss, or none for all that can be.
    #[serde(default)]
    key: Option<String>,
}

async fn dismiss_notification(State(app): State<Shared>, Json(b): Json<DismissBody>) -> Result<StatusCode, ApiError> {
    let command = match b.key {
        Some(key) if key.len() <= NOTIFICATION_KEY_LIMIT && !key.chars().any(char::is_control) => format!("notification:dismiss:{key}"),
        Some(_) => return Err(bad(t!("The TV doesn't have that notification."))),
        None => "notification:dismiss_all".to_string(),
    };
    on_core(&app, move |a| a.phone_command(&command)).await?.map_err(refused(mark!("The TV couldn't dismiss that. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
struct MessageBody {
    text: String,
}

/// A few words from the phone, shown on the TV as a pop-up.
async fn message(State(app): State<Shared>, Json(b): Json<MessageBody>) -> Result<StatusCode, ApiError> {
    let Some(alert) = crate::Alert::tidy(&b.text, None, None, None) else {
        return Err(bad(t!("Write something to show on the TV first.")));
    };
    on_core(&app, move |a| a.alert(alert)).await?.map_err(refused(mark!("The TV couldn't show that pop-up. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn alerts(State(app): State<Shared>) -> Response {
    Json(serde_json::json!({ "keySet": app.tokens.has_alert_key() })).into_response()
}

async fn new_alert_key(State(app): State<Shared>) -> Result<Response, ApiError> {
    let key = app.tokens.new_alert_key().map_err(|e| {
        tracing::warn!("companion: no key for pop-ups ({e})");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, t!("The TV couldn't make a key. Check it has free space, then try again."))
    })?;
    Ok(Json(serde_json::json!({ "key": key })).into_response())
}

async fn clear_alert_key(State(app): State<Shared>) -> Result<StatusCode, ApiError> {
    app.tokens.clear_alert_key().map_err(|e| {
        tracing::warn!("companion: the key for pop-ups was not removed ({e})");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, t!("The TV couldn't remove the key. Try again."))
    })?;
    Ok(StatusCode::NO_CONTENT)
}

/// Shows a pop-up from the phone, to see where and how one appears.
async fn test_alert(State(app): State<Shared>) -> Result<StatusCode, ApiError> {
    // Translators: the title and the line under it of a pop-up sent to the TV as a test.
    let alert = crate::Alert::tidy(&t!("This is a pop-up from your home"), Some(&t!("A ring at the door would show here.")), None, Some(10)).unwrap_or_default();
    // With its chime, so the person hears what a sender that asks for one sounds like.
    let alert = crate::Alert { sound: true, ..alert };
    on_core(&app, move |a| a.alert(alert)).await?.map_err(refused(mark!("The TV couldn't show that pop-up. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn plugin_command(State(app): State<Shared>, AxPath((id, command)): AxPath<(String, String)>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.plugin_command(&id, &command)).await?.map_err(refused(mark!("The TV couldn't do that with the plugin. Try again.")))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn diagnostics(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(json_raw(on_core(&app, |a| a.diagnostics_json()).await?))
}

async fn devices(State(app): State<Shared>, Extension(Paired(device)): Extension<Paired>) -> Response {
    Json(app.tokens.devices(Some(&device))).into_response()
}

async fn revoke_device(State(app): State<Shared>, AxPath(id): AxPath<String>) -> Result<StatusCode, ApiError> {
    match app.tokens.revoke(&id) {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err(ApiError(StatusCode::NOT_FOUND, t!("The TV had already forgotten that phone."))),
        Err(e) => {
            tracing::warn!("companion: a forgotten phone could not be saved ({e})");
            Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, t!("Forgotten, but the TV couldn't save that, so a restart could bring it back. Try again.")))
        }
    }
}

async fn backup(State(app): State<Shared>) -> Result<Response, ApiError> {
    let json = on_core(&app, |a| a.export_json()).await?;
    Ok((
        [(header::CONTENT_TYPE, "application/json"), (header::CONTENT_DISPOSITION, "attachment; filename=\"lounge-backup.json\"")],
        json,
    )
        .into_response())
}

async fn restore(State(app): State<Shared>, req: Request) -> Result<StatusCode, ApiError> {
    let _turn = upload_turn(&app).await?;
    let body = upload_body(req).await?;
    let json = String::from_utf8(body.to_vec()).map_err(|_| bad(tr(NOT_A_BACKUP)))?;
    on_core(&app, move |a| a.import_json(&json)).await?.map_err(refused(NOT_A_BACKUP))?;
    Ok(StatusCode::NO_CONTENT)
}

/// When each backup the TV keeps by itself was made, in milliseconds, newest first.
async fn kept_backups(State(app): State<Shared>) -> Result<Response, ApiError> {
    Ok(Json(on_core(&app, |a| a.kept_backups()).await?).into_response())
}

async fn restore_kept_backup(State(app): State<Shared>, AxPath(at): AxPath<i64>) -> Result<StatusCode, ApiError> {
    on_core(&app, move |a| a.restore_kept_backup(at)).await?.map_err(refused(NOT_A_BACKUP))?;
    Ok(StatusCode::NO_CONTENT)
}

// Translators: "Download backup" is a button in the phone app.
const NOT_A_BACKUP: &str = mark!("That file isn't a Lounge backup. Choose a file that Download backup saved.");

#[derive(Deserialize)]
struct ArtQuery {
    path: String,
}
async fn art(State(app): State<Shared>, Query(q): Query<ArtQuery>) -> Result<Response, ApiError> {
    let requested = PathBuf::from(&q.path);
    let canonical = tokio::fs::canonicalize(&requested).await.map_err(|_| ApiError(StatusCode::NOT_FOUND, "no such image".into()))?;
    let mut inside = false;
    for root in app.actions.art_roots() {
        let root_canonical = tokio::fs::canonicalize(&root).await.unwrap_or(root);
        if canonical.starts_with(&root_canonical) {
            inside = true;
            break;
        }
    }
    // Only the launcher knows a plugin's icon, and asking it may wait on what it is doing.
    let asked = canonical.clone();
    if !inside && !on_core(&app, move |a| a.is_plugin_icon(&asked)).await? {
        return Err(ApiError(StatusCode::FORBIDDEN, "not an artwork file".into()));
    }
    let bytes = tokio::fs::read(&canonical).await.map_err(|_| ApiError(StatusCode::NOT_FOUND, "no such image".into()))?;
    // An SVG opened by its own address is a page: this keeps it from running anything or asking for more.
    let locked = (header::CONTENT_SECURITY_POLICY, "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:");
    // Only a plugin's carried SVG, checked as it was kept, lies among the pictures under this name.
    let mime = if canonical.extension().is_some_and(|x| x == "svg") { "image/svg+xml" } else { picture_mime(&bytes) };
    Ok(([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "private, max-age=86400"), locked], bytes).into_response())
}

/// A picture's type from its first bytes; anything else is sent as plain bytes, never as a page.
fn picture_mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else {
        "application/octet-stream"
    }
}

/// Where a sign-in a plugin started comes back to, on whatever phone made it. The phone need not
/// be paired: the page hands its query to the plugin and says to look at the TV.
async fn signed_in(State(app): State<Shared>, AxPath((plugin, key)): AxPath<(String, String)>, uri: Uri) -> Response {
    let query = uri.query().unwrap_or_default().to_string();
    let (status, title, words) = match on_core(&app, move |a| a.signed_in(&plugin, &key, &query)).await {
        // Translators: the heading and the words of the page a sign-in ends on. {plugin} is the plugin that asked for it, such as Spotify.
        Ok(Ok(name)) => (StatusCode::OK, t!("Signed in"), t!("{plugin} has what it needs. Look at the TV.", plugin = name)),
        // Translators: the heading of the page a sign-in ends on when it did not go through.
        Ok(Err(why)) => (StatusCode::CONFLICT, t!("Not signed in"), why),
        Err(ApiError(status, why)) => (status, t!("Not signed in"), why),
    };
    (status, [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-store")], landing_page(&title, &words)).into_response()
}

/// The page a sign-in ends on. It stands alone, so it reads the same on a phone that has never
/// opened the companion.
fn landing_page(title: &str, words: &str) -> String {
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>{title}</title><style>\
         @font-face{{font-family:'Bricolage Headline';src:url('/fonts/bricolage-headline.woff2') format('woff2');font-weight:600;font-display:swap}}\
         @font-face{{font-family:'Figtree';src:url('/fonts/figtree-regular.woff2') format('woff2');font-weight:400;font-display:swap}}\
         html{{color-scheme:dark}}body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#120e27;color:#f6efe7;font-family:'Figtree',system-ui,sans-serif}}\
         main{{padding:32px;max-width:26em}}h1{{font-family:'Bricolage Headline',system-ui,sans-serif;font-weight:600;font-size:28px;margin:0 0 12px}}\
         p{{margin:0;color:#a8a0c2;font-size:17px;line-height:1.45}}\
         </style></head><body><main><h1>{title}</h1><p>{}</p></main></body></html>",
        escape(words),
        title = escape(title),
        lang = lounge_words::language(),
    )
}

/// The app's page marked as written in `lang`, so the app loads that language before it draws.
fn in_language(page: &[u8], lang: &str) -> Vec<u8> {
    String::from_utf8_lossy(page).replacen("<html lang=\"en\">", &format!("<html lang=\"{lang}\">"), 1).into_bytes()
}

/// Whether a browser takes a gzipped answer, by what its `Accept-Encoding` lists and does not rule out.
fn takes_gzip(headers: &HeaderMap) -> bool {
    let listed = headers.get_all(header::ACCEPT_ENCODING).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(','));
    listed.into_iter().any(|coding| {
        let mut parts = coding.split(';').map(str::trim);
        let named = parts.next().is_some_and(|name| name.eq_ignore_ascii_case("gzip"));
        named && !parts.any(|p| p.strip_prefix("q=").and_then(|q| q.trim().parse::<f32>().ok()) == Some(0.0))
    })
}

async fn static_file(uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() { "index.html" } else { path };
    // App routes without a dot ("/share") are the single page itself.
    let served = if Assets::get(path).is_some() || path.contains('.') { path } else { "index.html" };
    match Assets::get(served) {
        Some(file) => {
            let mime = mime_guess::from_path(served).first_or_octet_stream();
            let cache = if path.starts_with("assets/") || path.starts_with("fonts/") { "public, max-age=31536000, immutable" } else { "no-cache" };
            // The page's build writes a gzipped copy beside each script and style sheet. A browser
            // that takes gzip is sent that copy as it is, so the TV compresses nothing itself.
            let gzipped = Assets::get(&format!("{served}.gz"));
            let varies = gzipped.is_some();
            let packed = gzipped.filter(|_| takes_gzip(&headers));
            let encoded = packed.is_some();
            let file = packed.unwrap_or(file);
            let data = if served == "index.html" { in_language(&file.data, &lounge_words::language()).into() } else { file.data };
            // The page is never shown inside another, a file is taken for what it is said to be,
            // and a link the page opens does not tell the other site the TV's address.
            let guards = [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, cache.to_string()),
                (header::REFERRER_POLICY, "no-referrer".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
                (header::CONTENT_SECURITY_POLICY, "frame-ancestors 'none'".to_string()),
            ];
            let mut response = (guards, data).into_response();
            if varies {
                response.headers_mut().insert(header::VARY, header::HeaderValue::from_static("accept-encoding"));
            }
            if encoded {
                response.headers_mut().insert(header::CONTENT_ENCODING, header::HeaderValue::from_static("gzip"));
            }
            response
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gzip_is_sent_only_where_it_is_taken() {
        let asked = |value: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::ACCEPT_ENCODING, value.parse().unwrap());
            takes_gzip(&h)
        };
        for yes in ["gzip", "gzip, deflate", "deflate, GZIP;q=0.8", "br;q=1.0, gzip;q=0.001"] {
            assert!(asked(yes), "{yes}");
        }
        for no in ["", "identity", "br, deflate", "gzip;q=0", "gzip; q=0.0, deflate", "x-gzip-like"] {
            assert!(!asked(no), "{no}");
        }
        assert!(!takes_gzip(&HeaderMap::new()));
    }

    #[test]
    fn only_local_names_are_answered() {
        for ok in ["192.168.0.84:8787", "[fe80::1]:8787", "10.0.0.5", "tv:8787", "living-room.local", "tv.lan:8787", "localhost:8787"] {
            assert!(local_name(ok), "{ok}");
        }
        for no in ["attacker.example", "evil.com:8787", "", "rebind.attacker.example:8787"] {
            assert!(!local_name(no), "{no}");
        }
    }

    #[test]
    fn only_devices_on_the_home_network_are_answered() {
        for ok in ["192.168.0.20", "10.1.2.3", "172.16.5.4", "169.254.3.4", "127.0.0.1", "::1", "fe80::1", "fd12:3456::1", "::ffff:192.168.1.9"] {
            assert!(local_peer(ok.parse().unwrap()), "{ok}");
        }
        for no in ["8.8.8.8", "172.32.0.1", "100.64.0.1", "203.0.113.7", "2001:db8::1", "::ffff:8.8.8.8"] {
            assert!(!local_peer(no.parse().unwrap()), "{no}");
        }

        let router = Router::new().route("/", get(|| async { "ok" })).layer(middleware::from_fn(local_only));
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let status = |peer: Option<&str>| {
            let mut req = Request::builder().uri("/").header(header::HOST, "tv.local").body(axum::body::Body::empty()).unwrap();
            if let Some(peer) = peer {
                req.extensions_mut().insert(ConnectInfo(SocketAddr::new(peer.parse().unwrap(), 50_000)));
            }
            runtime.block_on(router.clone().oneshot(req)).unwrap().status()
        };
        assert_eq!(status(Some("192.168.1.9")), StatusCode::OK);
        assert_eq!(status(Some("203.0.113.7")), StatusCode::FORBIDDEN);
        assert_eq!(status(None), StatusCode::FORBIDDEN);
    }

    #[test]
    fn the_page_keeps_the_tv_s_address_to_itself_and_is_not_framed() {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        for path in ["/", "/share", "/mark.png"] {
            let answer = runtime.block_on(static_file(Uri::from_static(path), HeaderMap::new()));
            let said = |name: header::HeaderName| answer.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
            assert_eq!(answer.status(), StatusCode::OK, "{path}");
            assert_eq!(said(header::REFERRER_POLICY).as_deref(), Some("no-referrer"), "{path}");
            assert_eq!(said(header::X_CONTENT_TYPE_OPTIONS).as_deref(), Some("nosniff"), "{path}");
            assert_eq!(said(header::CONTENT_SECURITY_POLICY).as_deref(), Some("frame-ancestors 'none'"), "{path}");
        }
    }

    /// Sends each part, waiting `pause` seconds after it, then reads until the server closes the
    /// connection. Gives what it answered and how many seconds that took.
    async fn sent_in_parts(to: SocketAddr, parts: &[&str], pause: u64) -> (String, u64) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut s = tokio::net::TcpStream::connect(to).await.unwrap();
        for part in parts {
            s.write_all(part.as_bytes()).await.unwrap();
            tokio::time::sleep(Duration::from_secs(pause)).await;
        }
        let began = tokio::time::Instant::now();
        let mut answer = String::new();
        let _ = tokio::time::timeout(Duration::from_secs(600), s.read_to_string(&mut answer)).await;
        (answer, began.elapsed().as_secs())
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_stops_arriving_is_closed_and_a_slow_one_is_answered() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let to = listener.local_addr().unwrap();
        let router = within_limits(Router::new().route("/", post(|body: String| async move { body })));
        let (_stop, stopped) = tokio::sync::oneshot::channel();
        tokio::spawn(async move { serve(listener, router, stopped, &AtomicBool::new(true)).await });

        let head = "POST / HTTP/1.1\r\nHost: tv.local\r\nConnection: close\r\nContent-Length: 8\r\n\r\n";
        assert_eq!(sent_in_parts(to, &["POST / HTTP/1.1\r\n"], 0).await, (String::new(), HEAD_TIMEOUT.as_secs()));
        let (answer, after) = sent_in_parts(to, &[head, "ab"], 0).await;
        assert!(answer.starts_with("HTTP/1.1 400") && after == BODY_STALL.as_secs(), "{after} s: {answer}");
        // One that keeps coming may take longer in all than it may stop for.
        let (answer, _) = sent_in_parts(to, &[head, "ab", "cd", "ef", "gh"], 20).await;
        assert!(answer.starts_with("HTTP/1.1 200") && answer.ends_with("abcdefgh"), "{answer}");
    }

    #[test]
    fn cookies_are_read_by_name() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; lounge_session=tok; b=2".parse().unwrap());
        assert_eq!(cookie(&h, SESSION_COOKIE).as_deref(), Some("tok"));
        assert!(cookie_route(&Method::GET, "/api/art"));
        assert!(!cookie_route(&Method::POST, "/api/backup"));
        assert!(!cookie_route(&Method::GET, "/api/state"));
    }

    #[test]
    fn the_bearer_scheme_is_read_in_any_case() {
        let with = |value: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::AUTHORIZATION, value.parse().unwrap());
            bearer(&h)
        };
        assert_eq!(with("Bearer tok").as_deref(), Some("tok"));
        assert_eq!(with("bearer tok").as_deref(), Some("tok"));
        assert_eq!(with("Basic tok"), None);
        assert_eq!(with("Bearertok"), None);
    }

    #[test]
    fn device_names_read_well() {
        assert_eq!(device_name("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"), "Safari on iPhone");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 14; Pixel 8 Build/UQ1A) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120 Mobile Safari/537.36"), "Chrome on Pixel 8");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Mobile Safari/537.36"), "Chrome on Android phone");
        assert_eq!(device_name("Mozilla/5.0 (Android 15; Mobile; rv:140.0) Gecko/140.0 Firefox/140.0"), "Firefox on Android phone");
        assert_eq!(device_name("Mozilla/5.0 (X11; Linux x86_64; rv:140.0) Gecko/20100101 Firefox/140.0"), "Firefox on Linux");
        // The plugin tool pairs a computer as a browser does.
        assert_eq!(device_name("lgp-tool/1.0 (Linux)"), "lgp-tool on Linux");
        assert_eq!(device_name("lgp-tool/1.0 (Macintosh)"), "lgp-tool on Mac");
    }
}
