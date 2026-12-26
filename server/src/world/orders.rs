use super::rpg::{Attribute, Class, Gear};
use crate::{
    command::PartyAction,
    protocol::{AttackData, AttackKind, Choice},
};

#[derive(Debug)]
pub(super) enum Input {
    Move(f32, f32),
    Aim(f32),
    Draw(f32),
    UseAttack(AttackKind, Option<AttackData>),
    Equip(Gear, bool),
    Spend(Attribute),
    Class(Class),
    Party(PartyAction, Option<u32>),
    Talk,
    Choose(Choice),
}

impl Input {
    fn replaces(&self, earlier: &Self) -> bool {
        use Input::*;
        match self {
            Move(..) => matches!(earlier, Move(..)),
            // A shot uses the preceding facing. A new aim or draw cancels a pending shot.
            Aim(_) | Draw(_) => matches!(earlier, Aim(_) | Draw(_) | UseAttack(..)),
            UseAttack(..) | Equip(..) | Talk => matches!(earlier, UseAttack(..) | Equip(..) | Talk),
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
