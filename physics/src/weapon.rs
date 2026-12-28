use crate::{contacts, Contact, Motion, Pose, Scalar, Time, Vector};
use std::array;

/// The grip is a point in the box's rotating local frame, measured from
/// the motion pivot. For a slash that pivot is the shoulder.
pub struct WeaponMotion {
    body: Motion,
    grip_offset: Vector,
}

/// A sampled pose for animation, arm IK and starting a new motion.
/// Rotation is a unit quaternion in [w, x, y, z] order.
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponPose {
    pub grip: [f64; 3],
    pub rotation: [f64; 4],
}

fn fraction(time: &Time) -> Result<(), &'static str> {
    if time < &Time::at(0.into()) || time > &Time::at(1.into()) {
        return Err("motion parameter outside [0, 1]");
    }
    Ok(())
}

impl WeaponMotion {
    pub fn new(body: Motion, grip_offset: Vector) -> Self {
        Self { body, grip_offset }
    }

    pub fn body(&self) -> &Motion {
        &self.body
    }

    pub fn sample(&self, time: &Time) -> Result<WeaponPose, &'static str> {
        self.sample_world(time).map(|(_, pose)| pose)
    }

    /// Evaluate the world pose once for both the shoulder and the grip.
    pub fn sample_world(&self, time: &Time) -> Result<(Vector, WeaponPose), &'static str> {
        fraction(time)?;
        let pose = self.body.pose(&time.exact_value());
        let pivot = pose.pivot.each_ref().map(Scalar::sample);
        let rotation = pose.rotation.map(|v| v.sample());
        let length = rotation.iter().fold(0.0_f64, |norm, q| norm.hypot(*q));
        if !length.is_finite() || length == 0.0 {
            return Err("weapon pose outside floating-point range");
        }
        let rotation = rotation.map(|q| q / length);
        let [w, x, y, z] = rotation;
        let [a, b, c] = self.grip_offset.each_ref().map(Scalar::sample);
        let grip = [
            pivot[0]
                + a * (1. - 2. * (y * y + z * z))
                + 2. * (b * (x * y - w * z) + c * (x * z + w * y)),
            pivot[1]
                + b * (1. - 2. * (x * x + z * z))
                + 2. * (a * (x * y + w * z) + c * (y * z - w * x)),
            pivot[2]
                + c * (1. - 2. * (x * x + y * y))
                + 2. * (a * (x * z - w * y) + b * (y * z + w * x)),
        ];
        if !grip.iter().all(|p| p.is_finite()) {
            return Err("weapon pose outside floating-point range");
        }
        Ok((pose.pivot, WeaponPose { grip, rotation }))
    }

    /// Start a direct grip path from the sampled contact pose. The destination
    /// pivot is the desired world-space grip. Only this handoff rounds the
    /// starting pose. Collision queries on the resulting path are exact.
    pub fn restart(&self, contact: &Time, mut destination: Pose) -> Result<Self, &'static str> {
        let pose = self.sample(contact)?;
        let start = Pose {
            pivot: pose.grip.map(|p| Scalar::from_sample(p).unwrap()),
            rotation: pose.rotation.map(|q| Scalar::from_sample(q).unwrap()),
        };
        // Changing quaternion sign preserves orientation and selects the short turn.
        let dot = start
            .rotation
            .iter()
            .zip(&destination.rotation)
            .fold(Scalar::from(0), |sum, (a, b)| &sum + &(a * b));
        if dot.sign().is_lt() {
            destination.rotation = destination.rotation.map(|q| -&q);
        }
        let body = self
            .body
            .restart_at_grip(&self.grip_offset, start, destination)?;
        Ok(Self::new(body, array::from_fn(|_| 0.into())))
    }

    /// Reverse the original arc at contact. The shoulder travels linearly
    /// from its position at contact to the world-space destination over
    /// the caller's chosen return duration.
    pub fn returning(
        &self,
        contact: &Time,
        shoulder_end: Vector,
    ) -> Result<ReturnStroke, &'static str> {
        fraction(contact)?;
        let start = contact.exact_value();
        Ok(ReturnStroke {
            world: Self::new(
                self.body.reversed_from(&start, shoulder_end),
                self.grip_offset.clone(),
            ),
            contact: start,
        })
    }
}

/// A reversed arc with a linear world-space shoulder trajectory.
/// No rounded contact pose enters its collision math.
pub struct ReturnStroke {
    pub(crate) world: WeaponMotion,
    contact: Scalar,
}

impl ReturnStroke {
    pub(crate) fn grip_offset(&self) -> Vector {
        self.world.grip_offset.clone()
    }

    /// Progress is the elapsed fraction of the return's own duration.
    pub fn phase(&self, progress: &Scalar) -> Result<Time, &'static str> {
        if progress < &0.into() || progress > &1.into() {
            return Err("return progress outside [0, 1]");
        }
        Ok(Time::at(&self.contact * &(&Scalar::from(1) - progress)))
    }

    pub fn body(&self) -> &Motion {
        self.world.body()
    }

    pub fn sample(&self, progress: &Time) -> Result<WeaponPose, &'static str> {
        self.world.sample(progress)
    }

    /// Both motions use world coordinates and the same return interval.
    /// The reported times increase from 0 at reversal to 1 at completion.
    pub fn contacts(&self, world_box: &Motion) -> Vec<Contact> {
        contacts(self.body(), world_box)
    }
}
