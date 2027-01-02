use super::{
    entity::{distance, free, Body, Entities},
    physics,
    shape::Point,
    AreaKind, Map, Rect, DT, INPUT_TIMEOUT_TICKS,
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

pub(super) enum Progress {
    Moving,
    Waypoint,
    Blocked,
}

/// Pursuit destinations can move or be occupied. Keep the intermediate
/// corners in reverse order so a change of target only affects the last leg.
#[derive(Default)]
pub(super) struct Navigation {
    corners: Vec<Point>,
    destination: Point,
    retry_in: u8,
}

impl Navigation {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn advance(
        &mut self,
        body: &mut Body,
        map: &Map,
        others: &Entities,
        destination: Point,
        speed: f32,
        stop_distance: f32,
    ) -> Progress {
        let from = body.position;
        if arrived(from, destination, stop_distance) {
            self.reset();
            return Progress::Waypoint;
        }
        let step = speed * DT * body.parts.movement_scale();
        if body.immobilized || step <= 0. {
            return Progress::Blocked;
        }
        let goal = approach(from, destination, stop_distance);
        let next = if clear_leg(body, map, others, from, goal) {
            self.reset();
            goal
        } else {
            if distance(self.destination, destination) > 0.75 {
                self.reset();
            }
            if self.retry_in > 0 {
                self.retry_in -= 1;
                return Progress::Blocked;
            }
            if self
                .corners
                .last()
                .is_none_or(|&corner| !clear_leg(body, map, others, from, corner))
            {
                self.destination = destination;
                self.corners = path(body, map, others, destination, stop_distance);
            }
            let Some(&corner) = self.corners.last() else {
                // A moving actor may be blocking the only passage. Retry the
                // direct path every tick and the full search twice a second.
                self.retry_in = 4;
                return Progress::Blocked;
            };
            corner
        };
        body.turn(map, others, heading(from, next));
        let length = distance(from, next);
        let end = if length <= step {
            next
        } else {
            std::array::from_fn(|i| from[i] + (next[i] - from[i]) * (step / length))
        };
        if !body.clear_step(map, others, from, end) {
            self.reset();
            return Progress::Blocked;
        }
        body.move_to(end);
        if end == next {
            self.corners.pop();
        }
        if arrived(end, destination, stop_distance) {
            self.reset();
            Progress::Waypoint
        } else {
            Progress::Moving
        }
    }
}

fn arrived(from: Point, destination: Point, stop_distance: f32) -> bool {
    from == destination
        || (stop_distance > 0. && distance(from, destination) <= stop_distance + 0.00001)
}

fn approach(from: Point, destination: Point, stop_distance: f32) -> Point {
    if stop_distance == 0. {
        return destination;
    }
    let length = distance(from, destination);
    if length <= stop_distance {
        return from;
    }
    let fraction = 1. - stop_distance / length;
    std::array::from_fn(|i| from[i] + (destination[i] - from[i]) * fraction)
}

fn heading(from: Point, to: Point) -> f32 {
    (from[0] - to[0]).atan2(from[1] - to[1])
}

fn clear_leg(body: &Body, map: &Map, others: &Entities, from: Point, to: Point) -> bool {
    map.bounds.contains(to, body.shape.radius)
        && body.in_pasture(map, to)
        && !map.areas.iter().any(|area| {
            area.kind == AreaKind::Safe
                && physics::segment_interval(&area.rect, from, to, 0.).is_some()
        })
        && physics::clear_step(
            body.shape,
            heading(from, to),
            from,
            to,
            map,
            others,
            body.owner,
        )
}

// The visibility graph uses corners with enough clearance to turn. Each edge
// is checked against the actual body shape and the current living actors.
fn corners(rect: &Rect, clearance: f32) -> [Point; 4] {
    let [x, z] = rect.min.map(|v| v - clearance);
    let [a, b] = rect.max.map(|v| v + clearance);
    [[x, z], [x, b], [a, z], [a, b]]
}

fn path(
    body: &Body,
    map: &Map,
    others: &Entities,
    destination: Point,
    stop_distance: f32,
) -> Vec<Point> {
    let clearance = body.shape.turn_radius() + 0.01;
    let mut points = Vec::new();
    for wall in &map.obstacles {
        points.extend(corners(&wall.rect, clearance));
    }
    for area in &map.areas {
        if area.kind == AreaKind::Safe {
            points.extend(corners(&area.rect, 0.01));
        }
    }
    for actor in others.values() {
        let other = actor.body();
        if other.combat.health.hp > 0 {
            let radius = other.shape.turn_radius();
            points.extend(corners(
                &Rect {
                    min: other.position.map(|p| p - radius),
                    max: other.position.map(|p| p + radius),
                },
                clearance,
            ));
        }
    }
    points.retain(|&point| {
        map.bounds.contains(point, body.shape.radius)
            && body.in_pasture(map, point)
            && !map.safe(point)
    });
    points.insert(0, body.position);

    // A* can finish at any unobstructed approach to the destination.
    let mut cost = vec![f32::INFINITY; points.len()];
    let mut previous = vec![0; points.len()];
    let mut visited = vec![false; points.len()];
    cost[0] = 0.;
    loop {
        let estimate = |i: usize| cost[i] + distance(points[i], destination);
        let Some(mut current) = (0..points.len())
            .filter(|&i| !visited[i] && cost[i].is_finite())
            .min_by(|&a, &b| estimate(a).total_cmp(&estimate(b)))
        else {
            return Vec::new();
        };
        visited[current] = true;
        let from = points[current];
        let goal = approach(from, destination, stop_distance);
        if clear_leg(body, map, others, from, goal) {
            let mut result = Vec::new();
            while current != 0 {
                result.push(points[current]);
                current = previous[current];
            }
            return result;
        }
        for (next, &to) in points.iter().enumerate() {
            let candidate = cost[current] + distance(from, to);
            if !visited[next] && candidate < cost[next] && clear_leg(body, map, others, from, to) {
                previous[next] = current;
                cost[next] = candidate;
            }
        }
    }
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
        let speed = speed * body.parts.movement_scale();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{command::Placement, world::Npc};

    fn sewer() -> Map {
        serde_json::from_slice(include_bytes!("../../../resources/maps/sewer/sewer.json")).unwrap()
    }

    fn guard(position: Point) -> Body {
        let placement = serde_json::from_value(serde_json::json!({
            "item": "guard", "alias": "guard", "position": position
        }))
        .unwrap();
        Body::new(placement, 60, super::super::MOB_SPEED, 100, false)
    }

    fn player(position: Point) -> Box<Npc> {
        let placement: Placement = serde_json::from_value(serde_json::json!({
            "item": "adventurer", "alias": "hero", "position": position
        }))
        .unwrap();
        Box::new(Npc::new(placement))
    }

    fn travel(
        nav: &mut Navigation,
        body: &mut Body,
        map: &Map,
        others: &Entities,
        goal: Point,
        stop: f32,
    ) {
        for _ in 0..120 {
            let from = body.position;
            let result = nav.advance(body, map, others, goal, 2., stop);
            assert!(body.clear_step(map, others, from, body.position));
            assert!(distance(from, body.position) <= 0.20001);
            if matches!(result, Progress::Waypoint) {
                return;
            }
            assert!(matches!(result, Progress::Moving), "blocked at {from:?}");
        }
        panic!("failed to reach {goal:?} from {:?}", body.position);
    }

    #[test]
    fn pursuit_and_return_can_round_a_wall_longer_than_a_patrol_detour() {
        let map = sewer();
        let home = [-6.5, 16.5];
        let goal = [6.5, 16.5];
        let mut body = guard(home);
        let mut nav = Navigation::default();
        let others = Entities::new();
        assert!(!map.clear_path(home, goal, 0.));
        travel(&mut nav, &mut body, &map, &others, goal, 0.);
        assert_eq!(body.position, goal);
        travel(&mut nav, &mut body, &map, &others, home, 0.);
        assert_eq!(body.position, home);
    }

    #[test]
    fn pursuit_replans_when_an_actor_blocks_a_cached_corner() {
        let map = sewer();
        let mut body = guard([-6.5, 16.5]);
        let goal = [6.5, 16.5];
        let mut nav = Navigation::default();
        let mut others = Entities::new();
        others.insert(1, player(goal));
        assert!(matches!(
            nav.advance(&mut body, &map, &others, goal, 3., 0.75),
            Progress::Moving
        ));
        let corner = *nav.corners.last().unwrap();
        others.insert(2, player(corner));
        travel(&mut nav, &mut body, &map, &others, goal, 0.75);
        assert!(distance(body.position, goal) <= 0.75001);
        assert_ne!(body.position, goal);
    }

    #[test]
    fn blocked_home_is_retried_after_the_occupant_moves() {
        let map = sewer();
        let mut body = guard([8., 14.]);
        let goal = [10., 14.];
        let mut nav = Navigation::default();
        let mut others = Entities::new();
        others.insert(1, player(goal));
        assert!(matches!(
            nav.advance(&mut body, &map, &others, goal, 2., 0.),
            Progress::Blocked
        ));
        others.clear();
        travel(&mut nav, &mut body, &map, &others, goal, 0.);
        assert_eq!(body.position, goal);
    }

    #[test]
    fn direct_segments_cannot_cut_across_safe_areas_or_leave_the_pasture() {
        let mut map = sewer();
        map.areas
            .iter_mut()
            .find(|area| area.kind == AreaKind::Safe)
            .unwrap()
            .rect = Rect {
            min: [8., 13.],
            max: [9., 15.],
        };
        let mut body = guard([7., 14.]);
        let mut nav = Navigation::default();
        let others = Entities::new();
        let goal = [10., 14.];
        assert!(!clear_leg(&body, &map, &others, body.position, goal));
        travel(&mut nav, &mut body, &map, &others, goal, 0.);
        assert!(body.travel > 3.);
        assert!(!clear_leg(&body, &map, &others, body.position, [10., 27.]));
    }
}
