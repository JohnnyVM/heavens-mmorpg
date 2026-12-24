mod network;
mod protocol;
mod runtime;
#[cfg(feature = "scenarios")]
mod scenario;
mod world;

use axum::{http::header, routing::get, Router};
use network::AppState;
use runtime::Runtime;
use std::{num::NonZeroU32, sync::Arc};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let observer_token = std::env::var("HEAVENS_OBSERVER_TOKEN")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(Arc::<str>::from);
    if observer_token.is_none() {
        eprintln!("Observer access disabled: set HEAVENS_OBSERVER_TOKEN to enable it.");
    }
    let browser_port = std::env::var("HEAVENS_BROWSER_PORT")
        .unwrap_or_else(|_| "5173".to_owned())
        .parse::<u16>()?;
    let player_level = match std::env::var("HEAVENS_PLAYER_LEVEL") {
        Ok(value) => value
            .parse::<NonZeroU32>()
            .map_err(|_| "HEAVENS_PLAYER_LEVEL must be a positive integer")?,
        Err(std::env::VarError::NotPresent) => NonZeroU32::MIN,
        Err(error) => return Err(error.into()),
    };
    let state = AppState {
        runtime: Runtime::start(player_level),
        observer_token,
        browser_port,
    };
    #[cfg(feature = "scenarios")]
    let commands = state.runtime.commands.clone();
    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/ws", get(network::upgrade))
        .route(
            "/maps/test_world/test_world.json",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "application/json")],
                    world::MAP_JSON,
                )
            }),
        )
        .route(
            "/maps/test_world/test_world.glb",
            get(|| async {
                (
                    [(header::CONTENT_TYPE, "model/gltf-binary")],
                    world::MAP_GLB,
                )
            }),
        )
        .with_state(state);
    #[cfg(not(feature = "scenarios"))]
    let bind_addr =
        std::env::var("HEAVENS_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    #[cfg(feature = "scenarios")]
    let bind_addr = "127.0.0.1:0";
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    #[cfg(feature = "scenarios")]
    let control = scenario::start(commands, listener.local_addr()?);
    #[cfg(not(feature = "scenarios"))]
    println!(
        "Heavens server: http://{} ({} Hz, instance_001)",
        listener.local_addr()?,
        world::TICK_HZ
    );
    #[cfg(not(feature = "scenarios"))]
    axum::serve(listener, app).await?;
    #[cfg(feature = "scenarios")]
    tokio::select! {
        result = axum::serve(listener, app) => result?,
        result = control => result??,
    }
    Ok(())
}
