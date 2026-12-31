use super::{
    combat::{Strike, MOB_HP},
    entity::{distance, Body, Entities, Entity, Target},
    route::Route,
    AreaKind, Controller, Input, Map, DT, MOB_SPEED, RADIUS,
};
use crate::{
    command::{Item, Placement},
    protocol::{EntityKind, EntityState, MobState, MobStatus},
};

const SIGHT: f32 = 6.0;
const ASSIST: f32 = 7.0;
const LEASH: f32 = 14.0;
const FLEE_LEVEL_GAP: u32 = 5;

pub(super) struct Monster {
    body: Body,
    kind: EntityKind,
    peaceful: bool,
    state: MobState,
    route: Option<Route>,
    target: Option<u32>,
    home: [f32; 2],
    idle_goal: Option<[f32; 2]>,
    idle_until: u64,
    threat: std::collections::BTreeMap<u32, u32>,
}

impl Monster {
    pub fn new(placement: Placement, route: Option<Vec<[f32; 2]>>) -> Self {
        Self {
            kind: match placement.item {
                Item::Cockroach => EntityKind::Cockroach,
                Item::Patrol => EntityKind::Patrol,
                _ => EntityKind::Guard,
            },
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

    fn visible(&self, map: &Map, target: &Body) -> bool {
        !map.safe(target.position)
            && self.body.in_pasture(map, target.position)
            && distance(self.home, target.position) <= LEASH
            && map.clear_path(self.body.position, target.position, 0.0)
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
        // Keep a clear route back to the point where pursuit started.
        if map.clear_path(next, self.home, RADIUS) {
            self.body.move_to(next);
        }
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
            self.walk(map, others, self.home, MOB_SPEED);
            return;
        }
        self.body.combat.health.hp = MOB_HP;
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
            || (!self.peaceful && matches!(input, Input::Lunge))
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
        snapshot.can_attack &= interrupted_at.is_none();
        snapshot.mob = Some(MobStatus {
            state: self.state,
            target_id: self.target,
            interrupted_at,
        });
        snapshot
    }
    fn route(&self) -> Option<&[[f32; 2]]> {
        self.route.as_ref().map(Route::points)
    }
    fn on_control_change(&mut self) {
        self.target = None;
        self.idle_goal = None;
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
            self.target = None;
            self.threat.clear();
        } else {
            *self.threat.entry(attacker).or_default() += amount;
        }
    }
    fn forget(&mut self, id: u32) {
        self.threat.remove(&id);
        if self.target == Some(id) {
            self.target = None;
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

    fn can_assist(&self, map: &Map, ally: &Body, target: &dyn Entity) -> bool {
        self.can_target(target)
            && target.body().combat.health.hp > 0
            && distance(self.body.position, ally.position) <= ASSIST
            && map.clear_path(self.body.position, ally.position, 0.)
            && self.visible(map, target.body())
    }

    fn autonomous_turn(
        &mut self,
        map: &Map,
        others: &Entities,
        tick: u64,
        target: Option<Target>,
    ) -> Option<Strike> {
        if self.body.combat.in_lunge(tick) || self.body.combat.interrupted_at(tick).is_some() {
            return None;
        }
        self.target = target.as_ref().map(|t| t.id);
        let Some(target) = target else {
            self.wander(map, others, tick);
            return None;
        };
        self.idle_goal = None;
        self.idle_until = tick + 10;
        let [x, z] = target.position;
        let [mx, mz] = self.body.position;
        if self.body.combat.health.hp <= MOB_HP / 4
            || target.level.get().saturating_sub(self.body.level.get()) >= FLEE_LEVEL_GAP
        {
            self.state = MobState::Flee;
            self.walk(map, others, [2. * mx - x, 2. * mz - z], 3.);
        } else if !super::physics::within_lunge(&self.body, others[&target.id].body()) {
            self.state = MobState::Chase;
            self.walk(map, others, target.position, 3.);
        } else {
            self.state = MobState::Attack;
            self.body.turn(map, others, (mx - x).atan2(mz - z));
            return self.lunge(tick);
        }
        None
    }
}
