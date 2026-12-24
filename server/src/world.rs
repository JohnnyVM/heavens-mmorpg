use crate::protocol::{DebugState, EntityKind, EntityState, Snapshot, INSTANCE_ID};
use serde::Deserialize;
use std::{collections::BTreeMap, time::Instant};

pub const TICK_HZ: u32 = 10;
const DT: f32 = 1.0 / TICK_HZ as f32;
const PLAYER_SPEED: f32 = 4.5;
const MOB_SPEED: f32 = 2.0;
const RADIUS: f32 = 0.35;
const INPUT_TIMEOUT_TICKS: u64 = (TICK_HZ / 2) as u64;
const MOB_ID: u32 = 1;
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
}

#[derive(Clone, Debug, Deserialize)]
struct Map {
    id: String,
    revision: u32,
    bounds: Rect,
    safe_zone: Rect,
    spawn: [f32; 2],
    obstacles: Vec<Rect>,
    patrol: Vec<[f32; 2]>,
}

impl Map {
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
    map: Map,
    tick: u64,
    next_id: u32,
    players: BTreeMap<u32, Player>,
    mob_position: [f32; 2],
    mob_yaw: f32,
    patrol_target: usize,
    tick_ms: f64,
}

impl World {
    pub fn new() -> Self {
        let map: Map = serde_json::from_str(MAP_JSON).expect("Invalid built-in map");
        assert!(map.patrol.len() >= 2 && map.walkable(map.spawn));
        assert!(map.patrol.iter().all(|p| map.walkable(*p)));
        let mob_position = map.patrol[0];
        Self {
            map,
            tick: 0,
            next_id: 2,
            players: BTreeMap::new(),
            mob_position,
            mob_yaw: 0.0,
            patrol_target: 1,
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
                position: self.map.spawn,
                yaw: 0.0,
                input: None,
            },
        );
        Some(id)
    }

    pub fn leave(&mut self, id: u32) {
        self.players.remove(&id);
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
                player.input = Some((input, self.tick));
            }
        }
    }

    pub fn step(&mut self) {
        let start = Instant::now();
        self.tick += 1;
        for player in self.players.values_mut() {
            let Some((input, received)) = player.input else {
                continue;
            };
            if self.tick - received > INPUT_TIMEOUT_TICKS {
                continue;
            }
            player.yaw = input.yaw;
            let length = input.forward.hypot(input.strafe).max(1.0);
            let (sin, cos) = player.yaw.sin_cos();
            let scale = PLAYER_SPEED * DT / length;
            let delta = [
                (-sin * input.forward + cos * input.strafe) * scale,
                (-cos * input.forward - sin * input.strafe) * scale,
            ];
            player.position = self.map.move_entity(player.position, delta);
        }
        let target = self.map.patrol[self.patrol_target];
        let dx = target[0] - self.mob_position[0];
        let dz = target[1] - self.mob_position[1];
        let distance = dx.hypot(dz);
        if distance <= MOB_SPEED * DT {
            self.mob_position = target;
            self.patrol_target = (self.patrol_target + 1) % self.map.patrol.len();
        } else {
            self.mob_yaw = (-dx).atan2(-dz);
            let scale = MOB_SPEED * DT / distance;
            self.mob_position = self
                .map
                .move_entity(self.mob_position, [dx * scale, dz * scale]);
        }
        self.tick_ms = start.elapsed().as_secs_f64() * 1000.0;
    }

    pub fn frame(&self) -> Frame {
        let to_position = |p: [f32; 2]| [p[0], 0.0, p[1]];
        let mut entities = vec![EntityState {
            id: MOB_ID,
            kind: EntityKind::Mob,
            position: to_position(self.mob_position),
            yaw: self.mob_yaw,
            safe_zone: false,
        }];
        entities.extend(self.players.iter().map(|(&id, p)| EntityState {
            id,
            kind: EntityKind::Player,
            position: to_position(p.position),
            yaw: p.yaw,
            safe_zone: self.map.safe_zone.contains(p.position, 0.0),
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
                mob_state: "patrol",
                patrol_target: self.patrol_target,
                tick_ms: self.tick_ms,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut world = World::new();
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
        let mut world = World::new();
        let before = world.mob_position;
        for _ in 0..20 {
            world.step();
        }
        assert_ne!(before, world.mob_position);
        assert_eq!(world.frame().snapshot.tick, 20);
    }

    #[test]
    fn movement_is_authoritative_and_diagonal_is_normalized() {
        let mut world = World::new();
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
        let world = World::new();
        let near_wall = [-22.6, 12.0];
        assert_eq!(world.map.move_entity(near_wall, [-0.2, 0.0]), near_wall);
        let near_edge = [29.6, 0.0];
        assert_eq!(world.map.move_entity(near_edge, [0.2, 0.0]), near_edge);
    }

    #[test]
    fn stale_and_invalid_inputs_are_ignored() {
        let mut world = World::new();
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
    fn safe_zone_is_derived_from_position_and_leave_removes_entity() {
        let mut world = World::new();
        let id = world.join().unwrap();
        assert!(world.frame().snapshot.entities[1].safe_zone);
        for seq in 1..=50 {
            world.apply_input(id, input(seq, 1.0, 0.0));
            world.step();
        }
        assert!(!world.frame().snapshot.entities[1].safe_zone);
        world.leave(id);
        assert_eq!(world.frame().snapshot.entities.len(), 1);
    }
}
