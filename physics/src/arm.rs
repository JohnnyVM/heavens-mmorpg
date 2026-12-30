use crate::WeaponPose;
use std::array;

type Point = [f64; 3];

/// Two rigid arm segments. The bend direction points toward the preferred
/// elbow side in world space, independently of weapon orientation.
pub struct Arm {
    pub upper_length: f64,
    pub forearm_length: f64,
    pub bend_direction: Point,
}

#[derive(Debug, PartialEq)]
pub struct ArmPose {
    pub shoulder: Point,
    pub elbow: Point,
    pub wrist: Point,
    pub wrist_rotation: [f64; 4],
}

fn length(v: Point) -> f64 {
    v[0].hypot(v[1]).hypot(v[2])
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn perpendicular(v: Point, axis: Point) -> Point {
    let along = dot(v, axis);
    array::from_fn(|i| v[i] - along * axis[i])
}

impl Arm {
    /// Solve the shoulder-elbow-wrist triangle at the supplied weapon pose.
    /// An unreachable grip is reported instead of moving the weapon.
    pub fn solve(&self, shoulder: Point, weapon: &WeaponPose) -> Result<ArmPose, &'static str> {
        let upper = self.upper_length;
        let lower = self.forearm_length;
        if ![upper, lower].iter().all(|l| l.is_finite() && *l > 0.0)
            || !self
                .bend_direction
                .iter()
                .chain(&shoulder)
                .chain(&weapon.grip)
                .chain(&weapon.rotation)
                .all(|x| x.is_finite())
        {
            return Err("invalid arm or pose");
        }
        let delta = array::from_fn(|i| weapon.grip[i] - shoulder[i]);
        let distance = length(delta);
        let reach = upper + lower;
        let tolerance = 8.0 * f64::EPSILON * reach;
        if !distance.is_finite()
            || !reach.is_finite()
            || distance > reach + tolerance
            || distance + tolerance < (upper - lower).abs()
        {
            return Err("unreachable grip");
        }

        // At full fold the axis is undefined. Preserve the bend direction.
        let axis = if distance == 0.0 {
            [0.0; 3]
        } else {
            delta.map(|v| v / distance)
        };
        let mut bend = perpendicular(self.bend_direction, axis);
        if length(bend) <= 8.0 * f64::EPSILON * length(self.bend_direction) {
            // A pole parallel to the arm leaves the elbow plane undetermined.
            let index = (0..3)
                .min_by(|&i, &j| axis[i].abs().total_cmp(&axis[j].abs()))
                .unwrap();
            let mut fallback = [0.0; 3];
            fallback[index] = 1.0;
            bend = perpendicular(fallback, axis);
        }
        let along = if distance == 0.0 {
            0.0
        } else {
            (distance + (upper - lower) * (reach / distance)) * 0.5
        };
        let height = ((upper - along) * (upper + along)).max(0.0).sqrt();
        let bend_length = length(bend);
        let elbow =
            array::from_fn(|i| shoulder[i] + along * axis[i] + height * (bend[i] / bend_length));
        if !elbow.iter().all(|v| v.is_finite()) {
            return Err("invalid elbow pose");
        }
        Ok(ArmPose {
            shoulder,
            elbow,
            wrist: weapon.grip,
            wrist_rotation: weapon.rotation,
        })
    }
}
