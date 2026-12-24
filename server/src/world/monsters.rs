use super::{
    combat::{Health, MOB_HP},
    Map, Player, World, DT, MOB_SPEED, RADIUS, TICK_HZ,
};
use crate::protocol::{EntityKind, EntityState, MobState, MobStatus};
use std::{collections::BTreeMap, num::NonZeroU32};

const SIGHT: f32 = 6.0;
const ASSIST: f32 = 7.0;
const LEASH: f32 = 14.0;
const REACH: f32 = 1.6;
const FLEE_LEVEL_GAP: u32 = 5;
const RESPAWN: u64 = 10 * TICK_HZ as u64;

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) struct Mob {
    pub id: u32,
    pub level: NonZeroU32,
    pub position: [f32; 2],
    pub health: Health,
    pub state: MobState,
    pub waypoint: Option<usize>,
    spawn: [f32; 2],
    home: [f32; 2],
    yaw: f32,
    target: Option<u32>,
    threat: BTreeMap<u32, u32>,
    ready_at: u64,
}

impl Mob {
    pub fn new(id: u32, spawn: [f32; 2], waypoint: Option<usize>) -> Self {
        Self {
            id,
            level: NonZeroU32::MIN,
            spawn,
            home: spawn,
            position: spawn,
            waypoint,
            state: if waypoint.is_some() {
                MobState::Patrol
            } else {
                MobState::Guard
            },
            health: Health::new(MOB_HP),
            yaw: 0.0,
            target: None,
            threat: BTreeMap::new(),
            ready_at: 0,
        }
    }

    pub fn hit(&mut self, attacker: u32, damage: u32, tick: u64) -> u32 {
        let amount = self.health.damage(damage, tick, RESPAWN);
        if self.health.hp == 0 {
            self.state = MobState::Defeated;
            self.target = None;
            self.threat.clear();
        } else {
            *self.threat.entry(attacker).or_default() += amount;
        }
        amount
    }

    pub fn forget(&mut self, id: u32) {
        self.threat.remove(&id);
        if self.target == Some(id) {
            self.target = None;
        }
    }

    fn eligible(&self, map: &Map, player: &Player) -> bool {
        player.combat.health.hp > 0
            && !map.safe_zone.contains(player.position, 0.0)
            && distance(self.home, player.position) <= LEASH
            && map.clear_path(self.position, player.position, 0.0)
    }

    fn select_target(&self, map: &Map, players: &BTreeMap<u32, Player>) -> Option<u32> {
        if self.health.hp == 0 {
            return None;
        }
        players
            .iter()
            .filter(|(id, player)| {
                self.eligible(map, player)
                    && (self.threat.contains_key(id)
                        || self.target == Some(**id)
                        || distance(self.position, player.position) <= SIGHT)
            })
            .max_by(|(a, first), (b, second)| {
                self.threat
                    .get(a)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&self.threat.get(b).copied().unwrap_or(0))
                    .then_with(|| {
                        distance(self.position, second.position)
                            .total_cmp(&distance(self.position, first.position))
                    })
                    .then_with(|| b.cmp(a))
            })
            .map(|(&id, _)| id)
    }

    fn walk(&mut self, map: &Map, destination: [f32; 2], speed: f32) {
        let dx = destination[0] - self.position[0];
        let dz = destination[1] - self.position[1];
        let length = dx.hypot(dz);
        if length == 0.0 {
            return;
        }
        self.yaw = (-dx).atan2(-dz);
        let next = if length <= speed * DT && map.walkable(destination) {
            destination
        } else {
            let scale = (speed * DT / length).min(1.0);
            map.move_entity(self.position, [dx * scale, dz * scale])
        };
        // Keep a clear route back to the point where pursuit started.
        if !map.safe_zone.contains(next, 0.0) && map.clear_path(next, self.home, RADIUS) {
            self.position = next;
        }
    }

    fn advance(
        &mut self,
        map: &Map,
        players: &mut BTreeMap<u32, Player>,
        tick: u64,
        target: Option<u32>,
    ) {
        if self.health.hp == 0 {
            if tick >= self.health.respawn_at {
                *self = Self {
                    level: self.level,
                    ..Self::new(self.id, self.spawn, self.waypoint.map(|_| 1))
                };
            }
            return;
        }
        self.threat.retain(|id, _| {
            players.get(id).is_some_and(|p| {
                p.combat.health.hp > 0
                    && !map.safe_zone.contains(p.position, 0.0)
                    && distance(self.home, p.position) <= LEASH
            })
        });
        self.target = target;
        if let Some(id) = target {
            let player = players.get_mut(&id).unwrap();
            let [x, z] = player.position;
            let [mx, mz] = self.position;
            let level_gap = player.level.get().saturating_sub(self.level.get());
            if self.health.hp <= MOB_HP / 4 || level_gap >= FLEE_LEVEL_GAP {
                self.state = MobState::Flee;
                self.walk(map, [2.0 * mx - x, 2.0 * mz - z], 3.0);
            } else if distance(self.position, player.position) > REACH {
                self.state = MobState::Chase;
                self.walk(map, player.position, 3.0);
            } else {
                self.state = MobState::Attack;
                self.yaw = (mx - x).atan2(mz - z);
                if tick >= self.ready_at {
                    self.ready_at = tick + 12;
                    player.combat.health.damage(9, tick, 5 * TICK_HZ as u64);
                    if player.combat.health.hp == 0 {
                        player.combat.cancel_drawing(tick);
                        self.target = None;
                    }
                }
            }
        } else if self.position != self.home {
            self.state = MobState::Return;
            self.walk(map, self.home, MOB_SPEED);
        } else {
            self.health.hp = MOB_HP;
            self.threat.clear();
            if let Some(index) = self.waypoint {
                self.state = MobState::Patrol;
                self.walk(map, map.patrol[index], MOB_SPEED);
                self.home = self.position;
                if distance(self.position, map.patrol[index]) < 0.001 {
                    self.waypoint = Some((index + 1) % map.patrol.len());
                }
            } else {
                self.state = MobState::Guard;
            }
        }
    }

    pub fn snapshot(&self, map: &Map, tick: u64) -> EntityState {
        EntityState {
            id: self.id,
            level: self.level,
            kind: EntityKind::Mob,
            yaw: self.yaw,
            position: [self.position[0], 0.0, self.position[1]],
            zone: map.zone_at(self.position).to_owned(),
            safe_zone: false,
            hp: self.health.hp,
            max_hp: MOB_HP,
            last_hit_tick: self.health.last_hit,
            respawn_ticks: self.health.respawn_at.saturating_sub(tick),
            player: None,
            mob: Some(MobStatus {
                state: self.state,
                target_id: self.target,
            }),
        }
    }
}

impl World {
    pub(super) fn advance_mobs(&mut self) {
        // Read all decisions before moving anyone. Assistance travels one hop per tick.
        let direct: Vec<_> = self
            .mobs
            .iter()
            .map(|mob| mob.select_target(&self.map, &self.players))
            .collect();
        let targets: Vec<_> = self
            .mobs
            .iter()
            .zip(&direct)
            .map(|(mob, own)| {
                own.or_else(|| {
                    if mob.health.hp == 0 {
                        return None;
                    }
                    self.mobs.iter().zip(&direct).find_map(|(ally, target)| {
                        let id = (*target)?;
                        (distance(mob.position, ally.position) <= ASSIST
                            && self.map.clear_path(mob.position, ally.position, 0.0)
                            && mob.eligible(&self.map, &self.players[&id]))
                        .then_some(id)
                    })
                })
            })
            .collect();
        for (mob, target) in self.mobs.iter_mut().zip(targets) {
            let living = target.filter(|id| self.players[id].combat.health.hp > 0);
            mob.advance(&self.map, &mut self.players, self.tick, living);
        }
        for mob in &mut self.mobs {
            if let Some(id) = mob.target {
                if self.players[&id].combat.health.hp == 0 {
                    mob.forget(id);
                }
            }
        }
    }
}
