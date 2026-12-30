use super::rpg::{Attribute, Class, Gear};
use crate::{
    command::PartyAction,
    protocol::{AttackData, AttackKind, BowDraw, Choice},
};

#[derive(Debug)]
pub(super) enum Input {
    Move(f32, f32),
    Aim(f32),
    Draw(f32, Option<BowDraw>),
    UseAttack(AttackKind, Option<AttackData>),
    Attack(Attack),
    Equip(Gear, bool),
    Spend(Attribute),
    Class(Class),
    Party(PartyAction, Option<u32>),
    Talk,
    Choose(Choice),
}

#[derive(Debug)]
pub(super) enum Attack {
    Melee(Option<super::weapons::Slash>),
    HeavyStrike(Option<super::weapons::Slash>),
    Arrow {
        strength: f32,
        offset: f32,
        pitch: f32,
        double: bool,
    },
    Spell {
        kind: AttackKind,
        pitch: f32,
        started_at_ms: u64,
        duration_ms: u32,
    },
}

impl Attack {
    fn new(kind: AttackKind, data: Option<AttackData>) -> Option<Self> {
        match (kind, data) {
            (AttackKind::Melee, None) => Some(Self::Melee(None)),
            (AttackKind::HeavyStrike, None) => Some(Self::HeavyStrike(None)),
            (kind, Some(data)) if data.valid_for(kind) => match kind {
                AttackKind::Ranged => Some(Self::Arrow {
                    strength: data.strength?,
                    offset: data.offset?,
                    pitch: data.pitch?,
                    double: false,
                }),
                AttackKind::DoubleShot => Some(Self::Arrow {
                    strength: data.strength?,
                    offset: 0.,
                    pitch: data.pitch?,
                    double: true,
                }),
                kind => Some(Self::Spell {
                    kind,
                    pitch: data.pitch.unwrap_or(0.),
                    started_at_ms: data.draw_started_at_ms?,
                    duration_ms: data.draw_ms?,
                }),
            },
            _ => None,
        }
    }
}

impl Input {
    pub fn validated(self) -> Option<Self> {
        match self {
            Input::UseAttack(kind, data) => Attack::new(kind, data).map(Input::Attack),
            input => Some(input),
        }
    }

    fn replaces(&self, earlier: &Self) -> bool {
        use Input::*;
        match self {
            Move(..) => matches!(earlier, Move(..)),
            // A shot uses the preceding facing. A new aim or draw cancels a pending shot.
            Aim(_)
                if matches!(
                    earlier,
                    Attack(self::Attack::Melee(Some(_)) | self::Attack::HeavyStrike(Some(_)))
                ) =>
            {
                false
            }
            Aim(_) => matches!(earlier, Aim(_) | UseAttack(..) | Attack(..)),
            Draw(..) => matches!(earlier, Aim(_) | Draw(..) | UseAttack(..) | Attack(..)),
            // A release can arrive in the same tick as the draw that authorizes it.
            Attack(self::Attack::Arrow { .. }) => {
                matches!(earlier, UseAttack(..) | Attack(..) | Equip(..) | Talk)
            }
            Attack(..) | Equip(..) | Talk if matches!(earlier, Draw(..)) => true,
            UseAttack(..) | Attack(..) | Equip(..) | Talk => {
                matches!(earlier, UseAttack(..) | Attack(..) | Equip(..) | Talk)
            }
            Choose(_) => matches!(earlier, Choose(_)),
            Party(..) => matches!(earlier, Party(..)),
            Class(_) => matches!(earlier, Class(_)),
            Spend(attribute) => matches!(earlier, Spend(previous) if previous == attribute),
        }
    }
}

#[derive(Default)]
pub(super) struct Orders {
    pending: Vec<(u32, Input)>,
}

impl Orders {
    pub fn push(&mut self, id: u32, input: Input) {
        self.pending
            .retain(|(actor, earlier)| *actor != id || !input.replaces(earlier));
        self.pending.push((id, input));
    }

    pub fn clear(&mut self, id: u32) {
        self.pending.retain(|(actor, _)| *actor != id);
    }

    pub fn clear_movement(&mut self, id: u32) {
        self.pending
            .retain(|(actor, input)| *actor != id || !matches!(input, Input::Move(..)));
    }

    pub fn take(&mut self) -> Vec<(u32, Input)> {
        std::mem::take(&mut self.pending)
    }
}
