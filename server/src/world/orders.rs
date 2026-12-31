use super::{
    rpg::{Attribute, Class, Gear},
    weapons::Slash,
};
use crate::{
    command::{PartyAction, Result},
    protocol::{AttackData, AttackKind, BowDraw, Choice},
};

#[derive(Debug)]
pub(super) enum Input {
    Move(f32, f32),
    Aim(f32),
    Draw(f32, Option<BowDraw>),
    Attack(Attack),
    Equip(Gear, bool),
    Spend(Attribute),
    Class(Class),
    Party(PartyAction, Option<u32>),
    Talk,
    Choose(Choice),
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Attack {
    Melee(Option<Slash>),
    AimedMelee(Slash),
    HeavyStrike(Option<Slash>),
    Ranged {
        strength: f32,
        offset: f32,
        pitch: f32,
    },
    DoubleShot {
        strength: f32,
        pitch: f32,
    },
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
    pub fn from_command(
        kind: AttackKind,
        data: Option<AttackData>,
        slash: Option<Slash>,
        aim: Option<Slash>,
    ) -> Result<Self> {
        if let Some(aim) = aim {
            if kind != AttackKind::Melee
                || slash.is_some()
                || data.is_some()
                || !super::valid_angle(aim.yaw)
            {
                return Err("invalid melee aim".into());
            }
            return Ok(Self::AimedMelee(aim));
        }
        if slash.is_some_and(|s| !super::valid_angle(s.yaw) || data.is_some()) {
            return Err("invalid slash".into());
        }
        match (kind, data) {
            (AttackKind::Melee, None) => return Ok(Self::Melee(slash)),
            (AttackKind::HeavyStrike, None) => return Ok(Self::HeavyStrike(slash)),
            _ if slash.is_some() => return Err("invalid slash".into()),
            _ => {}
        }
        let AttackData {
            strength,
            offset,
            pitch,
            draw_started_at_ms,
            draw_ms,
        } = data.ok_or("invalid attack data")?;
        if strength.is_some_and(|v| !(0.1..=1.).contains(&v))
            || offset.is_some_and(|v| !(-std::f32::consts::PI..=std::f32::consts::PI).contains(&v))
            || pitch.is_some_and(|v| !(-1.5..=1.5).contains(&v))
            || draw_ms.is_some_and(|ms| ms > 3000)
        {
            return Err("invalid attack data".into());
        }
        match (kind, strength, offset, pitch, draw_started_at_ms, draw_ms) {
            (AttackKind::Ranged, Some(strength), Some(offset), Some(pitch), None, None) => {
                Ok(Self::Ranged {
                    strength,
                    offset,
                    pitch,
                })
            }
            (AttackKind::DoubleShot, Some(strength), None, Some(pitch), None, None) => {
                Ok(Self::DoubleShot { strength, pitch })
            }
            (AttackKind::Bolt, None, None, Some(pitch), Some(started_at_ms), Some(duration_ms)) => {
                Ok(Self::Bolt {
                    pitch,
                    started_at_ms,
                    duration_ms,
                })
            }
            (
                AttackKind::FireBolt,
                None,
                None,
                Some(pitch),
                Some(started_at_ms),
                Some(duration_ms),
            ) => Ok(Self::FireBolt {
                pitch,
                started_at_ms,
                duration_ms,
            }),
            (AttackKind::Mend, None, None, None, Some(started_at_ms), Some(duration_ms)) => {
                Ok(Self::Mend {
                    started_at_ms,
                    duration_ms,
                })
            }
            (AttackKind::GreaterMend, None, None, None, Some(started_at_ms), Some(duration_ms)) => {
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
            // A shot uses the preceding facing. A new aim or draw cancels a pending shot.
            Aim(_)
                if matches!(
                    earlier,
                    Attack(
                        self::Attack::AimedMelee(_)
                            | self::Attack::Melee(Some(_))
                            | self::Attack::HeavyStrike(Some(_))
                    )
                ) =>
            {
                false
            }
            Aim(_) => matches!(earlier, Aim(_) | Attack(..)),
            Draw(..) => matches!(earlier, Aim(_) | Draw(..) | Attack(..)),
            // A release can arrive in the same tick as the draw that authorizes it.
            Attack(self::Attack::Ranged { .. } | self::Attack::DoubleShot { .. }) => {
                matches!(earlier, Attack(..) | Equip(..) | Talk)
            }
            Attack(..) | Equip(..) | Talk => {
                matches!(earlier, Draw(..) | Attack(..) | Equip(..) | Talk)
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
