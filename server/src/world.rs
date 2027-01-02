mod combat;
mod control;
mod conversation;
pub mod damage;
mod entity;
mod monsters;
mod orders;
mod parts;
mod party;
mod passage;
mod physics;
mod route;
pub mod rpg;
mod shape;
mod verify;
pub(crate) mod weapons;

use crate::{
    command::{self, validate_name, Command, ControlAction, Item, Patch, Placement, Result},
    protocol::{CombatEvent, DebugState, ProjectileImpact, Snapshot, Stats},
};
use entity::{Entities, Entity, Npc};
use monsters::Monster;
use orders::{Input, Orders};
pub(crate) use passage::{Crossing, CrossingKind, CrossingResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub struct WorldActors {
    next_id: Arc<Mutex<u32>>,
    parties: party::Parties,
}

impl Instance {
    fn allocate(&self) -> Result<u32> {
        let mut id = self.next_id.lock().unwrap();
        *id = id.checked_add(1).ok_or("entity ID limit reached")?;
        Ok(*id)
    }
}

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
    Training,
}

#[derive(Clone, Debug, Deserialize)]
struct Area {
    kind: AreaKind,
    #[serde(flatten)]
    rect: Rect,
}

#[derive(Clone, Debug, Deserialize)]
struct Obstacle {
    #[serde(flatten)]
    rect: Rect,
    height: f32,
}

#[derive(Clone, Debug, Deserialize)]
struct Passage {
    #[serde(flatten)]
    door: Rect,
    destination: String,
    arrival: [f32; 2],
    angle: f32,
    #[serde(default)]
    return_on_death: bool,
    #[serde(default)]
    requires_interaction: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct Map {
    passage: Option<Passage>,
    id: String,
    revision: u32,
    bounds: Rect,
    zones: Vec<Zone>,
    areas: Vec<Area>,
    obstacles: Vec<Obstacle>,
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
            .filter(|wall| {
                (0..2).all(|axis| {
                    from[axis].min(to[axis]) - margin <= wall.rect.max[axis]
                        && from[axis].max(to[axis]) + margin >= wall.rect.min[axis]
                })
            })
            .any(|wall| physics::terrain_contact(wall, from, to, margin).is_some())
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
        self.passage.as_ref().is_none_or(|p| {
            self.walkable(p.arrival)
                && self.safe(p.arrival)
                && !p.door.contains(p.arrival, 0.)
                && valid_angle(p.angle)
                && self.safe(p.door.min)
                && self.safe(p.door.max)
                // The near edge of an interaction area can reach the door face.
                && self.clear_at(p.door.min, if p.requires_interaction { 0. } else { RADIUS })
                && self.walkable(p.door.max)
                && (0..2).all(|i| p.door.min[i] < p.door.max[i])
        }) && north == self.bounds.min[1]
            && self.bounds.min[0] < self.bounds.max[0]
            && self
                .obstacles
                .iter()
                .map(|obstacle| &obstacle.rect)
                .chain(self.areas.iter().map(|area| &area.rect))
                .all(|r| {
                    (0..2).all(|i| {
                        r.min[i] < r.max[i] && r.min[i].is_finite() && r.max[i].is_finite()
                    })
                })
            && self
                .obstacles
                .iter()
                .all(|obstacle| obstacle.height.is_finite() && obstacle.height > 0.)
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
        self.clear_at(p, RADIUS)
    }

    fn clear_at(&self, p: [f32; 2], margin: f32) -> bool {
        self.bounds.contains(p, margin)
            && !self
                .obstacles
                .iter()
                .any(|obstacle| obstacle.rect.contains(p, -margin))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub map: String,
    pub spawn: [f32; 2],
    #[serde(default)]
    pub elements: Vec<Placement>,
    #[serde(default)]
    pub physics_loadout: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Controller {
    Script,
    User(u32),
}

pub struct Instance {
    physics_loadout: bool,
    map: Map,
    spawn: [f32; 2],
    tick: u64,
    next_id: Arc<Mutex<u32>>,
    entities: Entities,
    pending: Orders,
    blocked_crossings: BTreeMap<u32, CrossingKind>,
    door_requests: BTreeSet<u32>,
    conversations: BTreeMap<u32, conversation::Conversation>,
    parties: party::Parties,
    projectiles: Vec<combat::Projectile>,
    projectile_impacts: VecDeque<ProjectileImpact>,
    hits: VecDeque<crate::protocol::CombatHit>,
    combat_events: VecDeque<CombatEvent>,
    next_combat_event_id: u64,
    next_projectile_id: u64,
    contacts: weapons::ContactStats,
    outgoing: Vec<u32>,
}

impl Instance {
    #[cfg(test)]
    pub fn new(definition: Definition, data: &[u8]) -> Result<Self> {
        Self::with_actors(definition, data, WorldActors::default())
    }

    pub fn with_actors(definition: Definition, data: &[u8], actors: WorldActors) -> Result<Self> {
        let map: Map = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        if map.id != definition.map
            || !map.valid()
            || !map.walkable(definition.spawn)
            || map.area(AreaKind::Spawn, definition.spawn).is_none()
        {
            return Err("invalid map or spawn".into());
        }
        let mut instance = Self {
            physics_loadout: definition.physics_loadout,
            map,
            spawn: definition.spawn,
            tick: 0,
            parties: actors.parties,
            next_id: actors.next_id,
            entities: BTreeMap::new(),
            pending: Orders::default(),
            blocked_crossings: BTreeMap::new(),
            door_requests: BTreeSet::new(),
            conversations: BTreeMap::new(),
            projectiles: Vec::new(),
            projectile_impacts: VecDeque::new(),
            hits: VecDeque::new(),
            combat_events: VecDeque::new(),
            next_combat_event_id: 1,
            next_projectile_id: 1,
            contacts: weapons::ContactStats::default(),
            outgoing: Vec::new(),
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

    fn create(&mut self, placement: Placement, spawn: bool) -> Result<u32> {
        self.place(self.allocate()?, placement, spawn)
    }

    fn place(&mut self, id: u32, mut placement: Placement, spawn: bool) -> Result<u32> {
        validate_name(&placement.alias)?;
        if placement.team.is_some() && !self.physics_loadout {
            return Err("teams require the physics arena".into());
        }
        if self.find(&placement.alias).is_some() {
            return Err(format!("duplicate alias {}", placement.alias));
        }
        if !placement.resistances.valid()
            || (matches!(placement.item, Item::Adventurer)
                && placement.level.is_some_and(|level| level.get() > 10))
        {
            return Err("invalid level or resistance".into());
        }
        if matches!(placement.item, Item::Dummy | Item::Bullseye)
            && self
                .map
                .area(AreaKind::Training, placement.position)
                .is_none()
        {
            return Err("practice targets require a training area".into());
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
            (Item::Dummy | Item::Bullseye, None) => Box::new(entity::Practice::new(placement)),
            (Item::Guard | Item::Cockroach | Item::Goblin, None) => {
                Box::new(Monster::new(placement, None))
            }
            (Item::Patrol | Item::Goblin, Some(route))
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
                Box::new(Monster::new(placement, Some(route)))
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
        } else if !entity::free(&self.entities, body.shape, body.position, body.yaw, None) {
            return Err("placement overlaps a living actor".into());
        }
        entity.assign(entity.default_controller(), self.tick);
        self.entities.insert(id, entity);
        Ok(id)
    }

    pub fn login(&mut self) -> Result<u32> {
        let id = self.allocate()?;
        let mut alias = format!("novice-{id}");
        while self.find(&alias).is_some() {
            alias.push('_');
        }
        self.place(
            id,
            Placement {
                item: Item::Adventurer,
                alias,
                position: self.spawn,
                angle: 0.,
                level: None,
                route: None,
                dialogue: None,
                stats: Default::default(),
                resistances: Default::default(),
                peaceful: false,
                team: None,
            },
            true,
        )?;
        let novice = self.entities.get_mut(&id).unwrap();
        if self.physics_loadout {
            let body = novice.body_mut();
            let character = body.character.as_mut().unwrap();
            character
                .inventory
                .extend([rpg::Gear::Sword, rpg::Gear::Mace]);
            character.equipment.equip(rpg::Gear::Sword);
        }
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
        self.door_requests.remove(&id);
        self.end_conversation(id);
        self.pending.clear(id);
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
        self.parties.leave(id);
        self.detach(id);
    }

    fn detach(&mut self, id: u32) -> Box<dyn Entity> {
        self.projectiles.retain(|p| p.source != id);
        self.projectile_impacts.retain(|p| p.target_id != Some(id));
        self.hits.retain(|hit| hit.target_id != id);
        let entity = self.entities.remove(&id).unwrap();
        self.pending.clear(id);
        self.blocked_crossings.remove(&id);
        self.door_requests.remove(&id);
        for entity in self.entities.values_mut() {
            entity.forget(id);
            entity.body_mut().combat.forget(id);
        }
        entity
    }

    fn patch(&mut self, id: u32, p: Patch) -> Result<()> {
        let body = self.entities[&id].body();
        if (p.position.is_some() || p.angle.is_some())
            && !entity::free(
                &self.entities,
                body.shape,
                p.position.unwrap_or(body.position),
                p.angle.unwrap_or(body.yaw),
                Some(id),
            )
        {
            return Err("placement overlaps a living actor".into());
        }
        let entity = self.entities.get_mut(&id).unwrap();
        if entity.apply_patch(&self.map, p)? {
            self.pending.clear_movement(id);
        }
        self.clear_exited_crossings();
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
                let id = match (a.id, a.alias) {
                    (Some(id), None) if self.entities.contains_key(&id) => id,
                    (Some(id), None) => return Err(format!("unknown entity ID {id}")),
                    (None, Some(alias)) => self.id(&alias)?,
                    _ => return Err("specify exactly one of id or alias".into()),
                };
                self.control(id, controller, a.args)?;
                return Ok((
                    json!({"id":id,"alias":self.entities[&id].body().alias}),
                    true,
                ));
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
                if [
                    a.strength,
                    a.agility,
                    a.intelligence,
                    a.vitality,
                    a.dexterity,
                ]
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
                    vitality: a.vitality.unwrap_or(old.vitality),
                    dexterity: a.dexterity.unwrap_or(old.dexterity),
                };
                body.clamp_resources();
                return Ok((json!({"alias":body.alias,"stats":body.stats}), true));
            }
            Command::Grant(a) => {
                let id = self.id(&a.alias)?;
                let character = self
                    .entities
                    .get_mut(&id)
                    .unwrap()
                    .body_mut()
                    .character
                    .as_mut()
                    .ok_or("adventurer required")?;
                if !character.inventory.contains(&a.item) {
                    character.inventory.push(a.item);
                }
                return Ok((json!({"alias":a.alias,"item":a.item}), true));
            }
            Command::Equip(a) => (a.alias, Input::Equip(a.item, a.equip)),
            Command::Spend(a) => (a.alias, Input::Spend(a.attribute)),
            Command::Class(a) => (a.alias, Input::Class(a.class)),
            Command::Party(a) => (a.alias, Input::Party(a.action, a.inviter)),
            Command::Set(a) => {
                self.patch(self.id(&a.alias)?, a.patch)?;
                return Ok((json!({"alias":a.alias}), true));
            }
            Command::Verify(a) => return self.verify(a, paused).map(|value| (value, false)),
            Command::Move(a) if a.forward.abs() <= 1. && a.strafe.abs() <= 1. => {
                (a.alias, Input::Move(a.forward, a.strafe))
            }
            Command::Aim(a) if valid_angle(a.angle) => (a.alias, Input::Aim(a.angle)),
            Command::Melee(a) => {
                let action = a.intent()?;
                (a.alias, Input::Melee(action))
            }
            Command::Bow(a) => {
                let action = a.intent()?;
                (a.alias, Input::Bow(action))
            }
            Command::Guard(a) => (a.alias, Input::Guard(a.active)),
            Command::Evade(a) => (a.alias, Input::Evade(a.direction)),
            Command::Lunge(a) => (a.alias, Input::Lunge),
            Command::Talk(a) => (a.alias, Input::Talk),
            Command::Enter(a) => (a.alias, Input::Enter),
            Command::Choose(a) => (a.alias, Input::Choose(a.choice)),
            Command::Attack(a) => (
                a.alias,
                Input::Attack(orders::Attack::from_command(a.kind, a.data)?),
            ),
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
        match &input {
            Input::Enter if body.owner != Some(id) || controller != Controller::User(id) => {
                return Err("only a player controlling their own character can enter".into());
            }
            Input::Melee(
                command::Melee::Prepare {
                    yaw,
                    height,
                    direction,
                }
                | command::Melee::Release {
                    yaw,
                    height,
                    direction,
                },
            ) => {
                let aim = weapons::Aim {
                    yaw: *yaw,
                    height: *height,
                };
                if !valid_angle(*yaw)
                    || !body.melee_equipment().is_some_and(|equipment| {
                        let gear = equipment.melee();
                        !equipment.hands_occupied()
                            && direction.valid_for(gear)
                            && aim.reachable(gear, body.parts.kind())
                    })
                {
                    return Err("invalid melee aim".into());
                }
            }
            Input::Bow(
                command::Bow::Start { yaw, pitch }
                | command::Bow::Aim { yaw, pitch }
                | command::Bow::Release { yaw, pitch },
            ) if !valid_angle(*yaw) || !(-1.5..=1.5).contains(pitch) => {
                return Err("invalid bow aim".into());
            }
            _ => {}
        }
        self.pending.push(id, input);
        Ok((json!({"queued":id}), false))
    }

    pub fn step(&mut self) {
        self.update_stances();
        for entity in self.entities.values_mut() {
            let body = entity.body_mut();
            body.motion_start = Some(body.skeleton_input());
            body.travel_speed = 0.;
        }
        for (id, input) in self.pending.take() {
            match input {
                Input::Party(action, inviter) => self.party_action(id, action, inviter),
                Input::Talk => self.talk(id),
                Input::Enter => self.enter(id),
                Input::Choose(choice) => self.choose(id, choice),
                _ if self.in_dialogue(id) => continue,
                _ => self.act(id, input),
            }
        }
        self.start_queued_melee();
        self.tick += 1;
        // Watch receivers can skip a frame. Keep the current and previous two ticks.
        let oldest = self.tick.saturating_sub(2);
        self.combat_events.retain(|event| event.tick >= oldest);
        for id in self.entities.keys().copied().collect::<Vec<_>>() {
            let mut entity = self.entities.remove(&id).unwrap();
            let body = entity.body();
            let returning = body.owner.is_some()
                && body.combat.health.hp == 0
                && self.map.passage.as_ref().is_some_and(|p| p.return_on_death);
            if !returning {
                entity.advance(&self.map, &mut self.entities, self.tick);
            }
            if entity.body().controller == Some(Controller::Script) && !self.busy(id) {
                entity.follow_route(&self.map, &self.entities, self.tick);
            }
            self.entities.insert(id, entity);
        }
        self.update_stances();
        self.advance_weapons();
        self.advance_projectiles();
        self.advance_autonomous();
        self.advance_lunges();
        self.clear_exited_crossings();
        self.check_conversations();
    }

    // Capture the weapon posture at both ends of the movement interval.
    // A snapshot can also be requested while paused, so it checks live positions.
    fn update_stances(&mut self) {
        let stances: Vec<_> = self
            .entities
            .iter()
            .filter(|(_, entity)| entity.body().melee_equipment().is_some())
            .map(|(&id, _)| (id, self.in_combat(id), self.low_guard(id)))
            .collect();
        for (id, in_combat, low_guard) in stances {
            let body = self.entities.get_mut(&id).unwrap().body_mut();
            body.in_combat = in_combat;
            body.low_guard = low_guard;
        }
    }

    pub fn snapshot(&self, alias: &str, paused: bool, revision: u64) -> Snapshot {
        Snapshot {
            tick: self.tick,
            revision,
            paused,
            instance_id: alias.into(),
            map_id: self.map.id.clone(),
            map_revision: self.map.revision,
            projectiles: self
                .projectiles
                .iter()
                .map(|projectile| projectile.snapshot())
                .collect(),
            projectile_impacts: self.projectile_impacts.iter().cloned().collect(),
            hits: self.hits.iter().cloned().collect(),
            combat_events: self.combat_events.iter().cloned().collect(),
            entities: self
                .entities
                .iter()
                .map(|(&id, entity)| {
                    let mut state = entity.snapshot(id, &self.map, self.tick);
                    state.in_combat = self.in_combat(id);
                    state.motion.left_hand = entity.body().left_hand(state.in_combat);
                    if let Some(character) = &mut state.character {
                        character.party = self.parties.members(id);
                    }
                    if let Some(status) = &mut state.adventurer {
                        status.dialogue = self.conversations.get(&id).map(|c| c.dialogue());
                        status.invitation = self.invitation(id);
                        status.can_enter = self.can_enter(id);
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
            physics: self.physics_debug(),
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
mod enemy_tests;
#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::MobState;
    use orders::Attack;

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

    fn equip(world: &mut Instance, id: u32, item: rpg::Gear) {
        world
            .entities
            .get_mut(&id)
            .unwrap()
            .body_mut()
            .character
            .as_mut()
            .unwrap()
            .equipment
            .equip(item);
    }

    fn thrust(yaw: f32, height: f32) -> Input {
        Input::Melee(command::Melee::Release {
            direction: weapons::Direction::Thrust,
            yaw,
            height,
        })
    }

    fn draw(world: &mut Instance, id: u32) {
        let command = Command::parse(
            r#"/bow {"action":"start","yaw":0,"pitch":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world.execute(command, Controller::User(id), true).unwrap();
    }

    fn full_draw(world: &mut Instance, id: u32) {
        draw(world, id);
        advance(world, 5);
        world.act(id, Input::Bow(command::Bow::Aim { yaw: 0., pitch: 0. }));
        advance(world, 5);
    }

    #[test]
    fn novice_starts_with_a_dagger_and_swaps_to_a_bow_in_twenty_ticks() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        let character = world.entities[&id].body().character.as_ref().unwrap();
        assert_eq!(character.equipment.right, Some(rpg::Gear::Dagger));
        assert_eq!(character.equipment.left, None);
        assert!(character.change.is_none());
        assert!(character.inventory.contains(&rpg::Gear::Book));
        assert!(character.inventory.contains(&rpg::Gear::Bow));

        world.act(id, Input::Equip(rpg::Gear::Bow, true));
        advance(&mut world, 5);
        let body = world.entities[&id].body();
        assert_eq!(body.motion().gear, -0.5);
        let character = body.character.as_ref().unwrap();
        assert_eq!(character.equipment.right, Some(rpg::Gear::Dagger));
        assert_eq!(character.change.as_ref().unwrap().total, 20);
        advance(&mut world, 5);
        let body = world.entities[&id].body();
        assert_eq!(body.motion().gear, -1.);
        let equipment = body.character.as_ref().unwrap().equipment;
        assert_eq!((equipment.left, equipment.right), (None, None));

        world.act(id, Input::Bow(command::Bow::Start { yaw: 0., pitch: 0. }));
        advance(&mut world, 5);
        assert!(world.entities[&id].body().draw.is_none());
        assert_eq!(world.entities[&id].body().motion().gear, 0.5);
        advance(&mut world, 4);
        let character = world.entities[&id].body().character.as_ref().unwrap();
        assert_eq!(character.change.as_ref().unwrap().remaining, 1);
        assert_eq!(character.equipment.right, None);
        world.step();
        let body = world.entities[&id].body();
        assert_eq!(body.motion().gear, 0.);
        let character = body.character.as_ref().unwrap();
        assert!(character.change.is_none());
        assert_eq!(character.equipment.left, Some(rpg::Gear::Bow));
        assert_eq!(character.equipment.right, Some(rpg::Gear::Bow));
        draw(&mut world, id);
        world.step();
        assert!(world.entities[&id].body().draw.is_some());
    }

    #[test]
    fn equipping_and_unequipping_each_take_ten_ticks() {
        let mut character = rpg::Character::new(1);
        assert!(character.switch(rpg::Gear::Dagger, false));
        for _ in 0..9 {
            character.advance();
        }
        assert_eq!(character.equipment.right, Some(rpg::Gear::Dagger));
        assert_eq!(character.change.as_ref().unwrap().remaining, 1);
        character.advance();
        assert!(character.change.is_none());
        assert_eq!(character.equipment.right, None);

        assert!(character.switch(rpg::Gear::Book, true));
        for _ in 0..9 {
            character.advance();
        }
        assert_eq!(character.equipment.right, None);
        assert_eq!(character.change.as_ref().unwrap().remaining, 1);
        character.advance();
        assert!(character.change.is_none());
        assert_eq!(character.equipment.left, Some(rpg::Gear::Book));
        assert_eq!(character.equipment.right, Some(rpg::Gear::Book));
    }

    #[test]
    fn obstacle_intersection_reports_first_contact_along_segment() {
        let wall = Obstacle {
            rect: Rect {
                min: [2., -1.],
                max: [3., 1.],
            },
            height: 2.,
        };
        let contact = |from, to| {
            physics::terrain_contact(&wall, from, to, 0.).map(|t| t.exact_value().sample())
        };
        assert_eq!(contact([0., 0.], [4., 0.]), Some(0.5));
        assert_eq!(contact([4., 0.], [0., 0.]), Some(0.25));
        assert_eq!(contact([0., 2.], [4., 2.]), None);
        assert_eq!(contact([2.5, 0.], [4., 0.]), Some(0.));
    }

    #[test]
    fn bow_draw_updates_expire_and_cancel_without_authorizing_a_shot() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        let character = world
            .entities
            .get_mut(&id)
            .unwrap()
            .body_mut()
            .character
            .as_mut()
            .unwrap();
        character.equipment.equip(rpg::Gear::Bow);
        let send = |world: &mut Instance, line: &str| {
            let command = Command::parse(line, crate::command::Privilege::Guest).unwrap();
            world.execute(command, Controller::User(id), true)
        };
        let fire = r#"/bow {"action":"release","yaw":0,"pitch":0}"#;
        for invalid in [
            r#"/bow {"action":"release","yaw":0,"pitch":0,"strength":1}"#,
            r#"/bow {"action":"start","yaw":0,"pitch":-1.6}"#,
            r#"/bow {"action":"aim","yaw":7,"pitch":0}"#,
        ] {
            let result = Command::parse(invalid, crate::command::Privilege::Guest)
                .and_then(|command| world.execute(command, Controller::User(id), true));
            assert!(result.is_err());
        }
        send(&mut world, fire).unwrap();
        world.step();
        assert!(world.projectiles.is_empty());
        draw(&mut world, id);
        send(&mut world, fire).unwrap();
        world.step();
        assert!(world.projectiles.is_empty());
        draw(&mut world, id);
        advance(&mut world, 4);
        send(&mut world, r#"/bow {"action":"aim","yaw":0,"pitch":0.2}"#).unwrap();
        world.step();
        let draw_state = world.snapshot("test", true, 1).entities[0]
            .motion
            .draw
            .unwrap();
        assert_eq!(draw_state.strength, 0.5);
        assert!((draw_state.pitch - 0.2).abs() < 0.01);
        advance(&mut world, 5);
        assert!(world.snapshot("test", true, 2).entities[0]
            .motion
            .draw
            .is_none());
        draw(&mut world, id);
        world.step();
        send(&mut world, r#"/bow {"action":"cancel"}"#).unwrap();
        send(&mut world, fire).unwrap();
        world.step();
        assert!(world.projectiles.is_empty());
        draw(&mut world, id);
        world.step();
        world.assign(id, Some(Controller::Script));
        assert!(world.snapshot("test", true, 3).entities[0]
            .motion
            .draw
            .is_none());
    }

    #[test]
    fn motion_tracks_travel_without_counting_teleports() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        world.act(id, Input::Move(1., 0.));
        world.step();
        let motion = &world.snapshot("test", true, 1).entities[0].motion;
        assert!((motion.distance - 0.45).abs() < 0.00001);
        assert!((motion.speed - 4.5).abs() < 0.00001);
        let patch = serde_json::from_value(json!({"position": [-20., 1.]})).unwrap();
        world.patch(id, patch).unwrap();
        world.step();
        let stationary = &world.snapshot("test", true, 2).entities[0].motion;
        assert_eq!(stationary.distance, motion.distance);
        assert_eq!(stationary.speed, 0.);
    }

    #[test]
    fn arrow_travels_through_guard_before_hitting_an_adventurer() {
        let (mut world, attacker) = encounter([-20., 4.]);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        let defender = world.entities.get_mut(&target).unwrap().body_mut();
        defender.position = [-20., 0.];
        defender.yaw = std::f32::consts::PI;
        let equip = Command::parse(
            r#"/equip {"item":"bow","equip":true}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(equip, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 20);
        full_draw(&mut world, attacker);
        let fire = Command::parse(
            r#"/bow {"action":"release","yaw":0,"pitch":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(fire, Controller::User(attacker), true)
            .unwrap();
        world.act(target, Input::Guard(true));
        world.step();
        assert_eq!(world.entities[&target].body().combat.health.hp, 100);
        assert_eq!(world.snapshot("test", true, 1).projectiles.len(), 1);
        world.step();
        assert!(world.entities[&target].body().combat.health.hp < 100);
        assert_eq!(world.entities[&target].body().combat.stamina, 100);
        let frame = world.snapshot("test", true, 2);
        assert!(frame.projectiles.is_empty());
        let impact = &frame.projectile_impacts[0];
        assert!(impact.contact && !impact.critical);
        assert_eq!(impact.target_id, Some(target));
        assert!(impact.attached.is_some());
        assert_eq!(world.entities[&target].body().position, [-20., 0.]);
        advance(&mut world, 300);
        assert_eq!(world.snapshot("test", true, 3).projectile_impacts.len(), 1);
        advance(&mut world, 9);
        assert_eq!(world.snapshot("test", true, 4).projectile_impacts.len(), 1);
        world.step();
        assert!(world
            .snapshot("test", true, 5)
            .projectile_impacts
            .is_empty());
    }

    #[test]
    fn duplicate_release_fires_one_arrow_without_rear_critical() {
        let (mut world, attacker) = encounter([-20., 4.]);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., 0.];
        let body = world.entities.get_mut(&attacker).unwrap().body_mut();
        let character = body.character.as_mut().unwrap();
        character.class = rpg::Class::Archer;
        character.equipment.equip(rpg::Gear::Bow);
        full_draw(&mut world, attacker);
        let command = Command::parse(
            r#"/bow {"action":"release","yaw":0,"pitch":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        world.step();
        world.act(
            attacker,
            Input::Bow(command::Bow::Release { yaw: 0., pitch: 0. }),
        );
        world.step();
        assert_eq!(world.entities[&target].body().combat.health.hp, 85);
        let snapshot = world.snapshot("test", true, 1);
        assert_eq!(snapshot.projectile_impacts.len(), 1);
        assert_eq!(snapshot.projectile_impacts[0].amount, 15);
        assert!(!snapshot.projectile_impacts[0].critical);
        assert_eq!(world.entities[&target].body().position, [-20., 0.]);
    }

    #[test]
    fn absorbed_thrust_keeps_its_damage_type_without_inflicting_damage() {
        let (mut world, attacker) = encounter([-20., 1.]);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        let victim = world.entities.get_mut(&target).unwrap().body_mut();
        victim.position = [-20., 0.];
        victim.stats.vitality = 100;
        let hp = victim.combat.health.hp;

        world.act(attacker, thrust(0., 0.885));
        advance(&mut world, 7);
        let health = &world.entities[&target].body().combat.health;
        assert_eq!(health.hp, hp);
        assert_eq!(health.last_hit, None);
        let action = world.entities[&attacker]
            .body()
            .combat
            .last_action
            .as_ref()
            .unwrap();
        assert_eq!(action.result, "hit");
        assert_eq!(action.target_id, Some(target));
        assert_eq!(action.amount, 0);
        assert!(matches!(
            action.damage_type,
            Some(damage::DamageType::Piercing)
        ));
        assert!(!action.critical);
    }

    fn bolt_encounter() -> (Instance, u32, u32) {
        let (mut world, attacker) = encounter([-20., 7.8]);
        equip(&mut world, attacker, rpg::Gear::Book);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., 3.8];
        let bolt = Command::parse(
            r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":1,"draw_ms":100}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(bolt, Controller::User(attacker), true)
            .unwrap();
        world.step();
        assert_eq!(world.projectiles.len(), 1);
        (world, attacker, target)
    }

    #[test]
    fn entering_a_safe_zone_after_launch_does_not_protect_the_target() {
        let (mut world, attacker, target) = bolt_encounter();
        assert!(!world.map.safe(world.entities[&attacker].body().position));
        world.act(attacker, Input::Move(-1., 0.));
        world.step();
        assert!(world.map.safe(world.entities[&attacker].body().position));
        assert_eq!(world.projectiles.len(), 1);
        advance(&mut world, 3);
        assert!(world.entities[&target].body().combat.health.hp < 100);
        let impact = &world.projectile_impacts[0];
        assert_eq!(impact.target_id, Some(target));
        assert_eq!(impact.result, "hit");
        assert!(impact.amount > 0);
    }

    #[test]
    fn late_impact_preserves_a_newer_equipment_action() {
        let (mut world, attacker, target) = bolt_encounter();
        let equip = Command::parse(
            r#"/equip {"item":"bow","equip":true}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(equip, Controller::User(attacker), true)
            .unwrap();
        world.step();
        assert_eq!(world.projectiles.len(), 1);
        advance(&mut world, 3);
        let impact = &world.projectile_impacts[0];
        assert_eq!(impact.target_id, Some(target));
        assert_eq!(impact.result, "hit");
        assert_eq!(
            world.entities[&target].body().combat.health.hp,
            100 - impact.amount
        );
        let action = world.entities[&attacker]
            .body()
            .combat
            .last_action
            .as_ref()
            .unwrap();
        assert_eq!(action.action, "equipment");
        assert_eq!(action.result, "changing");
        assert_eq!(action.target_id, None);
        assert_eq!(action.amount, 0);
        assert!(action.damage_type.is_none());
        assert!(!action.critical);
    }

    #[test]
    fn projectile_stops_on_protected_adventurer() {
        let (mut world, attacker) = encounter([-20., 7.]);
        equip(&mut world, attacker, rpg::Gear::Book);
        world.entities.retain(|&id, _| id == attacker);
        world.entities.get_mut(&attacker).unwrap().body_mut().yaw = std::f32::consts::PI;
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., 8.5];
        let command = Command::parse(
            r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":1,"draw_ms":100}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 2);
        let snapshot = world.snapshot("test", true, 1);
        assert_eq!(world.entities[&target].body().combat.health.hp, 100);
        assert_eq!(snapshot.projectile_impacts[0].target_id, Some(target));
        assert_eq!(snapshot.projectile_impacts[0].result, "protected");
        assert!(snapshot.projectile_impacts[0].contact);
        advance(&mut world, 49);
        assert_eq!(world.snapshot("test", true, 2).projectile_impacts.len(), 1);
        world.step();
        assert!(world
            .snapshot("test", true, 3)
            .projectile_impacts
            .is_empty());
    }

    #[test]
    fn arrows_fall_while_magic_projectiles_travel_straight() {
        let height_after_three_ticks = |bow: bool| {
            let (mut world, attacker) = encounter([-20., 4.]);
            world.entities.retain(|&id, _| id == attacker);
            equip(
                &mut world,
                attacker,
                if bow { rpg::Gear::Bow } else { rpg::Gear::Book },
            );
            let line = if bow {
                full_draw(&mut world, attacker);
                r#"/bow {"action":"release","yaw":0,"pitch":0}"#
            } else {
                r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":1,"draw_ms":100}}"#
            };
            let command = Command::parse(line, crate::command::Privilege::Guest).unwrap();
            world
                .execute(command, Controller::User(attacker), true)
                .unwrap();
            advance(&mut world, 3);
            world.snapshot("test", true, 1).projectiles[0].position[1]
        };
        assert!(height_after_three_ticks(true) < 1.65);
        assert!((height_after_three_ticks(false) - 1.65).abs() < 0.0001);
    }

    #[test]
    fn greater_mend_heals_an_aimed_party_member() {
        let (mut world, healer) = encounter([-20., 4.]);
        equip(&mut world, healer, rpg::Gear::Book);
        world.entities.retain(|&id, _| id == healer);
        let recipient = world.login().unwrap();
        let target = world.entities.get_mut(&recipient).unwrap().body_mut();
        target.position = [-20., 2.];
        target.combat.health.hp = 50;
        assert!(world.parties.join(healer, recipient));
        let source = world.entities.get_mut(&healer).unwrap().body_mut();
        let character = source.character.as_mut().unwrap();
        character.class = rpg::Class::Cleric;
        let command = Command::parse(
            r#"/attack {"kind":"greater_mend","data":{"draw_started_at_ms":10,"draw_ms":200}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(healer), true)
            .unwrap();
        world.step();
        assert_eq!(world.entities[&recipient].body().combat.health.hp, 100);
        assert_eq!(
            world.entities[&healer]
                .body()
                .combat
                .status(world.tick)
                .mana,
            65
        );
    }

    #[test]
    fn bow_reports_damage_on_bullseye_without_reducing_health() {
        let definition =
            serde_json::from_str(include_str!("../../resources/instances/village.json")).unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../resources/maps/village/village.json"),
        )
        .unwrap();
        let target = world.id("bullseye").unwrap();
        let attacker = world.login().unwrap();
        let body = world.entities.get_mut(&attacker).unwrap().body_mut();
        body.position = [6., 16.];
        let character = body.character.as_mut().unwrap();
        character.class = rpg::Class::Archer;
        character.equipment.equip(rpg::Gear::Bow);
        full_draw(&mut world, attacker);
        let command = Command::parse(
            r#"/bow {"action":"release","yaw":0,"pitch":0}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 3);
        let snapshot = world.snapshot("test", true, 1);
        let impact = snapshot
            .projectile_impacts
            .iter()
            .find(|impact| impact.target_id == Some(target))
            .unwrap();
        assert_eq!(impact.amount, 15);
        assert_eq!(world.entities[&target].body().combat.health.hp, 1);
        assert_eq!(
            world.entities[&attacker]
                .body()
                .combat
                .status(world.tick)
                .stamina,
            83
        );
    }

    #[test]
    fn sword_stops_at_first_contact_and_nearby_opponents_do_not_slow_movement() {
        let (mut world, attacker) = encounter([-20., -2.]);
        world.entities.retain(|&id, _| id == attacker);
        let left = world.login().unwrap();
        let right = world.login().unwrap();
        let victim = world.login().unwrap();
        for (id, x) in [(left, -20.6), (right, -19.4)] {
            world.entities.get_mut(&id).unwrap().body_mut().position = [x, -3.];
        }
        world.entities.get_mut(&victim).unwrap().body_mut().position = [-20., -3.8];
        let source = world.entities.get_mut(&attacker).unwrap().body_mut();
        source
            .character
            .as_mut()
            .unwrap()
            .equipment
            .equip(rpg::Gear::Sword);
        world.act(
            attacker,
            Input::Melee(command::Melee::Release {
                direction: weapons::Direction::UpperRight,
                yaw: 0.,
                height: 1.2,
            }),
        );
        assert_eq!(world.entities[&left].body().combat.health.hp, 100);
        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 1);
        assert_eq!(frame.hits.len(), 1);
        assert_eq!(frame.hits[0].target_id, right);
        assert_eq!(world.entities[&left].body().combat.health.hp, 100);
        assert!(frame
            .hits
            .iter()
            .all(|hit| !hit.critical && hit.amount == 30));
        assert_eq!(world.entities[&victim].body().combat.health.hp, 100);
        let target = frame.entities.iter().find(|e| e.id == right).unwrap();
        assert_eq!(target.hp, 70);
        assert!(target.in_combat);
        let source = frame.entities.iter().find(|e| e.id == attacker).unwrap();
        assert_eq!(
            source
                .adventurer
                .as_ref()
                .unwrap()
                .last_action
                .as_ref()
                .unwrap()
                .result,
            "hit"
        );

        // Both opponents face the attacker. Retreat is still at walking speed.
        world
            .entities
            .get_mut(&attacker)
            .unwrap()
            .body_mut()
            .combat
            .hostile_until
            .insert(left, world.tick + 100);
        for id in [left, right] {
            world.act(id, Input::Aim(std::f32::consts::PI));
        }
        world.act(attacker, Input::Move(-1., 0.));
        world.step();
        let frame = world.snapshot("test", true, 2);
        let source = frame.entities.iter().find(|e| e.id == attacker).unwrap();
        assert!(source.in_combat);
        assert!((source.position[2] + 1.55).abs() < 0.00001);
    }

    #[test]
    fn dagger_misses_beyond_reach_and_keeps_locked_aim() {
        let (mut world, attacker) = encounter([-20., -2.]);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        let other = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., -3.4];
        world.act(attacker, thrust(0., 0.885));
        advance(&mut world, 13);
        assert!(world.snapshot("test", true, 1).hits.is_empty());
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20.15, -3.4];
        world.entities.get_mut(&other).unwrap().body_mut().position = [-19.65, -2.8];
        world.act(attacker, thrust(0., 0.885));
        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 2);
        assert_eq!(frame.hits.len(), 1);
        assert_eq!(frame.hits[0].target_id, other);
        assert_eq!(frame.hits[0].amount, 24);
        assert!(!frame.hits[0].critical);
        let source = frame.entities.iter().find(|e| e.id == attacker).unwrap();
        assert_eq!(source.yaw, 0.);
    }

    #[test]
    fn melee_does_not_push_a_target_at_the_map_edge() {
        let (mut world, attacker) = encounter([-29., -5.]);
        world.entities.retain(|&id, _| id == attacker);
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-29.7, -5.];
        let source = world.entities.get_mut(&attacker).unwrap().body_mut();
        source.stats.strength = 6;
        source.yaw = std::f32::consts::FRAC_PI_2;

        world.act(attacker, thrust(std::f32::consts::FRAC_PI_2, 0.885));
        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 1);
        assert!(frame.hits.iter().any(|hit| hit.target_id == target));
        let victim = world.entities[&target].body();
        assert!(world
            .map
            .bounds
            .contains(victim.position, victim.shape.radius));
    }

    #[test]
    fn melee_does_not_push_monsters_into_safe_zones() {
        let (mut world, attacker) = encounter([-20., 7.2]);
        world.entities.retain(|&id, _| id == attacker);
        let guard = world
            .create(
                serde_json::from_value(json!({
                    "item": "guard", "alias": "guard", "position": [-20., 7.9], "peaceful": true
                }))
                .unwrap(),
                false,
            )
            .unwrap();
        let source = world.entities.get_mut(&attacker).unwrap().body_mut();
        source.stats.strength = 6;
        source.yaw = std::f32::consts::PI;

        world.act(attacker, thrust(std::f32::consts::PI, 0.16));
        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 1);
        assert!(frame.hits.iter().any(|hit| hit.target_id == guard));
        let position = world.entities[&guard].body().position;
        assert!(!world.map.safe(position), "guard pushed to {position:?}");
    }

    #[test]
    fn earlier_lethal_contact_cancels_the_other_swing() {
        let (mut world, first) = encounter([-20., -1.]);
        world.entities.retain(|&id, _| id == first);
        let second = world.login().unwrap();
        world.entities.get_mut(&second).unwrap().body_mut().position = [-20., -2.];
        for (id, yaw) in [(first, 0.), (second, std::f32::consts::PI)] {
            world
                .entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .health
                .hp = 1;
            let height = if id == first { 0.885 } else { 1.24 };
            world.act(id, thrust(yaw, height));
        }

        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 1);
        // The two strokes start together, but the arm poses give them
        // different contact times. The defeated actor cannot hit later.
        assert_eq!(frame.hits.len(), 1);
        assert_eq!(
            frame.entities.iter().filter(|actor| actor.hp == 0).count(),
            1
        );
        assert_eq!(frame.hits[0].amount, 1);
    }

    #[test]
    fn equipped_dagger_reaches_a_cockroach_in_front() {
        let (mut world, attacker) = encounter([-20., -1.]);
        world.entities.retain(|&id, _| id == attacker);
        let roach = world
            .create(
                serde_json::from_value(json!({
                    "item": "cockroach", "alias": "roach", "position": [-20., -2.]
                }))
                .unwrap(),
                false,
            )
            .unwrap();
        world
            .entities
            .get_mut(&roach)
            .unwrap()
            .body_mut()
            .immobilized = true;

        world.act(attacker, thrust(0., 0.16));
        advance(&mut world, 7);
        let frame = world.snapshot("test", true, 1);
        assert!(frame
            .hits
            .iter()
            .any(|hit| hit.target_id == roach && hit.amount > 0));
    }

    #[test]
    fn melee_can_damage_another_adventurer_without_awarding_xp() {
        let (mut world, attacker) = encounter([-20., 1.]);
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., 0.];
        world
            .entities
            .get_mut(&target)
            .unwrap()
            .body_mut()
            .combat
            .health
            .hp = 1;
        let command = Command::parse(
            r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":0.885}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 7);
        let snapshot = world.snapshot("test", true, 1);
        let victim = snapshot
            .entities
            .iter()
            .find(|entity| entity.id == target)
            .unwrap();
        assert_eq!(victim.hp, 0);
        let source = snapshot
            .entities
            .iter()
            .find(|entity| entity.id == attacker)
            .unwrap();
        assert_eq!(source.character.as_ref().unwrap().character.xp, 0);
    }

    #[test]
    fn safe_zone_protects_an_adventurer_from_melee() {
        let (mut world, attacker) = encounter([-20., 7.5]);
        world.entities.get_mut(&attacker).unwrap().body_mut().yaw = std::f32::consts::PI;
        let target = world.login().unwrap();
        world.entities.get_mut(&target).unwrap().body_mut().position = [-20., 8.5];
        let command = Command::parse(
            r#"/melee {"action":"release","direction":"thrust","yaw":3.14159265,"height":0.885}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 7);
        let snapshot = world.snapshot("test", true, 1);
        let victim = snapshot
            .entities
            .iter()
            .find(|entity| entity.id == target)
            .unwrap();
        assert_eq!(victim.hp, victim.max_hp);
        let source = snapshot
            .entities
            .iter()
            .find(|entity| entity.id == attacker)
            .unwrap();
        assert_eq!(
            source
                .adventurer
                .as_ref()
                .unwrap()
                .last_action
                .as_ref()
                .unwrap()
                .result,
            "protected"
        );
    }

    #[test]
    fn malformed_attack_preserves_a_pending_attack() {
        let (mut world, id) = encounter([-20., 4.]);
        let user = Controller::User(id);
        let melee = Command::parse(
            r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":0.885}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world.execute(melee, user, true).unwrap();
        let invalid = Command::parse(
            r#"/bow {"action":"release","yaw":0,"pitch":1.6}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        assert!(world.execute(invalid, user, true).is_err());
        world.step();
        let combat = &world.entities[&id].body().combat;
        assert_eq!(combat.last_action.as_ref().unwrap().action, "melee");
        assert_eq!(combat.stamina, 92);
    }

    #[test]
    fn later_facing_preserves_both_locked_attacks() {
        let (mut world, first) = encounter([-20., 4.]);
        let second = world.login().unwrap();
        world.entities.get_mut(&second).unwrap().body_mut().position = [-16., 4.];
        for id in [first, second] {
            let melee = Command::parse(
                r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":0.885}"#,
                crate::command::Privilege::Guest,
            )
            .unwrap();
            world.execute(melee, Controller::User(id), true).unwrap();
        }
        let turn = Command::parse(r#"/aim {"angle":1}"#, crate::command::Privilege::Guest).unwrap();
        world.execute(turn, Controller::User(first), true).unwrap();
        world.step();
        assert_eq!(world.entities[&first].body().yaw, 1.);
        for id in [first, second] {
            let combat = &world.entities[&id].body().combat;
            assert_eq!(combat.animation.as_ref().unwrap().yaw, 0.);
            assert_eq!(combat.stamina, 92);
        }
    }

    #[test]
    fn invalid_bow_action_cannot_fire_without_equipped_bow() {
        let (mut world, id) = encounter([-20., 4.]);
        for line in [
            r#"/bow {"action":"start","yaw":0,"pitch":0}"#,
            r#"/bow {"action":"release","yaw":0,"pitch":0}"#,
        ] {
            let attack = Command::parse(line, crate::command::Privilege::Guest).unwrap();
            world.execute(attack, Controller::User(id), true).unwrap();
        }
        world.step();
        assert!(world.projectiles.is_empty());
        assert_eq!(world.entities[&id].body().combat.stamina, 100);
    }

    #[test]
    fn spell_command_validates_draw_and_records_timing() {
        let (mut world, id) = encounter([-20., 4.]);
        equip(&mut world, id, rpg::Gear::Book);
        let invalid = Command::parse(
            r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":42,"draw_ms":3001}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        assert!(world.execute(invalid, Controller::User(id), true).is_err());
        let cast = Command::parse(
            r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":42,"draw_ms":400}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world.execute(cast, Controller::User(id), true).unwrap();
        world.step();
        let state = world.snapshot("test", true, 1);
        let source = state
            .entities
            .iter()
            .find(|entity| entity.id == id)
            .unwrap();
        let status = source.adventurer.as_ref().unwrap();
        let draw = status.spell_draw.as_ref().unwrap();
        assert_eq!(
            (draw.started_at_ms, draw.duration_ms, draw.cast_tick),
            (42, 400, 0)
        );
        assert_eq!(status.mana, 75);
        assert_eq!(state.projectiles.len(), 1);
    }

    #[test]
    fn level_bolt_passes_over_a_slime() {
        let (mut world, attacker) = encounter([-20., 5.]);
        equip(&mut world, attacker, rpg::Gear::Book);
        let command = Command::parse(
            r#"/attack {"kind":"bolt","data":{"pitch":0,"draw_started_at_ms":1,"draw_ms":200}}"#,
            crate::command::Privilege::Guest,
        )
        .unwrap();
        world
            .execute(command, Controller::User(attacker), true)
            .unwrap();
        advance(&mut world, 15);
        let snapshot = world.snapshot("test", true, 1);
        assert_eq!(snapshot.projectile_impacts[0].result, "miss");
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
    }

    #[test]
    fn allies_assist_and_damage_threat_outweighs_proximity() {
        let (mut world, second) = encounter([-20., 16.]);
        let first = world.login().unwrap();
        equip(&mut world, first, rpg::Gear::Book);
        world.entities.get_mut(&first).unwrap().body_mut().position = [-20., 5.];
        world
            .entities
            .get_mut(&2)
            .unwrap()
            .body_mut()
            .combat
            .health
            .hp = 100;
        world.act(
            first,
            Input::Attack(Attack::Bolt {
                pitch: -0.14,
                started_at_ms: 1,
                duration_ms: 100,
            }),
        );
        advance(&mut world, 16);
        for index in [2, 3] {
            let mob = mob(&world, index);
            assert!(matches!(mob.state, MobState::Chase | MobState::Flee));
            assert_eq!(mob.target_id, Some(first));
        }
        world
            .entities
            .get_mut(&2)
            .unwrap()
            .body_mut()
            .combat
            .health
            .hp = 100;
        let guard_position = world.entities[&2].body().position;
        let second_body = world.entities.get_mut(&second).unwrap().body_mut();
        second_body.position = [guard_position[0], guard_position[1] + 0.7];
        second_body.stats.strength = 30;
        // Isolate threat selection from the detour around the second player.
        world.entities.get_mut(&2).unwrap().body_mut().immobilized = true;
        world.step();
        assert_eq!(mob(&world, 2).target_id, Some(first));
        world.act(second, thrust(0., 0.16));
        advance(&mut world, 5);
        assert!(world
            .hits
            .iter()
            .any(|hit| hit.source_id == second && hit.target_id == 2 && hit.amount > 0));
        assert_eq!(mob(&world, 2).target_id, Some(second));
        world.entities.get_mut(&2).unwrap().body_mut().immobilized = false;
        world.logout(second);
        world.logout(first);
        // The brief chase may end only one step from home.
        assert!((0..3).any(|_| {
            world.step();
            mob(&world, 2).state == MobState::Return
        }));
        advance(&mut world, 20);
        assert_eq!(mob(&world, 2).state, MobState::Guard);
        assert_eq!(world.entities[&2].body().position, [-20., -5.]);
    }

    #[test]
    fn defeat_locks_actions_and_respawns_both_sides() {
        let (mut world, id) = encounter([-20., -4.3]);
        world.entities.remove(&3);
        world.entities.get_mut(&2).unwrap().body_mut().immobilized = true;
        // The guard turns to face the attacker after the first hit.
        world.act(id, thrust(0., 0.16));
        advance(&mut world, 13);
        assert_eq!(world.entities[&2].body().combat.health.hp, 36);
        world
            .entities
            .get_mut(&id)
            .unwrap()
            .body_mut()
            .stats
            .strength = 16;
        world.act(id, thrust(0., 0.16));
        let deadline = world.tick + 7;
        while world.entities[&2].body().combat.health.hp > 0 && world.tick < deadline {
            world.step();
        }
        assert_eq!(mob(&world, 2).state, MobState::Defeated);
        world.logout(id);
        advance(&mut world, 99);
        assert_eq!(world.entities[&2].body().combat.health.hp, 0);
        world.step();
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
        assert_eq!(mob(&world, 2).state, MobState::Guard);

        world.entities.get_mut(&2).unwrap().body_mut().immobilized = false;
        let id = world.login().unwrap();
        world.entities.get_mut(&id).unwrap().body_mut().position = [-20., -4.];
        let deadline = world.tick + 180;
        while world.entities[&id].body().combat.health.hp > 0 && world.tick < deadline {
            world.step();
        }
        assert_eq!(world.entities[&id].body().combat.health.hp, 0);
        world.act(id, thrust(0., 0.16));
        world.act(id, Input::Move(1., 0.));
        advance(&mut world, 49);
        assert_eq!(world.entities[&id].body().combat.health.hp, 0);
        world.step();
        assert_eq!(world.entities[&id].body().position, world.spawn);
        assert_eq!(world.entities[&id].body().combat.health.hp, 100);
        assert_eq!(world.entities[&2].body().combat.health.hp, 60);
    }

    #[test]
    fn failed_execution_drains_stamina_restarts_exhaustion_and_recovers() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        let source = world.entities.get_mut(&id).unwrap().body_mut();
        source.combat.stamina = 7;
        source.combat.mana = 50;
        world.act(id, thrust(0., 1.2));
        world.step();
        let state = &world.snapshot("test", true, 1).entities[0];
        assert_eq!(state.combat.phase, "preparing");
        assert_eq!(state.combat.exhaustion_count, 1);
        assert_eq!(state.adventurer.as_ref().unwrap().stamina, 0);
        advance(&mut world, 3);
        world.act(id, thrust(0., 1.2));
        let combat = &world.entities[&id].body().combat;
        assert_eq!(combat.exhaustion_count, 2);
        assert_eq!(combat.exhausted_until, world.tick + 6);
        advance(&mut world, 5);
        let combat = &world.entities[&id].body().combat;
        assert_eq!(combat.stamina, 0);
        assert!(combat.mana > 50);
        advance(&mut world, 2);
        assert_eq!(world.entities[&id].body().combat.stamina, 1);
        assert!(world.combat_events.is_empty());
    }

    #[test]
    fn feint_and_cancel_do_not_spend_stamina_and_release_locks_the_new_direction() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        let prepare = |direction| {
            Input::Melee(command::Melee::Prepare {
                direction,
                yaw: 0.,
                height: 1.2,
            })
        };
        world.act(id, prepare(weapons::Direction::UpperLeft));
        world.step();
        world.act(id, prepare(weapons::Direction::LowerRight));
        world.step();
        let state = &world.snapshot("test", true, 1).entities[0];
        assert_eq!(state.combat.direction, Some(weapons::Direction::LowerRight));
        assert_eq!(state.adventurer.as_ref().unwrap().stamina, 100);
        world.act(id, Input::Melee(command::Melee::Cancel));
        world.step();
        assert_eq!(world.entities[&id].body().combat.stamina, 100);
        assert!(world.combat_events.is_empty());
        world.act(id, prepare(weapons::Direction::UpperLeft));
        world.step();
        world.act(id, thrust(0., 1.2));
        world.act(id, Input::Aim(1.));
        world.step();
        let state = &world.snapshot("test", true, 2).entities[0];
        assert_eq!(state.combat.direction, Some(weapons::Direction::Thrust));
        assert_eq!(state.attack.as_ref().unwrap().yaw, 0.);
        assert_eq!(state.adventurer.as_ref().unwrap().stamina, 92);
    }

    #[test]
    fn bow_draw_costs_nothing_until_release_and_exhaustion_never_fires() {
        let (mut world, id) = encounter([-20., 4.]);
        world.entities.retain(|&other, _| other == id);
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        body.character
            .as_mut()
            .unwrap()
            .equipment
            .equip(rpg::Gear::Longbow);
        body.combat.stamina = 12;
        full_draw(&mut world, id);
        let body = world.entities[&id].body();
        assert_eq!(body.combat.stamina, 12);
        assert!((body.motion().draw.unwrap().strength - 2. / 3.).abs() < 0.0001);
        world.act(id, Input::Bow(command::Bow::Release { yaw: 0., pitch: 0. }));
        world.step();
        let body = world.entities[&id].body();
        assert_eq!(body.combat.stamina, 0);
        assert_eq!(body.combat.exhaustion_count, 1);
        assert!(body.draw.is_none());
        assert!(world.projectiles.is_empty());
        assert!(world.combat_events.is_empty());
    }

    #[test]
    fn malformed_weapon_commands_cannot_replace_valid_orders() {
        let (mut world, id) = encounter([-20., 4.]);
        let send = |world: &mut Instance, line: &str| {
            Command::parse(line, crate::command::Privilege::Guest)
                .and_then(|command| world.execute(command, Controller::User(id), true))
        };
        send(
            &mut world,
            r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":1.2}"#,
        )
        .unwrap();
        for line in [
            r#"/melee {"action":"cancel","yaw":0}"#,
            r#"/melee {"action":"release","direction":"upper_right","yaw":0}"#,
            r#"/melee {"action":"release","direction":"punch","yaw":0,"height":1.2}"#,
            r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":99}"#,
            r#"/bow {"action":"start","yaw":0,"pitch":0,"strength":1}"#,
            r#"/guard {"active":true,"alias":"other"}"#,
            r#"/evade {"direction":"forward"}"#,
            r#"/lunge {}"#,
        ] {
            assert!(send(&mut world, line).is_err(), "{line}");
        }
        world.step();
        assert_eq!(world.entities[&id].body().combat.stamina, 92);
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
        let mut world = village();
        let id = world.login().unwrap();
        let near_wall = [-22.6, 12.0];
        world.entities.get_mut(&id).unwrap().body_mut().position = near_wall;
        let moved =
            world.entities[&id]
                .body()
                .move_by(&world.map, &Entities::default(), [-0.2, 0.0]);
        assert!((moved[0] + 22.71).abs() < 0.00001);
        assert_eq!(moved[1], near_wall[1]);
        let near_edge = [29.6, 0.0];
        world.entities.get_mut(&id).unwrap().body_mut().position = near_edge;
        let moved =
            world.entities[&id]
                .body()
                .move_by(&world.map, &Entities::default(), [0.2, 0.0]);
        assert_eq!(moved, near_edge);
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
    fn players_cross_test_world_boundaries_independently() {
        let definition =
            serde_json::from_str(include_str!("../../resources/instances/arena.json")).unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../resources/maps/test_world/test_world.json"),
        )
        .unwrap();
        let traveler = world.login().unwrap();
        let stationary = world.login().unwrap();
        world
            .entities
            .get_mut(&traveler)
            .unwrap()
            .body_mut()
            .position = [-21.5, 16.];
        let mut visited = Vec::new();
        for sequence in 1..=120 {
            let forward = if sequence <= 60 { 1.0 } else { -1.0 };
            world.act(traveler, Input::Move(forward, 0.0));
            world.step();
            let frame = world.snapshot("arena", true, 0);
            let player = frame.entities.iter().find(|e| e.id == traveler).unwrap();
            if visited.last() != Some(&player.zone) {
                visited.push(player.zone.clone());
            }
            let other = frame.entities.iter().find(|e| e.id == stationary).unwrap();
            assert_eq!(other.zone, "Village");
            assert!(other.safe_zone);
        }
        assert_eq!(
            visited,
            ["Village", "Meadow", "Dungeon Entrance", "Meadow", "Village"]
        );
    }

    #[test]
    fn players_stay_safe_throughout_the_village() {
        let definition =
            serde_json::from_str(include_str!("../../resources/instances/village.json")).unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../resources/maps/village/village.json"),
        )
        .unwrap();
        let traveler = world.login().unwrap();
        let stationary = world.login().unwrap();
        let origin = world.entities[&traveler].body().position;
        let stationary_position = world.entities[&stationary].body().position;
        for sequence in 1..=120 {
            let forward = if sequence <= 60 { 1.0 } else { -1.0 };
            world.act(traveler, Input::Move(forward, 0.0));
            world.step();
            let frame = world.snapshot("village", true, 0);
            let entities = &frame.entities;
            let player = entities.iter().find(|e| e.id == traveler).unwrap();
            assert_eq!(player.zone, "Village");
            assert!(player.safe_zone);
            if sequence == 60 {
                assert!(player.position[2] < -8.);
            }
            let other = entities.iter().find(|e| e.id == stationary).unwrap();
            assert_eq!(other.zone, "Village");
            assert!(other.safe_zone);
            assert_eq!(
                world.entities[&stationary].body().position,
                stationary_position
            );
        }
        assert!(entity::distance(world.entities[&traveler].body().position, origin) < 0.1);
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
