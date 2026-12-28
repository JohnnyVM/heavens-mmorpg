use super::entity::distance;
use crate::command::Item;

pub type Point = [f32; 2];

pub fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1]]
}
pub fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}
pub fn scale(a: Point, k: f32) -> Point {
    [a[0] * k, a[1] * k]
}
pub fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}
pub fn forward(yaw: f32) -> Point {
    [-yaw.sin(), -yaw.cos()]
}
pub fn right(yaw: f32) -> Point {
    [yaw.cos(), -yaw.sin()]
}

#[derive(Clone, Copy)]
pub struct Shape {
    pub radius: f32,
    pub height: f32,
    // The cockroach's shell and head extend along its direction of travel.
    half_length: f32,
}

impl Shape {
    pub fn new(item: Item) -> Self {
        let (radius, height, half_length) = match item {
            Item::Guard | Item::Patrol => (0.35, 0.5, 0.),
            Item::Cockroach => (0.21, 0.32, 0.17),
            Item::Adventurer => (0.29, 1.77, 0.),
            Item::Dummy => (0.32, 1.95, 0.),
            Item::Bullseye => (0.32, 2.07, 0.),
        };
        Self {
            radius,
            height,
            half_length,
        }
    }

    pub fn at(self, center: Point, yaw: f32) -> Footprint {
        let axis = scale(forward(yaw), self.half_length);
        Footprint {
            center,
            axis,
            radius: self.radius,
        }
    }

    pub fn half_extents(self) -> [f64; 3] {
        [
            f64::from(self.radius),
            f64::from(self.height / 2.),
            f64::from(self.radius + self.half_length),
        ]
    }

    pub fn turn_radius(self) -> f32 {
        self.radius.hypot(self.radius + self.half_length)
    }
}

#[derive(Clone, Copy)]
pub struct Footprint {
    pub center: Point,
    axis: Point,
    pub radius: f32,
}

impl Footprint {
    pub fn ends(self) -> [Point; 2] {
        [sub(self.center, self.axis), add(self.center, self.axis)]
    }

    pub fn nearest(self, point: Point) -> Point {
        let length = dot(self.axis, self.axis);
        if length == 0. {
            return self.center;
        }
        let t = dot(sub(point, self.center), self.axis) / length;
        add(self.center, scale(self.axis, t.clamp(-1., 1.)))
    }

    pub fn gap(self, other: Self) -> f32 {
        let mut closest = f32::INFINITY;
        for (a, b) in [(self, other), (other, self)] {
            for p in a.ends() {
                closest = closest.min(distance(p, b.nearest(p)));
            }
        }
        closest - self.radius - other.radius
    }
}
