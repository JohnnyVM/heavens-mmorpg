use super::{
    entity::{distance, free, Body, Entities},
    Map, DT, INPUT_TIMEOUT_TICKS,
};
use std::collections::VecDeque;

const WALK_SPEED: f32 = 0.8;
const CELL: f32 = 0.25;
const SIZE: usize = 17;

pub(super) struct Guide {
    pub route: Vec<[f32; 2]>,
    waypoint: usize,
    pause_until: u64,
    detour: Vec<[f32; 2]>,
}

impl Guide {
    pub fn new(route: Vec<[f32; 2]>) -> Self {
        Self {
            route,
            waypoint: 1,
            pause_until: 30,
            detour: Vec::new(),
        }
    }

    pub fn advance(&mut self, body: &mut Body, map: &Map, others: &Entities, tick: u64) {
        if body.immobilized
            || body.combat.health.hp == 0
            || tick < self.pause_until
            || body
                .movement
                .is_some_and(|(_, _, received)| tick - received <= INPUT_TIMEOUT_TICKS)
        {
            return;
        }
        let goal = self.route[self.waypoint];
        let from = body.position;
        if from == goal || !free(others, goal, None) {
            self.waypoint = (self.waypoint + 1) % self.route.len();
            self.pause_until = tick + 20;
            self.detour.clear();
            return;
        }
        if body.clear_step(map, others, from, goal) {
            self.detour.clear();
        } else if self
            .detour
            .last()
            .is_none_or(|&next| !body.clear_step(map, others, from, next))
        {
            self.detour = find_detour(body, map, others, goal);
            if self.detour.is_empty() {
                self.pause_until = tick + 10;
                return;
            }
        }
        let next = self.detour.last().copied().unwrap_or(goal);
        let delta = [next[0] - from[0], next[1] - from[1]];
        let length = distance(from, next);
        body.yaw = (-delta[0]).atan2(-delta[1]);
        if length <= WALK_SPEED * DT {
            body.position = next;
            self.detour.pop();
        } else {
            let scale = WALK_SPEED * DT / length;
            body.position = [from[0] + delta[0] * scale, from[1] + delta[1] * scale];
        }
    }
}

// Only search near the guide. A moving blocker can invalidate a waypoint on the next tick.
fn find_detour(body: &Body, map: &Map, others: &Entities, goal: [f32; 2]) -> Vec<[f32; 2]> {
    let start = SIZE * SIZE / 2;
    let point = |index: usize| {
        let offset = |n: usize| (n as f32 - (SIZE / 2) as f32) * CELL;
        [
            body.position[0] + offset(index % SIZE),
            body.position[1] + offset(index / SIZE),
        ]
    };
    let mut previous = [None; SIZE * SIZE];
    previous[start] = Some(start);
    let mut queue = VecDeque::from([start]);
    while let Some(index) = queue.pop_front() {
        let from = point(index);
        if body.clear_step(map, others, from, goal) {
            let mut path = Vec::new();
            let mut current = index;
            while current != start {
                path.push(point(current));
                current = previous[current].unwrap();
            }
            return path;
        }
        let (x, z) = (index % SIZE, index / SIZE);
        for row in z.saturating_sub(1)..=(z + 1).min(SIZE - 1) {
            for col in x.saturating_sub(1)..=(x + 1).min(SIZE - 1) {
                let next = row * SIZE + col;
                if previous[next].is_none() && body.clear_step(map, others, from, point(next)) {
                    previous[next] = Some(index);
                    queue.push_back(next);
                }
            }
        }
    }
    Vec::new()
}
