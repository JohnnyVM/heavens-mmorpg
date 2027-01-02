use super::{
    combat::{Combat, Strike, PLAYER_HP},
    damage::Resistances,
    parts::Parts,
    physics,
    rpg::{Character, Derived, Equipment, Gear},
    shape::Shape,
    AreaKind, Controller, Input, Instance, Map, Rect, DT, INPUT_TIMEOUT_TICKS, PLAYER_SPEED,
};
use crate::{
    command::{DialogueKind, Item, Patch, Placement, Result},
    protocol::{BowDraw, EntityKind, EntityState, MotionState, Stats},
};
use std::{collections::BTreeMap, num::NonZeroU32};

pub(super) type Entities = BTreeMap<u32, Box<dyn Entity>>;

pub(super) fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub(super) fn free(
    entities: &Entities,
    shape: Shape,
    position: [f32; 2],
    yaw: f32,
    ignore: Option<u32>,
) -> bool {
    entities.iter().all(|(&id, entity)| {
        let body = entity.body();
        ignore == Some(id)
            || body.combat.health.hp == 0
            || !physics::overlaps(shape, position, yaw, body.shape, body.position, body.yaw)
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
    fn can_assist(&self, _map: &Map, _ally: &dyn Entity, _target: &dyn Entity) -> bool {
        false
    }
    fn autonomous_turn(
        &mut self,
        _map: &Map,
        _others: &Entities,
        _tick: u64,
        _target: Option<Target>,
    ) -> Option<Input> {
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
            Input::Move(forward, strafe) => {
                if !body.immobilized && body.parts.movement_scale() > 0. {
                    body.movement = Some((forward, strafe, tick));
                }
            }
            action => return self.action(action, map, tick, id),
        }
        None
    }

    fn assign(&mut self, controller: Option<Controller>, _tick: u64) {
        let body = self.body_mut();
        body.controller = controller;
        body.movement = None;
        body.draw = None;
        body.combat.cancel_attack();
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
                body.revive();
                self.on_respawn();
            }
            return;
        }
        if let Some(character) = &mut body.character {
            character.advance();
        }
        body.advance_held(tick);
        let derived = body.derived();
        body.combat.recover(tick, derived, body.draw.is_some());
        if body.fixed_weapon.is_some() {
            body.combat
                .recover_stamina(tick, false, super::combat::MAX_RESOURCE, 5.);
        }
        if let Some((end, step)) = body.combat.evade {
            if tick <= end && !body.immobilized {
                let step = super::shape::scale(step, body.parts.movement_scale());
                body.move_to(body.sweep(map, others, step).0);
                return;
            }
            body.combat.evade = None;
        }
        let delta = body.requested_step(tick);
        if delta == [0.; 2] {
            return;
        }
        body.move_to(body.walk(map, others, delta));
    }

    fn damage(&mut self, attacker: u32, amount: u32, tick: u64) -> u32 {
        let body = self.body_mut();
        if amount == 0 {
            return 0;
        }
        let dealt = body.combat.health.damage(amount, tick, body.respawn_delay);
        if body.combat.health.hp == 0 {
            if let Some(character) = &mut body.character {
                character.change = None;
            }
            body.movement = None;
            body.draw = None;
            body.combat.cancel_attack();
        }
        self.on_damage(attacker, dealt);
        dealt
    }
}

pub(super) struct Body {
    pub team: Option<u16>,
    pub alias: String,
    pub dialogue: Option<DialogueKind>,
    pub stats: Stats,
    pub character: Option<Character>,
    fixed_weapon: Option<Gear>,
    pub resistances: Resistances,
    pub level: NonZeroU32,
    pub shape: Shape,
    pub(super) in_combat: bool,
    pub(super) low_guard: bool,
    pub position: [f32; 2],
    pub spawn: [f32; 2],
    pub yaw: f32,
    pub combat: Combat,
    pub parts: Parts,
    pub immobilized: bool,
    pub movement: Option<(f32, f32, u64)>,
    pub(super) draw: Option<(u64, BowDraw)>,
    pub(super) travel: f64,
    pub(super) travel_speed: f64,
    pub(super) motion_start: Option<heavens_physics::skeleton::Input>,
    pub controller: Option<Controller>,
    pub owner: Option<u32>,
    max_hp: u32,
    speed: f32,
    respawn_delay: u64,
    pub(super) safe_zone_access: bool,
}

impl Body {
    // Count each actual displacement, including pushes and route segments.
    // Spawn, revival and portal placement set position directly.
    pub(super) fn move_to(&mut self, next: [f32; 2]) {
        let traveled = f64::from(distance(self.position, next));
        self.travel += traveled;
        self.travel_speed += traveled * f64::from(super::TICK_HZ);
        self.position = next;
    }

    pub(super) fn requested_step(&self, tick: u64) -> [f32; 2] {
        let Some((forward, strafe, received)) = self.movement else {
            return [0.; 2];
        };
        if tick - received > INPUT_TIMEOUT_TICKS || self.immobilized || self.combat.in_lunge(tick) {
            return [0.; 2];
        }
        let length = forward.hypot(strafe).max(1.0);
        let (sin, cos) = self.yaw.sin_cos();
        let scale = self.speed * self.parts.movement_scale() * DT / length;
        [
            (-sin * forward + cos * strafe) * scale,
            (-cos * forward - sin * strafe) * scale,
        ]
    }

    pub fn new(
        placement: Placement,
        hp: u32,
        speed: f32,
        respawn_delay: u64,
        safe_zone_access: bool,
    ) -> Self {
        let level = placement.level.unwrap_or(NonZeroU32::MIN);
        let mut character =
            matches!(placement.item, Item::Adventurer).then(|| Character::new(level.get()));
        if placement.dialogue.is_some() {
            if let Some(character) = &mut character {
                character.equipment = Default::default();
            }
        }
        let mut combat = Combat::new(hp);
        if let Some(character) = &character {
            let derived = Derived::new(placement.stats, character);
            combat.health.hp = derived.max_hp;
            combat.stamina = derived.max_stamina;
            combat.mana = derived.max_mana;
        }
        Self {
            team: placement.team,
            fixed_weapon: matches!(placement.item, Item::Goblin).then_some(Gear::Mace),
            character,
            resistances: placement.resistances,
            alias: placement.alias,
            dialogue: placement.dialogue,
            stats: placement.stats,
            level,
            shape: Shape::new(placement.item),
            in_combat: false,
            low_guard: false,
            position: placement.position,
            spawn: placement.position,
            yaw: placement.angle,
            parts: Parts::new(placement.item, combat.health.hp),
            combat,
            immobilized: false,
            movement: None,
            draw: None,
            travel: 0.,
            travel_speed: 0.,
            motion_start: None,
            controller: None,
            owner: None,
            max_hp: hp,
            speed,
            respawn_delay,
            safe_zone_access,
        }
    }

    pub fn revive(&mut self) {
        self.motion_start = None;
        self.travel_speed = 0.;
        self.draw = None;
        let failures = self.combat.exhaustion_count;
        self.combat = Combat::new(self.max_hp());
        self.combat.exhaustion_count = failures;
        self.parts.restore(self.combat.health.hp);
        if let Some(stats) = self.derived() {
            self.combat.stamina = stats.max_stamina;
            self.combat.mana = stats.max_mana;
        }
    }

    pub fn clamp_resources(&mut self) {
        if let Some(stats) = self.derived() {
            self.combat.health.hp = self.combat.health.hp.min(stats.max_hp);
            self.parts.clamp(stats.max_hp);
            self.combat.stamina = self.combat.stamina.min(stats.max_stamina);
            self.combat.mana = self.combat.mana.min(stats.max_mana);
        }
    }

    pub fn melee_equipment(&self) -> Option<Equipment> {
        if let Some(character) = &self.character {
            return character.change.is_none().then_some(character.equipment);
        }
        self.fixed_weapon.map(|weapon| Equipment {
            right: Some(weapon),
            ..Equipment::default()
        })
    }

    pub fn derived(&self) -> Option<Derived> {
        self.character
            .as_ref()
            .map(|character| Derived::new(self.stats, character))
    }

    fn max_hp(&self) -> u32 {
        self.derived().map_or(self.max_hp, |stats| stats.max_hp)
    }

    pub fn can_occupy(&self, map: &Map, position: [f32; 2]) -> bool {
        self.can_occupy_at(map, position, self.yaw)
    }

    fn can_occupy_at(&self, map: &Map, position: [f32; 2], yaw: f32) -> bool {
        map.bounds.contains(position, self.shape.radius)
            && physics::clear_map_pose(self.shape, position, yaw, map)
            && (self.safe_zone_access || !map.safe(position))
            && self.in_pasture(map, position)
    }

    pub fn turn(&mut self, map: &Map, others: &Entities, yaw: f32) {
        if self.yaw == yaw {
            return;
        }
        let previous = self.yaw;
        self.yaw = yaw;
        if !self.can_occupy(map, self.position)
            || !physics::clear_pose(
                self.shape,
                self.position,
                previous,
                yaw,
                map,
                others,
                self.owner,
            )
        {
            self.yaw = previous;
        }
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
        self.aim_offset(map, position, range, width, 0.)
    }

    pub fn aim_offset(
        &self,
        map: &Map,
        position: [f32; 2],
        range: f32,
        width: f32,
        offset: f32,
    ) -> Option<f32> {
        let (sin, cos) = (self.yaw + offset).sin_cos();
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
        self.can_occupy(map, to)
            && physics::clear_step(self.shape, self.yaw, from, to, map, others, self.owner)
    }

    // Forced movement stops at contact and never slides along a wall.
    pub fn sweep(&self, map: &Map, others: &Entities, delta: [f32; 2]) -> ([f32; 2], Option<u32>) {
        if self.parts.movement_scale() == 0. {
            return (self.position, None);
        }
        physics::sweep_body(self, map, others, delta)
    }

    fn walk(&self, map: &Map, others: &mut Entities, delta: [f32; 2]) -> [f32; 2] {
        let destination = super::shape::add(self.position, delta);
        if self.stats.strength == 0 || !self.can_occupy(map, destination) {
            return self.move_by(map, others, delta);
        }
        let mut group = std::collections::BTreeSet::new();
        let mut pending = vec![(self, delta)];
        let mut strength = self.stats.strength;
        let mut step = delta;
        while let Some((actor, movement)) = pending.pop() {
            for id in physics::blocking_actors(actor, others, movement) {
                if !group.insert(id) {
                    continue;
                }
                let target = others[&id].body();
                strength = strength.min(self.stats.strength.saturating_sub(target.stats.strength));
                if strength == 0 || target.immobilized || target.parts.movement_scale() == 0. {
                    return self.move_by(map, others, delta);
                }
                let ratio = f32::from(strength) / (1. + f32::from(strength));
                step = super::shape::scale(delta, ratio);
                pending.push((target, step));
            }
        }
        if group.is_empty() {
            return self.move_by(map, others, delta);
        }
        let destination = super::shape::add(self.position, step);
        if !self.combat.weapon.allows_movement(map, destination) {
            return self.position;
        }
        for id in &group {
            let target = others[id].body();
            let end = super::shape::add(target.position, step);
            if !target.combat.weapon.allows_movement(map, end)
                || !target.can_occupy(map, end)
                || !physics::clear_step(
                    target.shape,
                    target.yaw,
                    target.position,
                    end,
                    map,
                    &Entities::new(),
                    None,
                )
            {
                return self.position;
            }
        }
        for id in group {
            let entity = others.get_mut(&id).unwrap();
            let target = entity.body_mut();
            target.move_to(super::shape::add(target.position, step));
            entity.on_pushed();
        }
        destination
    }

    pub fn move_by(&self, map: &Map, others: &Entities, delta: [f32; 2]) -> [f32; 2] {
        let destination = physics::move_body(self, map, others, delta);
        if self.combat.weapon.allows_movement(map, destination) {
            destination
        } else {
            self.position
        }
    }

    pub fn spawn_position(&self, map: &Map, others: &Entities) -> Option<[f32; 2]> {
        self.find_spawn(
            map,
            others,
            self.spawn,
            self.yaw,
            std::iter::once(&map.bounds),
            |_| true,
        )
    }

    pub fn find_spawn<'a>(
        &self,
        map: &Map,
        others: &Entities,
        preferred: [f32; 2],
        yaw: f32,
        search_areas: impl Iterator<Item = &'a Rect>,
        allowed: impl Fn([f32; 2]) -> bool,
    ) -> Option<[f32; 2]> {
        let clear = |p| allowed(p) && self.can_occupy_at(map, p, yaw);
        let available = |p| {
            if !clear(p) {
                return false;
            }
            if self.character.is_none() {
                return free(others, self.shape, p, yaw, self.owner);
            }
            // Leave enough space for both actors to turn at a shared spawn.
            others.iter().all(|(&id, entity)| {
                let body = entity.body();
                Some(id) == self.owner
                    || body.combat.health.hp == 0
                    || distance(p, body.position)
                        >= self.shape.turn_radius() + body.shape.turn_radius()
            })
        };
        if clear(preferred) && free(others, self.shape, preferred, yaw, self.owner) {
            return Some(preferred);
        }
        let mut nearest = None;
        let mut best = f32::INFINITY;
        if let Some(area) = map.area(AreaKind::Spawn, preferred) {
            let steps = |axis: usize| ((area.max[axis] - area.min[axis]) * 10.).floor() as i32;
            for x in 0..=steps(0) {
                for z in 0..=steps(1) {
                    let p = [area.min[0] + x as f32 / 10., area.min[1] + z as f32 / 10.];
                    let d = distance(p, preferred);
                    if d < best && area.contains(p, 0.) && available(p) {
                        nearest = Some(p);
                        best = d;
                    }
                }
            }
            if nearest.is_some() {
                return nearest;
            }
        }
        // Expand in 10 cm rings and stop once no later ring can be closer.
        let extent = search_areas
            .flat_map(|area| {
                (0..2).map(move |axis| {
                    (preferred[axis] - area.min[axis])
                        .abs()
                        .max((preferred[axis] - area.max[axis]).abs())
                })
            })
            .fold(0., f32::max);
        for ring in 1..=(extent * 10.).ceil() as i32 {
            if ring as f32 / 10. > best {
                break;
            }
            for x in -ring..=ring {
                for z in -ring..=ring {
                    if x.abs() != ring && z.abs() != ring {
                        continue;
                    }
                    let p = [preferred[0] + x as f32 / 10., preferred[1] + z as f32 / 10.];
                    let d = distance(p, preferred);
                    if d < best && available(p) {
                        nearest = Some(p);
                        best = d;
                    }
                }
            }
        }
        nearest
    }

    pub fn apply_patch(&mut self, map: &Map, patch: Patch, resources: bool) -> Result<bool> {
        let next_stats = patch.stats.unwrap_or(self.stats);
        let derived = self
            .character
            .as_ref()
            .map(|character| Derived::new(next_stats, character));
        let max_hp = derived.map_or(self.max_hp, |stats| stats.max_hp);
        let max_stamina = derived
            .map(|stats| stats.max_stamina)
            .or(self.fixed_weapon.map(|_| super::combat::MAX_RESOURCE));
        if self.combat.health.hp == 0
            || patch.resistances.is_some_and(|values| !values.valid())
            || resources && patch.level.is_some_and(|level| level.get() > 10)
            || patch.position.is_some_and(|p| !self.can_occupy(map, p))
            || patch.angle.is_some_and(|a| !super::valid_angle(a))
            || patch.angle.is_some_and(|a| {
                let position = patch.position.unwrap_or(self.position);
                !physics::clear_map_pose(self.shape, position, a, map)
            })
            || patch.hp.is_some_and(|hp| !(1..=max_hp).contains(&hp))
            || patch
                .mana
                .is_some_and(|v| derived.is_none_or(|stats| v > stats.max_mana))
            || patch
                .stamina
                .is_some_and(|v| max_stamina.is_none_or(|max| v > max))
        {
            return Err("invalid entity state".into());
        }
        let reset_movement =
            patch.position.is_some() || patch.angle.is_some() || patch.immobilized.is_some();
        if reset_movement {
            self.movement = None;
        }
        self.level = patch.level.unwrap_or(self.level);
        self.stats = next_stats;
        self.resistances = patch.resistances.unwrap_or(self.resistances);
        if let (Some(level), Some(character)) = (patch.level, &mut self.character) {
            character.set_level(level.get());
        }
        self.clamp_resources();
        self.position = patch.position.unwrap_or(self.position);
        if patch.position.is_some() {
            self.travel_speed = 0.;
            self.motion_start = None;
        }
        self.yaw = patch.angle.unwrap_or(self.yaw);
        self.immobilized = patch.immobilized.unwrap_or(self.immobilized);
        if self.immobilized && self.fixed_weapon.is_some() {
            self.combat.cancel_preparation();
        }
        self.combat.health.hp = patch.hp.unwrap_or(self.combat.health.hp);
        self.combat.mana = patch.mana.unwrap_or(self.combat.mana);
        self.combat.stamina = patch.stamina.unwrap_or(self.combat.stamina);
        Ok(reset_movement)
    }

    pub(super) fn motion(&self) -> MotionState {
        let gear = self
            .character
            .as_ref()
            .and_then(|c| c.change.as_ref())
            .map_or(0., super::rpg::Change::motion);
        MotionState {
            distance: self.travel,
            speed: self.travel_speed,
            draw: self.draw.map(|(_, draw)| draw),
            gear,
            left_hand: self.left_hand(self.in_combat),
        }
    }

    pub fn snapshot(&self, kind: EntityKind, id: u32, map: &Map, tick: u64) -> EntityState {
        let health = &self.combat.health;
        EntityState {
            id,
            alias: self.alias.clone(),
            dialogue_role: self.dialogue,
            level: self.level,
            stats: self.stats,
            kind,
            yaw: self.yaw,
            motion: self.motion(),
            position: [self.position[0], 0., self.position[1]],
            zone: map.zone_at(self.position).into(),
            safe_zone: map.safe(self.position),
            hp: health.hp,
            max_hp: self.max_hp(),
            parts: self.parts.snapshot(self.max_hp()),
            movement_scale: self.parts.movement_scale(),
            can_attack: health.hp > 0 && self.parts.can_attack(),
            resistances: self.resistances,
            character: self
                .character
                .clone()
                .map(|character| crate::protocol::CharacterState {
                    character,
                    party: Vec::new(),
                }),
            derived: self.derived(),
            last_hit_tick: health.last_hit,
            body_height: self.shape.height,
            attack: self.combat.animation.clone(),
            training: map.area(AreaKind::Training, self.position).is_some(),
            combat: self.combat.state(tick, self.draw.is_some()),
            in_combat: false,
            respawn_ticks: health.respawn_at.saturating_sub(tick),
            adventurer: None,
            mob: None,
        }
    }
}

pub(super) struct Practice {
    body: Body,
    kind: EntityKind,
}

impl Practice {
    pub fn new(placement: Placement) -> Self {
        let kind = if matches!(placement.item, Item::Dummy) {
            EntityKind::Dummy
        } else {
            EntityKind::Bullseye
        };
        let mut body = Body::new(placement, 1, 0., 0, true);
        body.immobilized = true;
        Self { body, kind }
    }
}

impl Entity for Practice {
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
    fn accepts(&self, _: &Input) -> bool {
        false
    }
    fn can_target(&self, _: &dyn Entity) -> bool {
        false
    }
    fn action(&mut self, _: Input, _: &Map, _: u64, _: u32) -> Option<Strike> {
        None
    }
    fn snapshot(&self, id: u32, map: &Map, tick: u64) -> EntityState {
        self.body.snapshot(self.kind, id, map, tick)
    }
    fn damage(&mut self, _: u32, amount: u32, tick: u64) -> u32 {
        self.body.combat.health.last_hit = Some(tick);
        amount
    }
    fn apply_patch(&mut self, _: &Map, _: Patch) -> Result<bool> {
        Err("practice targets are stationary".into())
    }
}

pub(super) struct Npc {
    pub(super) body: Body,
    guide: Option<super::route::Guide>,
}

impl Npc {
    pub fn new(mut placement: Placement) -> Self {
        Self {
            guide: placement.route.take().map(super::route::Guide::new),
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
        matches!(
            other.kind(),
            EntityKind::Adventurer
                | EntityKind::Goblin
                | EntityKind::Cockroach
                | EntityKind::Guard
                | EntityKind::Patrol
                | EntityKind::Dummy
                | EntityKind::Bullseye
        )
    }
    fn accepts(&self, input: &Input) -> bool {
        !matches!(input, Input::Lunge)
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
        self.guide.as_ref().map(|guide| guide.route.points())
    }
    fn action(&mut self, input: Input, map: &Map, tick: u64, _: u32) -> Option<Strike> {
        self.adventurer_action(input, map, tick)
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
                                self.entities[&ally].as_ref(),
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
            if let Some(input) = attack {
                self.act(id, input);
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
