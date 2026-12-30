use super::{
    combat::LUNGE,
    entity::{distance, Body},
    shape::{add, dot, forward, right, scale, sub, Footprint, Point},
    Instance, Map, DT,
};
use crate::protocol::EntityKind;

pub(super) struct ControlZone {
    pub id: u32,
    center: Point,
    yaw: f32,
    radius: f32,
}

impl ControlZone {
    pub fn contains(&self, body: Footprint) -> bool {
        let near = body.nearest(self.center);
        let offset = sub(near, self.center);
        if distance(near, self.center) > self.radius + body.radius {
            return false;
        }
        if dot(offset, forward(self.yaw)) >= 0. {
            return true;
        }
        // Behind the diameter, only a body crossing the straight edge can overlap.
        let axis = right(self.yaw);
        let mut low = -self.radius;
        let mut high = self.radius;
        for _ in 0..16 {
            let a = (2. * low + high) / 3.;
            let b = (low + 2. * high) / 3.;
            let gap = |t| {
                let p = add(self.center, scale(axis, t));
                distance(p, body.nearest(p))
            };
            if gap(a) < gap(b) {
                high = b;
            } else {
                low = a;
            }
        }
        let p = add(self.center, scale(axis, (low + high) * 0.5));
        distance(p, body.nearest(p)) <= body.radius
    }
}

impl Instance {
    pub fn control_radius(&self, id: u32) -> f32 {
        let entity = &self.entities[&id];
        let body = entity.body();
        if body.combat.health.hp == 0
            || !body.parts.can_attack()
            || self.map.safe(body.position)
            || entity.kind().practice()
        {
            return 0.;
        }
        if let Some(character) = &body.character {
            if character.change.is_some() || character.equipment.bow().is_some() {
                return 0.;
            }
            return 0.5 + super::weapons::reach(character.equipment.melee());
        }
        if entity.accepts(&super::Input::Attack(super::orders::Attack::Melee(None))) {
            LUNGE + 0.5
        } else {
            0.
        }
    }

    pub(super) fn zones(&self, id: u32) -> Vec<ControlZone> {
        let actor = &self.entities[&id];
        let body = actor.body();
        if body.combat.health.hp == 0 || self.map.safe(body.position) || actor.kind().practice() {
            return Vec::new();
        }
        let party = self.parties.members(id);
        self.entities
            .iter()
            .filter_map(|(&other, entity)| {
                if other == id || party.contains(&other) {
                    return None;
                }
                let radius = self.control_radius(other);
                let source = entity.body();
                if radius == 0. || !entity.can_target(actor.as_ref()) {
                    return None;
                }
                if actor.kind() == EntityKind::Adventurer
                    && entity.kind() == EntityKind::Adventurer
                    && body
                        .combat
                        .hostile_until
                        .get(&other)
                        .is_none_or(|&until| self.tick >= until)
                {
                    return None;
                }
                if actor.kind() != EntityKind::Adventurer && !actor.can_target(entity.as_ref()) {
                    return None;
                }
                if !self.map.clear_path(source.position, body.position, 0.) {
                    return None;
                }
                Some(ControlZone {
                    id: other,
                    center: source.position,
                    yaw: source.yaw,
                    radius,
                })
            })
            .collect()
    }
}

impl Body {
    pub fn slowed_speed(&self, map: &Map, direction: Point, speed: f32) -> f32 {
        let speed = speed * self.parts.movement_scale();
        let length = direction[0].hypot(direction[1]);
        if length == 0. {
            return speed;
        }
        let delta = scale(direction, speed * DT / length);
        speed * self.step_fraction(map, delta)
    }

    pub fn slowed_step(&self, map: &Map, delta: Point) -> Point {
        scale(delta, self.step_fraction(map, delta))
    }

    fn step_fraction(&self, map: &Map, delta: Point) -> f32 {
        if self.zones.is_empty() {
            return 1.;
        }
        // Spend the tick's movement budget along the path. A centimetre
        // inside any number of zones takes as long as two centimetres outside.
        let length = delta[0].hypot(delta[1]);
        let pieces = (length / 0.005).ceil().max(1.) as u32;
        let mut remaining = pieces as f32;
        for i in 0..pieces {
            let point = add(
                self.position,
                scale(delta, (i as f32 + 0.5) / pieces as f32),
            );
            let shape = self.shape.at(point, self.yaw);
            let slow = !map.safe(point) && self.zones.iter().any(|zone| zone.contains(shape));
            let cost = if slow { 2. } else { 1. };
            if remaining <= cost {
                return (i as f32 + remaining / cost) / pieces as f32;
            }
            remaining -= cost;
        }
        1.
    }
}
