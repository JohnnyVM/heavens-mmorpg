mod combat;
mod monsters;
#[cfg(feature = "scenarios")]
mod scenarios;

use crate::protocol::{DebugState, EntityKind, EntityState, Snapshot, INSTANCE_ID};
pub use combat::Action;
use combat::{Combat, PLAYER_HP};
use monsters::Mob;
use serde::Deserialize;
use std::{collections::BTreeMap, num::NonZeroU32, time::Instant};

pub const TICK_HZ: u32 = 10;
const DT: f32 = 1.0 / TICK_HZ as f32;
const PLAYER_SPEED: f32 = 4.5;
const MOB_SPEED: f32 = 2.0;
const RADIUS: f32 = 0.35;
const INPUT_TIMEOUT_TICKS: u64 = (TICK_HZ / 2) as u64;
pub const MAP_JSON: &str = include_str!("../../maps/test_world/test_world.json");
pub const MAP_GLB: &[u8] = include_bytes!("../../maps/test_world/test_world.glb");

#[derive(Clone, Debug, Deserialize)]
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

#[derive(Clone, Debug, Deserialize)]
struct Map {
    id: String,
    revision: u32,
    bounds: Rect,
    zones: Vec<Zone>,
    safe_zone: Rect,
    spawn: [f32; 2],
    obstacles: Vec<Rect>,
    patrol: Vec<[f32; 2]>,
    guards: Vec<[f32; 2]>,
}

impl Map {
    fn clear_path(&self, from: [f32; 2], to: [f32; 2], margin: f32) -> bool {
        !self
            .obstacles
            .iter()
            .any(|wall| wall.intersects(from, to, margin))
    }

    fn validate_zones(&self) {
        let mut north = self.bounds.max[1];
        for (index, zone) in self.zones.iter().enumerate() {
            let area = &zone.area;
            assert!(!zone.name.trim().is_empty());
            assert!(self.zones[..index]
                .iter()
                .all(|other| other.name != zone.name));
            assert_eq!(area.min[0], self.bounds.min[0]);
            assert_eq!(area.max[0], self.bounds.max[0]);
            assert_eq!(area.max[1], north);
            assert!(area.min[1] < north);
            north = area.min[1];
        }
        assert_eq!(north, self.bounds.min[1]);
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

    fn move_entity(&self, p: [f32; 2], delta: [f32; 2]) -> [f32; 2] {
        // Small fixed-tick movements and axis separation allow sliding along walls.
        let mut next = p;
        for axis in 0..2 {
            let mut candidate = next;
            candidate[axis] += delta[axis];
            if self.walkable(candidate) {
                next = candidate;
            }
        }
        next
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MoveInput {
    pub sequence: u32,
    pub forward: f32,
    pub strafe: f32,
    pub yaw: f32,
}

impl MoveInput {
    pub fn valid(&self) -> bool {
        self.forward.is_finite()
            && self.strafe.is_finite()
            && self.yaw.is_finite()
            && self.forward.abs() <= 1.0
            && self.strafe.abs() <= 1.0
            && self.yaw.abs() <= std::f32::consts::TAU
    }
}

struct Player {
    level: NonZeroU32,
    #[cfg(feature = "scenarios")]
    immobilized: bool,
    combat: Combat,
    position: [f32; 2],
    yaw: f32,
    input: Option<(MoveInput, u64)>,
}

#[derive(Clone, Debug)]
pub struct Frame {
    pub snapshot: Snapshot,
    pub debug: DebugState,
}

pub struct World {
    player_level: NonZeroU32,
    map: Map,
    tick: u64,
    next_id: u32,
    players: BTreeMap<u32, Player>,
    mobs: Vec<Mob>,
    tick_ms: f64,
}

impl World {
    pub fn new(player_level: NonZeroU32) -> Self {
        let map: Map = serde_json::from_str(MAP_JSON).expect("Invalid built-in map");
        map.validate_zones();
        assert!(map.patrol.len() >= 2 && map.walkable(map.spawn));
        assert!(map
            .patrol
            .iter()
            .all(|p| map.walkable(*p) && !map.safe_zone.contains(*p, 0.0)));
        let mut mobs = vec![Mob::new(1, map.patrol[0], Some(1))];
        for &spawn in &map.guards {
            assert!(map.walkable(spawn) && !map.safe_zone.contains(spawn, 0.0));
            mobs.push(Mob::new(mobs.len() as u32 + 1, spawn, None));
        }
        Self {
            player_level,
            next_id: mobs.len() as u32 + 1,
            mobs,
            map,
            tick: 0,
            players: BTreeMap::new(),
            tick_ms: 0.0,
        }
    }

    pub fn join(&mut self) -> Option<u32> {
        if self.players.len() >= 32 {
            return None;
        }
        let id = self.next_id;
        self.next_id = self.next_id.checked_add(1)?;
        self.players.insert(
            id,
            Player {
                level: self.player_level,
                #[cfg(feature = "scenarios")]
                immobilized: false,
                combat: Combat::new(),
                position: self.map.spawn,
                yaw: 0.0,
                input: None,
            },
        );
        Some(id)
    }

    pub fn leave(&mut self, id: u32) {
        self.players.remove(&id);
        for mob in &mut self.mobs {
            mob.forget(id);
        }
    }

    pub fn apply_input(&mut self, id: u32, input: MoveInput) {
        if !input.valid() {
            return;
        }
        if let Some(player) = self.players.get_mut(&id) {
            if player
                .input
                .is_none_or(|(last, _)| input.sequence > last.sequence)
            {
                #[cfg(feature = "scenarios")]
                let input = if player.immobilized {
                    MoveInput {
                        forward: 0.0,
                        strafe: 0.0,
                        ..input
                    }
                } else {
                    input
                };
                if input.moving() {
                    player.combat.cancel_drawing(self.tick);
                }
                player.input = Some((input, self.tick));
            }
        }
    }

    pub fn step(&mut self) {
        let start = Instant::now();
        self.tick += 1;
        for player in self.players.values_mut() {
            player.advance(&self.map, self.tick);
        }
        self.advance_mobs();
        self.tick_ms = start.elapsed().as_secs_f64() * 1000.0;
    }

    pub fn frame(&self) -> Frame {
        let to_position = |p: [f32; 2]| [p[0], 0.0, p[1]];
        let mut entities: Vec<_> = self
            .mobs
            .iter()
            .map(|mob| mob.snapshot(&self.map, self.tick))
            .collect();
        entities.extend(self.players.iter().map(|(&id, p)| EntityState {
            id,
            level: p.level,
            kind: EntityKind::Player,
            position: to_position(p.position),
            yaw: p.yaw,
            zone: self.map.zone_at(p.position).to_owned(),
            safe_zone: self.map.safe_zone.contains(p.position, 0.0),
            hp: p.combat.health.hp,
            max_hp: PLAYER_HP,
            respawn_ticks: p.combat.health.respawn_at.saturating_sub(self.tick),
            last_hit_tick: p.combat.health.last_hit,
            player: Some(p.combat.status(self.tick)),
            mob: None,
        }));
        Frame {
            snapshot: Snapshot {
                tick: self.tick,
                instance_id: INSTANCE_ID,
                map_id: self.map.id.clone(),
                map_revision: self.map.revision,
                entities,
            },
            debug: DebugState {
                mob_state: self.mobs[0].state,
                patrol_target: self.mobs[0].waypoint.unwrap(),
                tick_ms: self.tick_ms,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{AttackKind, MobState};

    fn encounter(position: [f32; 2]) -> (World, u32) {
        let mut world = World::new(NonZeroU32::MIN);
        let id = world.join().unwrap();
        world.players.get_mut(&id).unwrap().position = position;
        (world, id)
    }

    fn advance(world: &mut World, ticks: u64) {
        for _ in 0..ticks {
            world.step();
        }
    }

    #[test]
    fn attacks_require_aim_range_and_unobstructed_sight() {
        let (mut world, id) = encounter([-20., 4.]);
        let shot = |yaw| Action::Attack(AttackKind::Ranged, yaw);
        world.apply_action(id, 1, Action::Attack(AttackKind::Melee, 0.));
        assert_eq!(world.mobs[1].health.hp, 60);
        advance(&mut world, 6);
        world.apply_action(id, 2, shot(std::f32::consts::PI));
        assert_eq!(world.mobs[1].health.hp, 60);
        advance(&mut world, 6);
        world.apply_action(id, 3, shot(0.));
        assert_eq!(world.mobs[1].health.hp, 45);
        world.apply_action(id, 4, shot(0.));
        assert_eq!(world.mobs[1].health.hp, 45);
        advance(&mut world, 6);
        world.apply_action(id, 3, shot(0.));
        assert_eq!(world.mobs[1].health.hp, 45);
        assert_eq!(world.players[&id].combat.status(world.tick).stamina, 58);

        let (mut blocked, id) = encounter([-16., -12.]);
        blocked.apply_action(id, 1, shot(std::f32::consts::PI));
        blocked.step();
        assert_eq!(blocked.mobs[2].health.hp, 60);
        assert_eq!(blocked.mobs[2].state, MobState::Guard);
        assert!(!blocked.map.clear_path([-16., -12.], [-16., -5.], 0.));
        assert!(blocked.map.clear_path([-20., -10.5], [-20., -5.], 0.));
    }

    #[test]
    fn gestures_require_a_live_stationary_draw_and_bounded_samples() {
        let (mut world, id) = encounter([-20., 4.]);
        let bolt = || Action::Finish(0., vec![[0., 0.], [0., -0.5]]);
        assert!(!Action::Finish(0., vec![[0., 0.]; 65]).valid());
        assert!(!Action::Finish(0., vec![[0., 0.], [0., f32::NAN]]).valid());
        assert!(!Action::Attack(AttackKind::Melee, f32::INFINITY).valid());
        world.apply_action(id, 1, bolt());
        world.apply_action(id, 2, Action::Start);
        world.apply_input(id, input(1, 1., 0.));
        world.apply_input(id, input(2, 0., 0.));
        world.apply_action(id, 3, bolt());
        world.apply_action(id, 4, Action::Start);
        advance(&mut world, 31);
        world.apply_action(id, 5, bolt());
        world.apply_action(id, 6, Action::Start);
        world.apply_action(id, 7, Action::Finish(0., vec![[0., 0.], [0.5, 0.]]));
        assert_eq!(world.mobs[1].health.hp, 60);
        assert_eq!(world.players[&id].combat.status(world.tick).mana, 100);
        world.apply_action(id, 8, Action::Start);
        world.apply_action(id, 9, bolt());
        assert_eq!(world.mobs[1].health.hp, 30);
        assert_eq!(world.players[&id].combat.status(world.tick).mana, 75);
        advance(&mut world, 6);
        world.apply_action(id, 10, Action::Start);
        world.apply_action(
            id,
            11,
            Action::Finish(0., vec![[0., 0.], [0.3, 0.3], [0.6, 0.]]),
        );
        assert_eq!(world.players[&id].combat.health.hp, 100);
        assert_eq!(world.players[&id].combat.status(world.tick).mana, 56);
    }

    #[test]
    fn allies_assist_and_damage_threat_outweighs_proximity() {
        let (mut world, first) = encounter([-20., 5.]);
        world.apply_action(first, 1, Action::Attack(AttackKind::Ranged, 0.));
        world.step();
        for mob in &world.mobs[1..] {
            assert_eq!(mob.state, MobState::Chase);
            assert_eq!(
                mob.snapshot(&world.map, world.tick).mob.unwrap().target_id,
                Some(first)
            );
        }
        let second = world.join().unwrap();
        world.players.get_mut(&second).unwrap().position = [-20., -3.];
        world.step();
        assert_eq!(
            world.mobs[1]
                .snapshot(&world.map, world.tick)
                .mob
                .unwrap()
                .target_id,
            Some(first)
        );
        world.apply_action(second, 1, Action::Attack(AttackKind::Melee, 0.));
        world.step();
        assert_eq!(
            world.mobs[1]
                .snapshot(&world.map, world.tick)
                .mob
                .unwrap()
                .target_id,
            Some(second)
        );
        world.leave(second);
        world.leave(first);
        world.step();
        assert_eq!(world.mobs[1].state, MobState::Return);
        advance(&mut world, 20);
        assert_eq!(world.mobs[1].state, MobState::Guard);
        assert_eq!(world.mobs[1].position, world.map.guards[0]);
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
            world.apply_action(id, sequence, Action::Attack(kind, 0.));
            if sequence < 3 {
                advance(&mut world, 6);
            }
        }
        assert_eq!(world.mobs[1].state, MobState::Defeated);
        world.leave(id);
        advance(&mut world, 99);
        assert_eq!(world.mobs[1].health.hp, 0);
        world.step();
        assert_eq!(world.mobs[1].health.hp, 60);
        assert_eq!(world.mobs[1].state, MobState::Guard);

        let id = world.join().unwrap();
        world.players.get_mut(&id).unwrap().position = [-20., -4.];
        while world.players[&id].combat.health.hp > 0 && world.tick < 300 {
            world.step();
        }
        assert_eq!(world.players[&id].combat.health.hp, 0);
        world.apply_action(id, 1, Action::Attack(AttackKind::Melee, 0.));
        world.apply_input(id, input(1, 1., 0.));
        advance(&mut world, 49);
        assert_eq!(world.players[&id].combat.health.hp, 0);
        world.step();
        assert_eq!(world.players[&id].position, world.map.spawn);
        assert_eq!(world.players[&id].combat.health.hp, 100);
        assert_eq!(world.mobs[1].health.hp, 60);
    }

    fn input(sequence: u32, forward: f32, strafe: f32) -> MoveInput {
        MoveInput {
            sequence,
            forward,
            strafe,
            yaw: 0.0,
        }
    }

    #[test]
    fn simulation_frequency_is_ten_hz() {
        assert_eq!(TICK_HZ, 10);
        assert_eq!(INPUT_TIMEOUT_TICKS, 5);
    }

    #[test]
    fn players_have_unique_ids_and_are_removed_independently() {
        let mut world = World::new(NonZeroU32::MIN);
        let first = world.join().unwrap();
        let second = world.join().unwrap();
        assert_ne!(first, second);
        world.leave(first);
        let entities = world.frame().snapshot.entities;
        assert!(!entities.iter().any(|entity| entity.id == first));
        assert!(entities.iter().any(|entity| entity.id == second));
    }

    #[test]
    fn mob_moves_without_players() {
        let mut world = World::new(NonZeroU32::MIN);
        let before = world.mobs[0].position;
        for _ in 0..20 {
            world.step();
        }
        assert_ne!(before, world.mobs[0].position);
        assert_eq!(world.frame().snapshot.tick, 20);
    }

    #[test]
    fn movement_is_authoritative_and_diagonal_is_normalized() {
        let mut world = World::new(NonZeroU32::MIN);
        let id = world.join().unwrap();
        let before = world.players[&id].position;
        world.apply_input(id, input(1, 1.0, 1.0));
        world.step();
        let after = world.players[&id].position;
        assert!(
            ((after[0] - before[0]).hypot(after[1] - before[1]) - PLAYER_SPEED * DT).abs() < 0.0001
        );
    }

    #[test]
    fn collision_and_bounds_block_movement() {
        let world = World::new(NonZeroU32::MIN);
        let near_wall = [-22.6, 12.0];
        assert_eq!(world.map.move_entity(near_wall, [-0.2, 0.0]), near_wall);
        let near_edge = [29.6, 0.0];
        assert_eq!(world.map.move_entity(near_edge, [0.2, 0.0]), near_edge);
    }

    #[test]
    fn stale_and_invalid_inputs_are_ignored() {
        let mut world = World::new(NonZeroU32::MIN);
        let id = world.join().unwrap();
        world.apply_input(id, input(2, 1.0, 0.0));
        world.apply_input(id, input(1, -1.0, 0.0));
        world.apply_input(id, input(3, 5.0, 0.0));
        for _ in 0..INPUT_TIMEOUT_TICKS {
            world.step();
        }
        let stopped = world.players[&id].position;
        assert!(stopped[1] < world.map.spawn[1]);
        world.step();
        assert_eq!(world.players[&id].position, stopped);
    }

    #[test]
    fn shared_edges_belong_to_the_southern_zone() {
        let map = World::new(NonZeroU32::MIN).map;
        assert_eq!(map.zone_at([-20.0, 8.0]), "Village");
        assert_eq!(map.zone_at([-20.0, -8.0]), "Meadow");
        assert_eq!(map.zone_at([-20.0, -8.01]), "Dungeon Entrance");
    }

    #[test]
    fn players_cross_both_boundaries_and_return_independently() {
        let mut world = World::new(NonZeroU32::MIN);
        let traveler = world.join().unwrap();
        let stationary = world.join().unwrap();
        let mut visited = Vec::new();
        for sequence in 1..=120 {
            let forward = if sequence <= 60 { 1.0 } else { -1.0 };
            world.apply_input(traveler, input(sequence, forward, 0.0));
            world.step();
            let frame = world.frame();
            let entities = &frame.snapshot.entities;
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
                .frame()
                .snapshot
                .entities
                .iter()
                .find(|e| e.id == traveler)
                .unwrap()
                .safe_zone
        );
    }

    #[test]
    fn safe_zone_is_derived_from_position_and_leave_removes_entity() {
        let mut world = World::new(NonZeroU32::MIN);
        let id = world.join().unwrap();
        assert!(world.frame().snapshot.entities.last().unwrap().safe_zone);
        for seq in 1..=50 {
            world.apply_input(id, input(seq, 1.0, 0.0));
            world.step();
        }
        assert!(!world.frame().snapshot.entities.last().unwrap().safe_zone);
        world.leave(id);
        assert_eq!(world.frame().snapshot.entities.len(), world.mobs.len());
    }
}
