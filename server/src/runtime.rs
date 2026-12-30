use crate::{
    command::{ClockAction, Command, Result, TimeArgs},
    protocol::{DebugState, Snapshot},
    world::{Controller, Crossing, CrossingResult, Instance, TICK_HZ},
};
use serde_json::{json, Value};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{broadcast, mpsc, oneshot, watch, Mutex},
    time::{interval, MissedTickBehavior},
};

pub struct Frame {
    pub snapshot: Snapshot,
    pub debug: DebugState,
    pub destinations: std::collections::BTreeMap<u32, Crossing>,
    pub controlled: std::collections::BTreeMap<u32, u32>,
}

#[derive(Clone)]
pub struct Runtime {
    alias: Arc<str>,
    state: Arc<Mutex<State>>,
    tx: mpsc::Sender<Request>,
    publisher: std::sync::Weak<Publisher>,
    pub frames: watch::Receiver<Arc<Frame>>,
}

struct Publisher {
    latest: watch::Sender<Arc<Frame>>,
    observers: broadcast::Sender<Arc<Frame>>,
}

pub(crate) enum Transfer {
    Moved,
    Stale,
    Blocked {
        source_tick: u64,
        destination_revision: Option<u64>,
    },
}

enum Request {
    Execute(Box<Command>, Controller, oneshot::Sender<Result<Value>>),
    Login(oneshot::Sender<Result<u32>>),
    Logout(u32),
}

struct State {
    instance: Instance,
    alias: Arc<str>,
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
        let alias: Arc<str> = alias.into();
        let state = State {
            instance,
            alias: alias.clone(),
            paused: true,
            revision: 0,
            tick_ms: 0.,
        };
        let (tx, mut rx) = mpsc::channel(256);
        let (latest, frames) = watch::channel(state.frame());
        let (observers, _) = broadcast::channel(32);
        let publisher = Arc::new(Publisher { latest, observers });
        let state = Arc::new(Mutex::new(state));
        let runtime = Self {
            alias,
            state: state.clone(),
            tx,
            publisher: Arc::downgrade(&publisher),
            frames,
        };
        tokio::spawn(async move {
            let mut clock = interval(Duration::from_millis(1000 / TICK_HZ as u64));
            clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                let paused = state.lock().await.paused;
                let request = tokio::select! {
                    biased;
                    _ = clock.tick(), if !paused => {
                        let mut state = state.lock().await;
                        state.step();
                        state.publish(&publisher);
                        continue;
                    }
                    request = rx.recv() => request,
                };
                let mut state = state.lock().await;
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
                            command => state.instance.execute(command, controller, paused),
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
        Some(self.publisher.upgrade()?.observers.subscribe())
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
    pub(crate) async fn transfer(
        &self,
        user: u32,
        crossing: &Crossing,
        destination: Option<&Runtime>,
        first_attempt: bool,
    ) -> Transfer {
        let Some(publisher) = self.publisher.upgrade() else {
            return Transfer::Stale;
        };
        let Some(destination) = destination
            .filter(|next| next.alias != self.alias && next.alias.as_ref() == crossing.destination)
        else {
            let mut source = self.state.lock().await;
            return match source.instance.block_crossing(user, crossing) {
                CrossingResult::Blocked => {
                    if first_attempt {
                        source.publish(&publisher);
                    }
                    Transfer::Blocked {
                        source_tick: source.instance.tick(),
                        destination_revision: None,
                    }
                }
                CrossingResult::Stale => Transfer::Stale,
                CrossingResult::Moved => {
                    unreachable!("a missing destination cannot accept a crossing")
                }
            };
        };

        let Some(target_publisher) = destination.publisher.upgrade() else {
            return Transfer::Stale;
        };
        // Opposing crossings take the same locks in the same order.
        let (mut source, mut target) = if self.alias < destination.alias {
            (self.state.lock().await, destination.state.lock().await)
        } else {
            let target = destination.state.lock().await;
            (self.state.lock().await, target)
        };
        let paused = target.paused;
        match source
            .instance
            .cross(user, crossing, &mut target.instance, paused)
        {
            CrossingResult::Moved => {
                source.publish(&publisher);
                target.publish(&target_publisher);
                Transfer::Moved
            }
            CrossingResult::Stale => Transfer::Stale,
            CrossingResult::Blocked => {
                if first_attempt {
                    source.publish(&publisher);
                }
                Transfer::Blocked {
                    source_tick: source.instance.tick(),
                    destination_revision: Some(target.revision),
                }
            }
        }
    }

    pub async fn logout(&self, id: u32) {
        let _ = self.tx.send(Request::Logout(id)).await;
    }
}
