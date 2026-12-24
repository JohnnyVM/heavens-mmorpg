use crate::runtime::Command;
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{self, BufRead, Write},
    net::SocketAddr,
    num::NonZeroU32,
};
use tokio::{
    sync::{mpsc, oneshot},
    task::JoinHandle,
};

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Player {
        id: u32,
        level: Option<NonZeroU32>,
        position: Option<[f32; 2]>,
        yaw: Option<f32>,
        hp: Option<u32>,
        stamina: Option<u32>,
        mana: Option<u32>,
        immobilized: Option<bool>,
    },
    Monster {
        id: u32,
        level: Option<NonZeroU32>,
        hp: Option<u32>,
    },
    Advance {
        ticks: u32,
    },
}

// The parent process owns these pipes. Gameplay sockets cannot submit requests.
pub fn start(commands: mpsc::Sender<Command>, address: SocketAddr) -> JoinHandle<io::Result<()>> {
    tokio::task::spawn_blocking(move || {
        let mut output = io::stdout().lock();
        writeln!(output, "{}", json!({"address": address.to_string()}))?;
        for line in io::stdin().lock().lines() {
            let response = match serde_json::from_str::<Request>(&line?) {
                Err(error) => json!({"error": error.to_string()}),
                Ok(request) => {
                    let (reply, result) = oneshot::channel();
                    commands
                        .blocking_send(Command::Scenario(request, reply))
                        .map_err(io::Error::other)?;
                    match result.blocking_recv().map_err(io::Error::other)? {
                        Ok(tick) => json!({"tick": tick}),
                        Err(error) => json!({"error": error}),
                    }
                }
            };
            writeln!(output, "{response}")?;
        }
        Ok(())
    })
}
