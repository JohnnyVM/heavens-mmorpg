use super::{
    entity::{distance, free, Body, Entities},
    Map, DT, INPUT_TIMEOUT_TICKS,
};
use std::collections::VecDeque;

const WALK_SPEED: f32 = 0.8;
const CELL: f32 = 0.25;
const SIZE: usize = 17;

pub(super) struct Route {
    points: Vec<[f32; 2]>,
    waypoint: usize,
    detour: Vec<[f32; 2]>,
}

enum Progress {
    Moving,
    Waypoint,
    Blocked,
}

impl Route {
    pub fn new(points: Vec<[f32; 2]>) -> Self {
        Self {
            points,
            waypoint: 1,
            detour: Vec::new(),
        }
    }

    pub fn points(&self) -> &[[f32; 2]] {
        &self.points
    }

    pub fn reset(&mut self) {
        self.waypoint = 1;
        self.detour.clear();
    }

    fn next_waypoint(&mut self) {
        self.waypoint = (self.waypoint + 1) % self.points.len();
        self.detour.clear();
    }

    fn advance(&mut self, body: &mut Body, map: &Map, others: &Entities, speed: f32) -> Progress {
        let goal = self.points[self.waypoint];
        let from = body.position;
        // An occupied waypoint cannot be reached. Continue with the next leg.
        if from == goal || !free(others, body.shape, goal, body.yaw, None) {
            self.next_waypoint();
            return Progress::Waypoint;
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
                return Progress::Blocked;
            }
        }
        let next = self.detour.last().copied().unwrap_or(goal);
        let delta = [next[0] - from[0], next[1] - from[1]];
        let length = distance(from, next);
        body.yaw = (-delta[0]).atan2(-delta[1]);
        let speed = body.slowed_speed(map, delta, speed);
        // Avoid spending another tick on rounding error at the end of a leg.
        if length <= speed * DT + 0.00001 {
            body.move_to(next);
            if next == goal {
                self.next_waypoint();
                return Progress::Waypoint;
            }
            self.detour.pop();
        } else {
            let scale = speed * DT / length;
            body.move_to([from[0] + delta[0] * scale, from[1] + delta[1] * scale]);
        }
        Progress::Moving
    }

    pub fn patrol(&mut self, body: &mut Body, map: &Map, others: &Entities) {
        if body.immobilized || body.parts.movement_scale() == 0. {
            return;
        }
        // A blocked leg can have a clear exit toward the next waypoint.
        if let Progress::Blocked = self.advance(body, map, others, super::MOB_SPEED) {
            self.next_waypoint();
        }
    }
}

pub(super) struct Guide {
    pub route: Route,
    pause_until: u64,
}

impl Guide {
    pub fn new(points: Vec<[f32; 2]>) -> Self {
        Self {
            route: Route::new(points),
            pause_until: 30,
        }
    }

    pub fn advance(&mut self, body: &mut Body, map: &Map, others: &Entities, tick: u64) {
        if body.immobilized
            || body.parts.movement_scale() == 0.
            || body.combat.health.hp == 0
            || tick < self.pause_until
            || body
                .movement
                .is_some_and(|(_, _, received)| tick - received <= INPUT_TIMEOUT_TICKS)
        {
            return;
        }
        match self.route.advance(body, map, others, WALK_SPEED) {
            Progress::Moving => {}
            Progress::Waypoint => self.pause_until = tick + 20,
            Progress::Blocked => self.pause_until = tick + 10,
        }
    }
}

// Search locally. Each step is checked again because blockers can move between ticks.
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
