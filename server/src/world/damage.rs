use super::rpg::{Class, Derived, Gear};
use crate::protocol::Stats;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DamageType {
    Piercing,
    Slash,
    Blunt,
    Fire,
    Ice,
    Electric,
    Poison,
    Holy,
}

#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Resistances {
    piercing: u8,
    slash: u8,
    blunt: u8,
    fire: u8,
    ice: u8,
    electric: u8,
    poison: u8,
    holy: u8,
}

impl Resistances {
    fn percent(self, kind: DamageType) -> u8 {
        match kind {
            DamageType::Piercing => self.piercing,
            DamageType::Slash => self.slash,
            DamageType::Blunt => self.blunt,
            DamageType::Fire => self.fire,
            DamageType::Ice => self.ice,
            DamageType::Electric => self.electric,
            DamageType::Poison => self.poison,
            DamageType::Holy => self.holy,
        }
    }

    pub fn valid(self) -> bool {
        [
            self.piercing,
            self.slash,
            self.blunt,
            self.fire,
            self.ice,
            self.electric,
            self.poison,
            self.holy,
        ]
        .into_iter()
        .all(|value| value <= 100)
    }
}

#[derive(Clone, Copy)]
pub struct Damage {
    pub kind: DamageType,
    pub power: f64,
}

impl Damage {
    pub fn weapon(item: Option<Gear>, stats: Stats, thrust: bool) -> Self {
        let strength = f64::from(stats.strength.saturating_sub(1));
        let dexterity = f64::from(stats.dexterity.saturating_sub(1));
        let (kind, base, str_scale, dex_scale) = match item {
            Some(Gear::Dagger) if thrust => (DamageType::Piercing, 24., 0.8, 0.3),
            Some(Gear::Dagger) => (DamageType::Slash, 18., 0.8, 0.3),
            Some(Gear::Bow) => (DamageType::Piercing, 15., 0.2, 0.9),
            Some(Gear::Longbow) => (DamageType::Piercing, 20., 0.2, 0.9),
            Some(Gear::Sword) if thrust => (DamageType::Piercing, 26., 1.2, 0.3),
            Some(Gear::Sword) => (DamageType::Slash, 30., 1.2, 0.3),
            Some(Gear::Mace) => (DamageType::Blunt, 22., 1.1, 0.),
            _ => (DamageType::Blunt, 8., 0.5, 0.),
        };
        Self {
            kind,
            power: base + strength * str_scale + dexterity * dex_scale,
        }
    }

    pub fn spell(fire: bool, stats: Stats, class: Class) -> Self {
        let (kind, base) = if fire {
            (DamageType::Fire, 45.)
        } else {
            (DamageType::Electric, 30.)
        };
        let multiplier = if class == Class::Mage { 1.2 } else { 1. };
        Self {
            kind,
            power: (base + f64::from(stats.intelligence.saturating_sub(1))) * multiplier,
        }
    }

    pub fn resolve(
        self,
        defense: Option<Derived>,
        resistances: Resistances,
        critical: bool,
        armored: bool,
    ) -> u32 {
        let fixed = defense.map_or(0., |stats| match self.kind {
            DamageType::Piercing | DamageType::Slash | DamageType::Blunt => stats.physical_defense,
            _ => stats.magic_defense,
        });
        let scaled = self.power * if critical { 1.5 } else { 1. };
        let protection = if armored {
            match self.kind {
                DamageType::Slash => 0.4,
                DamageType::Piercing => 0.25,
                DamageType::Blunt => 0.1,
                _ => 0.,
            }
        } else {
            0.
        };
        let remaining = (scaled - f64::from(fixed)).max(0.) * (1. - protection);
        (remaining * f64::from(100 - resistances.percent(self.kind)) / 100.).floor() as u32
    }
}
