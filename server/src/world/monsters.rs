use super::{
    combat::{Strike, MACE_COST, MOB_HP},
    entity::{distance, free, Body, Entities, Entity, Target},
    route::{Navigation, Progress, Route},
    weapons::Direction,
    AreaKind, Controller, Input, Map, DT, MOB_SPEED, TICK_HZ,
};
use crate::{
    command::{Item, Melee, Placement},
    protocol::{EntityKind, EntityState, MobState, MobStatus},
};

const SIGHT: f32 = 6.0;
const ASSIST: f32 = 7.0;
const LEASH: f32 = 14.0;
const FLEE_LEVEL_GAP: u32 = 5;

const SEARCH_TICKS: u64 = 3 * TICK_HZ as u64;
const CHASE_SPEED: f32 = 3.;
const MACE_DISTANCE: f32 = 0.84;

#[derive(Default)]
struct MaceTactics {
    swings: u8,
    guard_next: bool,
    release_at: u64,
}

impl MaceTactics {
    fn direction(&self) -> Direction {
        // Four overhead strikes and six alternating diagonals in ten swings.
        use Direction::*;
        [
            Overhead, UpperLeft, UpperRight, Overhead, LowerLeft, Overhead, LowerRight, UpperLeft,
            Overhead, UpperRight,
        ][self.swings as usize % 10]
    }

    fn decide(&mut self, body: &Body, target: &Body, tick: u64) -> Option<Input> {
        let combat = &body.combat;
        if let Some(since) = combat.guard_since {
            if tick < since + 4 && tick >= combat.riposte_until {
                return None;
            }
            return Some(Input::Guard(false));
        }
        let yaw = body.yaw;
        let height = 0.90;
        if let Some((_, direction)) = combat.preparing {
            if tick < self.release_at {
                return None;
            }
            self.swings = (self.swings + 1) % 30;
            self.guard_next = self.swings % 3 == 2;
            return Some(Input::Melee(Melee::Release {
                direction,
                yaw,
                height,
            }));
        }
        if self.guard_next
            && target
                .melee_equipment()
                .and_then(|gear| gear.melee())
                .is_some()
        {
            self.guard_next = false;
            return Some(Input::Guard(true));
        }
        self.release_at = tick + 3;
        Some(Input::Melee(Melee::Prepare {
            direction: self.direction(),
            yaw,
            height,
        }))
    }
}

pub(super) struct Monster {
    body: Body,
    kind: EntityKind,
    peaceful: bool,
    state: MobState,
    route: Option<Route>,
    target: Option<u32>,
    last_seen: Option<[f32; 2]>,
    search_until: Option<u64>,
    navigation: Navigation,
    mace: Option<MaceTactics>,
    home: [f32; 2],
    idle_goal: Option<[f32; 2]>,
    idle_until: u64,
    threat: std::collections::BTreeMap<u32, u32>,
}

impl Monster {
    pub fn new(placement: Placement, route: Option<Vec<[f32; 2]>>) -> Self {
        Self {
            kind: match placement.item {
                Item::Goblin => EntityKind::Goblin,
                Item::Cockroach => EntityKind::Cockroach,
                Item::Patrol => EntityKind::Patrol,
                _ => EntityKind::Guard,
            },
            mace: matches!(placement.item, Item::Goblin).then(MaceTactics::default),
            last_seen: None,
            search_until: None,
            navigation: Navigation::default(),
            home: placement.position,
            peaceful: placement.peaceful,
            idle_goal: None,
            idle_until: 10,
            body: Body::new(placement, MOB_HP, MOB_SPEED, 100, false),
            state: if route.is_none() {
                MobState::Guard
            } else {
                MobState::Patrol
            },
            route: route.map(Route::new),
            target: None,
            threat: Default::default(),
        }
    }

    fn eligible(&self, map: &Map, target: &Body) -> bool {
        !map.safe(target.position)
            && self.body.in_pasture(map, target.position)
            && distance(self.home, target.position) <= LEASH
    }

    fn visible(&self, map: &Map, target: &Body) -> bool {
        self.eligible(map, target) && map.clear_path(self.body.position, target.position, 0.0)
    }

    fn lunge(&mut self, tick: u64) -> Option<Strike> {
        let start = tick + u64::from(self.body.controller.is_some());
        if self.body.combat.ready_at > tick
            || self.body.combat.interrupted_at(start).is_some()
            || self.body.immobilized
            || !self.body.parts.can_attack()
        {
            return None;
        }
        let agility = u64::from(self.body.stats.agility.saturating_sub(1));
        self.body.combat.ready_at = tick + (12 - (agility * 2 / 5).min(9));
        Some(Strike::monster_melee())
    }

    fn walk(&mut self, map: &Map, others: &Entities, destination: [f32; 2], speed: f32) {
        if self.body.immobilized || self.body.parts.movement_scale() == 0. {
            return;
        }
        let dx = destination[0] - self.body.position[0];
        let dz = destination[1] - self.body.position[1];
        let length = dx.hypot(dz);
        if length == 0.0 {
            return;
        }
        self.body.turn(map, others, (-dx).atan2(-dz));
        let speed = speed * self.body.parts.movement_scale();
        let scale = (speed * DT / length).min(1.0);
        let delta = if scale == 1. {
            [dx, dz]
        } else {
            [dx * scale, dz * scale]
        };
        let next = self.body.move_by(map, others, delta);
        self.body.move_to(next);
    }

    fn clear_target(&mut self) {
        self.target = None;
        self.last_seen = None;
        self.search_until = None;
        self.navigation.reset();
    }

    fn investigate(&mut self, map: &Map, others: &Entities, tick: u64) -> bool {
        let Some(point) = self.last_seen else {
            return false;
        };
        let Some(target) = self.target.and_then(|id| others.get(&id)) else {
            return false;
        };
        // Never steer toward a hidden player's current location.
        if !self.eligible(map, target.body())
            || target.body().combat.health.hp == 0
            || self.state == MobState::Flee
        {
            return false;
        }
        self.state = MobState::Investigate;
        // A temporary obstruction is not an arrival. Retry for up to three
        // seconds, then give up if the last sighting remains unreachable.
        if self.search_until.is_none() || distance(self.body.position, point) > 0.35001 {
            match self
                .navigation
                .advance(&mut self.body, map, others, point, CHASE_SPEED, 0.35)
            {
                Progress::Moving => {
                    self.search_until = None;
                    return true;
                }
                Progress::Blocked => {
                    return tick < *self.search_until.get_or_insert(tick + SEARCH_TICKS)
                }
                Progress::Waypoint => self.search_until = Some(tick + SEARCH_TICKS),
            }
        }
        if self.search_until.is_some_and(|until| tick >= until) {
            return false;
        }
        self.body.turn(
            map,
            others,
            (self.body.yaw + std::f32::consts::TAU / SEARCH_TICKS as f32)
                .rem_euclid(std::f32::consts::TAU),
        );
        true
    }

    fn roam(&mut self, map: &Map, others: &Entities, tick: u64) {
        if map.area(AreaKind::Pasture, self.home).is_none()
            || tick < self.idle_until
            || self.body.immobilized
        {
            return;
        }
        let destination = *self.idle_goal.get_or_insert_with(|| {
            let angle = rand::random_range(0.0..std::f32::consts::TAU);
            let length = rand::random_range(1.0..2.2);
            [
                self.body.spawn[0] + length * angle.cos(),
                self.body.spawn[1] + length * angle.sin(),
            ]
        });
        let before = self.body.position;
        self.walk(map, others, destination, 0.95);
        self.home = self.body.position;
        if self.home == before || distance(self.home, destination) < 0.01 {
            self.idle_goal = None;
            self.idle_until = tick + rand::random_range(6..22);
        }
    }

    fn wander(&mut self, map: &Map, others: &Entities, tick: u64) {
        if self.peaceful {
            self.state = MobState::Guard;
            return;
        }
        if self.body.position != self.home {
            self.state = MobState::Return;
            let occupied = !free(others, self.body.shape, self.home, self.body.yaw, None);
            let stop = if occupied { 1. } else { 0. };
            if matches!(
                self.navigation
                    .advance(&mut self.body, map, others, self.home, MOB_SPEED, stop),
                Progress::Waypoint
            ) && occupied
            {
                self.home = self.body.position;
            }
            return;
        }
        if self.body.combat.health.hp < MOB_HP {
            self.body.combat.health.hp = MOB_HP;
            self.body.parts.restore(MOB_HP);
        }
        self.threat.clear();
        let Some(route) = &mut self.route else {
            self.state = MobState::Guard;
            self.roam(map, others, tick);
            return;
        };
        self.state = MobState::Patrol;
        route.patrol(&mut self.body, map, others);
        self.home = self.body.position;
    }
}

impl Entity for Monster {
    fn body(&self) -> &Body {
        &self.body
    }
    fn body_mut(&mut self) -> &mut Body {
        &mut self.body
    }
    fn kind(&self) -> EntityKind {
        self.kind
    }
    fn default_controller(&self) -> Option<Controller> {
        None
    }
    fn can_target(&self, other: &dyn Entity) -> bool {
        !self.peaceful && other.kind() == EntityKind::Adventurer
    }
    fn accepts(&self, input: &Input) -> bool {
        matches!(input, Input::Aim(_) | Input::Move(..))
            || (!self.peaceful
                && if self.mace.is_some() {
                    !self.body.immobilized && matches!(input, Input::Melee(_) | Input::Guard(_))
                } else {
                    matches!(input, Input::Lunge)
                })
    }
    fn action(&mut self, input: Input, _map: &Map, tick: u64, _id: u32) -> Option<Strike> {
        match input {
            Input::Lunge => self.lunge(tick),
            _ => None,
        }
    }
    fn snapshot(&self, id: u32, map: &Map, tick: u64) -> EntityState {
        let mut snapshot = self.body.snapshot(self.kind(), id, map, tick);
        let interrupted_at = self
            .body
            .combat
            .interrupted_at(tick)
            .filter(|_| snapshot.hp > 0);
        snapshot.can_attack &= interrupted_at.is_none() && !self.body.immobilized;
        snapshot.mob = Some(MobStatus {
            state: self.state,
            target_id: self.target,
            interrupted_at,
            stamina: self.mace.as_ref().map(|_| self.body.combat.stamina),
        });
        snapshot
    }
    fn route(&self) -> Option<&[[f32; 2]]> {
        self.route.as_ref().map(Route::points)
    }
    fn on_control_change(&mut self) {
        self.clear_target();
        self.idle_goal = None;
        if let Some(mace) = &mut self.mace {
            *mace = MaceTactics::default();
        }
        if self.body.combat.health.hp > 0 {
            self.state = if self.body.controller.is_some() {
                MobState::Controlled
            } else if self.route.is_none() {
                MobState::Guard
            } else {
                MobState::Patrol
            };
        }
    }
    fn on_pushed(&mut self) {
        if self.target.is_none() {
            self.home = self.body.position;
            self.idle_goal = None;
        }
    }
    fn on_respawn(&mut self) {
        if let Some(route) = &mut self.route {
            route.reset();
        }
        self.home = self.body.position;
        self.threat.clear();
        self.on_control_change();
    }
    fn on_damage(&mut self, attacker: u32, amount: u32) {
        if self.body.combat.health.hp == 0 {
            self.state = MobState::Defeated;
            self.clear_target();
            self.threat.clear();
        } else {
            *self.threat.entry(attacker).or_default() += amount;
        }
    }
    fn forget(&mut self, id: u32) {
        self.threat.remove(&id);
        if self.target == Some(id) {
            self.clear_target();
        }
    }

    fn select_target(&self, map: &Map, entities: &Entities) -> Option<u32> {
        entities
            .iter()
            .filter(|(id, entity)| {
                let target = entity.body();
                self.can_target(entity.as_ref())
                    && target.combat.health.hp > 0
                    && (self.threat.contains_key(id)
                        || self.target == Some(**id)
                        || distance(self.body.position, target.position) <= SIGHT)
                    && self.visible(map, target)
            })
            .max_by(|(a, first), (b, second)| {
                self.threat
                    .get(a)
                    .copied()
                    .unwrap_or(0)
                    .cmp(&self.threat.get(b).copied().unwrap_or(0))
                    .then_with(|| {
                        distance(self.body.position, second.body().position)
                            .total_cmp(&distance(self.body.position, first.body().position))
                    })
                    .then_with(|| b.cmp(a))
            })
            .map(|(&id, _)| id)
    }

    fn can_assist(&self, map: &Map, ally: &dyn Entity, target: &dyn Entity) -> bool {
        self.kind != EntityKind::Goblin
            && ally.kind() != EntityKind::Goblin
            && self.can_target(target)
            && target.body().combat.health.hp > 0
            && distance(self.body.position, ally.body().position) <= ASSIST
            && map.clear_path(self.body.position, ally.body().position, 0.)
            && self.visible(map, target.body())
    }

    fn autonomous_turn(
        &mut self,
        map: &Map,
        others: &Entities,
        tick: u64,
        target: Option<Target>,
    ) -> Option<Input> {
        if let Some(seen) = &target {
            if self.target != Some(seen.id) {
                self.navigation.reset();
                self.body.combat.cancel_preparation();
            }
            self.target = Some(seen.id);
            self.last_seen = Some(seen.position);
            self.search_until = None;
        }
        if self.body.combat.in_lunge(tick)
            || self.body.combat.interrupted_at(tick).is_some()
            || self.body.combat.weapon.active()
        {
            return None;
        }
        let Some(target) = target else {
            self.body.combat.cancel_preparation();
            if !self.investigate(map, others, tick) {
                if self.target.is_some() {
                    self.clear_target();
                }
                self.wander(map, others, tick);
            }
            return None;
        };
        self.idle_goal = None;
        self.idle_until = tick + 10;
        let [x, z] = target.position;
        let [mx, mz] = self.body.position;
        let enemy = others[&target.id].body();
        let gap = distance(self.body.position, target.position);
        let exhausted = self.mace.is_some()
            && (self.body.combat.stamina < MACE_COST || tick < self.body.combat.exhausted_until);
        if self.body.combat.health.hp <= MOB_HP / 4
            || target.level.get().saturating_sub(self.body.level.get()) >= FLEE_LEVEL_GAP
            || exhausted
            || !self.body.parts.can_attack()
        {
            self.body.combat.cancel_preparation();
            self.state = MobState::Flee;
            if !exhausted || gap < 2. {
                self.walk(map, others, [2. * mx - x, 2. * mz - z], CHASE_SPEED);
            }
            return None;
        }
        let in_reach = if self.mace.is_some() {
            gap <= MACE_DISTANCE
        } else {
            super::physics::within_lunge(&self.body, enemy)
        };
        if !in_reach {
            self.body.combat.cancel_preparation();
            self.state = MobState::Chase;
            // Stop the planned path outside both turning envelopes. Otherwise
            // the target's own collider can send pursuers on needless detours.
            let approach = self.body.shape.turn_radius() + enemy.shape.turn_radius() + 0.01;
            if self.mace.is_none() && gap <= approach + CHASE_SPEED * DT {
                self.walk(map, others, target.position, CHASE_SPEED);
                return None;
            }
            self.navigation.advance(
                &mut self.body,
                map,
                others,
                target.position,
                CHASE_SPEED,
                approach,
            );
            return None;
        }
        if self.body.immobilized {
            self.body.combat.cancel_preparation();
            self.state = MobState::Guard;
            return None;
        }
        self.state = MobState::Attack;
        self.body.turn(map, others, (mx - x).atan2(mz - z));
        if let Some(mace) = &mut self.mace {
            mace.decide(&self.body, enemy, tick)
        } else {
            Some(Input::Lunge)
        }
    }
}
