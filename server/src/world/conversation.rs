use super::{entity::distance, Instance};
use crate::{
    command::{DialogueKind, PartyAction},
    protocol::{Choice, Dialogue, EntityKind},
};

const REACH: f32 = 2.5;

pub(super) struct Conversation {
    partner: u32,
    guide: bool,
    player: bool,
    invited: bool,
    turn: u8,
}

impl Conversation {
    pub fn dialogue(&self) -> Dialogue {
        let (question, reply, next) = match (self.guide, self.turn) {
            (_, 0) if self.player => (None, self.invited.then_some("Waiting for a reply…"), Choice::Invite),
            (_, 0) => (None, None, Choice::Information),
            (true, 1) => (
                Some("Where can I find the Porings?"),
                Some("Follow the road north past the plaza. The farm gate is on your right."),
                Choice::Another,
            ),
            (true, _) => (
                Some("Where does the road lead?"),
                Some("Cross the Meadow and walk between the stone pillars to reach the Dungeon Entrance."),
                Choice::Again,
            ),
            (false, _) => (
                Some("What do you know about this place?"),
                Some("The blue plaza is safe. Beyond it, keep an eye out for monsters."),
                Choice::Again,
            ),
        };
        Dialogue {
            partner_id: self.partner,
            question,
            reply,
            options: [next, Choice::Exit],
        }
    }
}

impl Instance {
    pub(super) fn busy(&self, id: u32) -> bool {
        self.conversations.contains_key(&id) || self.conversations.values().any(|c| c.partner == id)
    }

    pub(super) fn in_dialogue(&self, id: u32) -> bool {
        self.conversations.contains_key(&id)
            || (self.entities[&id].body().controller == Some(super::Controller::Script)
                && self
                    .conversations
                    .values()
                    .any(|c| c.guide && c.partner == id))
    }

    pub(super) fn talk_target(&self, id: u32) -> Option<u32> {
        let source = self.entities[&id].body();
        if source.combat.health.hp == 0 || self.entities[&id].kind() != EntityKind::Adventurer {
            return None;
        }
        self.entities
            .iter()
            .filter_map(|(&other, entity)| {
                let body = entity.body();
                if other == id
                    || entity.kind() != EntityKind::Adventurer
                    || body.combat.health.hp == 0
                {
                    return None;
                }
                source
                    .aim_distance(&self.map, body.position, REACH, 1.1)
                    .map(|d| (d, other))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, other)| other)
    }

    pub(super) fn talk(&mut self, id: u32) {
        if self.entities[&id].body().combat.health.hp == 0 || self.conversations.contains_key(&id) {
            return;
        }
        let target = self.talk_target(id);
        let result = match target {
            None => "out_of_reach",
            Some(other) if self.busy(id) || self.busy(other) => "busy",
            Some(partner) => {
                let guide = matches!(
                    self.entities[&partner].body().dialogue,
                    Some(DialogueKind::Guide)
                );
                self.conversations.insert(
                    id,
                    Conversation {
                        partner,
                        guide,
                        player: self.entities[&id].body().owner.is_some()
                            && self.entities[&partner].body().owner.is_some(),
                        invited: false,
                        turn: 0,
                    },
                );
                let body = self.entities.get_mut(&id).unwrap().body_mut();
                body.movement = None;
                "started"
            }
        };
        self.entities
            .get_mut(&id)
            .unwrap()
            .body_mut()
            .combat
            .report(self.tick, "talk", result, target, 0);
    }

    pub(super) fn choose(&mut self, id: u32, choice: Choice) {
        let Some(conversation) = self.conversations.get_mut(&id) else {
            return;
        };
        let partner = conversation.partner;
        let result = match choice {
            Choice::Exit => {
                self.conversations.remove(&id);
                "exited"
            }
            Choice::Invite if conversation.player => {
                let source = self.entities[&id].body().character.as_ref().unwrap();
                let recipient = self.entities[&partner].body().character.as_ref().unwrap();
                if source.party.len() >= 4 || !recipient.party.is_empty() {
                    "party_unavailable"
                } else {
                    conversation.invited = true;
                    "invited"
                }
            }
            Choice::Information if conversation.turn == 0 && !conversation.player => {
                conversation.turn = 1;
                "information"
            }
            Choice::Another if conversation.guide && conversation.turn == 1 => {
                conversation.turn = 2;
                "another"
            }
            Choice::Again
                if conversation.turn == 2 || (!conversation.guide && conversation.turn == 1) =>
            {
                conversation.turn = 1;
                "again"
            }
            _ => return,
        };
        self.entities
            .get_mut(&id)
            .unwrap()
            .body_mut()
            .combat
            .report(self.tick, "talk", result, Some(partner), 0);
    }

    pub(super) fn invitation(&self, id: u32) -> Option<u32> {
        self.conversations
            .iter()
            .find_map(|(&source, c)| (c.partner == id && c.invited).then_some(source))
    }

    pub(super) fn leave_party(&mut self, id: u32) {
        let Some(character) = self
            .entities
            .get_mut(&id)
            .and_then(|entity| entity.body_mut().character.as_mut())
        else {
            return;
        };
        let members = std::mem::take(&mut character.party);
        for member in members.into_iter().filter(|&member| member != id) {
            let party = &mut self
                .entities
                .get_mut(&member)
                .unwrap()
                .body_mut()
                .character
                .as_mut()
                .unwrap()
                .party;
            party.retain(|&member| member != id);
            if party.len() == 1 {
                party.clear();
            }
        }
    }

    pub(super) fn party_action(&mut self, id: u32, action: PartyAction, inviter: Option<u32>) {
        if matches!(action, PartyAction::Leave) {
            self.leave_party(id);
            return;
        }
        let Some(source) = inviter.filter(|&source| self.invitation(id) == Some(source)) else {
            return;
        };
        self.check_conversations();
        if self.invitation(id) != Some(source) {
            return;
        }
        self.end_conversation(source);
        let mut members = self.entities[&source]
            .body()
            .character
            .as_ref()
            .unwrap()
            .party
            .clone();
        if members.is_empty() {
            members.push(source);
        }
        let accepted = matches!(action, PartyAction::Accept)
            && members.len() < 4
            && self.entities[&id]
                .body()
                .character
                .as_ref()
                .unwrap()
                .party
                .is_empty();
        if accepted {
            members.push(id);
            for &member in &members {
                self.entities
                    .get_mut(&member)
                    .unwrap()
                    .body_mut()
                    .character
                    .as_mut()
                    .unwrap()
                    .party
                    .clone_from(&members);
            }
        }
        for (member, other) in [(source, id), (id, source)] {
            self.entities
                .get_mut(&member)
                .unwrap()
                .body_mut()
                .combat
                .report(
                    self.tick,
                    "party",
                    if accepted { "joined" } else { "declined" },
                    Some(other),
                    0,
                );
        }
    }

    pub(super) fn end_conversation(&mut self, id: u32) {
        self.conversations
            .retain(|&source, c| source != id && c.partner != id);
    }

    pub(super) fn check_conversations(&mut self) {
        self.conversations.retain(|&source, c| {
            let a = self.entities[&source].body();
            let b = self.entities[&c.partner].body();
            a.combat.health.hp > 0
                && b.combat.health.hp > 0
                && distance(a.position, b.position) <= REACH
                && self.map.clear_path(a.position, b.position, 0.)
        });
        for (&source, c) in &self.conversations {
            if c.guide {
                let [x, z] = self.entities[&source].body().position;
                let guide = self.entities.get_mut(&c.partner).unwrap().body_mut();
                if guide.controller == Some(super::Controller::Script) {
                    guide.movement = None;
                    guide.yaw = (guide.position[0] - x).atan2(guide.position[1] - z);
                }
            }
        }
    }
}
