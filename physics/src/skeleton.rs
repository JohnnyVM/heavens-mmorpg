//! The browser and the server evaluate the same joint transforms.
//! Collision queries use continuous box motions between the two poses.
use crate::{Arm, Motion, Pose, Scalar, WeaponPose};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::f64::consts::FRAC_PI_2;
use std::sync::LazyLock;

type Point = [f64; 3];
type Rotation = [f64; 4];
const IDENTITY: Rotation = [0., 0., 0., 1.];
pub const ARM_LENGTH: f64 = 0.34;
const JOINTS: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Adventurer,
    Cockroach,
    Goblin,
}

impl Kind {
    pub fn scale(self) -> f64 {
        match self {
            Self::Goblin => 1.2 / 1.77,
            Self::Adventurer | Self::Cockroach => 1.,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftHand {
    #[default]
    Relaxed,
    Raised,
    Support,
    Occupied,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub root: Point,
    pub yaw: f64,
    pub distance: f64,
    pub speed: f64,
    pub gear: f64,
    pub draw: [f64; 3],
    pub bow: bool,
    pub left_hand: LeftHand,
    /// World shoulder, elbow, grip, and blade quaternion in WXYZ order.
    pub weapon: Option<(Point, Point, Point, Rotation)>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    parts: Vec<Part>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub max_hp_percent: u32,
    pub on_zero: Response,
    boxes: Vec<Hitbox>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Response {
    Stop,
    BlockAttacks,
    Disable,
    HalveSpeed,
    Remove,
}

impl Part {
    pub fn max_hp(&self, actor_max: u32) -> u32 {
        (u64::from(actor_max) * u64::from(self.max_hp_percent)).div_ceil(100) as u32
    }

    pub fn response(&self, hp: u32) -> Option<Response> {
        (hp == 0).then_some(self.on_zero)
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hitbox {
    joint: usize,
    offset: Point,
    half: Point,
}

fn parse(source: &str, kind: Kind) -> Result<Definition, String> {
    let definition: Definition = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let (parts, joints) = match kind {
        Kind::Adventurer | Kind::Goblin => (6, JOINTS),
        Kind::Cockroach => (7, 7),
    };
    let mut names = HashSet::new();
    let mut covered = HashSet::new();
    for part in &definition.parts {
        if part.name.trim().is_empty()
            || !names.insert(&part.name)
            || !(1..=100).contains(&part.max_hp_percent)
            || part.boxes.is_empty()
        {
            return Err(format!("invalid skeleton part {}", part.name));
        }
        for shape in &part.boxes {
            if shape.joint >= joints
                || shape.offset.iter().any(|v| !v.is_finite())
                || shape.half.iter().any(|v| !v.is_finite() || *v <= 0.)
            {
                return Err(format!("invalid hitbox for {}", part.name));
            }
            covered.insert(shape.joint);
        }
    }
    if names.len() != parts || covered.len() != joints {
        return Err("incomplete skeleton".into());
    }
    Ok(definition)
}

pub fn parts(kind: Kind) -> &'static [Part] {
    static ADVENTURER: LazyLock<Definition> = LazyLock::new(|| {
        parse(
            include_str!("../../resources/skeletons/adventurer.json"),
            Kind::Adventurer,
        )
        .expect("invalid adventurer skeleton")
    });
    static COCKROACH: LazyLock<Definition> = LazyLock::new(|| {
        parse(
            include_str!("../../resources/skeletons/cockroach.json"),
            Kind::Cockroach,
        )
        .expect("invalid cockroach skeleton")
    });
    static GOBLIN: LazyLock<Definition> = LazyLock::new(|| {
        let mut definition = ADVENTURER.clone();
        let scale = Kind::Goblin.scale();
        for shape in definition.parts.iter_mut().flat_map(|part| &mut part.boxes) {
            shape.offset = shape.offset.map(|v| v * scale);
            shape.half = shape.half.map(|v| v * scale);
        }
        definition
    });
    match kind {
        Kind::Adventurer => &ADVENTURER.parts,
        Kind::Cockroach => &COCKROACH.parts,
        Kind::Goblin => &GOBLIN.parts,
    }
}

/// Match a swept box to the part that owns it and its index within that part.
pub fn hitbox_part(kind: Kind, mut index: usize) -> (usize, usize) {
    for (part_index, part) in parts(kind).iter().enumerate() {
        if index < part.boxes.len() {
            return (part_index, index);
        }
        index -= part.boxes.len();
    }
    unreachable!("hitbox index outside the skeleton definition")
}

fn length(v: Point) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}

/// Horizontal reach of all joint pivots plus the furthest box corner.
pub fn radius(kind: Kind) -> f64 {
    static ADVENTURER: LazyLock<f64> =
        LazyLock::new(|| bound(Kind::Adventurer, 0.2 + 2. * ARM_LENGTH));
    static COCKROACH: LazyLock<f64> =
        LazyLock::new(|| bound(Kind::Cockroach, 0.15_f64.hypot(0.15)));
    static GOBLIN: LazyLock<f64> =
        LazyLock::new(|| bound(Kind::Goblin, (0.2 + 2. * ARM_LENGTH) * Kind::Goblin.scale()));
    match kind {
        Kind::Adventurer => *ADVENTURER,
        Kind::Cockroach => *COCKROACH,
        Kind::Goblin => *GOBLIN,
    }
}

fn bound(kind: Kind, reach: f64) -> f64 {
    let corner = parts(kind)
        .iter()
        .flat_map(|part| &part.boxes)
        .map(|shape| length(shape.offset) + length(shape.half))
        .fold(0., f64::max);
    reach + corner
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}

fn axis(index: usize, angle: f64) -> Rotation {
    let (sin, cos) = (angle / 2.).sin_cos();
    let mut rotation = [0., 0., 0., cos];
    rotation[index] = sin;
    rotation
}

fn inverse([x, y, z, w]: Rotation) -> Rotation {
    [-x, -y, -z, w]
}

fn multiply([x, y, z, w]: Rotation, [a, b, c, d]: Rotation) -> Rotation {
    [
        w * a + x * d + y * c - z * b,
        w * b - x * c + y * d + z * a,
        w * c + x * b - y * a + z * d,
        w * d - x * a - y * b - z * c,
    ]
}

fn rotate(q: Rotation, [x, y, z]: Point) -> Point {
    let [a, b, c, _] = multiply(multiply(q, [x, y, z, 0.]), inverse(q));
    [a, b, c]
}

fn down_to([x, y, z]: Point) -> Rotation {
    let w = x.hypot(y).hypot(z) - y;
    let norm = w.hypot(x).hypot(z);
    if norm < 1e-12 {
        return [1., 0., 0., 0.];
    }
    [-z / norm, 0., x / norm, w / norm]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub position: Point,
    /// Local orientation in XYZW order.
    pub rotation: Rotation,
}

impl Joint {
    const IDENTITY: Self = Self {
        position: [0.; 3],
        rotation: IDENTITY,
    };

    fn child(self, local: Self) -> Self {
        let offset = rotate(self.rotation, local.position);
        Self {
            position: std::array::from_fn(|i| self.position[i] + offset[i]),
            rotation: multiply(self.rotation, local.rotation),
        }
    }

    fn local(self, world: Point) -> Point {
        rotate(inverse(self.rotation), sub(world, self.position))
    }
}

fn limb(shoulder: Point, elbow: Point, grip: Point, hand: Rotation) -> [Joint; 3] {
    let upper = sub(elbow, shoulder);
    let lower = sub(grip, elbow);
    let shoulder_rotation = down_to(upper);
    let elbow_rotation = down_to(rotate(inverse(shoulder_rotation), lower));
    let wrist = inverse(multiply(shoulder_rotation, elbow_rotation));
    [
        Joint {
            position: shoulder,
            rotation: shoulder_rotation,
        },
        Joint {
            position: [0., -length(upper), 0.],
            rotation: elbow_rotation,
        },
        Joint {
            position: [0., -length(lower), 0.],
            rotation: multiply(wrist, hand),
        },
    ]
}

fn bow_arm(shoulder: Point, side: f64, draw: Point) -> [Joint; 3] {
    let [strength, offset, pitch] = draw;
    let rotation = multiply(axis(1, offset), axis(0, pitch));
    let forward = rotate(rotation, [0., 0., -1.]);
    let origin = [-0.06, 0.39, 0.];
    let pull = 0.24 + 0.35 * strength;
    // Intersect the aim ray with each arm's reach sphere. Both hands
    // must use the same bow position, even at extreme yaw and pitch.
    let reach = |x| {
        let delta = sub(origin, [x, 0.44, 0.]);
        let along = delta.iter().zip(forward).map(|(a, b)| a * b).sum::<f64>();
        ((2. * ARM_LENGTH).powi(2) - length(delta).powi(2) + along.powi(2)).sqrt() - along
    };
    let depth = 0.6_f64.min(reach(-0.2)).min(reach(0.2) + pull);
    let distance = if side < 0. { depth } else { depth - pull };
    let grip = std::array::from_fn(|i| origin[i] + distance * forward[i]);
    let arm = Arm {
        upper_length: ARM_LENGTH,
        forearm_length: ARM_LENGTH,
        bend_direction: [0., -1., 0.],
    };
    let pose = arm
        .solve(
            shoulder,
            &WeaponPose {
                grip,
                rotation: [1., 0., 0., 0.],
            },
        )
        .expect("bow grip within reach");
    limb(shoulder, pose.elbow, grip, rotation)
}

fn raised_arm(
    shoulder: Point,
    torso: Joint,
    weapon: Option<(Point, Point, Point, Rotation)>,
    scale: f64,
) -> [Joint; 3] {
    let mut grip = [-0.14, 0.51, -0.36].map(|v| v * scale);
    let mut hand = axis(0, -0.95);
    if let Some((_, _, primary, [w, x, y, z])) = weapon {
        let blade = multiply(inverse(torso.rotation), [x, y, z, w]);
        let offset = rotate(blade, [0., 0., 0.115]);
        let primary = torso.local(primary);
        let support = std::array::from_fn(|i| primary[i] + offset[i]);
        let reach = 2. * ARM_LENGTH * scale;
        // Stay on the handle while reachable. As the swing moves beyond
        // reach, ease the free hand back toward its raised position.
        let excess = ((length(sub(support, shoulder)) - reach) / (0.22 * scale)).clamp(0., 1.);
        let release = excess * excess * (3. - 2. * excess);
        grip = std::array::from_fn(|i| support[i] + release * (grip[i] - support[i]));
        let delta = sub(grip, shoulder);
        let scale = (reach / length(delta)).min(1.);
        grip = std::array::from_fn(|i| shoulder[i] + delta[i] * scale);
        let wrist = multiply(blade, axis(0, -FRAC_PI_2));
        let sign = if hand.iter().zip(wrist).map(|(a, b)| a * b).sum::<f64>() < 0. {
            -1.
        } else {
            1.
        };
        hand = std::array::from_fn(|i| wrist[i] * sign * (1. - release) + hand[i] * release);
        let norm = hand.iter().map(|v| v * v).sum::<f64>().sqrt();
        hand = hand.map(|v| v / norm);
    }
    let arm = Arm {
        upper_length: ARM_LENGTH * scale,
        forearm_length: ARM_LENGTH * scale,
        bend_direction: [-0.55, -1., 0.],
    };
    let elbow = arm
        .solve(
            shoulder,
            &WeaponPose {
                grip,
                rotation: [1., 0., 0., 0.],
            },
        )
        .expect("raised hand within reach")
        .elbow;
    limb(shoulder, elbow, grip, hand)
}

pub fn pose(kind: Kind, input: Input) -> [Joint; JOINTS] {
    let mut joints = [Joint::IDENTITY; JOINTS];
    let swing = (input.distance * 2.5).sin() * (input.speed / 3.).clamp(0., 1.);
    if kind == Kind::Cockroach {
        for (i, joint) in joints[..6].iter_mut().enumerate() {
            let side = if i < 3 { -1. } else { 1. };
            let phase = if i % 2 == 0 { 1. } else { -1. };
            *joint = Joint {
                position: [side * 0.15, 0.16, (i as f64 % 3. - 1.) * 0.15],
                rotation: axis(1, phase * 0.32 * swing),
            };
        }
        return joints;
    }
    let root = Joint {
        position: input.root,
        rotation: axis(1, input.yaw),
    };
    let scale = kind.scale();
    let bow = kind == Kind::Adventurer && input.bow;
    let weapon = input.weapon.filter(|_| input.gear == 0. && !bow);
    let turn = weapon.map_or(0., |(shoulder, _, _, _)| {
        let [x, _, z] = root.local(shoulder);
        (-z).atan2(x)
    });
    joints[0] = Joint {
        position: [
            0.,
            (0.92
                + if weapon.is_some() {
                    0.
                } else {
                    0.04 * swing.abs()
                })
                * scale,
            0.,
        ],
        rotation: axis(1, turn),
    };
    let torso = root.child(joints[0]);
    // Plant the lead foot ahead of the rear foot and flex both knees.
    // Walking progressively replaces the planted stance with the stride.
    let planted = if matches!(input.left_hand, LeftHand::Support | LeftHand::Raised) {
        (1. - input.speed / 3.).clamp(0., 1.)
    } else {
        0.
    };
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let step = side * swing;
        let hip = 7 + i * 2;
        joints[hip] = Joint {
            position: [
                side * (0.1 + 0.018 * planted) * scale,
                (0.86 - 0.021 * planted) * scale,
                // Keep the leading boot inside the movement collider.
                if i == 0 { 0. } else { 0.066 * planted * scale },
            ],
            rotation: multiply(
                axis(2, side * 0.105 * planted),
                axis(0, step * 0.45 + (0.15 - side * 0.05) * planted),
            ),
        };
        joints[hip + 1] = Joint {
            position: [0., -0.4 * scale, 0.],
            rotation: axis(0, -step.max(0.) * 0.58 - 0.31 * planted),
        };
        let shoulder = [side * 0.2 * scale, 0.44 * scale, 0.];
        let arm = 1 + i * 3;
        let mut bones = [
            Joint {
                position: shoulder,
                rotation: multiply(axis(0, 0.8 - 0.2 * step), axis(2, side * 0.06)),
            },
            Joint {
                position: [0., -ARM_LENGTH * scale, 0.],
                rotation: axis(0, 0.52 + 0.1 * step.abs()),
            },
            Joint {
                position: [0., -ARM_LENGTH * scale, 0.],
                rotation: axis(0, -FRAC_PI_2),
            },
        ];
        if input.gear != 0. {
            let stow = if input.gear < 0. {
                -input.gear
            } else {
                1. - input.gear
            };
            bones[0].rotation = multiply(axis(0, 0.8 - stow), axis(2, side * 0.06));
            bones[1].rotation = axis(0, 0.52 + 0.9 * stow);
        } else if bow {
            bones = bow_arm(shoulder, side, input.draw);
        } else if i == 0 && matches!(input.left_hand, LeftHand::Support | LeftHand::Raised) {
            let support = (input.left_hand == LeftHand::Support)
                .then_some(weapon)
                .flatten();
            bones = raised_arm(shoulder, torso, support, scale);
        } else if let Some((pivot, elbow, grip, [w, x, y, z])) = weapon.filter(|_| i == 1) {
            let hand = multiply(
                multiply(inverse(torso.rotation), [x, y, z, w]),
                axis(0, -FRAC_PI_2),
            );
            bones = limb(
                torso.local(pivot),
                torso.local(elbow),
                torso.local(grip),
                hand,
            );
        } else if i != 0 || input.left_hand == LeftHand::Relaxed {
            bones[0].rotation = multiply(axis(0, -0.34 * step), axis(2, side * 0.07));
            bones[1].rotation = axis(0, 0.16 + 0.05 * step.abs());
            bones[2].rotation = axis(0, -FRAC_PI_2);
        }
        joints[arm..arm + 3].copy_from_slice(&bones);
    }
    joints
}

fn world(kind: Kind, input: Input) -> [Joint; JOINTS] {
    let root = Joint {
        position: input.root,
        rotation: axis(1, input.yaw),
    };
    let mut joints = pose(kind, input);
    if kind == Kind::Cockroach {
        for joint in &mut joints {
            *joint = root.child(*joint);
        }
    } else {
        for (i, parent) in [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(0),
            Some(4),
            Some(5),
            None,
            Some(7),
            None,
            Some(9),
        ]
        .into_iter()
        .enumerate()
        {
            joints[i] = parent.map_or(root, |index| joints[index]).child(joints[i]);
        }
    }
    joints
}

fn exact<const N: usize>(values: [f64; N]) -> [Scalar; N] {
    values.map(|v| Scalar::from_sample(v).expect("finite skeleton transform"))
}

fn endpoint(joint: Joint) -> Pose {
    let [x, y, z, w] = joint.rotation;
    Pose {
        pivot: exact(joint.position),
        rotation: exact([w, x, y, z]),
    }
}

/// One continuous segment per box, with linear pivots and normalized
/// quaternion interpolation. The offset rotates about its joint.
pub fn boxes(kind: Kind, start: Input, end: Input) -> Vec<Motion> {
    let from = world(kind, start);
    let to = world(kind, end);
    parts(kind)
        .iter()
        .flat_map(|part| &part.boxes)
        .map(|shape| {
            let a = from[shape.joint];
            let mut b = to[shape.joint];
            let dot = a
                .rotation
                .iter()
                .zip(b.rotation)
                .map(|(x, y)| x * y)
                .sum::<f64>();
            if dot < 0. {
                b.rotation = b.rotation.map(|v| -v);
            }
            Motion::new(
                exact(shape.half),
                exact(shape.offset),
                endpoint(a),
                endpoint(b),
            )
            .expect("valid hitbox motion")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::first_contact;

    #[test]
    fn both_hands_follow_the_same_bow_at_every_aim_extreme() {
        for offset in [-std::f64::consts::PI, -1.5, 0., 1.5, std::f64::consts::PI] {
            for pitch in [-1.5, 0., 1.5] {
                for strength in [0., 0.5, 1.] {
                    let input = Input {
                        bow: true,
                        draw: [strength, offset, pitch],
                        speed: 4.5,
                        distance: 0.6,
                        ..Input::default()
                    };
                    let joints = world(Kind::Adventurer, input);
                    let nock = joints[3].child(Joint {
                        position: [0., 0., 0.24 + 0.35 * strength],
                        rotation: IDENTITY,
                    });
                    assert!(length(sub(nock.position, joints[6].position)) < 1e-10);
                    for (shoulder, elbow, hand) in [(1, 2, 3), (4, 5, 6)] {
                        for (a, b) in [(shoulder, elbow), (elbow, hand)] {
                            let distance = length(sub(joints[a].position, joints[b].position));
                            assert!((distance - ARM_LENGTH).abs() < 1e-10);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_walking_swordsman_keeps_the_grip_and_moves_both_legs() {
        let input = Input {
            root: [4., 0., -3.],
            yaw: 0.7,
            distance: 0.6,
            speed: 4.5,
            weapon: Some((
                [4.2, 1.36, -3.],
                [4.2, 1.1, -3.2],
                [4.2, 1.2, -3.48],
                [1., 0., 0., 0.],
            )),
            ..Input::default()
        };
        let joints = world(Kind::Adventurer, input);
        assert!(length(sub(joints[6].position, input.weapon.unwrap().2)) < 1e-10);
        let local = pose(Kind::Adventurer, input);
        assert!(local[7].rotation[0] < 0. && local[9].rotation[0] > 0.);
    }

    #[test]
    fn goblin_joints_and_hitboxes_share_the_same_scale() {
        let input = Input {
            distance: 0.6,
            speed: 3.,
            ..Default::default()
        };
        let scale = Kind::Goblin.scale();
        let adult = pose(Kind::Adventurer, input);
        let goblin = pose(Kind::Goblin, input);
        for (a, g) in adult.iter().zip(goblin) {
            assert_eq!(g.position, a.position.map(|p| p * scale));
            assert_eq!(g.rotation, a.rotation);
        }
        let boxes = boxes(Kind::Goblin, Input::default(), Input::default());
        let point = |height| {
            let p = exact([0., height, 0.]);
            Motion::segment(p.clone(), p)
        };
        assert!(first_contact(&boxes[1], &point(1.07)).is_some());
        assert!(boxes
            .iter()
            .all(|shape| first_contact(shape, &point(1.21)).is_none()));
        assert_eq!(parts(Kind::Goblin)[1].max_hp(60), 30);
    }

    #[test]
    fn hitbox_contacts_are_continuous_between_clear_endpoints() {
        let start = Input {
            root: [-1., 0., 0.],
            ..Input::default()
        };
        let end = Input {
            root: [1., 0., 0.],
            ..start
        };
        let point = Motion::segment(exact([0., 1.13, 0.]), exact([0., 1.13, 0.]));
        let torso = &boxes(Kind::Adventurer, start, end)[0];
        let hit = first_contact(torso, &point).unwrap();
        assert!(hit > crate::Time::at(0.into()) && hit < crate::Time::at(1.into()));
        for input in [start, end] {
            assert!(first_contact(&boxes(Kind::Adventurer, input, input)[0], &point).is_none());
        }
    }

    #[test]
    fn configuration_validates_part_health_responses_and_joint_references() {
        let source = include_str!("../../resources/skeletons/cockroach.json");
        let parts = parts(Kind::Cockroach);
        assert_eq!(parts.len(), 7);
        assert_eq!(parts[1].max_hp(60), 15);
        assert_eq!(parts[1].response(0), Some(Response::Remove));
        assert_eq!(parts[1].response(1), None);
        assert_eq!(parts[0].response(0), Some(Response::Stop));
        for invalid in [
            source.replace("\"joint\": 6", "\"joint\": 7"),
            source.replace("\"max_hp_percent\": 25", "\"max_hp_percent\": 0"),
            source.replace("\"remove\"", "\"unknown\""),
            source.replace("left_front", "left_back"),
        ] {
            assert!(parse(&invalid, Kind::Cockroach).is_err());
        }
    }
}
