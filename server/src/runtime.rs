use crate::world::{Action, Frame, MoveInput, World, TICK_HZ};
use std::{num::NonZeroU32, sync::Arc, time::Duration};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{interval, MissedTickBehavior},
};

pub enum Command {
    Join(oneshot::Sender<Option<u32>>),
    Leave(u32),
    Move(u32, MoveInput),
    Act(u32, u32, Action),
    #[cfg(feature = "scenarios")]
    Scenario(
        crate::scenario::Request,
        oneshot::Sender<Result<u64, &'static str>>,
    ),
}

#[derive(Clone)]
pub struct Runtime {
    pub commands: mpsc::Sender<Command>,
    pub frames: watch::Receiver<Arc<Frame>>,
}

impl Runtime {
    pub fn start(player_level: NonZeroU32) -> Self {
        let mut world = World::new(player_level);
        let (commands, mut receiver) = mpsc::channel(256);
        let (publisher, frames) = watch::channel(Arc::new(world.frame()));
        tokio::spawn(async move {
            let mut clock = interval(Duration::from_millis(1000 / TICK_HZ as u64));
            clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    biased;
                    _ = clock.tick(), if !cfg!(feature = "scenarios") => {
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
                        Some(Command::Act(id, sequence, action)) => world.apply_action(id, sequence, action),
                        #[cfg(feature = "scenarios")]
                        Some(Command::Scenario(request, reply)) => {
                            let result = world.scenario(request).map(|publish| {
                                if publish {
                                    publisher.send_replace(Arc::new(world.frame()));
                                }
                                world.tick()
                            });
                            let _ = reply.send(result);
                        }
                        None => break,
                    }
                }
            }
        });
        Self { commands, frames }
    }
}
