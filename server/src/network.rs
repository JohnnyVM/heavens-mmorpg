use crate::{
    protocol::{ClientMessage, Role, ServerMessage, INSTANCE_ID, VERSION},
    runtime::{Command, Runtime},
    world::{Action, MoveInput, TICK_HZ},
};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use std::{sync::Arc, time::Duration};
use tokio::{sync::oneshot, time::timeout};

#[derive(Clone)]
pub struct AppState {
    pub runtime: Runtime,
    pub observer_token: Option<Arc<str>>,
    pub browser_port: u16,
}

pub async fn upgrade(
    State(state): State<AppState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    // The development server accepts only the local Vite application and local tools.
    if let Some(origin) = headers.get("origin") {
        if !origin
            .to_str()
            .is_ok_and(|origin| allowed_origin(origin, state.browser_port))
        {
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
    if role == Role::Observer
        && (state.observer_token.is_none() || token.as_deref() != state.observer_token.as_deref())
    {
        error(
            &mut socket,
            "observer_denied",
            "Observer access requires the development token.",
        )
        .await;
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
    match handshake_message(&mut socket).await {
        Some(ClientMessage::JoinInstance { instance_id }) if instance_id == INSTANCE_ID => {}
        _ => {
            error(
                &mut socket,
                "invalid_instance",
                "Join instance_001 after welcome.",
            )
            .await;
            return;
        }
    }
    let player_id = if role == Role::Player {
        let (reply, result) = oneshot::channel();
        if state
            .runtime
            .commands
            .send(Command::Join(reply))
            .await
            .is_err()
        {
            return;
        }
        match result.await {
            Ok(Some(id)) => Some(id),
            _ => {
                error(&mut socket, "instance_full", "No player slots available.").await;
                return;
            }
        }
    } else {
        None
    };
    let joined = send(
        &mut socket,
        ServerMessage::Joined {
            instance_id: INSTANCE_ID,
            player_id,
        },
    )
    .await;
    if joined {
        stream(&mut socket, &state.runtime, role, player_id).await;
    }
    if let Some(id) = player_id {
        let _ = state.runtime.commands.send(Command::Leave(id)).await;
    }
}

async fn stream(socket: &mut WebSocket, runtime: &Runtime, role: Role, player_id: Option<u32>) {
    let mut frames = runtime.frames.clone();
    frames.mark_changed();
    loop {
        tokio::select! {
            result = frames.changed() => {
                if result.is_err() { break; }
                // Release the watch lock before network I/O; slow clients skip old frames.
                let frame = frames.borrow_and_update().clone();
                let debug = (role == Role::Observer).then_some(&frame.debug);
                if !send(socket, ServerMessage::Snapshot { world: &frame.snapshot, debug }).await { break; }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    let Some(id) = player_id else {
                        if !error(socket, "read_only", "Observers cannot submit gameplay input.").await { break; }
                        continue;
                    };
                    let command = match serde_json::from_str::<ClientMessage>(&text) {
                        Ok(ClientMessage::MoveInput { sequence, forward, strafe, yaw }) => {
                            let input = MoveInput { sequence, forward, strafe, yaw };
                            if !input.valid() {
                                if !error(socket, "invalid_input", "Movement input is outside allowed ranges.").await { break; }
                                continue;
                            }
                            Command::Move(id, input)
                        }
                        Ok(ClientMessage::Attack { sequence, kind, yaw }) =>
                            Command::Act(id, sequence, Action::Attack(kind, yaw)),
                        Ok(ClientMessage::GestureStart { sequence }) =>
                            Command::Act(id, sequence, Action::Start),
                        Ok(ClientMessage::GestureFinish { sequence, yaw, points }) =>
                            Command::Act(id, sequence, Action::Finish(yaw, points)),
                        _ => {
                            if !error(socket, "unexpected_message", "Expected movement, attack or gesture input.").await { break; }
                            continue;
                        }
                    };
                    if let Command::Act(_, _, action) = &command {
                        if !action.valid() {
                            if !error(socket, "invalid_input", "Invalid aim or gesture samples.").await { break; }
                            continue;
                        }
                    }
                    if runtime.commands.send(command).await.is_err() { break; }
                    #[cfg(feature = "scenarios")]
                    if !send(socket, ServerMessage::InputQueued).await { break; }
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {},
                Some(Ok(Message::Binary(_))) => { error(socket, "invalid_encoding", "Use JSON text messages.").await; break; }
                _ => break,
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
