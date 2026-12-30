use crate::protocol::Stats;
use serde::{Deserialize, Serialize};
use std::num::NonZeroU32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    #[default]
    Novice,
    Warrior,
    Archer,
    Mage,
    Cleric,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gear {
    Dagger,
    Book,
    Bow,
    Longbow,
    Wand,
    Sword,
    Mace,
    Armor,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Attribute {
    Strength,
    Agility,
    Vitality,
    Intelligence,
    Dexterity,
    Luck,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Equipment {
    pub left: Option<Gear>,
    pub right: Option<Gear>,
    pub armor: Option<Gear>,
}

impl Equipment {
    pub fn has(self, item: Gear) -> bool {
        [self.left, self.right, self.armor].contains(&Some(item))
    }

    pub fn bow(self) -> Option<Gear> {
        self.left
            .filter(|item| matches!(item, Gear::Bow | Gear::Longbow))
    }

    pub fn melee(self) -> Option<Gear> {
        self.right
            .filter(|item| matches!(item, Gear::Dagger | Gear::Sword | Gear::Mace))
    }

    fn remove(&mut self, item: Gear) {
        for slot in [&mut self.left, &mut self.right, &mut self.armor] {
            if *slot == Some(item) {
                *slot = None;
            }
        }
    }

    fn equip(&mut self, item: Gear) {
        if let Some(bow) = self.bow().filter(|_| item != Gear::Armor) {
            self.remove(bow);
        }
        match item {
            Gear::Bow | Gear::Longbow => {
                self.left = Some(item);
                self.right = Some(item);
            }
            Gear::Book | Gear::Wand => self.left = Some(item),
            Gear::Armor => self.armor = Some(item),
            _ => self.right = Some(item),
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Change {
    pub target: Equipment,
    pub remaining: u64,
    pub total: u64,
    #[serde(skip)]
    stowing: bool,
}

impl Change {
    pub fn motion(&self) -> f64 {
        if self.stowing && (self.total == 20 || self.remaining >= 20) {
            -((self.total - self.remaining) as f64) / 20.
        } else {
            1. - self.remaining as f64 / 20.
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Character {
    pub class: Class,
    pub gold: u64,
    pub xp: u32,
    pub next_xp: Option<u32>,
    pub points: u32,
    pub inventory: Vec<Gear>,
    pub equipment: Equipment,
    pub change: Option<Change>,
}

fn threshold(level: u32) -> Option<u32> {
    match level {
        1..=4 => Some(100),
        5..=9 => Some(150),
        _ => None,
    }
}

impl Character {
    pub fn new(level: u32) -> Self {
        Self {
            class: Class::Novice,
            gold: 0,
            xp: 0,
            next_xp: threshold(level),
            points: 3 * (level.min(10) - 1),
            inventory: vec![Gear::Dagger, Gear::Book, Gear::Bow],
            equipment: Equipment {
                left: Some(Gear::Book),
                right: Some(Gear::Dagger),
                armor: None,
            },
            change: None,
        }
    }

    pub fn set_level(&mut self, level: u32) {
        self.points = 3 * (level - 1);
        self.xp = 0;
        self.next_xp = threshold(level);
    }

    pub fn award(&mut self, level: &mut NonZeroU32, xp: u32) {
        if let Some(required) = self.next_xp {
            self.xp += xp;
            if self.xp >= required {
                self.xp -= required;
                *level = level.saturating_add(1);
                self.points += 3;
                self.next_xp = threshold(level.get());
                if self.next_xp.is_none() {
                    self.xp = 0;
                }
            }
        }
    }

    pub fn spend(&mut self, stats: &mut Stats, attribute: Attribute) -> bool {
        let value = match attribute {
            Attribute::Strength => &mut stats.strength,
            Attribute::Agility => &mut stats.agility,
            Attribute::Vitality => &mut stats.vitality,
            Attribute::Intelligence => &mut stats.intelligence,
            Attribute::Dexterity => &mut stats.dexterity,
            Attribute::Luck => &mut stats.luck,
        };
        if self.points == 0 || *value == u16::MAX {
            return false;
        }
        self.points -= 1;
        *value += 1;
        true
    }

    pub fn switch(&mut self, item: Gear, equip: bool) -> bool {
        if self.change.is_some()
            || !self.inventory.contains(&item)
            || self.equipment.has(item) == equip
        {
            return false;
        }
        let mut target = self.equipment;
        if equip {
            target.equip(item);
        } else {
            target.remove(item);
        }
        let current = self.equipment;
        let removing = [current.left, current.right, current.armor]
            .into_iter()
            .flatten()
            .any(|old| !target.has(old));
        let total = 20 * (u64::from(removing) + u64::from(equip));
        self.change = Some(Change {
            target,
            total,
            remaining: total,
            stowing: removing,
        });
        true
    }

    pub fn advance(&mut self) {
        let Some(change) = &mut self.change else {
            return;
        };
        change.remaining -= 1;
        if change.remaining == 0 {
            self.equipment = change.target;
            self.change = None;
        } else if change.remaining == 20 {
            for item in [
                self.equipment.left,
                self.equipment.right,
                self.equipment.armor,
            ]
            .into_iter()
            .flatten()
            {
                if !change.target.has(item) {
                    self.equipment.remove(item);
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Derived {
    pub max_hp: u32,
    pub max_stamina: u32,
    pub max_mana: u32,
    pub physical_defense: f32,
    pub magic_defense: f32,
    pub stamina_per_second: f32,
    pub mana_per_second: f32,
    pub physical_cooldown: f32,
    pub spell_cooldown: f32,
    pub critical_percent: u16,
}

impl Derived {
    pub fn new(stats: Stats, character: &Character) -> Self {
        let bonus = |value: u16| u32::from(value.saturating_sub(1));
        let vitality = bonus(stats.vitality);
        let intelligence = bonus(stats.intelligence);
        let warrior = character.class == Class::Warrior;
        let cooldown = |value| (0.6 - 0.012 * bonus(value) as f32).max(0.3);
        Self {
            max_hp: 100 + 5 * vitality + 20 * u32::from(warrior),
            max_stamina: 100 + 5 * bonus(stats.strength),
            max_mana: 100 + 5 * intelligence + 20 * u32::from(character.class == Class::Mage),
            physical_defense: vitality as f32 * 0.5
                + if warrior { 2. } else { 0. }
                + if character.equipment.has(Gear::Armor) {
                    2.
                } else {
                    0.
                },
            magic_defense: intelligence as f32 * 0.5,
            stamina_per_second: 20.
                + bonus(stats.agility) as f32 * 0.5
                + if character.class == Class::Archer {
                    5.
                } else {
                    0.
                },
            mana_per_second: 10. + intelligence as f32 * 0.5,
            physical_cooldown: cooldown(stats.agility),
            spell_cooldown: cooldown(stats.dexterity),
            critical_percent: stats.luck.clamp(1, 100),
        }
    }
}
