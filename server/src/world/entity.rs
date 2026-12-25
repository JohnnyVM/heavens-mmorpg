use super::{
    combat::{Combat, Strike, MAX_RESOURCE, PLAYER_HP},
    AreaKind, Controller, Input, Instance, Map, DT, INPUT_TIMEOUT_TICKS, PLAYER_SPEED, RADIUS,
};
use crate::{
    command::{DialogueKind, Patch, Placement, Result},
    protocol::{EntityKind, EntityState, Stats},
};
use std::{collections::BTreeMap, num::NonZeroU32};

pub(super) type Entities = BTreeMap<u32, Box<dyn Entity>>;

pub(super) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn free(entities: &Entities, position: [f32; 2], ignore: Option<u32>) -> bool {
    entities.iter().all(|(&id, entity)| {
        let body = entity.body();
        ignore == Some(id)
            || body.combat.health.hp == 0
            || distance(body.position, position) >= 2. * RADIUS
    })
}

pub(super) struct Target {
    pub id: u32,
    pub position: [f32; 2],
    pub level: NonZeroU32,
}

// The instance owns command ordering and resolves interactions between entities.
// Each entity owns its abilities, state transitions and autonomous behavior.
pub(super) trait Entity: Send {
    fn body(&self) -> &Body;
    fn body_mut(&mut self) -> &mut Body;
    fn snapshot(&self, id: u32, map: &Map, tick: u64) -> EntityState;
    fn accepts(&self, input: &Input) -> bool;
    fn action(&mut self, input: Input, map: &Map, tick: u64, id: u32) -> Option<Strike>;
    fn can_target(&self, other: &dyn Entity) -> bool;
    fn kind(&self) -> EntityKind;
    fn default_controller(&self) -> Option<Controller>;
    fn has_resources(&self) -> bool {
        false
    }
    fn follow_route(&mut self, _map: &Map, _others: &Entities, _tick: u64) {}
    fn on_control_change(&mut self) {}
    fn on_respawn(&mut self) {}
    fn on_pushed(&mut self) {}
    fn on_damage(&mut self, _attacker: u32, _amount: u32) {}
    fn forget(&mut self, _id: u32) {}
    fn route(&self) -> Option<&[[f32; 2]]> {
        None
    }

    fn select_target(&self, _map: &Map, _entities: &Entities) -> Option<u32> {
        None
    }
    fn can_assist(&self, _map: &Map, _ally: &Body, _target: &dyn Entity) -> bool {
        false
    }
    fn autonomous_turn(
        &mut self,
        _map: &Map,
        _others: &Entities,
        _tick: u64,
        _target: Option<Target>,
    ) -> Option<(u32, Strike)> {
        None
    }

    fn home_controller(&self) -> Option<Controller> {
        self.body()
            .owner
            .map(Controller::User)
            .or_else(|| self.default_controller())
    }

    fn apply_patch(&mut self, map: &Map, patch: Patch) -> Result<bool> {
        let resources = self.has_resources();
        self.body_mut().apply_patch(map, patch, resources)
    }

    fn receive_command(&mut self, input: Input, map: &Map, tick: u64, id: u32) -> Option<Strike> {
        let body = self.body_mut();
        if body.combat.health.hp == 0 {
            return None;
        }
        match input {
            Input::Aim(angle) => body.yaw = angle,
            Input::Move(forward, strafe) => {
                if !body.immobilized {
                    if forward != 0. || strafe != 0. {
                        body.combat.cancel_drawing(tick);
                    }
                    body.movement = Some((forward, strafe, tick));
                }
            }
            action => return self.action(action, map, tick, id),
        }
        None
    }

    fn assign(&mut self, controller: Option<Controller>, tick: u64) {
        let body = self.body_mut();
        body.controller = controller;
        body.movement = None;
        body.combat.cancel_drawing(tick);
        self.on_control_change();
    }

    fn advance(&mut self, map: &Map, others: &mut Entities, tick: u64) {
        let body = self.body_mut();
        if body.combat.health.hp == 0 {
            if tick >= body.combat.health.respawn_at {
                let Some(position) = body.spawn_position(map, others) else {
                    return;
                };
                body.position = position;
                body.movement = None;
                body.combat = Combat::new(body.max_hp);
                self.on_respawn();
            }
            return;
        }
        body.combat.recover(tick);
        let Some((forward, strafe, received)) = body.movement else {
            return;
        };
        if tick - received > INPUT_TIMEOUT_TICKS || body.immobilized {
            return;
        }
        let length = forward.hypot(strafe).max(1.0);
        let (sin, cos) = body.yaw.sin_cos();
        let scale = body.speed * DT / length;
        let delta = [
            (-sin * forward + cos * strafe) * scale,
            (-cos * forward - sin * strafe) * scale,
        ];
        body.position = body.move_with_push(map, others, delta);
    }

    fn damage(&mut self, attacker: u32, amount: u32, tick: u64) -> u32 {
        let body = self.body_mut();
        let dealt = body.combat.health.damage(amount, tick, body.respawn_delay);
        if body.combat.health.hp == 0 {
            body.combat.cancel_drawing(tick);
            body.movement = None;
        }
        self.on_damage(attacker, dealt);
        dealt
    }
}

pub(super) struct Body {
    pub alias: String,
    pub dialogue: Option<DialogueKind>,
    pub stats: Stats,
    pub level: NonZeroU32,
    pub position: [f32; 2],
    pub spawn: [f32; 2],
    pub yaw: f32,
    pub combat: Combat,
    pub immobilized: bool,
    pub movement: Option<(f32, f32, u64)>,
    pub controller: Option<Controller>,
    pub owner: Option<u32>,
    max_hp: u32,
    speed: f32,
    respawn_delay: u64,
    safe_zone_access: bool,
}

impl Body {
    pub fn new(
        placement: Placement,
        hp: u32,
        speed: f32,
        respawn_delay: u64,
        safe_zone_access: bool,
    ) -> Self {
        Self {
            alias: placement.alias,
            dialogue: placement.dialogue,
            stats: placement.stats,
            level: placement.level.unwrap_or(NonZeroU32::MIN),
            position: placement.position,
            spawn: placement.position,
            yaw: placement.angle,
            combat: Combat::new(hp),
            immobilized: false,
            movement: None,
            controller: None,
            owner: None,
            max_hp: hp,
            speed,
            respawn_delay,
            safe_zone_access,
        }
    }

    pub fn can_occupy(&self, map: &Map, position: [f32; 2]) -> bool {
        map.walkable(position)
            && (self.safe_zone_access || !map.safe(position))
            && self.in_pasture(map, position)
    }

    pub fn in_pasture(&self, map: &Map, position: [f32; 2]) -> bool {
        self.safe_zone_access
            || map
                .area(AreaKind::Pasture, self.spawn)
                .is_none_or(|area| area.contains(position, 0.))
    }

    pub fn aim_distance(
        &self,
        map: &Map,
        position: [f32; 2],
        range: f32,
        width: f32,
    ) -> Option<f32> {
        let (sin, cos) = self.yaw.sin_cos();
        let dx = position[0] - self.position[0];
        let dz = position[1] - self.position[1];
        let distance = dx.hypot(dz);
        (distance <= range
            && -dx * sin - dz * cos >= 0.
            && (dx * cos - dz * sin).abs() <= width
            && map.clear_path(self.position, position, 0.))
        .then_some(distance)
    }

    pub fn clear_step(&self, map: &Map, others: &Entities, from: [f32; 2], to: [f32; 2]) -> bool {
        if !self.can_occupy(map, to) || !map.clear_path(from, to, RADIUS) {
            return false;
        }
        others.values().all(|other| !other.body().blocks(from, to))
    }

    fn blocks(&self, from: [f32; 2], to: [f32; 2]) -> bool {
        let dx = to[0] - from[0];
        let dz = to[1] - from[1];
        let length_squared = dx * dx + dz * dz;
        if self.combat.health.hp == 0 || length_squared == 0. {
            return false;
        }
        // Test the nearest point on the step, permitting only separation of overlapping arrivals.
        let offset = [self.position[0] - from[0], self.position[1] - from[1]];
        let t = ((offset[0] * dx + offset[1] * dz) / length_squared).clamp(0., 1.);
        let closest = [from[0] + t * dx, from[1] + t * dz];
        distance(closest, self.position) < (2. * RADIUS).min(distance(from, self.position))
    }

    fn move_with_push(&self, map: &Map, others: &mut Entities, delta: [f32; 2]) -> [f32; 2] {
        let mut current = self.position;
        for axis in 0..2 {
            let mut next = current;
            next[axis] += delta[axis];
            if self.clear_step(map, others, current, next) {
                current = next;
                continue;
            }
            if !self.can_occupy(map, next) || !map.clear_path(current, next, RADIUS) {
                continue;
            }
            let Some(displacement) = self.push(map, others, current, next, axis) else {
                continue;
            };
            // The pusher only advances as far as the displaced actor permits.
            next[axis] = current[axis] + displacement;
            if self.clear_step(map, others, current, next) {
                current = next;
            }
        }
        current
    }

    // Resolve the entire contact group before changing any position. A blocked
    // actor stops the push, including when a weaker actor is pinned against a wall.
    fn push(
        &self,
        map: &Map,
        others: &mut Entities,
        from: [f32; 2],
        to: [f32; 2],
        axis: usize,
    ) -> Option<f32> {
        let mut group = std::collections::BTreeSet::new();
        let mut steps = vec![(from, to)];
        let mut displacement = to[axis] - from[axis];
        let mut gap = self.stats.strength;
        while let Some((start, end)) = steps.pop() {
            for (&id, entity) in others.iter() {
                let body = entity.body();
                if group.contains(&id) || !body.blocks(start, end) {
                    continue;
                }
                gap = gap.min(self.stats.strength.saturating_sub(body.stats.strength));
                if gap == 0 || body.immobilized {
                    return None;
                }
                group.insert(id);
                displacement = (to[axis] - from[axis]) * f32::from(gap) / (1. + f32::from(gap));
                let mut next = body.position;
                next[axis] += displacement;
                steps.push((body.position, next));
            }
        }
        for &id in &group {
            let body = others[&id].body();
            let mut next = body.position;
            next[axis] += displacement;
            if !body.can_occupy(map, next) || !map.clear_path(body.position, next, RADIUS) {
                return None;
            }
        }
        for id in group {
            let entity = others.get_mut(&id).unwrap();
            entity.body_mut().position[axis] += displacement;
            entity.on_pushed();
        }
        Some(displacement)
    }

    pub fn move_by(&self, map: &Map, others: &Entities, delta: [f32; 2]) -> [f32; 2] {
        map.move_entity(self.position, delta, |from, to| {
            self.clear_step(map, others, from, to)
        })
    }

    pub fn spawn_position(&self, map: &Map, others: &Entities) -> Option<[f32; 2]> {
        if free(others, self.spawn, None) {
            return Some(self.spawn);
        }
        let area = map.area(AreaKind::Spawn, self.spawn)?;
        // Search the bounded zone in 10 cm steps, preferring the closest legal centre.
        let mut nearest = None;
        let mut best = f32::INFINITY;
        let steps = |axis: usize| ((area.max[axis] - area.min[axis]) * 10.).floor() as i32;
        for x in 0..=steps(0) {
            for z in 0..=steps(1) {
                let p = [area.min[0] + x as f32 / 10., area.min[1] + z as f32 / 10.];
                let d = distance(p, self.spawn);
                if d < best
                    && area.contains(p, 0.)
                    && self.can_occupy(map, p)
                    && free(others, p, None)
                {
                    nearest = Some(p);
                    best = d;
                }
            }
        }
        Some(nearest.unwrap_or(self.spawn))
    }

    pub fn apply_patch(&mut self, map: &Map, patch: Patch, resources: bool) -> Result<bool> {
        if self.combat.health.hp == 0
            || patch.position.is_some_and(|p| !self.can_occupy(map, p))
            || patch.angle.is_some_and(|a| !super::valid_angle(a))
            || patch.hp.is_some_and(|hp| !(1..=self.max_hp).contains(&hp))
            || patch.mana.is_some_and(|v| !resources || v > MAX_RESOURCE)
            || patch
                .stamina
                .is_some_and(|v| !resources || v > MAX_RESOURCE)
        {
            return Err("invalid entity state".into());
        }
        let reset_movement =
            patch.position.is_some() || patch.angle.is_some() || patch.immobilized.is_some();
        if reset_movement {
            self.movement = None;
        }
        self.level = patch.level.unwrap_or(self.level);
        self.stats = patch.stats.unwrap_or(self.stats);
        self.position = patch.position.unwrap_or(self.position);
        self.yaw = patch.angle.unwrap_or(self.yaw);
        self.immobilized = patch.immobilized.unwrap_or(self.immobilized);
        self.combat.health.hp = patch.hp.unwrap_or(self.combat.health.hp);
        self.combat.mana = patch.mana.unwrap_or(self.combat.mana);
        self.combat.stamina = patch.stamina.unwrap_or(self.combat.stamina);
        Ok(reset_movement)
    }

    pub fn snapshot(&self, kind: EntityKind, id: u32, map: &Map, tick: u64) -> EntityState {
        let health = &self.combat.health;
        EntityState {
            id,
            alias: self.alias.clone(),
            level: self.level,
            stats: self.stats,
            kind,
            yaw: self.yaw,
            position: [self.position[0], 0., self.position[1]],
            zone: map.zone_at(self.position).into(),
            safe_zone: map.safe(self.position),
            hp: health.hp,
            max_hp: self.max_hp,
            last_hit_tick: health.last_hit,
            respawn_ticks: health.respawn_at.saturating_sub(tick),
            adventurer: None,
            mob: None,
        }
    }
}

pub(super) struct Npc {
    pub(super) body: Body,
    guide: Option<super::guide::Guide>,
}

impl Npc {
    pub fn new(mut placement: Placement) -> Self {
        Self {
            guide: placement.route.take().map(super::guide::Guide::new),
            body: Body::new(placement, PLAYER_HP, PLAYER_SPEED, 50, true),
        }
    }
}

impl Entity for Npc {
    fn body(&self) -> &Body {
        &self.body
    }
    fn body_mut(&mut self) -> &mut Body {
        &mut self.body
    }
    fn kind(&self) -> EntityKind {
        EntityKind::Adventurer
    }
    fn default_controller(&self) -> Option<Controller> {
        Some(Controller::Script)
    }
    fn can_target(&self, other: &dyn Entity) -> bool {
        matches!(other.kind(), EntityKind::Guard | EntityKind::Patrol)
    }
    fn accepts(&self, _: &Input) -> bool {
        true
    }
    fn has_resources(&self) -> bool {
        true
    }
    fn follow_route(&mut self, map: &Map, others: &Entities, tick: u64) {
        if let Some(guide) = &mut self.guide {
            guide.advance(&mut self.body, map, others, tick);
        }
    }
    fn route(&self) -> Option<&[[f32; 2]]> {
        self.guide.as_ref().map(|guide| guide.route.as_slice())
    }
    fn action(&mut self, input: Input, map: &Map, tick: u64, id: u32) -> Option<Strike> {
        self.adventurer_action(input, map, tick, id)
    }
    fn snapshot(&self, id: u32, map: &Map, tick: u64) -> EntityState {
        let mut snapshot = self.body.snapshot(self.kind(), id, map, tick);
        snapshot.adventurer = Some(self.body.combat.status(tick));
        snapshot
    }
}

impl Instance {
    pub(super) fn advance_autonomous(&mut self) {
        // Read all decisions before moving anyone. Assistance travels one hop per tick.
        let direct: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| {
                let body = entity.body();
                (body.controller.is_none() && body.combat.health.hp > 0)
                    .then(|| (id, entity.select_target(&self.map, &self.entities)))
            })
            .collect();
        let decisions: Vec<_> = direct
            .iter()
            .map(|&(id, own)| {
                let target = own.or_else(|| {
                    direct.iter().find_map(|&(ally, target)| {
                        let target = target?;
                        self.entities[&id]
                            .can_assist(
                                &self.map,
                                self.entities[&ally].body(),
                                self.entities[&target].as_ref(),
                            )
                            .then_some(target)
                    })
                });
                (id, target)
            })
            .collect();
        for (id, target) in decisions {
            let target = target.and_then(|id| {
                let body = self.entities[&id].body();
                (body.combat.health.hp > 0).then_some(Target {
                    id,
                    position: body.position,
                    level: body.level,
                })
            });
            let mut entity = self.entities.remove(&id).unwrap();
            let attack = entity.autonomous_turn(&self.map, &self.entities, self.tick, target);
            self.entities.insert(id, entity);
            if let Some((victim, strike)) = attack {
                self.entities
                    .get_mut(&victim)
                    .unwrap()
                    .damage(id, strike.damage, self.tick);
            }
        }
        let defeated: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| (entity.body().combat.health.hp == 0).then_some(id))
            .collect();
        for id in defeated {
            for entity in self.entities.values_mut() {
                entity.forget(id);
            }
        }
    }
}
