mod command;
mod network;
mod protocol;
mod runtime;
mod server;
mod world;

use server::Server;
use std::io::{self, BufRead, IsTerminal, Write};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut script = None;
    let mut exit = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--script" if script.is_none() => {
                script = Some(args.next().ok_or("missing script path")?)
            }
            "--exit-after-script" => exit = true,
            _ => return Err("usage: heavens-server [--script PATH [--exit-after-script]]".into()),
        }
    }
    // Start the sweep workers before an instance can run its first tick.
    rayon::current_num_threads();
    let mut server = Server::default();
    if let Some(path) = script {
        let lines = std::fs::read_to_string(&path)?;
        for (index, line) in lines.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let result = server
                .execute(line)
                .await
                .map_err(|e| format!("{path}:{}: {e}", index + 1))?;
            println!("{result}");
        }
        if exit {
            return Ok(());
        }
    } else if exit {
        return Err("--exit-after-script requires --script".into());
    }
    let interactive = io::stdin().is_terminal();
    let (tx, mut rx) = mpsc::channel(16);
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else {
                break;
            };
            if tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    let signal = tokio::signal::ctrl_c();
    tokio::pin!(signal);
    loop {
        if interactive {
            print!("> ");
            io::stdout().flush()?;
        }
        tokio::select! {
            _=&mut signal=>break,
            line=rx.recv()=>match line{
                Some(line) if !line.trim().is_empty()=>match server.execute(&line).await{
                    Ok(result)=>println!("{result}"),
                    Err(error)=>println!("{}",serde_json::json!({"error":error})),
                },
                Some(_)=>continue,
                None if interactive=>break,
                None=>{signal.await?;break;}
            }
        }
    }
    Ok(())
}
