use super::{
    entity::{Body, Entities},
    shape::{Point, Shape},
    Map,
};
use heavens_physics::{first_contact, first_entry, slide, Motion, Pose, Scalar, Time, Vector};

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

fn obstacle_motion(obstacle: &super::Obstacle) -> Motion {
    let center = [
        f64::from((obstacle.rect.min[0] + obstacle.rect.max[0]) / 2.),
        f64::from(obstacle.height / 2.),
        f64::from((obstacle.rect.min[1] + obstacle.rect.max[1]) / 2.),
    ];
    let half = [
        f64::from((obstacle.rect.max[0] - obstacle.rect.min[0]) / 2.),
        f64::from(obstacle.height / 2.),
        f64::from((obstacle.rect.max[1] - obstacle.rect.min[1]) / 2.),
    ];
    let pose = Pose {
        pivot: vector(center),
        rotation: [1.into(), 0.into(), 0.into(), 0.into()],
    };
    Motion::new(vector(half), vector([0.; 3]), pose.clone(), pose).expect("valid terrain box")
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
        .all(|other| first_contact(&moving, &other).is_none())
}

pub(super) fn clear_map_pose(shape: Shape, position: Point, yaw: f32, map: &Map) -> bool {
    let pose = motion(shape, position, yaw, position, yaw);
    local_obstacles(map, position, position, shape.turn_radius() + 0.001)
        .iter()
        .all(|other| first_contact(&pose, other).is_none())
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
    let moving = motion(shape, from, yaw, to, yaw);
    let reach = shape.turn_radius() + 0.001;
    let obstacles = local_obstacles(map, from, to, reach)
        .into_iter()
        .chain(local_actors(entities, ignore, from, to, reach))
        .collect::<Vec<_>>();
    slide(&moving, &obstacles).is_ok_and(|resolved| {
        [to[0], shape.height / 2., to[1]]
            .iter()
            .enumerate()
            .all(|(axis, target)| {
                (resolved.end[axis].sample() - f64::from(*target)).abs() < 0.00001
            })
    })
}

/// Move on the world XZ plane with exact 3D box sweeps. Resolving each axis
/// through the same contact solver preserves wall sliding.
pub(super) fn move_body(
    body: &Body,
    map: &Map,
    entities: &Entities,
    delta: Point,
    ignore: Option<u32>,
) -> Point {
    let mut position = body.position;
    for axis in 0..2 {
        let mut destination = position;
        destination[axis] += delta[axis];
        if !map.bounds.contains(destination, super::RADIUS) || !body.can_occupy(map, destination) {
            continue;
        }
        let moving = motion(body.shape, position, body.yaw, destination, body.yaw);
        let reach = body.shape.turn_radius() + 0.001;
        let obstacles = local_obstacles(map, position, destination, reach)
            .into_iter()
            .chain(local_actors(entities, ignore, position, destination, reach))
            .collect::<Vec<_>>();
        let Ok(resolved) = slide(&moving, &obstacles) else {
            continue;
        };
        let candidate = contact_position(position, &resolved.end);
        if resolved.contacts.is_empty()
            && map.bounds.contains(candidate, super::RADIUS)
            && body.can_occupy(map, candidate)
        {
            position = candidate;
        }
    }
    position
}

// A rounded position must stay on the approach side of the contact plane.
fn contact_position(start: Point, pivot: &Vector) -> Point {
    std::array::from_fn(|i| {
        let exact = &pivot[2 * i];
        let value = exact.sample() as f32;
        let rounded = Scalar::from_sample(value.into()).unwrap();
        if (value > start[i] && rounded > *exact) || (value < start[i] && rounded < *exact) {
            // Adjacent representable value toward the starting coordinate.
            let bits = value.to_bits();
            if value == 0. {
                f32::from_bits(1).copysign(start[i])
            } else if value.abs() > start[i].abs() || value.signum() != start[i].signum() {
                f32::from_bits(bits - 1)
            } else {
                f32::from_bits(bits + 1)
            }
        } else {
            value
        }
    })
}

pub(super) fn blocking_actors(body: &Body, entities: &Entities, delta: Point) -> Vec<u32> {
    let start = body.position;
    let end = super::shape::add(start, delta);
    let reach = body.shape.turn_radius();
    let moving = motion(body.shape, start, body.yaw, end, body.yaw);
    nearby(entities, body.owner, start, end, reach)
        .filter(|(_, other)| !matches!(first_entry(&moving, other), Ok(None)))
        .map(|(id, _)| id)
        .collect()
}

pub(super) fn sweep_body(
    body: &Body,
    map: &Map,
    entities: &Entities,
    delta: Point,
) -> (Point, Option<u32>) {
    let destination = [body.position[0] + delta[0], body.position[1] + delta[1]];
    let moving = motion(body.shape, body.position, body.yaw, destination, body.yaw);
    let mut first: Option<(Time, Option<u32>)> = None;
    let start = body.position;
    let reach = body.shape.turn_radius();
    for (id, other) in local_obstacles(map, start, destination, reach)
        .into_iter()
        .map(|motion| (None, motion))
        .chain(
            nearby(entities, body.owner, start, destination, reach)
                .map(|(id, motion)| (Some(id), motion)),
        )
    {
        let time = match first_entry(&moving, &other) {
            Ok(Some(time)) => time,
            Ok(None) => {
                let Some(t) = first_contact(&moving, &other) else {
                    continue;
                };
                if t == Time::at(0.into()) {
                    continue;
                }
                t
            }
            Err(_) => return (body.position, None),
        };
        if first.as_ref().is_none_or(|(current, _)| time < *current) {
            first = Some((time, id));
        }
    }
    first.map_or((destination, None), |(time, id)| {
        let pivot = moving.pose(&time.exact_value()).pivot;
        (contact_position(body.position, &pivot), id)
    })
}

pub(super) fn projectile_contact(
    map: &Map,
    entities: &Entities,
    source: u32,
    from: [f32; 3],
    to: [f32; 3],
) -> (Option<f32>, Option<u32>) {
    let pose = |point: [f32; 3]| Pose {
        pivot: vector(point.map(f64::from)),
        rotation: [1.into(), 0.into(), 0.into(), 0.into()],
    };
    let moving = Motion::new(vector([0.01; 3]), vector([0.; 3]), pose(from), pose(to))
        .expect("valid projectile box");
    let mut first: Option<(Time, Option<u32>)> = None;
    let start = [from[0], from[2]];
    let destination = [to[0], to[2]];
    let reach = 0.01;
    for (id, other) in local_obstacles(map, start, destination, reach)
        .into_iter()
        .map(|motion| (None, motion))
        .chain(
            nearby(entities, Some(source), start, destination, reach)
                .map(|(id, motion)| (Some(id), motion)),
        )
    {
        let Some(time) = first_contact(&moving, &other) else {
            continue;
        };
        if first.as_ref().is_none_or(|(current, _)| time < *current) {
            first = Some((time, id));
        }
    }
    first.map_or((None, None), |(time, id)| {
        (Some(time.exact_value().sample() as f32), id)
    })
}
