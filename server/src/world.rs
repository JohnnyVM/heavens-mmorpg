mod combat;
mod conversation;
mod entity;
mod guide;
mod monsters;
mod verify;

use crate::{
    command::{validate_name, Command, ControlAction, Item, Patch, Placement, Result},
    protocol::{AttackKind, DebugState, Snapshot, Stats},
};
use entity::{Entities, Entity, Npc};
use monsters::Monster;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

pub const TICK_HZ: u32 = 10;
const DT: f32 = 1.0 / TICK_HZ as f32;
const PLAYER_SPEED: f32 = 4.5;
const MOB_SPEED: f32 = 2.0;
const RADIUS: f32 = 0.35;
const INPUT_TIMEOUT_TICKS: u64 = 5;

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Rect {
    min: [f32; 2],
    max: [f32; 2],
}

impl Rect {
    fn contains(&self, p: [f32; 2], margin: f32) -> bool {
        (0..2).all(|i| p[i] >= self.min[i] + margin && p[i] <= self.max[i] - margin)
    }

    // Clip the segment's parameter interval against the two axis slabs.
    fn intersects(&self, from: [f32; 2], to: [f32; 2], margin: f32) -> bool {
        let mut enter = 0.0_f32;
        let mut exit = 1.0_f32;
        for axis in 0..2 {
            let delta = to[axis] - from[axis];
            let min = self.min[axis] - margin - from[axis];
            let max = self.max[axis] + margin - from[axis];
            if delta == 0.0 {
                if min > 0.0 || max < 0.0 {
                    return false;
                }
            } else {
                let a = min / delta;
                let b = max / delta;
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
            }
        }
        enter <= exit
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Zone {
    name: String,
    #[serde(flatten)]
    area: Rect,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum AreaKind {
    Safe,
    Spawn,
    Pasture,
}

#[derive(Clone, Debug, Deserialize)]
struct Area {
    kind: AreaKind,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Clone, Debug, Deserialize)]
struct Map {
    id: String,
    revision: u32,
    bounds: Rect,
    zones: Vec<Zone>,
    areas: Vec<Area>,
    obstacles: Vec<Rect>,
}

impl Map {
    fn area(&self, kind: AreaKind, p: [f32; 2]) -> Option<&Rect> {
        self.areas
            .iter()
            .find(|zone| zone.kind == kind && zone.rect.contains(p, 0.))
            .map(|zone| &zone.rect)
    }

    fn safe(&self, p: [f32; 2]) -> bool {
        self.area(AreaKind::Safe, p).is_some()
    }

    fn clear_path(&self, from: [f32; 2], to: [f32; 2], margin: f32) -> bool {
        !self
            .obstacles
            .iter()
            .any(|wall| wall.intersects(from, to, margin))
    }

    fn valid(&self) -> bool {
        let mut north = self.bounds.max[1];
        for (index, zone) in self.zones.iter().enumerate() {
            let area = &zone.area;
            if zone.name.trim().is_empty() {
                return false;
            }
            if !(self.zones[..index]
                .iter()
                .all(|other| other.name != zone.name))
            {
                return false;
            }
            if area.min[0] != self.bounds.min[0] {
                return false;
            }
            if area.max[0] != self.bounds.max[0] {
                return false;
            }
            if area.max[1] != north {
                return false;
            }
            if area.min[1] >= north {
                return false;
            }
            north = area.min[1];
        }
        north == self.bounds.min[1]
            && self.bounds.min[0] < self.bounds.max[0]
            && self
                .obstacles
                .iter()
                .chain(self.areas.iter().map(|area| &area.rect))
                .all(|r| {
                    (0..2).all(|i| {
                        r.min[i] < r.max[i] && r.min[i].is_finite() && r.max[i].is_finite()
                    })
                })
            && self.areas.iter().all(|area| {
                self.bounds.contains(area.rect.min, 0.)
                    && self.bounds.contains(area.rect.max, 0.)
                    && (area.kind != AreaKind::Spawn
                        || (0..2).all(|i| area.rect.max[i] - area.rect.min[i] <= 8.))
            })
    }

    fn zone_at(&self, position: [f32; 2]) -> &str {
        // The southern zone wins on a shared edge.
        &self
            .zones
            .iter()
            .find(|zone| zone.area.contains(position, 0.0))
            .expect("Walkable positions must belong to a zone")
            .name
    }

    fn walkable(&self, p: [f32; 2]) -> bool {
        self.bounds.contains(p, RADIUS) && !self.obstacles.iter().any(|r| r.contains(p, -RADIUS))
    }

    fn move_entity(
        &self,
        p: [f32; 2],
        delta: [f32; 2],
        allowed: impl Fn([f32; 2], [f32; 2]) -> bool,
    ) -> [f32; 2] {
        // Small fixed-tick movements and axis separation allow sliding along walls.
        let mut next = p;
        for axis in 0..2 {
            let mut candidate = next;
            candidate[axis] += delta[axis];
            if self.walkable(candidate) && allowed(next, candidate) {
                next = candidate;
            }
        }
        next
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub map: String,
    pub spawn: [f32; 2],
    #[serde(default)]
    pub elements: Vec<Placement>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Controller {
    Script,
    User(u32),
}

#[derive(Debug)]
enum Input {
    Move(f32, f32),
    Aim(f32),
    Attack(AttackKind),
    Start,
    Finish(Vec<[f32; 2]>),
    Talk,
    Choose(crate::protocol::Choice),
}

pub struct Instance {
    map: Map,
    spawn: [f32; 2],
    tick: u64,
    next_id: u32,
    entities: Entities,
    pending: VecDeque<(u32, Input)>,
    conversations: BTreeMap<u32, conversation::Conversation>,
}

impl Instance {
    pub fn new(definition: Definition, data: &[u8]) -> Result<Self> {
        let map: Map = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        if map.id != definition.map
            || !map.valid()
            || !map.walkable(definition.spawn)
            || map.area(AreaKind::Spawn, definition.spawn).is_none()
        {
            return Err("invalid map or spawn".into());
        }
        let mut instance = Self {
            map,
            spawn: definition.spawn,
            tick: 0,
            next_id: 1,
            entities: BTreeMap::new(),
            pending: VecDeque::new(),
            conversations: BTreeMap::new(),
        };
        for placement in definition.elements {
            instance.create(placement, false)?;
        }
        Ok(instance)
    }

    fn find(&self, alias: &str) -> Option<u32> {
        self.entities
            .iter()
            .find_map(|(&id, entity)| (entity.body().alias == alias).then_some(id))
    }

    fn id(&self, alias: &str) -> Result<u32> {
        self.find(alias)
            .ok_or_else(|| format!("unknown entity {alias}"))
    }

    fn create(&mut self, mut placement: Placement, spawn: bool) -> Result<u32> {
        validate_name(&placement.alias)?;
        if self.find(&placement.alias).is_some() {
            return Err(format!("duplicate alias {}", placement.alias));
        }
        if placement.peaceful && !matches!(placement.item, Item::Guard) {
            return Err("only guards can be peaceful".into());
        }
        if placement.dialogue.is_some() && !matches!(placement.item, Item::Adventurer) {
            return Err("only adventurers can have dialogue".into());
        }
        let mut entity: Box<dyn Entity> = match (placement.item, placement.route.take()) {
            (Item::Adventurer, None) => Box::new(Npc::new(placement)),
            (Item::Adventurer, Some(route))
                if matches!(
                    placement.dialogue,
                    Some(crate::command::DialogueKind::Guide)
                ) && (2..=256).contains(&route.len())
                    && route[0] == placement.position
                    && route.iter().all(|&point| self.map.walkable(point)) =>
            {
                placement.route = Some(route);
                Box::new(Npc::new(placement))
            }
            (Item::Guard, None) => Box::new(Monster::new(placement, vec![])),
            (Item::Patrol, Some(route))
                if (2..=256).contains(&route.len())
                    && route[0] == placement.position
                    && route.iter().enumerate().all(|(i, &point)| {
                        self.map.walkable(point)
                            && !self.map.safe(point)
                            && self.map.area(AreaKind::Pasture, point)
                                == self.map.area(AreaKind::Pasture, placement.position)
                            && self
                                .map
                                .clear_path(point, route[(i + 1) % route.len()], RADIUS)
                    }) =>
            {
                Box::new(Monster::new(placement, route))
            }
            _ => return Err("invalid patrol route".into()),
        };
        let body = entity.body();
        if !body.can_occupy(&self.map, body.position) || !valid_angle(body.yaw) {
            return Err("invalid placement".into());
        }
        if spawn {
            entity.body_mut().position = body
                .spawn_position(&self.map, &self.entities)
                .ok_or("spawn occupied")?;
        } else if !entity::free(&self.entities, body.position, None) {
            return Err("placement overlaps a living actor".into());
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("entity ID limit reached")?;
        entity.assign(entity.default_controller(), self.tick);
        self.entities.insert(id, entity);
        Ok(id)
    }

    pub fn login(&mut self) -> Result<u32> {
        if self
            .entities
            .values()
            .filter(|entity| entity.body().owner.is_some())
            .count()
            >= 32
        {
            return Err("instance full".into());
        }
        let mut alias = format!("novice-{}", self.next_id);
        while self.find(&alias).is_some() {
            alias.push('_');
        }
        let id = self.create(
            Placement {
                item: Item::Adventurer,
                alias,
                position: self.spawn,
                angle: 0.,
                level: None,
                route: None,
                dialogue: None,
                stats: Default::default(),
                peaceful: false,
            },
            true,
        )?;
        let novice = self.entities.get_mut(&id).unwrap();
        novice.body_mut().owner = Some(id);
        novice.assign(Some(Controller::User(id)), self.tick);
        Ok(id)
    }

    pub fn controllers(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.entities
            .iter()
            .filter_map(|(&id, entity)| match entity.body().controller {
                Some(Controller::User(user)) => Some((user, id)),
                _ => None,
            })
    }

    fn controlled(&self, user: u32) -> Option<u32> {
        self.controllers()
            .find_map(|(owner, id)| (owner == user).then_some(id))
    }

    fn assign(&mut self, id: u32, controller: Option<Controller>) {
        self.end_conversation(id);
        self.pending.retain(|(target, _)| *target != id);
        self.entities
            .get_mut(&id)
            .unwrap()
            .assign(controller, self.tick);
    }

    fn release(&mut self, id: u32) {
        let controller = self.entities[&id].body().controller;
        let original = self.entities[&id].home_controller();
        self.assign(id, original);
        if let Some(Controller::User(user)) = controller {
            if self.entities.contains_key(&user) {
                self.assign(user, Some(Controller::User(user)));
            }
        }
    }

    fn control(&mut self, id: u32, controller: Controller, action: ControlAction) -> Result<()> {
        let body = self.entities[&id].body();
        match action {
            ControlAction::Take => {
                if body.controller == Some(controller) {
                    return Ok(());
                }
                if matches!(body.controller, Some(Controller::User(owner)) if owner != id)
                    || (body.owner.is_some() && body.controller != Some(Controller::User(id)))
                {
                    return Err("entity already taken over".into());
                }
                if body.owner.is_some() && self.controlled(id) != Some(id) {
                    return Err("owner is controlling another entity".into());
                }
                if let Controller::User(user) = controller {
                    if self.controlled(user) != Some(user) {
                        return Err("release current entity first".into());
                    }
                    self.assign(user, None);
                }
                self.assign(id, Some(controller));
            }
            ControlAction::Release => {
                if body.controller != Some(controller)
                    || body.controller == self.entities[&id].home_controller()
                {
                    return Err("cannot release this entity".into());
                }
                self.release(id);
            }
        }
        Ok(())
    }

    pub fn logout(&mut self, user: u32) {
        if let Some(id) = self.controlled(user).filter(|&id| id != user) {
            self.release(id);
        }
        self.remove(user);
    }

    fn remove(&mut self, id: u32) {
        if let Some(Controller::User(user)) = self.entities[&id].body().controller {
            if id != user {
                self.assign(user, Some(Controller::User(user)));
            }
        }
        self.end_conversation(id);
        self.entities.remove(&id);
        self.pending.retain(|(target, _)| *target != id);
        for entity in self.entities.values_mut() {
            entity.forget(id);
            entity.body_mut().combat.forget(id);
        }
    }

    fn patch(&mut self, id: u32, p: Patch) -> Result<()> {
        if p.position
            .is_some_and(|point| !entity::free(&self.entities, point, Some(id)))
        {
            return Err("placement overlaps a living actor".into());
        }
        let entity = self.entities.get_mut(&id).unwrap();
        if entity.apply_patch(&self.map, p)? {
            self.pending
                .retain(|(target, input)| *target != id || !matches!(input, Input::Move(..)));
        }
        self.check_conversations();
        Ok(())
    }

    pub fn execute(
        &mut self,
        command: Command,
        controller: Controller,
        paused: bool,
    ) -> Result<(Value, bool)> {
        let (alias, input) = match command {
            Command::Create(a) => {
                return Ok((json!({"id":self.create(a.placement, false)?}), true))
            }
            Command::Spawn(a) => return Ok((json!({"id":self.create(a.placement, true)?}), true)),
            Command::Remove(a) => {
                let id = self.id(&a.alias)?;
                if self.entities[&id].body().owner.is_some() {
                    return Err("cannot remove a connected novice".into());
                }
                self.remove(id);
                return Ok((json!({"removed":a.alias}), true));
            }
            Command::Control(a) => {
                self.control(self.id(&a.alias)?, controller, a.args)?;
                return Ok((json!({"alias":a.alias}), true));
            }
            Command::Stats(a) => {
                let Controller::User(user) = controller else {
                    return Err("stats requires a controlled NPC".into());
                };
                let id = self.controlled(user).ok_or("no NPC under your control")?;
                let entity = self.entities.get_mut(&id).unwrap();
                if !entity.has_resources() {
                    return Err("stats requires an adventurer".into());
                }
                if [a.strength, a.agility, a.intelligence, a.luck, a.resistance]
                    .iter()
                    .all(Option::is_none)
                {
                    return Err("specify at least one stat".into());
                }
                let body = entity.body_mut();
                let old = body.stats;
                body.stats = Stats {
                    strength: a.strength.unwrap_or(old.strength),
                    agility: a.agility.unwrap_or(old.agility),
                    intelligence: a.intelligence.unwrap_or(old.intelligence),
                    luck: a.luck.unwrap_or(old.luck),
                    resistance: a.resistance.unwrap_or(old.resistance),
                };
                return Ok((json!({"alias":body.alias,"stats":body.stats}), true));
            }
            Command::Set(a) => {
                self.patch(self.id(&a.alias)?, a.patch)?;
                return Ok((json!({"alias":a.alias}), true));
            }
            Command::Verify(a) => return self.verify(a, paused).map(|value| (value, false)),
            Command::Move(a) if a.forward.abs() <= 1. && a.strafe.abs() <= 1. => {
                (a.alias, Input::Move(a.forward, a.strafe))
            }
            Command::Aim(a) if valid_angle(a.angle) => (a.alias, Input::Aim(a.angle)),
            Command::Talk(a) => (a.alias, Input::Talk),
            Command::Choose(a) => (a.alias, Input::Choose(a.choice)),
            Command::Attack(a) => (a.alias, Input::Attack(a.kind)),
            Command::GestureStart(a) => (a.alias, Input::Start),
            Command::GestureFinish(a)
                if (2..=64).contains(&a.points.len())
                    && a.points.iter().flatten().all(|v| v.abs() <= 1.) =>
            {
                (a.alias, Input::Finish(a.points))
            }
            _ => return Err("invalid input".into()),
        };
        let id = match controller {
            Controller::Script => self.id(alias.as_deref().ok_or("entity alias required")?)?,
            Controller::User(user) => self.controlled(user).ok_or("no NPC under your control")?,
        };
        let entity = &self.entities[&id];
        let body = entity.body();
        if body.controller != Some(controller) || alias.is_some_and(|name| name != body.alias) {
            return Err("entity not under your control".into());
        }
        if !entity.accepts(&input) {
            return Err("ability unavailable".into());
        }
        if self.pending.len() >= 1024 {
            return Err("input queue full".into());
        }
        self.pending.push_back((id, input));
        Ok((json!({"queued":id}), false))
    }

    pub fn step(&mut self) {
        while let Some((id, input)) = self.pending.pop_front() {
            match input {
                Input::Talk => self.talk(id),
                Input::Choose(choice) => self.choose(id, choice),
                _ if self.in_dialogue(id) => continue,
                _ => self.act(id, input),
            }
        }
        self.tick += 1;
        for id in self.entities.keys().copied().collect::<Vec<_>>() {
            let mut entity = self.entities.remove(&id).unwrap();
            entity.advance(&self.map, &mut self.entities, self.tick);
            if entity.body().controller == Some(Controller::Script) && !self.busy(id) {
                entity.follow_route(&self.map, &self.entities, self.tick);
            }
            self.entities.insert(id, entity);
        }
        self.advance_autonomous();
        self.check_conversations();
    }

    pub fn snapshot(&self, alias: &str, paused: bool, revision: u64) -> Snapshot {
        Snapshot {
            tick: self.tick,
            revision,
            paused,
            instance_id: alias.into(),
            map_id: self.map.id.clone(),
            map_revision: self.map.revision,
            entities: self
                .entities
                .iter()
                .map(|(&id, entity)| {
                    let mut state = entity.snapshot(id, &self.map, self.tick);
                    if let Some(status) = &mut state.adventurer {
                        status.dialogue = self.conversations.get(&id).map(|c| c.dialogue());
                        status.can_talk = !self.busy(id)
                            && self
                                .talk_target(id)
                                .is_some_and(|target| !self.busy(target));
                    }
                    state
                })
                .collect(),
        }
    }

    pub fn debug(&self, tick_ms: f64) -> DebugState {
        DebugState {
            tick_ms,
            routes: self
                .entities
                .values()
                .filter_map(|entity| entity.route().map(<[_]>::to_vec))
                .collect(),
        }
    }
    pub fn tick(&self) -> u64 {
        self.tick
    }
}

fn valid_angle(angle: f32) -> bool {
    angle.abs() <= std::f32::consts::TAU
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AttackKind, MobState};

    fn village() -> Instance {
        let definition =
            serde_json::from_str(include_str!("../../resources/instances/encounter.json")).unwrap();
        Instance::new(
            definition,
            include_bytes!("../../resources/maps/test_world/test_world.json"),
        )
        .unwrap()
    }
    fn mob(world: &Instance, id: u32) -> crate::protocol::MobStatus {
        world.entities[&id]
            .snapshot(id, &world.map, world.tick)
            .mob
            .unwrap()
    }

    fn encounter(position: [f32; 2]) -> (Instance, u32) {
        let mut world = village();
        let id = world.login().unwrap();
        world.entities.get_mut(&id).unwrap().body_mut().position = position;
        (world, id)
    }

    fn advance(world: &mut Instance, ticks: u64) {
        for _ in 0..ticks {
            world.step();
        }
    }

    #[test]
    fn attacks_require_aim_range_and_unobstructed_sight() {
        let (mut world, id) = encounter([-20., 4.]);
        let shot = || Input::Attack(AttackKind::Ranged);
        world.act(id, Input::Attack(AttackKind::Melee));
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
        advance(&mut world, 6);
        world.entities.get_mut(&id).unwrap().body_mut().yaw = std::f32::consts::PI;
        world.act(id, shot());
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
        advance(&mut world, 6);
        world.entities.get_mut(&id).unwrap().body_mut().yaw = 0.;
        world.act(id, shot());
        assert_eq!(world.entities[&2].body().combat.health.hp, 45);
        world.act(id, shot());
        assert_eq!(world.entities[&2].body().combat.health.hp, 45);
        advance(&mut world, 6);
        assert_eq!(
            world.entities[&id].body().combat.status(world.tick).stamina,
            58
        );

        let (mut blocked, id) = encounter([-16., -12.]);
        blocked.entities.get_mut(&id).unwrap().body_mut().yaw = std::f32::consts::PI;
        blocked.act(id, shot());
        blocked.step();
        assert_eq!(blocked.entities[&3].body().combat.health.hp, 60);
        assert_eq!(mob(&blocked, 3).state, MobState::Guard);
        assert!(!blocked.map.clear_path([-16., -12.], [-16., -5.], 0.));
        assert!(blocked.map.clear_path([-20., -10.5], [-20., -5.], 0.));
    }

    #[test]
    fn gestures_require_a_live_stationary_draw_and_bounded_samples() {
        let (mut world, id) = encounter([-20., 4.]);
        let bolt = || Input::Finish(vec![[0., 0.], [0., -0.5]]);
        for line in [
            r#"/gesture_finish {"points":[[0,0],[0,-2]]}"#,
            r#"/aim {"angle":7}"#,
        ] {
            let command = Command::parse(line, crate::command::Privilege::Guest).unwrap();
            assert!(world.execute(command, Controller::User(id), true).is_err());
        }
        world.act(id, bolt());
        world.act(id, Input::Start);
        world.act(id, Input::Move(1., 0.));
        world.act(id, Input::Move(0., 0.));
        world.act(id, bolt());
        world.act(id, Input::Start);
        advance(&mut world, 31);
        world.act(id, bolt());
        world.act(id, Input::Start);
        world.act(id, Input::Finish(vec![[0., 0.], [0.5, 0.]]));
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
        assert_eq!(
            world.entities[&id].body().combat.status(world.tick).mana,
            100
        );
        world.act(id, Input::Start);
        world.act(id, bolt());
        assert_eq!(world.entities[&2].body().combat.health.hp, 30);
        assert_eq!(
            world.entities[&id].body().combat.status(world.tick).mana,
            75
        );
        advance(&mut world, 6);
        world.act(id, Input::Start);
        world.act(id, Input::Finish(vec![[0., 0.], [0.3, 0.3], [0.6, 0.]]));
        assert_eq!(world.entities[&id].body().combat.health.hp, 100);
        assert_eq!(
            world.entities[&id].body().combat.status(world.tick).mana,
            56
        );
    }

    #[test]
    fn allies_assist_and_damage_threat_outweighs_proximity() {
        let (mut world, first) = encounter([-20., 5.]);
        world.act(first, Input::Attack(AttackKind::Ranged));
        world.step();
        for index in [2, 3] {
            let mob = mob(&world, index);
            assert_eq!(mob.state, MobState::Chase);
            assert_eq!(mob.target_id, Some(first));
        }
        let second = world.login().unwrap();
        world.entities.get_mut(&second).unwrap().body_mut().position = [-20., -3.];
        world.step();
        assert_eq!(mob(&world, 2).target_id, Some(first));
        world.act(second, Input::Attack(AttackKind::Melee));
        world.step();
        assert_eq!(mob(&world, 2).target_id, Some(second));
        world.logout(second);
        world.logout(first);
        world.step();
        assert_eq!(mob(&world, 2).state, MobState::Return);
        advance(&mut world, 20);
        assert_eq!(mob(&world, 2).state, MobState::Guard);
        assert_eq!(world.entities[&2].body().position, [-20., -5.]);
    }

    #[test]
    fn defeat_locks_actions_and_respawns_both_sides() {
        let (mut world, id) = encounter([-20., -3.]);
        for sequence in 1..=3 {
            let kind = if sequence < 3 {
                AttackKind::Melee
            } else {
                AttackKind::Ranged
            };
            world.act(id, Input::Attack(kind));
            if sequence < 3 {
                advance(&mut world, 6);
            }
        }
        assert_eq!(mob(&world, 2).state, MobState::Defeated);
        world.logout(id);
        advance(&mut world, 99);
        assert_eq!(world.entities[&2].body().combat.health.hp, 0);
        world.step();
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
        assert_eq!(mob(&world, 2).state, MobState::Guard);

        let id = world.login().unwrap();
        world.entities.get_mut(&id).unwrap().body_mut().position = [-20., -4.];
        while world.entities[&id].body().combat.health.hp > 0 && world.tick < 300 {
            world.step();
        }
        assert_eq!(world.entities[&id].body().combat.health.hp, 0);
        world.act(id, Input::Attack(AttackKind::Melee));
        world.act(id, Input::Move(1., 0.));
        advance(&mut world, 49);
        assert_eq!(world.entities[&id].body().combat.health.hp, 0);
        world.step();
        assert_eq!(world.entities[&id].body().position, world.spawn);
        assert_eq!(world.entities[&id].body().combat.health.hp, 100);
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
    }

    #[test]
    fn simulation_frequency_is_ten_hz() {
        assert_eq!(TICK_HZ, 10);
        assert_eq!(INPUT_TIMEOUT_TICKS, 5);
    }

    #[test]
    fn players_have_unique_ids_and_are_removed_independently() {
        let mut world = village();
        let first = world.login().unwrap();
        let second = world.login().unwrap();
        assert_ne!(first, second);
        world.logout(first);
        let entities = world.snapshot("village", true, 0).entities;
        assert!(!entities.iter().any(|entity| entity.id == first));
        assert!(entities.iter().any(|entity| entity.id == second));
    }

    #[test]
    fn mob_moves_without_players() {
        let mut world = village();
        let before = world.entities[&1].body().position;
        for _ in 0..20 {
            world.step();
        }
        assert_ne!(before, world.entities[&1].body().position);
        assert_eq!(world.snapshot("village", true, 0).tick, 20);
    }

    #[test]
    fn movement_is_authoritative_and_diagonal_is_normalized() {
        let mut world = village();
        let id = world.login().unwrap();
        let before = world.entities[&id].body().position;
        world.act(id, Input::Move(1.0, 1.0));
        world.step();
        let after = world.entities[&id].body().position;
        assert!(
            ((after[0] - before[0]).hypot(after[1] - before[1]) - PLAYER_SPEED * DT).abs() < 0.0001
        );
    }

    #[test]
    fn collision_and_bounds_block_movement() {
        let world = village();
        let near_wall = [-22.6, 12.0];
        assert_eq!(
            world.map.move_entity(near_wall, [-0.2, 0.0], |_, _| true),
            near_wall
        );
        let near_edge = [29.6, 0.0];
        assert_eq!(
            world.map.move_entity(near_edge, [0.2, 0.0], |_, _| true),
            near_edge
        );
    }

    #[test]
    fn invalid_inputs_are_rejected_and_movement_expires() {
        let mut world = village();
        let id = world.login().unwrap();
        let user = Controller::User(id);
        let invalid = Command::parse(
            r#"/move {"forward":5,"strafe":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        assert!(world.execute(invalid, user, true).is_err());
        let valid = Command::parse(
            r#"/move {"forward":1,"strafe":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world.execute(valid, user, true).unwrap();
        advance(&mut world, INPUT_TIMEOUT_TICKS);
        let stopped = world.entities[&id].body().position;
        assert!(stopped[1] < world.spawn[1]);
        world.step();
        assert_eq!(world.entities[&id].body().position, stopped);
    }

    #[test]
    fn shared_edges_belong_to_the_southern_zone() {
        let map = village().map;
        assert_eq!(map.zone_at([-20.0, 8.0]), "Village");
        assert_eq!(map.zone_at([-20.0, -8.0]), "Meadow");
        assert_eq!(map.zone_at([-20.0, -8.01]), "Dungeon Entrance");
    }

    #[test]
    fn players_cross_both_boundaries_and_return_independently() {
        let definition =
            serde_json::from_str(include_str!("../../resources/instances/village.json")).unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../resources/maps/village/village.json"),
        )
        .unwrap();
        let traveler = world.login().unwrap();
        let stationary = world.login().unwrap();
        let mut visited = Vec::new();
        for sequence in 1..=120 {
            let forward = if sequence <= 60 { 1.0 } else { -1.0 };
            world.act(traveler, Input::Move(forward, 0.0));
            world.step();
            let frame = world.snapshot("village", true, 0);
            let entities = &frame.entities;
            let player = entities.iter().find(|e| e.id == traveler).unwrap();
            if visited.last() != Some(&player.zone) {
                visited.push(player.zone.clone());
            }
            let other = entities.iter().find(|e| e.id == stationary).unwrap();
            assert_eq!(other.zone, "Village");
            assert!(other.safe_zone);
        }
        assert_eq!(
            visited,
            ["Village", "Meadow", "Dungeon Entrance", "Meadow", "Village"]
        );
        assert!(
            world
                .snapshot("village", true, 0)
                .entities
                .iter()
                .find(|e| e.id == traveler)
                .unwrap()
                .safe_zone
        );
    }

    #[test]
    fn safe_zone_is_derived_from_position_and_leave_removes_entity() {
        let mut world = village();
        let id = world.login().unwrap();
        assert!(
            world
                .snapshot("village", true, 0)
                .entities
                .last()
                .unwrap()
                .safe_zone
        );
        for _ in 1..=50 {
            world.act(id, Input::Move(1.0, 0.0));
            world.step();
        }
        assert!(
            !world
                .snapshot("village", true, 0)
                .entities
                .last()
                .unwrap()
                .safe_zone
        );
        world.logout(id);
        assert_eq!(world.snapshot("village", true, 0).entities.len(), 3);
    }
}
