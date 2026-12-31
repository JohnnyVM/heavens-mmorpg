use crate::{
    command::{Command, Privilege, Result},
    protocol::{ClientMessage, Role, ServerMessage, VERSION},
    runtime::{Frame, Runtime, Transfer},
    server::World,
    world::{Controller, Crossing, CrossingKind, TICK_HZ},
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path, State,
    },
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use serde_json::json;
use std::{
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, RwLock},
    time::Duration,
};
use tokio::{
    sync::{broadcast, watch},
    time::timeout,
};

#[derive(Clone)]
struct AppState {
    alias: Arc<str>,
    world: Arc<RwLock<World>>,
    observer_token: Option<Arc<str>>,
    superuser_token: Option<Arc<str>>,
    public_origin: Option<Arc<str>>,
    browser_port: u16,
    port: u16,
    client: PathBuf,
}

fn token(key: &str) -> Option<Arc<str>> {
    std::env::var(key)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(Arc::from)
}

pub async fn portal(
    alias: String,
    world: Arc<RwLock<World>>,
    port: Option<u16>,
) -> Result<SocketAddr> {
    let bind = std::env::var("HEAVENS_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".into());
    let mut address = bind.parse::<SocketAddr>().map_err(|e| e.to_string())?;
    if let Some(port) = port {
        address.set_port(port);
    }
    let client =
        PathBuf::from(std::env::var("HEAVENS_CLIENT_DIR").unwrap_or_else(|_| "client/dist".into()));
    if !client.join("index.html").is_file() {
        return Err(
            "build the client with npm run build in client/ before opening a portal".into(),
        );
    }
    let listener = tokio::net::TcpListener::bind(address)
        .await
        .map_err(|e| e.to_string())?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let state = AppState {
        alias: alias.into(),
        world,
        observer_token: token("HEAVENS_OBSERVER_TOKEN"),
        superuser_token: token("HEAVENS_SUPERUSER_TOKEN"),
        public_origin: token("HEAVENS_PUBLIC_ORIGIN"),
        browser_port: std::env::var("HEAVENS_BROWSER_PORT")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(address.port()),
        client,
        port: address.port(),
    };
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(upgrade))
        .route("/portal", get(info))
        .route("/maps/{map}/{file}", get(map_file))
        .route(
            "/",
            get(|State(s): State<AppState>| async move {
                asset(s.client.join("index.html"), "text/html; charset=utf-8").await
            }),
        )
        .route(
            "/world-display.wasm",
            get(|State(s): State<AppState>| async move {
                asset(s.client.join("world-display.wasm"), "application/wasm").await
            }),
        )
        .route("/assets/{file}", get(client_file))
        .with_state(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            eprintln!("portal {address}: {e}");
        }
    });
    Ok(address)
}

async fn info(State(state): State<AppState>) -> impl IntoResponse {
    let world = state.world.read().unwrap();
    let entry = world.entry.as_ref().unwrap();
    let frame = world.instances[entry].frames.borrow();
    (
        [(
            "x-heavens-server-version",
            concat!("v", env!("CARGO_PKG_VERSION")),
        )],
        axum::Json(json!({"world":state.alias.as_ref(),"entry":entry,"map":frame.snapshot.map_id})),
    )
}

async fn map_file(
    State(state): State<AppState>,
    Path((map, file)): Path<(String, String)>,
) -> Response {
    let world = state.world.read().unwrap();
    let Some(files) = world.maps.get(&map) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match file.as_str() {
        name if name == format!("{map}.json") => (
            [(header::CONTENT_TYPE, "application/json")],
            files.json.clone(),
        )
            .into_response(),
        name if name == format!("{map}.glb") => (
            [(header::CONTENT_TYPE, "model/gltf-binary")],
            files.glb.clone(),
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn client_file(State(state): State<AppState>, Path(file): Path<String>) -> Response {
    if !file
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return StatusCode::NOT_FOUND.into_response();
    }
    let mime = if file.ends_with(".js") {
        "text/javascript"
    } else if file.ends_with(".css") {
        "text/css"
    } else if file.ends_with(".ogg") {
        "audio/ogg"
    } else {
        return StatusCode::NOT_FOUND.into_response();
    };
    asset(state.client.join("assets").join(file), mime).await
}

async fn asset(path: PathBuf, mime: &'static str) -> Response {
    match tokio::fs::read(path).await {
        Ok(data) => ([(header::CONTENT_TYPE, mime)], data).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn upgrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    if let Some(origin) = headers.get("origin") {
        if !origin.to_str().is_ok_and(|origin| {
            allowed_origin(origin, state.browser_port)
                || allowed_origin(origin, state.port)
                || state.public_origin.as_deref() == Some(origin)
        }) {
            return StatusCode::FORBIDDEN.into_response();
        }
    }
    ws.max_message_size(4096)
        .max_frame_size(4096)
        .on_upgrade(move |socket| session(socket, state))
}

fn allowed_origin(origin: &str, browser_port: u16) -> bool {
    [5173, 4173, browser_port].into_iter().any(|port| {
        origin == format!("http://localhost:{port}") || origin == format!("http://127.0.0.1:{port}")
    })
}

async fn send(socket: &mut WebSocket, message: ServerMessage<'_>) -> bool {
    let Ok(text) = serde_json::to_string(&message) else {
        return false;
    };
    matches!(
        timeout(
            Duration::from_secs(2),
            socket.send(Message::Text(text.into()))
        )
        .await,
        Ok(Ok(()))
    )
}

async fn error(socket: &mut WebSocket, code: &'static str, message: &str) -> bool {
    send(socket, ServerMessage::Error { code, message }).await
}

async fn handshake_message(socket: &mut WebSocket) -> Option<ClientMessage> {
    match timeout(Duration::from_secs(10), socket.recv()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str(&text).ok(),
        _ => None,
    }
}

async fn session(mut socket: WebSocket, state: AppState) {
    let Some(ClientMessage::Hello {
        version,
        role,
        token,
    }) = handshake_message(&mut socket).await
    else {
        error(
            &mut socket,
            "expected_hello",
            "Send a valid hello message first.",
        )
        .await;
        return;
    };
    if version != VERSION {
        error(
            &mut socket,
            "version_mismatch",
            "Unsupported protocol version.",
        )
        .await;
        return;
    }

    let required = match role {
        Role::Player => None,
        Role::Observer => Some(&state.observer_token),
        Role::Superuser => Some(&state.superuser_token),
    };
    if required
        .is_some_and(|expected| expected.is_none() || token.as_deref() != expected.as_deref())
    {
        error(&mut socket, "access_denied", "Invalid session credentials.").await;
        return;
    }
    if !send(
        &mut socket,
        ServerMessage::Welcome {
            version: VERSION,
            role,
            tick_hz: TICK_HZ,
        },
    )
    .await
    {
        return;
    }
    let Some(ClientMessage::JoinInstance { instance_id }) = handshake_message(&mut socket).await
    else {
        error(&mut socket, "invalid_instance", "Expected join_instance.").await;
        return;
    };
    let selected = {
        let world = state.world.read().unwrap();
        let entry = world.entry.as_ref().unwrap();
        let alias = instance_id.as_ref().unwrap_or(entry);
        if role == Role::Player && alias != entry {
            None
        } else {
            world
                .instances
                .get(alias)
                .cloned()
                .map(|runtime| (alias.clone(), runtime))
        }
    };
    let Some((alias, runtime)) = selected else {
        error(&mut socket, "invalid_instance", "Instance unavailable.").await;
        return;
    };
    let user = if role == Role::Observer {
        None
    } else {
        match runtime.login().await {
            Ok(id) => Some(id),
            Err(message) => {
                error(&mut socket, "login_failed", &message).await;
                return;
            }
        }
    };
    stream(&mut socket, &state, alias, runtime, role, user).await;
}

async fn execute(
    line: &str,
    world: &str,
    instance: &str,
    runtime: &Runtime,
    role: Role,
    user: Option<u32>,
) -> Result<serde_json::Value> {
    let privilege = if role == Role::Superuser {
        Privilege::Superuser
    } else {
        Privilege::Guest
    };
    if role == Role::Observer {
        return Err("read only".into());
    }
    let command = Command::parse(line, privilege)?;
    if matches!(command, Command::Help(_)) {
        return Ok(json!(Command::help(privilege)));
    }
    let user = user.ok_or("read only")?;
    let scope = command.scope().ok_or("permission denied")?;
    if scope.world.as_deref().is_some_and(|w| w != world)
        || scope.instance.as_deref().is_some_and(|i| i != instance)
    {
        return Err("target outside current instance".into());
    }
    runtime.execute(command, Controller::User(user)).await
}

enum Updates {
    Latest(watch::Receiver<Arc<Frame>>),
    Observer {
        changes: broadcast::Receiver<Arc<Frame>>,
        revision: Option<u64>,
    },
}

impl Updates {
    fn new(runtime: &Runtime, role: Role) -> Option<Self> {
        if role == Role::Observer {
            return Some(Self::Observer {
                changes: runtime.subscribe()?,
                revision: None,
            });
        }
        let mut frames = runtime.frames.clone();
        frames.mark_changed();
        Some(Self::Latest(frames))
    }

    async fn next(&mut self, runtime: &Runtime) -> Option<Arc<Frame>> {
        match self {
            Self::Latest(frames) => {
                frames.changed().await.ok()?;
                Some(frames.borrow_and_update().clone())
            }
            Self::Observer { changes, revision } => {
                // Subscribe before reading the baseline so a running tick
                // followed immediately by a pause cannot be overwritten.
                let frame = loop {
                    let Some(last) = *revision else {
                        break runtime.frames.borrow().clone();
                    };
                    match changes.recv().await {
                        Ok(frame) if frame.snapshot.revision > last => break frame,
                        Ok(_) => continue,
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            *changes = changes.resubscribe();
                            break runtime.frames.borrow().clone();
                        }
                        Err(broadcast::error::RecvError::Closed) => return None,
                    }
                };
                *revision = Some(frame.snapshot.revision);
                Some(frame)
            }
        }
    }
}

struct Session {
    runtime: Runtime,
    user: Option<u32>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(user) = self.user {
            let runtime = self.runtime.clone();
            tokio::spawn(async move { runtime.logout(user).await });
        }
    }
}

struct RevivalRetry {
    crossing: Crossing,
    source_tick: u64,
    destination: Option<(watch::Receiver<Arc<Frame>>, u64)>,
}

async fn wait_for_destination(retry: &mut Option<RevivalRetry>, state: &AppState, instance: &str) {
    if let Some(retry) = retry {
        if let Some((frames, revision)) = &mut retry.destination {
            if frames
                .wait_for(|frame| frame.snapshot.revision > *revision)
                .await
                .is_ok()
            {
                return;
            }
        } else if retry.crossing.destination != instance {
            // Check and subscribe under the same lock so an insertion cannot be missed.
            loop {
                let mut added = {
                    let world = state.world.read().unwrap();
                    if world.instances.contains_key(&retry.crossing.destination) {
                        return;
                    }
                    world.instance_added.subscribe()
                };
                if added.changed().await.is_err() {
                    break;
                }
            }
        }
    }
    std::future::pending().await
}

async fn stream(
    socket: &mut WebSocket,
    state: &AppState,
    mut instance: String,
    runtime: Runtime,
    role: Role,
    user: Option<u32>,
) {
    let mut session = Session { runtime, user };
    loop {
        if !send(
            socket,
            ServerMessage::Joined {
                instance_id: &instance,
                npc_id: user,
            },
        )
        .await
        {
            break;
        }
        let Some(mut updates) = Updates::new(&session.runtime, role) else {
            break;
        };
        let mut retry: Option<RevivalRetry> = None;
        'session: loop {
            let update = tokio::select! {
                result = updates.next(&session.runtime) => {
                    let Some(frame) = result else { return; };
                    Some(frame)
                }
                () = wait_for_destination(&mut retry, state, &instance) => None,
                incoming = socket.recv() => {
                    let text = match incoming {
                        Some(Ok(Message::Text(text))) => text,
                        Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                        Some(Ok(Message::Binary(_))) => {
                            error(socket, "invalid_encoding", "Use JSON text messages.").await;
                            return;
                        }
                        _ => return,
                    };
                    let result = match serde_json::from_str::<ClientMessage>(&text) {
                        Ok(ClientMessage::Command { line }) => execute(&line, &state.alias, &instance, &session.runtime, role, user).await,
                        _ => Err("expected command".into()),
                    };
                    let sent = match result {
                        Ok(result) => send(socket, ServerMessage::CommandResult { result }).await,
                        Err(message) => error(socket, "command_failed", &message).await,
                    };
                    if !sent { return; }
                    continue;
                }
            };
            let source_changed = update.is_some();
            let frame = update.unwrap_or_else(|| session.runtime.frames.borrow().clone());
            let crossing = user.and_then(|id| frame.destinations.get(&id));
            if let (Some(id), Some(crossing)) = (user, crossing) {
                let waiting = retry.as_ref().filter(|r| r.crossing == *crossing);
                let first_attempt = waiting.is_none();
                if !source_changed || waiting.is_none_or(|r| frame.snapshot.tick > r.source_tick) {
                    let next = state
                        .world
                        .read()
                        .unwrap()
                        .instances
                        .get(&crossing.destination)
                        .cloned();
                    match session
                        .runtime
                        .transfer(id, crossing, next.as_ref(), first_attempt)
                        .await
                    {
                        Transfer::Moved => {
                            session.runtime = next.expect("a crossing requires a destination");
                            instance = crossing.destination.clone();
                            break 'session;
                        }
                        Transfer::Stale => {
                            retry = None;
                            continue;
                        }
                        Transfer::Blocked {
                            source_tick,
                            destination_revision,
                        } => {
                            retry =
                                (crossing.kind == CrossingKind::Revival).then(|| RevivalRetry {
                                    crossing: crossing.clone(),
                                    source_tick,
                                    destination: next
                                        .zip(destination_revision)
                                        .map(|(runtime, revision)| (runtime.frames, revision)),
                                });
                            if first_attempt {
                                let message = if crossing.kind == CrossingKind::Revival {
                                    "Waiting for a safe place to revive."
                                } else {
                                    "The entrance is unavailable. Step back and try again."
                                };
                                if !error(socket, "travel_unavailable", message).await {
                                    return;
                                }
                                continue;
                            }
                        }
                    }
                }
            } else {
                retry = None;
            }
            if source_changed {
                let debug = (role != Role::Player).then_some(&frame.debug);
                let physics = debug.is_none().then_some(&frame.debug.physics);
                let controlled_id = user.and_then(|id| frame.controlled.get(&id).copied());
                let message = ServerMessage::Snapshot {
                    world: &frame.snapshot,
                    debug,
                    physics,
                    controlled_id,
                };
                if !send(socket, message).await {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::allowed_origin;

    #[test]
    fn allows_configured_local_browser_port_only() {
        assert!(allowed_origin("http://localhost:5173", 5173));
        assert!(allowed_origin("http://127.0.0.1:5180", 5180));
        assert!(!allowed_origin("http://127.0.0.1:5180", 5173));
        assert!(!allowed_origin("http://example.org:5180", 5180));
        assert!(!allowed_origin("http://localhost:5180.evil.org", 5180));
    }
}
