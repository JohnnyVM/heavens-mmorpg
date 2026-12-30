use super::{entity::Body, AreaKind, Controller, Instance, Passage};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Crossing {
    pub destination: String,
    pub kind: CrossingKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrossingKind {
    Door,
    Revival,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CrossingResult {
    Moved,
    Stale,
    Blocked,
}

impl Passage {
    fn trigger(&self, body: &Body, tick: u64) -> Option<CrossingKind> {
        let health = &body.combat.health;
        if health.hp == 0 {
            (self.return_on_death && tick >= health.respawn_at).then_some(CrossingKind::Revival)
        } else {
            self.door
                .contains(body.position, 0.)
                .then_some(CrossingKind::Door)
        }
    }
}

impl Instance {
    fn crossing(&self, id: u32) -> Option<Crossing> {
        let passage = self.map.passage.as_ref()?;
        let body = self.entities.get(&id)?.body();
        if body.owner != Some(id) || body.controller != Some(Controller::User(id)) {
            return None;
        }
        let kind = passage.trigger(body, self.tick)?;
        if kind == CrossingKind::Door && self.blocked_crossings.contains_key(&id) {
            return None;
        }
        Some(Crossing {
            destination: passage.destination.clone(),
            kind,
        })
    }

    pub(crate) fn destinations(&self) -> BTreeMap<u32, Crossing> {
        self.entities
            .keys()
            .filter_map(|&id| self.crossing(id).map(|crossing| (id, crossing)))
            .collect()
    }

    // Track exits in the simulation even when the portal skips intermediate snapshots.
    pub(super) fn clear_exited_crossings(&mut self) {
        if let Some(passage) = &self.map.passage {
            self.blocked_crossings.retain(|id, kind| {
                passage.trigger(self.entities[id].body(), self.tick) == Some(*kind)
            });
        }
    }

    pub(crate) fn block_crossing(&mut self, id: u32, expected: &Crossing) -> CrossingResult {
        if self.crossing(id).as_ref() != Some(expected) {
            return CrossingResult::Stale;
        }
        if self.blocked_crossings.get(&id) != Some(&expected.kind) {
            self.blocked_crossings.insert(id, expected.kind);
            self.pending.clear_movement(id);
            let body = self.entities.get_mut(&id).unwrap().body_mut();
            body.movement = None;
            body.combat
                .report(self.tick, "travel", "unavailable", None, 0);
        }
        CrossingResult::Blocked
    }

    fn arrival(&self, body: &Body, kind: CrossingKind, paused: bool) -> Option<([f32; 2], f32)> {
        let passage = self.map.passage.as_ref()?;
        let (preferred, yaw) = match kind {
            CrossingKind::Door if paused => return None,
            CrossingKind::Door => (passage.arrival, passage.angle),
            CrossingKind::Revival => (self.spawn, 0.),
        };
        let safe_areas = self
            .map
            .areas
            .iter()
            .filter(|area| area.kind == AreaKind::Safe)
            .map(|area| &area.rect);
        let position =
            body.find_spawn(&self.map, &self.entities, preferred, yaw, safe_areas, |p| {
                self.map.safe(p) && !passage.door.contains(p, 0.)
            })?;
        Some((position, yaw))
    }

    pub(crate) fn cross(
        &mut self,
        id: u32,
        expected: &Crossing,
        destination: &mut Instance,
        destination_paused: bool,
    ) -> CrossingResult {
        if self.crossing(id).as_ref() != Some(expected) {
            return CrossingResult::Stale;
        }
        let body = self.entities[&id].body();
        if destination.entities.contains_key(&id) || destination.find(&body.alias).is_some() {
            return self.block_crossing(id, expected);
        }
        let Some((position, yaw)) = destination.arrival(body, expected.kind, destination_paused)
        else {
            return self.block_crossing(id, expected);
        };

        self.end_conversation(id);
        let mut entity = self.detach(id);
        let body = entity.body_mut();
        body.spawn = destination.spawn;
        body.position = position;
        body.motion_start = None;
        body.travel_speed = 0.;
        body.draw = None;
        body.yaw = yaw;
        body.movement = None;
        match expected.kind {
            CrossingKind::Door => body.combat.change_clock(self.tick, destination.tick),
            CrossingKind::Revival => body.revive(),
        }
        destination.entities.insert(id, entity);
        CrossingResult::Moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{entity::distance, orders::Attack, Definition, Input, Rect, WorldActors};

    fn instances() -> (Instance, Instance) {
        let actors = WorldActors::default();
        let load = |definition: &str, map: &[u8]| {
            let mut definition: Definition = serde_json::from_str(definition).unwrap();
            definition.elements.clear();
            Instance::with_actors(definition, map, actors.clone()).unwrap()
        };
        (
            load(
                include_str!("../../../resources/instances/village.json"),
                include_bytes!("../../../resources/maps/village/village.json"),
            ),
            load(
                include_str!("../../../resources/instances/sewer.json"),
                include_bytes!("../../../resources/maps/sewer/sewer.json"),
            ),
        )
    }

    #[test]
    fn blocked_revival_waits_for_a_free_safe_position_even_when_paused() {
        let (mut village, mut sewer) = instances();
        // A single occupant covers every legal arrival in this small safe area.
        let safe = village
            .map
            .areas
            .iter_mut()
            .find(|area| area.kind == AreaKind::Safe)
            .unwrap();
        safe.rect = Rect {
            min: [-20.3, 15.7],
            max: [-19.7, 16.3],
        };
        let passage = village.map.passage.as_mut().unwrap();
        passage.door = Rect {
            min: [-20.3, 15.7],
            max: [-20.1, 15.9],
        };
        passage.arrival = village.spawn;
        assert!(village.map.valid());
        let occupant = village.login().unwrap();
        let id = sewer.login().unwrap();
        let body = sewer.entities.get_mut(&id).unwrap().body_mut();
        body.combat.health.hp = 0;
        body.combat.health.respawn_at = 1;
        assert!(sewer.destinations().is_empty());
        sewer.step();
        let crossing = sewer.destinations().remove(&id).unwrap();
        assert_eq!(crossing.kind, CrossingKind::Revival);
        assert_eq!(
            sewer.cross(id, &crossing, &mut village, true),
            CrossingResult::Blocked
        );
        assert_eq!(sewer.entities[&id].body().combat.health.hp, 0);
        assert!(!village.entities.contains_key(&id));

        sewer.step();
        assert_eq!(
            sewer.cross(id, &crossing, &mut village, true),
            CrossingResult::Blocked
        );
        assert_eq!(
            sewer.entities[&id]
                .body()
                .combat
                .last_action
                .as_ref()
                .unwrap()
                .tick,
            1
        );
        village.logout(occupant);
        assert_eq!(
            sewer.cross(id, &crossing, &mut village, true),
            CrossingResult::Moved
        );
        assert!(!sewer.entities.contains_key(&id));
        let body = village.entities[&id].body();
        assert_eq!(body.position, village.spawn);
        assert_eq!(body.combat.health.hp, body.derived().unwrap().max_hp);
        assert_eq!(body.controller, Some(Controller::User(id)));
    }

    #[test]
    fn arrival_search_skips_free_points_inside_the_door_and_outside_safety() {
        let (mut village, mut sewer) = instances();
        let id = village.login().unwrap();
        village.entities.get_mut(&id).unwrap().body_mut().position = [-25., 14.2];
        let crossing = village.destinations().remove(&id).unwrap();
        let passage = sewer.map.passage.as_mut().unwrap();
        passage.door = Rect {
            min: [-1., 31.],
            max: [1., 31.9],
        };
        let safe = sewer
            .map
            .areas
            .iter_mut()
            .find(|area| area.kind == AreaKind::Safe)
            .unwrap();
        safe.rect = Rect {
            min: [-1., 31.],
            max: [1., 32.4],
        };
        assert!(sewer.map.valid());
        let occupant = sewer.login().unwrap();
        assert_eq!(
            village.cross(id, &crossing, &mut sewer, false),
            CrossingResult::Moved
        );
        let position = sewer.entities[&id].body().position;
        assert!(sewer.map.safe(position));
        assert!(!sewer
            .map
            .passage
            .as_ref()
            .unwrap()
            .door
            .contains(position, 0.));
        let actor = sewer.entities[&id].body();
        let other = sewer.entities[&occupant].body();
        assert!(
            distance(position, other.position)
                >= actor.shape.turn_radius() + other.shape.turn_radius()
        );
    }

    #[test]
    fn rejection_clears_only_movement_until_the_npc_exits_and_reenters() {
        let (mut village, mut sewer) = instances();
        let id = village.login().unwrap();
        let partner = village.login().unwrap();
        assert!(village.parties.join(id, partner));
        village.entities.get_mut(&id).unwrap().body_mut().position = [-4., 16.];
        village.act(
            id,
            Input::Attack(Attack::Bolt {
                pitch: 0.,
                started_at_ms: 1,
                duration_ms: 100,
            }),
        );
        assert_eq!(village.projectiles.len(), 1);
        let body = village.entities.get_mut(&id).unwrap().body_mut();
        body.position = [-25., 14.2];
        body.movement = Some((1., 0., 0));
        village
            .entities
            .get_mut(&partner)
            .unwrap()
            .body_mut()
            .position = [-25., 16.];
        village.talk(partner);
        village.pending.push(id, Input::Move(1., 0.));
        village.pending.push(id, Input::Aim(1.));
        let crossing = village.destinations().remove(&id).unwrap();
        assert_eq!(
            village.cross(id, &crossing, &mut sewer, true),
            CrossingResult::Blocked
        );
        assert!(village.entities[&id].body().movement.is_none());
        assert!(!village.destinations().contains_key(&id));
        assert_eq!(village.projectiles.len(), 1);
        assert_eq!(village.conversations[&partner].dialogue().partner_id, id);
        let partner_action = village.entities[&partner]
            .body()
            .combat
            .last_action
            .as_ref()
            .unwrap();
        assert_eq!(partner_action.target_id, Some(id));
        village.step();
        assert_eq!(village.entities[&id].body().position, [-25., 14.2]);
        assert_eq!(village.entities[&id].body().yaw, 1.);
        assert_eq!(
            village.cross(id, &crossing, &mut sewer, false),
            CrossingResult::Stale
        );
        // The portal need not see the intermediate snapshot.
        for position in [[-25., 15.2], [-25., 14.2]] {
            let patch =
                serde_json::from_value(serde_json::json!({ "position": position })).unwrap();
            village.patch(id, patch).unwrap();
        }
        sewer.tick = 100;
        let remaining = village.entities[&id].body().combat.ready_at - village.tick;
        assert_eq!(
            village.cross(id, &crossing, &mut sewer, false),
            CrossingResult::Moved
        );
        assert_eq!(
            sewer.entities[&id].body().combat.ready_at,
            sewer.tick + remaining
        );
        assert_eq!(sewer.parties.members(id), [id, partner]);
        assert!(village.projectiles.is_empty());
        assert!(village.conversations.is_empty());
        let partner_action = village.entities[&partner]
            .body()
            .combat
            .last_action
            .as_ref()
            .unwrap();
        assert_eq!(partner_action.target_id, None);
    }
}
