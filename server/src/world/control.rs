use super::{
    combat::LUNGE,
    entity::{distance, Body},
    weapons::reach,
    Input, Instance,
};
use crate::protocol::EntityKind;

fn melee_reach(body: &Body) -> f32 {
    body.character.as_ref().map_or(LUNGE, |character| {
        if character.change.is_some() || character.equipment.hands_occupied() {
            0.
        } else {
            reach(character.equipment.melee())
        }
    })
}

impl Instance {
    pub(super) fn low_guard(&self, id: u32) -> bool {
        use super::shape::{dot, forward, sub};
        let body = self.entities[&id].body();
        if body.combat.guard_since.is_none() {
            return false;
        }
        let facing = forward(body.yaw);
        self.entities
            .iter()
            .filter_map(|(&other, entity)| {
                let enemy = entity.body();
                let gap = distance(body.position, enemy.position);
                if other == id
                    || gap > 2.
                    || enemy.combat.health.hp == 0
                    || dot(facing, sub(enemy.position, body.position)) <= 0.7 * gap
                    || !entity.can_target(self.entities[&id].as_ref())
                    || !self.map.clear_path(body.position, enemy.position, 0.)
                {
                    return None;
                }
                if entity.kind() == EntityKind::Adventurer {
                    let hostile = matches!((body.team, enemy.team), (Some(a), Some(b)) if a != b)
                        || body
                            .combat
                            .hostile_until
                            .get(&other)
                            .is_some_and(|&until| self.tick < until);
                    hostile.then_some((gap, false))
                } else {
                    entity.accepts(&Input::Lunge).then_some((gap, true))
                }
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .is_some_and(|(_, low)| low)
    }

    // Proximity raises the weapon visually. An actual guard requires an order.
    pub(super) fn in_combat(&self, id: u32) -> bool {
        let actor = &self.entities[&id];
        let body = actor.body();
        if body.combat.health.hp == 0
            || !body.parts.can_attack()
            || self.map.safe(body.position)
            || actor.kind().practice()
        {
            return false;
        }
        let party = self.parties.members(id);
        let own_reach = melee_reach(body);
        self.entities.iter().any(|(&other, entity)| {
            let enemy = entity.body();
            if other == id
                || enemy.combat.health.hp == 0
                || !enemy.parts.can_attack()
                || party.contains(&other)
                || self.map.safe(enemy.position)
                || entity.kind().practice()
                || !entity.can_target(actor.as_ref())
            {
                return false;
            }
            if entity.kind() == EntityKind::Adventurer {
                let sparring = matches!((body.team, enemy.team), (Some(a), Some(b)) if a != b);
                if !sparring
                    && body
                        .combat
                        .hostile_until
                        .get(&other)
                        .is_none_or(|&until| self.tick >= until)
                {
                    return false;
                }
            } else if !entity.accepts(&Input::Lunge) {
                return false;
            }
            distance(body.position, enemy.position) <= own_reach.max(melee_reach(enemy)) + 1.
                && self.map.clear_path(body.position, enemy.position, 0.)
        })
    }
}
