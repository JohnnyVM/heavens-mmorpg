use crate::{
    command::{ClockAction, Command, Result, TimeArgs},
    protocol::{DebugState, Snapshot},
    world::{Controller, Instance, Traveler, TICK_HZ},
};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{broadcast, mpsc, oneshot, watch},
    time::{interval, MissedTickBehavior},
};

pub struct Frame {
    pub snapshot: Snapshot,
    pub debug: DebugState,
    pub destinations: std::collections::BTreeMap<u32, String>,
    pub controlled: std::collections::BTreeMap<u32, u32>,
}

#[derive(Clone)]
pub struct Runtime {
    tx: mpsc::Sender<Request>,
    pub frames: watch::Receiver<Arc<Frame>>,
    observers: broadcast::WeakSender<Arc<Frame>>,
}

struct Publisher {
    latest: watch::Sender<Arc<Frame>>,
    observers: broadcast::Sender<Arc<Frame>>,
}

enum Request {
    Execute(Box<Command>, Controller, oneshot::Sender<Result<Value>>),
    Login(oneshot::Sender<Result<u32>>),
    Logout(u32),
    Depart(u32, oneshot::Sender<Option<Traveler>>),
    Arrive(Traveler, oneshot::Sender<Option<Traveler>>),
    Restore(Traveler),
}

struct State {
    instance: Instance,
    alias: String,
    paused: bool,
    revision: u64,
    tick_ms: f64,
}

impl State {
    fn frame(&self) -> Arc<Frame> {
        let snapshot = self
            .instance
            .snapshot(&self.alias, self.paused, self.revision);
        let controlled = self.instance.controllers().collect();
        Arc::new(Frame {
            destinations: self.instance.destinations(),
            snapshot,
            debug: self.instance.debug(self.tick_ms),
            controlled,
        })
    }

    fn step(&mut self) {
        let start = Instant::now();
        self.instance.step();
        self.tick_ms = start.elapsed().as_secs_f64() * 1000.;
    }

    fn publish(&mut self, publisher: &Publisher) {
        self.revision += 1;
        let frame = self.frame();
        publisher.latest.send_replace(Arc::clone(&frame));
        let _ = publisher.observers.send(frame);
    }

    fn time(&mut self, args: TimeArgs) -> Result<Value> {
        match (args.args, args.ticks) {
            (ClockAction::Stop, None) => self.paused = true,
            (ClockAction::Resume, None) => self.paused = false,
            (ClockAction::Advance, Some(ticks @ 1..=1000)) if self.paused => {
                for _ in 0..ticks {
                    self.step();
                }
            }
            _ => return Err("advance requires a paused instance and 1 through 1000 ticks".into()),
        }
        Ok(json!({"tick":self.instance.tick(),"paused":self.paused}))
    }
}

impl Runtime {
    pub fn start(alias: String, instance: Instance) -> Self {
        let mut state = State {
            instance,
            alias,
            paused: true,
            revision: 0,
            tick_ms: 0.,
        };
        let (tx, mut rx) = mpsc::channel(256);
        let (latest, frames) = watch::channel(state.frame());
        let (observers, _) = broadcast::channel(32);
        let runtime = Self {
            tx,
            frames,
            observers: observers.downgrade(),
        };
        let publisher = Publisher { latest, observers };
        tokio::spawn(async move {
            let mut clock = interval(Duration::from_millis(1000 / TICK_HZ as u64));
            clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                let request = tokio::select! {
                    biased;
                    _ = clock.tick(), if !state.paused => {
                        state.step();
                        state.publish(&publisher);
                        continue;
                    }
                    request = rx.recv() => request,
                };
                match request {
                    None => break,
                    Some(Request::Login(sender)) => {
                        if sender.is_closed() {
                            continue;
                        }
                        let result = state.instance.login();
                        if result.is_ok() {
                            state.publish(&publisher);
                        }
                        if let Err(Ok(id)) = sender.send(result) {
                            state.instance.logout(id);
                            state.publish(&publisher);
                        }
                    }
                    Some(Request::Depart(id, sender)) => {
                        let traveler = state.instance.depart(id);
                        if traveler.is_some() {
                            state.publish(&publisher);
                        }
                        if let Err(Some(traveler)) = sender.send(traveler) {
                            state.instance.restore(traveler);
                            state.publish(&publisher);
                        }
                    }
                    Some(Request::Arrive(traveler, sender)) => {
                        let rejected = state.instance.arrive(traveler, state.paused).err();
                        if rejected.is_none() {
                            state.publish(&publisher);
                        }
                        let _ = sender.send(rejected);
                    }
                    Some(Request::Restore(traveler)) => {
                        state.instance.restore(traveler);
                        state.publish(&publisher);
                    }
                    Some(Request::Logout(id)) => {
                        state.instance.logout(id);
                        state.publish(&publisher);
                    }
                    Some(Request::Execute(command, controller, sender)) => {
                        let result = match *command {
                            Command::Time(args) => {
                                let was_paused = state.paused;
                                let result = state.time(args);
                                if was_paused && !state.paused {
                                    clock.reset();
                                }
                                result.map(|value| (value, true))
                            }
                            command => state.instance.execute(command, controller, state.paused),
                        };
                        let _ = sender.send(result.map(|(value, changed)| {
                            if changed {
                                state.publish(&publisher);
                            }
                            value
                        }));
                    }
                }
            }
        });
        runtime
    }

    pub fn subscribe(&self) -> Option<broadcast::Receiver<Arc<Frame>>> {
        Some(self.observers.upgrade()?.subscribe())
    }

    pub async fn execute(&self, command: Command, controller: Controller) -> Result<Value> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Request::Execute(Box::new(command), controller, tx))
            .await
            .map_err(|_| "instance closed")?;
        rx.await.map_err(|_| "instance closed")?
    }
    pub async fn login(&self) -> Result<u32> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Request::Login(tx))
            .await
            .map_err(|_| "instance closed")?;
        rx.await.map_err(|_| "instance closed")?
    }
    pub async fn transfer(&self, user: u32, destination: &Runtime) -> bool {
        let (tx, rx) = oneshot::channel();
        if self.tx.send(Request::Depart(user, tx)).await.is_err() {
            return false;
        }
        let Ok(Some(traveler)) = rx.await else {
            return false;
        };
        let (tx, rx) = oneshot::channel();
        let rejected = match destination.tx.send(Request::Arrive(traveler, tx)).await {
            Ok(()) => rx.await.ok().flatten(),
            Err(mpsc::error::SendError(Request::Arrive(traveler, _))) => Some(traveler),
            Err(_) => unreachable!(),
        };
        if let Some(traveler) = rejected {
            let _ = self.tx.send(Request::Restore(traveler)).await;
            return false;
        }
        true
    }

    pub async fn logout(&self, id: u32) {
        let _ = self.tx.send(Request::Logout(id)).await;
    }
}
