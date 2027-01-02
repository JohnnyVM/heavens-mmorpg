use super::{
    entity::{Body, Entities},
    shape::{Point, Shape},
    AreaKind, Map, Rect,
};
use crate::protocol::ImpactSurface;
use heavens_physics::{
    clear_path, first_contact, first_entry, slide, Motion, Pose, Scalar, Time, Vector,
};

fn vector(values: [f64; 3]) -> Vector {
    values.map(|value| Scalar::from_sample(value).expect("finite world coordinate"))
}

fn motion(shape: Shape, from: Point, from_yaw: f32, to: Point, to_yaw: f32) -> Motion {
    let pose = |position: Point, yaw: f32| {
        let (sin, cos) = (f64::from(yaw) / 2.).sin_cos();
        Pose {
            pivot: vector([
                f64::from(position[0]),
                f64::from(shape.height) / 2.,
                f64::from(position[1]),
            ]),
            rotation: [
                Scalar::from_sample(cos).unwrap(),
                0.into(),
                Scalar::from_sample(sin).unwrap(),
                0.into(),
            ],
        }
    };
    let start = pose(from, from_yaw);
    let mut end = pose(to, to_yaw);
    if start
        .rotation
        .iter()
        .zip(&end.rotation)
        .map(|(a, b)| a.sample() * b.sample())
        .sum::<f64>()
        < 0.
    {
        end.rotation.iter_mut().for_each(|value| *value = -&*value);
    }
    Motion::new(vector(shape.half_extents()), vector([0.; 3]), start, end).expect("valid actor box")
}

pub(super) fn obstacle_motion(obstacle: &super::Obstacle) -> Motion {
    let [x, z] = obstacle.rect.min.map(f64::from);
    let [a, b] = obstacle.rect.max.map(f64::from);
    let center = [(x + a) / 2., f64::from(obstacle.height / 2.), (z + b) / 2.];
    let half = [(a - x) / 2., f64::from(obstacle.height / 2.), (b - z) / 2.];
    let pose = Pose {
        pivot: vector(center),
        rotation: [1.into(), 0.into(), 0.into(), 0.into()],
    };
    Motion::new(vector(half), vector([0.; 3]), pose.clone(), pose).expect("valid terrain box")
}

/// A returning weapon checks only solid map geometry. A face touch is
/// allowed while sliding or retreating. The broad phase is conservative.
pub(super) fn clear_terrain(moving: &Motion, map: &Map) -> bool {
    let bounds = moving.bounds();
    for wall in &map.obstacles {
        if bounds[1].0 > f64::from(wall.height)
            || (0..2).any(|axis| {
                let (lo, hi) = bounds[2 * axis];
                hi < f64::from(wall.rect.min[axis]) || lo > f64::from(wall.rect.max[axis])
            })
        {
            continue;
        }
        if !clear_path(moving, &obstacle_motion(wall)) {
            return false;
        }
    }

    if bounds[1].0 >= 0.
        && (0..2).all(|axis| {
            bounds[2 * axis].0 >= f64::from(map.bounds.min[axis])
                && bounds[2 * axis].1 <= f64::from(map.bounds.max[axis])
        })
    {
        return true;
    }
    weapon_limits(map)
        .iter()
        .all(|wall| !moving.may_overlap(wall) || clear_path(moving, wall))
}

// The same floor and perimeter constrain both directions of the stroke.
// Extend past the playable area by more than the maximum blade reach.
pub(super) fn weapon_limits(map: &Map) -> [Motion; 5] {
    let [x, z] = map.bounds.min.map(f64::from);
    let [a, b] = map.bounds.max.map(f64::from);
    let center = [(x + a) / 2., (z + b) / 2.];
    let half = [(a - x) / 2. + 2., (b - z) / 2. + 2.];
    let slab = |pivot: [f64; 3], extents: [f64; 3]| {
        let pose = Pose {
            pivot: vector(pivot),
            rotation: [1.into(), 0.into(), 0.into(), 0.into()],
        };
        Motion::new(vector(extents), vector([0.; 3]), pose.clone(), pose).unwrap()
    };
    [
        slab([center[0], -1., center[1]], [half[0], 1., half[1]]),
        slab([x - 1., 2., center[1]], [1., 2., half[1]]),
        slab([a + 1., 2., center[1]], [1., 2., half[1]]),
        slab([center[0], 2., z - 1.], [half[0], 2., 1.]),
        slab([center[0], 2., b + 1.], [half[0], 2., 1.]),
    ]
}

pub(super) fn terrain_contact(
    obstacle: &super::Obstacle,
    from: Point,
    to: Point,
    margin: f32,
) -> Option<Time> {
    let pose = |p: Point| Pose {
        pivot: vector([f64::from(p[0]), 0., f64::from(p[1])]),
        rotation: [1.into(), 0.into(), 0.into(), 0.into()],
    };
    let path = if margin == 0. {
        Motion::segment(pose(from).pivot, pose(to).pivot)
    } else {
        Motion::new(
            vector([f64::from(margin); 3]),
            vector([0.; 3]),
            pose(from),
            pose(to),
        )
        .unwrap()
    };
    first_contact(&path, &obstacle_motion(obstacle))
}

fn local_obstacles(map: &Map, start: Point, end: Point, reach: f32) -> Vec<Motion> {
    map.obstacles
        .iter()
        .filter(|wall| {
            (0..2).all(|axis| {
                start[axis].min(end[axis]) - reach <= wall.rect.max[axis]
                    && start[axis].max(end[axis]) + reach >= wall.rect.min[axis]
            })
        })
        .map(obstacle_motion)
        .collect()
}

fn local_actors(
    entities: &Entities,
    ignore: Option<u32>,
    start: Point,
    end: Point,
    reach: f32,
) -> Vec<Motion> {
    nearby(entities, ignore, start, end, reach)
        .map(|(_, motion)| motion)
        .collect()
}

fn nearby(
    entities: &Entities,
    ignore: Option<u32>,
    start: Point,
    end: Point,
    reach: f32,
) -> impl Iterator<Item = (u32, Motion)> + '_ {
    entities
        .iter()
        .filter(move |(id, entity)| {
            let body = entity.body();
            let extent = reach + body.shape.turn_radius();
            Some(**id) != ignore
                && body.combat.health.hp > 0
                && (0..2).all(|axis| {
                    body.position[axis] >= start[axis].min(end[axis]) - extent
                        && body.position[axis] <= start[axis].max(end[axis]) + extent
                })
        })
        .map(|(&id, entity)| {
            let body = entity.body();
            (
                id,
                motion(body.shape, body.position, body.yaw, body.position, body.yaw),
            )
        })
}

pub(super) fn overlaps(
    a_shape: Shape,
    a_position: Point,
    a_yaw: f32,
    b_shape: Shape,
    b_position: Point,
    b_yaw: f32,
) -> bool {
    let reach = a_shape.turn_radius() + b_shape.turn_radius() + 0.001;
    if (0..2).any(|axis| (a_position[axis] - b_position[axis]).abs() > reach) {
        return false;
    }
    first_contact(
        &motion(a_shape, a_position, a_yaw, a_position, a_yaw),
        &motion(b_shape, b_position, b_yaw, b_position, b_yaw),
    )
    .is_some()
}

pub(super) fn clear_pose(
    shape: Shape,
    position: Point,
    from_yaw: f32,
    to_yaw: f32,
    map: &Map,
    entities: &Entities,
    ignore: Option<u32>,
) -> bool {
    let moving = motion(shape, position, from_yaw, position, to_yaw);
    let reach = shape.turn_radius() + 0.001;
    local_obstacles(map, position, position, reach)
        .into_iter()
        .chain(local_actors(entities, ignore, position, position, reach))
        .all(|other| !moving.may_overlap(&other) || first_contact(&moving, &other).is_none())
}

pub(super) fn clear_map_pose(shape: Shape, position: Point, yaw: f32, map: &Map) -> bool {
    let pose = motion(shape, position, yaw, position, yaw);
    local_obstacles(map, position, position, shape.turn_radius() + 0.001)
        .iter()
        .all(|other| first_contact(&pose, other).is_none())
}

// Route searches ask whether a straight translation is clear, without needing
// a contact pose. Reject separated boxes and definite crossings before invoking
// the exact solver. Near a face or a graze, retain the original slide test.
struct GroundBox {
    center: [f64; 2],
    axes: [[f64; 2]; 2],
    half: [f64; 2],
}

impl GroundBox {
    fn actor(shape: Shape, position: Point, yaw: f32) -> Self {
        let (sin, cos) = f64::from(yaw).sin_cos();
        let [width, _, length] = shape.half_extents();
        Self {
            center: position.map(f64::from),
            axes: [[cos, -sin], [sin, cos]],
            half: [width, length],
        }
    }

    fn wall(rect: &Rect) -> Self {
        let min = rect.min.map(f64::from);
        let max = rect.max.map(f64::from);
        Self {
            center: std::array::from_fn(|i| (min[i] + max[i]) * 0.5),
            axes: [[1., 0.], [0., 1.]],
            half: std::array::from_fn(|i| (max[i] - min[i]) * 0.5),
        }
    }

    fn clear_path(&self, end: Point, other: &Self) -> Option<bool> {
        let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
        let support = |body: &Self, axis| {
            body.half[0] * dot(body.axes[0], axis).abs()
                + body.half[1] * dot(body.axes[1], axis).abs()
        };
        let start = std::array::from_fn(|i| self.center[i] - other.center[i]);
        let delta = std::array::from_fn(|i| f64::from(end[i]) - self.center[i]);
        // The inner interval must exceed the slide endpoint tolerance on both axes.
        let mut outer = [0_f64, 1_f64];
        let mut inner = outer;
        for axis in self.axes.into_iter().chain(other.axes) {
            let offset = dot(start, axis);
            let speed = dot(delta, axis);
            let radius = support(self, axis) + support(other, axis);
            for (interval, margin) in [(&mut outer, 0.0001), (&mut inner, -0.0001)] {
                let extent = radius + margin;
                if speed.abs() < 1e-12 {
                    if offset.abs() >= extent {
                        interval[1] = -1.;
                    }
                    continue;
                }
                let a = (-extent - offset) / speed;
                let b = (extent - offset) / speed;
                interval[0] = interval[0].max(a.min(b));
                interval[1] = interval[1].min(a.max(b));
            }
            if outer[0] > outer[1] {
                return Some(true);
            }
        }
        (inner[0] < inner[1]).then_some(false)
    }
}

// The outer interval proves separation for the entire translation. Near
// contact, the caller still needs the exact motion and any slide normals.
fn ground_clear(
    shape: Shape,
    yaw: f32,
    from: Point,
    to: Point,
    map: &Map,
    entities: &Entities,
    ignore: Option<u32>,
) -> Option<bool> {
    let body = GroundBox::actor(shape, from, yaw);
    let walls = map.obstacles.iter().map(|wall| GroundBox::wall(&wall.rect));
    let actors = entities.iter().filter_map(|(&id, entity)| {
        let other = entity.body();
        (ignore != Some(id) && other.combat.health.hp > 0)
            .then(|| GroundBox::actor(other.shape, other.position, other.yaw))
    });
    let mut uncertain = false;
    for other in walls.chain(actors) {
        match body.clear_path(to, &other) {
            Some(false) => return Some(false),
            Some(true) => {}
            None => uncertain = true,
        }
    }
    (!uncertain).then_some(true)
}

pub(super) fn clear_step(
    shape: Shape,
    yaw: f32,
    from: Point,
    to: Point,
    map: &Map,
    entities: &Entities,
    ignore: Option<u32>,
) -> bool {
    if let Some(clear) = ground_clear(shape, yaw, from, to, map, entities, ignore) {
        return clear;
    }
    let reach = shape.turn_radius() + 0.001;
    let obstacles = local_obstacles(map, from, to, reach)
        .into_iter()
        .chain(local_actors(entities, ignore, from, to, reach))
        .collect::<Vec<_>>();
    if obstacles.is_empty() {
        return true;
    }
    let moving = motion(shape, from, yaw, to, yaw);
    slide(&moving, &obstacles).is_ok_and(|resolved| {
        [to[0], shape.height / 2., to[1]]
            .iter()
            .enumerate()
            .all(|(axis, target)| {
                (resolved.end[axis].sample() - f64::from(*target)).abs() < 0.00001
            })
    })
}

/// Resolve the full step against the same solid boxes used by weapons.
pub(super) fn move_body(body: &Body, map: &Map, entities: &Entities, delta: Point) -> Point {
    let start = body.position;
    let end = super::shape::add(start, delta);
    if !map.bounds.contains(end, super::RADIUS)
        || (!body.safe_zone_access && map.safe(end))
        || !body.in_pasture(map, end)
    {
        return start;
    }
    if ground_clear(body.shape, body.yaw, start, end, map, entities, None) == Some(true) {
        return end;
    }
    let reach = body.shape.turn_radius() + 0.001;
    let mut obstacles = local_obstacles(map, start, end, reach);
    let walls = obstacles.len();
    obstacles.extend(local_actors(entities, None, start, end, reach));
    if obstacles.is_empty() {
        return end;
    }
    let moving = motion(body.shape, start, body.yaw, end, body.yaw);
    let Ok(result) = slide(&moving, &obstacles) else {
        return start;
    };
    // A blocked push keeps the tangential part of the requested step.
    if result.contacts.iter().any(|&i| i >= walls) {
        let tangent = [
            result.tangent[0].sample() as f32,
            result.tangent[2].sample() as f32,
        ];
        let candidate = super::shape::add(start, tangent);
        if body.clear_step(map, entities, start, candidate) {
            return candidate;
        }
        return start;
    }
    let candidate = contact_position(body, map, entities, &result.end);
    if map.bounds.contains(candidate, super::RADIUS) && body.in_pasture(map, candidate) {
        candidate
    } else {
        start
    }
}

fn toward_start(value: f32, start: f32) -> f32 {
    if value == start {
        return value;
    }
    if value == 0. {
        return f32::from_bits(1).copysign(start);
    }
    let bits = value.to_bits();
    if value.abs() > start.abs() || value.signum() != start.signum() {
        f32::from_bits(bits - 1)
    } else {
        f32::from_bits(bits + 1)
    }
}

// Prefer the coordinate on the approach side, then the other f32 bracketing
// the exact contact. At a rotated face, the two preferred coordinates can
// together place the body inside the obstacle after a slide.
fn contact_coordinates(start: f32, exact: &Scalar) -> [f32; 2] {
    let value = exact.sample() as f32;
    let rounded = Scalar::from_sample(value.into()).unwrap();
    let [lower, upper] = match rounded.cmp(exact) {
        std::cmp::Ordering::Less => [value, toward_start(value, f32::INFINITY)],
        std::cmp::Ordering::Greater => [toward_start(value, f32::NEG_INFINITY), value],
        std::cmp::Ordering::Equal => return [value; 2],
    };
    if start <= lower {
        [lower, upper]
    } else {
        [upper, lower]
    }
}

fn contact_position(body: &Body, map: &Map, entities: &Entities, pivot: &Vector) -> Point {
    let [x, other_x] = contact_coordinates(body.position[0], &pivot[0]);
    let [z, other_z] = contact_coordinates(body.position[1], &pivot[2]);
    let obstacles = nearby_objects(
        map,
        entities,
        body.owner,
        [x, z],
        [other_x, other_z],
        body.shape.turn_radius() + 0.001,
    )
    .collect::<Vec<_>>();
    for candidate in [[x, z], [other_x, z], [x, other_z], [other_x, other_z]] {
        if !map.bounds.contains(candidate, body.shape.radius)
            || (!body.safe_zone_access && map.safe(candidate))
            || !body.in_pasture(map, candidate)
        {
            continue;
        }
        let pose = motion(body.shape, candidate, body.yaw, candidate, body.yaw);
        if obstacles.iter().all(|(_, other)| clear_path(&pose, other)) {
            return candidate;
        }
    }
    body.position
}

pub(super) fn blocking_actors(body: &Body, entities: &Entities, delta: Point) -> Vec<u32> {
    let start = body.position;
    let end = super::shape::add(start, delta);
    let reach = body.shape.turn_radius();
    let moving = motion(body.shape, start, body.yaw, end, body.yaw);
    nearby(entities, body.owner, start, end, reach)
        .filter(|(_, other)| {
            moving.may_overlap(other) && !matches!(first_entry(&moving, other), Ok(None))
        })
        .map(|(id, _)| id)
        .collect()
}

pub(super) fn within_lunge(body: &Body, target: &Body) -> bool {
    let start = body.position;
    let delta = super::shape::sub(target.position, start);
    let distance = delta[0].hypot(delta[1]);
    let reach = super::combat::LUNGE + 0.00001;
    let radius = target.parts.kind().map_or_else(
        || f64::from(target.shape.turn_radius()),
        heavens_physics::skeleton::radius,
    );
    if f64::from(distance) > f64::from(reach + body.shape.turn_radius()) + radius {
        return false;
    }
    let yaw = (-delta[0]).atan2(-delta[1]);
    let end = super::shape::add(
        start,
        super::shape::scale(super::shape::forward(yaw), reach),
    );
    super::weapons::attack_contact(&motion(body.shape, start, yaw, end, yaw), target).is_some()
}

// Intersect the segment with both slabs, including a graze at a corner.
pub(super) fn segment_interval(
    rect: &Rect,
    start: Point,
    end: Point,
    margin: f32,
) -> Option<[f64; 2]> {
    let mut enter = 0_f64;
    let mut exit = 1_f64;
    for axis in 0..2 {
        let min = rect.min[axis] + margin;
        let max = rect.max[axis] - margin;
        let origin = f64::from(start[axis]);
        let delta = f64::from(end[axis]) - origin;
        if delta == 0. {
            if !(min..=max).contains(&start[axis]) {
                return None;
            }
            continue;
        }
        let a = (f64::from(min) - origin) / delta;
        let b = (f64::from(max) - origin) / delta;
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (enter <= exit).then_some([enter, exit])
}

fn forced_destination(body: &Body, map: &Map, end: Point) -> Point {
    let start = body.position;
    let Some([_, mut limit]) = segment_interval(&map.bounds, start, end, body.shape.radius) else {
        return start;
    };
    if !body.safe_zone_access {
        if let Some(pasture) = map.area(AreaKind::Pasture, body.spawn) {
            let Some([_, exit]) = segment_interval(pasture, start, end, 0.) else {
                return start;
            };
            limit = limit.min(exit);
        }
        for area in map.areas.iter().filter(|area| area.kind == AreaKind::Safe) {
            if let Some([enter, _]) = segment_interval(&area.rect, start, end, 0.) {
                limit = limit.min(enter);
            }
        }
    }
    if limit == 1. && (body.safe_zone_access || !map.safe(end)) {
        return end;
    }
    let mut position = std::array::from_fn(|i| {
        let origin = f64::from(start[i]);
        (origin + (f64::from(end[i]) - origin) * limit) as f32
    });
    // Safe areas include their boundary. Stop on the last representable point outside.
    if !body.safe_zone_access && map.safe(position) {
        position = std::array::from_fn(|i| toward_start(position[i], start[i]));
    }
    position
}

pub(super) fn sweep_body(
    body: &Body,
    map: &Map,
    entities: &Entities,
    delta: Point,
) -> (Point, Option<u32>) {
    let destination = forced_destination(body, map, super::shape::add(body.position, delta));
    if ground_clear(
        body.shape,
        body.yaw,
        body.position,
        destination,
        map,
        entities,
        body.owner,
    ) == Some(true)
    {
        return (destination, None);
    }
    let moving = motion(body.shape, body.position, body.yaw, destination, body.yaw);
    let (time, id) = body_limit(body, map, entities, destination, &moving);
    let pivot = moving.pose(&time.exact_value()).pivot;
    (contact_position(body, map, entities, &pivot), id)
}

fn body_limit(
    body: &Body,
    map: &Map,
    entities: &Entities,
    destination: Point,
    moving: &Motion,
) -> (Time, Option<u32>) {
    let mut first: Option<(Time, Option<u32>)> = None;
    let start = body.position;
    let reach = body.shape.turn_radius();
    for (id, other) in nearby_objects(map, entities, body.owner, start, destination, reach) {
        let time = match first_entry(moving, &other) {
            Ok(Some(time)) => time,
            Ok(None) => {
                let Some(t) = first_contact(moving, &other) else {
                    continue;
                };
                if t == Time::at(0.into()) {
                    continue;
                }
                t
            }
            Err(_) => return (Time::at(0.into()), None),
        };
        if first.as_ref().is_none_or(|(current, _)| time < *current) {
            first = Some((time, id));
        }
    }
    first.unwrap_or_else(|| (Time::at(1.into()), None))
}

// Search in XZ first. Walls precede actors so they win ties at the same time.
fn nearby_objects<'a>(
    map: &Map,
    entities: &'a Entities,
    ignore: Option<u32>,
    start: Point,
    end: Point,
    reach: f32,
) -> impl Iterator<Item = (Option<u32>, Motion)> + 'a {
    local_obstacles(map, start, end, reach)
        .into_iter()
        .map(|wall| (None, wall))
        .chain(nearby(entities, ignore, start, end, reach).map(|(id, actor)| (Some(id), actor)))
}

pub(super) struct LungeHit {
    pub guard: bool,
    pub body_contact: bool,
    pub target: u32,
    pub parts: Vec<usize>,
    pub position: [f32; 3],
}

// The collision hull limits displacement. Only a hit on an attached part
// can deal damage, including a limb protruding beyond that hull.
pub(super) fn lunge(
    body: &Body,
    map: &Map,
    entities: &Entities,
    delta: Point,
    tick: u64,
) -> (Point, Option<LungeHit>) {
    let destination = forced_destination(body, map, super::shape::add(body.position, delta));
    let moving = motion(body.shape, body.position, body.yaw, destination, body.yaw);
    let (limit, blocker) = body_limit(body, map, entities, destination, &moving);
    let position = contact_position(
        body,
        map,
        entities,
        &moving.pose(&limit.exact_value()).pivot,
    );
    let contact = attack_contact(map, entities, body.owner, &moving);
    let guard = nearby(
        entities,
        body.owner,
        body.position,
        destination,
        body.shape.turn_radius() + 1.2,
    )
    .filter_map(|(id, _)| {
        let time = super::weapons::lunge_guard(&moving, entities[&id].body(), tick)?;
        (time <= limit).then_some((time, id))
    })
    .min_by(|a, b| a.0.cmp(&b.0));
    if let Some((time, target)) = guard {
        if contact
            .as_ref()
            .is_none_or(|(first, hit)| time < *first || (time == *first && hit.is_some()))
        {
            let parts = contact
                .filter(|(_, hit)| hit.as_ref().is_some_and(|hit| hit.target == target))
                .and_then(|(_, hit)| hit)
                .map(|hit| hit.parts);
            return (
                contact_position(body, map, entities, &moving.pose(&time.exact_value()).pivot),
                Some(LungeHit {
                    target,
                    guard: true,
                    position: moving
                        .center(&time.exact_value())
                        .map(|v| v.sample() as f32),
                    body_contact: parts.is_some(),
                    parts: parts.unwrap_or_default(),
                }),
            );
        }
    }
    let Some((time, Some(hit))) = contact else {
        return (position, None);
    };
    if time <= limit {
        return (
            contact_position(body, map, entities, &moving.pose(&time.exact_value()).pivot),
            Some(hit),
        );
    }
    // The first blocking actor can have a gap between its movement hull
    // and its nearest part. The strike can reach that part without moving
    // the attacker through the hull or striking a second actor behind it.
    (position, (blocker == Some(hit.target)).then_some(hit))
}

// A wall wins an exact tie. Actor order only resolves ties between separate
// targets of a single projectile or lunge. Tied parts of one actor all count.
fn attack_contact(
    map: &Map,
    entities: &Entities,
    ignore: Option<u32>,
    moving: &Motion,
) -> Option<(Time, Option<LungeHit>)> {
    let mut first = map
        .obstacles
        .iter()
        .filter_map(|wall| {
            let wall = obstacle_motion(wall);
            moving
                .may_overlap(&wall)
                .then(|| first_contact(moving, &wall))
                .flatten()
        })
        .min()
        .map(|time| (time, None));
    for (&target, entity) in entities {
        let body = entity.body();
        if Some(target) == ignore || body.combat.health.hp == 0 {
            continue;
        }
        let Some((time, parts)) = super::weapons::attack_contact(moving, body) else {
            continue;
        };
        if first.as_ref().is_none_or(|(earliest, _)| time < *earliest) {
            let position = moving
                .center(&time.exact_value())
                .map(|v| v.sample() as f32);
            first = Some((
                time,
                Some(LungeHit {
                    target,
                    position,
                    parts,
                    guard: false,
                    body_contact: true,
                }),
            ));
        }
    }
    first
}

const PROJECTILE_HALF_SIZE: f64 = 0.01;

fn projectile_hitbox(from: [f32; 3], to: [f32; 3]) -> Motion {
    let pose = |point: [f32; 3]| Pose {
        pivot: vector(point.map(f64::from)),
        rotation: [1.into(), 0.into(), 0.into(), 0.into()],
    };
    // A 2 cm cube translates along the segment with its center at the pivot.
    Motion::new(
        vector([PROJECTILE_HALF_SIZE; 3]),
        vector([0.; 3]),
        pose(from),
        pose(to),
    )
    .expect("valid projectile box")
}

pub(super) struct ProjectileContact {
    pub fraction: f32,
    pub target: Option<u32>,
    pub parts: Vec<usize>,
    pub surface: ImpactSurface,
}

// Ground and map edges use the projectile center and win ties with box contacts.
fn boundary_contact(map: &Map, from: [f32; 3], to: [f32; 3]) -> Option<ProjectileContact> {
    let mut first = (to[1] <= 0. && from[1] > 0.).then(|| ProjectileContact {
        fraction: from[1] / (from[1] - to[1]),
        target: None,
        parts: Vec::new(),
        surface: ImpactSurface::Ground,
    });
    for axis in [0, 2] {
        let delta = to[axis] - from[axis];
        if delta == 0. {
            continue;
        }
        let edge = if delta > 0. {
            map.bounds.max[axis / 2]
        } else {
            map.bounds.min[axis / 2]
        };
        let fraction = (edge - from[axis]) / delta;
        if (0. ..=first.as_ref().map_or(1., |contact| contact.fraction)).contains(&fraction) {
            first = Some(ProjectileContact {
                fraction,
                target: None,
                parts: Vec::new(),
                surface: ImpactSurface::Edge,
            });
        }
    }
    first
}

/// A contact at fraction 1 is a hit at the endpoint. None means open flight.
pub(super) fn projectile_contact(
    map: &Map,
    entities: &Entities,
    source: u32,
    from: [f32; 3],
    to: [f32; 3],
) -> Option<ProjectileContact> {
    let hitbox = projectile_hitbox(from, to);
    let boundary = boundary_contact(map, from, to);
    if let Some((time, hit)) = attack_contact(map, entities, Some(source), &hitbox) {
        let fraction = time.exact_value().sample() as f32;
        if boundary
            .as_ref()
            .is_none_or(|edge| fraction < edge.fraction)
        {
            let (target, parts, surface) = hit
                .map_or((None, Vec::new(), ImpactSurface::Obstacle), |hit| {
                    (Some(hit.target), hit.parts, ImpactSurface::Entity)
                });
            return Some(ProjectileContact {
                fraction,
                target,
                parts,
                surface,
            });
        }
    }
    boundary
}
