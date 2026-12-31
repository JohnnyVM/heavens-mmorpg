use super::rpg::{Attribute, Class, Gear};
use crate::{
    command::{Bow, Evade, Melee, PartyAction, Result},
    protocol::{AttackData, AttackKind, Choice},
};

#[derive(Debug)]
pub(super) enum Input {
    Move(f32, f32),
    Aim(f32),
    Melee(Melee),
    Bow(Bow),
    Guard(bool),
    Evade(Evade),
    Lunge,
    Attack(Attack),
    Equip(Gear, bool),
    Spend(Attribute),
    Class(Class),
    Party(PartyAction, Option<u32>),
    Talk,
    Enter,
    Choose(Choice),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Attack {
    Bolt {
        pitch: f32,
        started_at_ms: u64,
        duration_ms: u32,
    },
    FireBolt {
        pitch: f32,
        started_at_ms: u64,
        duration_ms: u32,
    },
    Mend {
        started_at_ms: u64,
        duration_ms: u32,
    },
    GreaterMend {
        started_at_ms: u64,
        duration_ms: u32,
    },
}

impl Attack {
    pub fn from_command(kind: AttackKind, data: AttackData) -> Result<Self> {
        let AttackData {
            pitch,
            draw_started_at_ms,
            draw_ms,
        } = data;
        if pitch.is_some_and(|v| !(-1.5..=1.5).contains(&v)) || draw_ms.is_some_and(|ms| ms > 3000)
        {
            return Err("invalid attack data".into());
        }
        match (kind, pitch, draw_started_at_ms, draw_ms) {
            (AttackKind::Bolt, Some(pitch), Some(started_at_ms), Some(duration_ms)) => {
                Ok(Self::Bolt {
                    pitch,
                    started_at_ms,
                    duration_ms,
                })
            }
            (AttackKind::FireBolt, Some(pitch), Some(started_at_ms), Some(duration_ms)) => {
                Ok(Self::FireBolt {
                    pitch,
                    started_at_ms,
                    duration_ms,
                })
            }
            (AttackKind::Mend, None, Some(started_at_ms), Some(duration_ms)) => Ok(Self::Mend {
                started_at_ms,
                duration_ms,
            }),
            (AttackKind::GreaterMend, None, Some(started_at_ms), Some(duration_ms)) => {
                Ok(Self::GreaterMend {
                    started_at_ms,
                    duration_ms,
                })
            }
            _ => Err("invalid attack data".into()),
        }
    }
}

impl Input {
    fn replaces(&self, earlier: &Self) -> bool {
        use Input::*;
        match self {
            Move(..) => matches!(earlier, Move(..)),
            Aim(_) => matches!(earlier, Aim(_) | Attack(..)),
            // A release carries its own aim. Look updates may still steer movement.
            Melee(crate::command::Melee::Prepare { .. }) => {
                matches!(
                    earlier,
                    Melee(crate::command::Melee::Prepare { .. }) | Attack(..)
                )
            }
            Melee(crate::command::Melee::Cancel) => {
                matches!(
                    earlier,
                    Melee(crate::command::Melee::Prepare { .. } | crate::command::Melee::Cancel)
                )
            }
            Bow(crate::command::Bow::Aim { .. }) => {
                matches!(earlier, Bow(crate::command::Bow::Aim { .. }))
            }
            Bow(crate::command::Bow::Release { .. }) => {
                matches!(
                    earlier,
                    Bow(crate::command::Bow::Aim { .. } | crate::command::Bow::Release { .. })
                        | Attack(..)
                        | Equip(..)
                        | Talk
                        | Enter
                )
            }
            Bow(crate::command::Bow::Cancel) => {
                matches!(
                    earlier,
                    Bow(crate::command::Bow::Start { .. }
                        | crate::command::Bow::Aim { .. }
                        | crate::command::Bow::Cancel)
                )
            }
            Guard(false) => matches!(earlier, Guard(_)),
            Guard(true) => matches!(
                earlier,
                Guard(_) | Melee(crate::command::Melee::Prepare { .. })
            ),
            Melee(_) | Bow(_) | Evade(_) | Lunge | Attack(_) | Equip(..) | Talk | Enter => {
                matches!(
                    earlier,
                    Melee(_)
                        | Bow(_)
                        | Guard(_)
                        | Evade(_)
                        | Lunge
                        | Attack(_)
                        | Equip(..)
                        | Talk
                        | Enter
                )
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
