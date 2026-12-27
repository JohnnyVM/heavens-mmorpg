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

    // Earliest contact of two swept capsules. At first contact an end cap
    // touches the other capsule, including when their long sides are parallel.
    pub fn contact(self, delta: Point, other: Self) -> Option<f32> {
        let radius = self.radius + other.radius;
        let mut first = None;
        for (a, b, step) in [(self, other, delta), (other, self, scale(delta, -1.))] {
            for p in a.ends() {
                if let Some(t) = b.entry(p, step, radius) {
                    first = Some(first.map_or(t, |old: f32| old.min(t)));
                }
            }
        }
        first
    }

    fn entry(self, point: Point, step: Point, radius: f32) -> Option<f32> {
        let offset = sub(point, self.nearest(point));
        if dot(offset, offset) <= radius * radius + 0.000001 {
            return (dot(offset, step) < -0.000001).then_some(0.);
        }
        let mut first = f32::INFINITY;
        let speed = dot(step, step);
        if speed == 0. {
            return None;
        }
        for end in self.ends() {
            let d = sub(point, end);
            let b = dot(d, step);
            let discriminant = b * b - speed * (dot(d, d) - radius * radius);
            if b < 0. && discriminant >= 0. {
                first = first.min((-b - discriminant.sqrt()) / speed);
            }
        }
        let length = dot(self.axis, self.axis).sqrt();
        if length > 0. {
            let along = scale(self.axis, 1. / length);
            let normal = [-along[1], along[0]];
            let offset = sub(point, self.center);
            let side = dot(offset, normal);
            let speed = dot(step, normal);
            if side.abs() > radius && side * speed < 0. {
                let t = (side.signum() * radius - side) / speed;
                if dot(add(offset, scale(step, t)), along).abs() <= length {
                    first = first.min(t);
                }
            }
        }
        (0. ..=1.).contains(&first).then_some(first)
    }

    pub fn projectile(self, from: [f32; 3], to: [f32; 3], height: f32) -> Option<f32> {
        let start = [from[0], from[2]];
        let delta = sub([to[0], to[2]], start);
        let inside = |p| distance(p, self.nearest(p)) <= self.radius;
        let entry = if inside(start) {
            0.
        } else {
            self.entry(start, delta, self.radius)?
        };
        let dy = to[1] - from[1];
        let t = if from[1] > height && dy < 0. {
            entry.max((height - from[1]) / dy)
        } else if from[1] < 0. && dy > 0. {
            entry.max(-from[1] / dy)
        } else {
            entry
        };
        let y = from[1] + dy * t;
        (t <= 1.
            && y >= -0.00001
            && y <= height + 0.00001
            && (t == entry || inside(add(start, scale(delta, t)))))
        .then_some(t)
    }
}
