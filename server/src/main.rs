mod network;
mod protocol;
mod runtime;
mod world;

use axum::{http::header, routing::get, Router};
use network::AppState;
use runtime::Runtime;
use std::sync::Arc;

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
    let state = AppState {
        runtime: Runtime::start(),
        observer_token,
        browser_port,
    };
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
    let bind_addr =
        std::env::var("HEAVENS_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_owned());
    let listener = tokio::net::TcpListener::bind(&bind_addr).await?;
    println!(
        "Heavens server: http://{} ({} Hz, instance_001)",
        listener.local_addr()?,
        world::TICK_HZ
    );
    axum::serve(listener, app).await?;
    Ok(())
}
