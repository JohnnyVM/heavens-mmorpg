//! The browser and the server evaluate the same joint transforms.
//! Collision queries use continuous box motions between the two poses.
use crate::{Arm, Motion, Pose, Scalar, WeaponPose};
use serde::Deserialize;
use std::collections::HashSet;
use std::f64::consts::FRAC_PI_2;
use std::sync::LazyLock;

type Point = [f64; 3];
type Rotation = [f64; 4];
const IDENTITY: Rotation = [0., 0., 0., 1.];
const ARM_LENGTH: f64 = 0.34;
const JOINTS: usize = 11;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Adventurer,
    Cockroach,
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
    /// World shoulder, elbow, grip, and blade quaternion in WXYZ order.
    pub weapon: Option<(Point, Point, Point, Rotation)>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    parts: Vec<Part>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    pub name: String,
    pub max_hp_percent: u32,
    pub on_zero: Response,
    boxes: Vec<Hitbox>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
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

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Hitbox {
    joint: usize,
    offset: Point,
    half: Point,
}

fn parse(source: &str, kind: Kind) -> Result<Definition, String> {
    let definition: Definition = serde_json::from_str(source).map_err(|error| error.to_string())?;
    let (parts, joints) = match kind {
        Kind::Adventurer => (6, JOINTS),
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
    match kind {
        Kind::Adventurer => &ADVENTURER.parts,
        Kind::Cockroach => &COCKROACH.parts,
    }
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
    match kind {
        Kind::Adventurer => *ADVENTURER,
        Kind::Cockroach => *COCKROACH,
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
    let pull = if side < 0. {
        0.
    } else {
        0.24 + 0.35 * strength
    };
    let mut grip = rotate(rotation, [-0.06, -0.05, -0.60 + pull]);
    grip[1] += 0.44;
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
    let weapon = input.weapon.filter(|_| input.gear == 0. && !input.bow);
    let turn = weapon.map_or(0., |(shoulder, _, _, _)| {
        let [x, _, z] = root.local(shoulder);
        (-z).atan2(x)
    });
    joints[0] = Joint {
        position: [
            0.,
            0.92 + if weapon.is_some() {
                0.
            } else {
                0.04 * swing.abs()
            },
            0.,
        ],
        rotation: axis(1, turn),
    };
    let torso = root.child(joints[0]);
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let step = side * swing;
        let hip = 7 + i * 2;
        joints[hip] = Joint {
            position: [side * 0.1, 0.86, 0.],
            rotation: axis(0, step * 0.45),
        };
        joints[hip + 1] = Joint {
            position: [0., -0.4, 0.],
            rotation: axis(0, -step.max(0.) * 0.58),
        };
        let shoulder = [side * 0.2, 0.44, 0.];
        let arm = 1 + i * 3;
        let mut bones = [
            Joint {
                position: shoulder,
                rotation: multiply(axis(0, 0.8 - 0.2 * step), axis(2, side * 0.06)),
            },
            Joint {
                position: [0., -ARM_LENGTH, 0.],
                rotation: axis(0, 0.52 + 0.1 * step.abs()),
            },
            Joint {
                position: [0., -ARM_LENGTH, 0.],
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
        } else if input.bow {
            bones = bow_arm(shoulder, side, input.draw);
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
