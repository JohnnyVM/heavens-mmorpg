use crate::world::{Frame, MoveInput, World, TICK_HZ};
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{interval, MissedTickBehavior},
};

pub enum Command {
    Join(oneshot::Sender<Option<u32>>),
    Leave(u32),
    Move(u32, MoveInput),
}

#[derive(Clone)]
pub struct Runtime {
    pub commands: mpsc::Sender<Command>,
    pub frames: watch::Receiver<Arc<Frame>>,
}

impl Runtime {
    pub fn start() -> Self {
        let mut world = World::new();
        let (commands, mut receiver) = mpsc::channel(256);
        let (publisher, frames) = watch::channel(Arc::new(world.frame()));
        tokio::spawn(async move {
            let mut clock = interval(Duration::from_millis(1000 / TICK_HZ as u64));
            clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    _ = clock.tick() => {
                        world.step();
                        publisher.send_replace(Arc::new(world.frame()));
                    }
                    command = receiver.recv() => match command {
                        Some(Command::Join(reply)) => {
                            let id = world.join();
                            if reply.send(id).is_err() {
                                if let Some(id) = id { world.leave(id); }
                            }
                        }
                        Some(Command::Leave(id)) => world.leave(id),
                        Some(Command::Move(id, input)) => world.apply_input(id, input),
                        None => break,
                    }
                }
            }
        });
        Self { commands, frames }
    }
}
