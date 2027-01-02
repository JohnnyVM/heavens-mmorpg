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
            Item::Goblin => (0.20, 1.20, 0.),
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
