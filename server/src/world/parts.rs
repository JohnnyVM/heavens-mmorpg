use crate::{command::Item, protocol::PartState};
use heavens_physics::skeleton::{self, Kind, Part, Response};

/// Per-actor health in the same order as the shared skeleton definition.
pub(super) struct Parts {
    kind: Option<Kind>,
    hp: Vec<u32>,
}

impl Parts {
    pub fn new(item: Item, actor_max: u32) -> Self {
        let kind = match item {
            Item::Goblin => Some(Kind::Goblin),
            Item::Adventurer => Some(Kind::Adventurer),
            Item::Cockroach => Some(Kind::Cockroach),
            _ => None,
        };
        let mut parts = Self {
            kind,
            hp: Vec::new(),
        };
        parts.restore(actor_max);
        parts
    }

    pub fn kind(&self) -> Option<Kind> {
        self.kind
    }

    fn definitions(&self) -> &'static [Part] {
        self.kind.map_or(&[], skeleton::parts)
    }

    pub fn restore(&mut self, actor_max: u32) {
        self.hp = self
            .definitions()
            .iter()
            .map(|part| part.max_hp(actor_max))
            .collect();
    }

    pub fn clamp(&mut self, actor_max: u32) {
        for (part, hp) in self.definitions().iter().zip(&mut self.hp) {
            *hp = (*hp).min(part.max_hp(actor_max));
        }
    }

    pub fn attached(&self, index: usize) -> bool {
        self.definitions()[index].response(self.hp[index]) != Some(Response::Remove)
    }

    pub fn has_response(&self, response: Response) -> bool {
        self.definitions()
            .iter()
            .zip(&self.hp)
            .any(|(part, &hp)| part.response(hp) == Some(response))
    }

    pub fn disabled(&self, name: &str) -> bool {
        self.definitions()
            .iter()
            .zip(&self.hp)
            .any(|(part, &hp)| part.name == name && part.response(hp) == Some(Response::Disable))
    }

    pub fn can_attack(&self) -> bool {
        !self.has_response(Response::Stop)
            && !self.has_response(Response::BlockAttacks)
            && !self.disabled("left_arm")
            && !self.disabled("right_arm")
    }

    pub fn movement_scale(&self) -> f32 {
        if self.has_response(Response::Stop) {
            0.
        } else if self.has_response(Response::HalveSpeed) {
            0.5
        } else {
            1.
        }
    }

    pub fn torso(&self) -> Option<usize> {
        self.definitions()
            .iter()
            .position(|part| part.name == "torso")
    }

    pub fn damage(
        &mut self,
        indices: &[usize],
        amount: u32,
        armored: Option<(usize, u32)>,
    ) -> Vec<&'static str> {
        let mut names = Vec::new();
        for (index, part) in self.definitions().iter().enumerate() {
            if indices.contains(&index) {
                let damage = armored
                    .filter(|(part, _)| *part == index)
                    .map_or(amount, |(_, damage)| damage);
                self.hp[index] = self.hp[index].saturating_sub(damage);
                names.push(part.name.as_str());
            }
        }
        names
    }

    pub fn heal(&mut self, actor_max: u32, amount: u32) {
        let target = self
            .definitions()
            .iter()
            .enumerate()
            .filter_map(|(index, part)| {
                let hp = self.hp[index];
                let max = part.max_hp(actor_max);
                let disabled = part.response(hp) == Some(Response::Disable);
                (hp < max && self.attached(index)).then_some((index, hp, max, disabled))
            })
            // Compare remaining percentages exactly, preserving definition order on ties.
            .min_by(|(_, a, a_max, a_disabled), (_, b, b_max, b_disabled)| {
                b_disabled.cmp(a_disabled).then_with(|| {
                    (u64::from(*a) * u64::from(*b_max)).cmp(&(u64::from(*b) * u64::from(*a_max)))
                })
            });
        if let Some((index, hp, max, _)) = target {
            self.hp[index] = hp.saturating_add(amount).min(max);
        }
    }

    pub fn snapshot(&self, actor_max: u32) -> Vec<PartState> {
        self.definitions()
            .iter()
            .zip(&self.hp)
            .map(|(part, &hp)| PartState {
                name: &part.name,
                hp,
                max_hp: part.max_hp(actor_max),
                on_zero: part.on_zero,
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_and_responses_follow_distinct_parts() {
        let mut parts = Parts::new(Item::Adventurer, 100);
        assert_eq!(parts.damage(&[2, 2, 4], 20, None), ["left_arm", "left_leg"]);
        assert_eq!(parts.hp, [100, 50, 20, 40, 20, 40]);
        parts.damage(&[2, 4, 5], 40, None);
        assert!(!parts.can_attack());
        assert!(parts.attached(2));
        assert_eq!(parts.movement_scale(), 0.5);
        parts.heal(100, 10);
        assert!(parts.can_attack());
        assert_eq!(parts.hp, [100, 50, 10, 40, 0, 0]);
        parts.damage(&[1], 50, None);
        assert!(!parts.can_attack());
        parts.damage(&[0], 100, None);
        assert_eq!(parts.movement_scale(), 0.);
    }

    #[test]
    fn spells_heal_one_part_by_remaining_percentage() {
        let mut parts = Parts::new(Item::Adventurer, 100);
        parts.damage(&[0], 70, None);
        parts.damage(&[2], 20, None);
        parts.heal(100, 15);
        assert_eq!(parts.hp, [45, 50, 20, 40, 40, 40]);
        parts.clamp(40);
        assert_eq!(parts.hp, [40, 20, 16, 16, 16, 16]);
    }

    #[test]
    fn removed_legs_are_excluded_until_revival() {
        let mut parts = Parts::new(Item::Cockroach, 60);
        parts.damage(&[1], 15, None);
        assert!(!parts.attached(1));
        parts.heal(60, 30);
        assert_eq!(parts.hp[1], 0);
        parts.restore(60);
        assert!(parts.attached(1));
        assert_eq!(parts.hp, [60, 15, 15, 15, 15, 15, 15]);
        assert!(Parts::new(Item::Guard, 60).snapshot(60).is_empty());
    }
}
