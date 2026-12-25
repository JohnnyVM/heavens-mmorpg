use super::{
    entity::{Body, Npc},
    Input, Instance, Map, RADIUS, TICK_HZ,
};
use crate::protocol::{ActionResult, AdventurerStatus, AttackKind};
pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
pub(super) const MAX_RESOURCE: u32 = 100;
const DRAW_TICKS: u64 = 3 * TICK_HZ as u64;
const COOLDOWN: u64 = 6;

#[derive(Clone, Copy)]
enum Ability {
    Melee,
    Ranged,
    Bolt,
    Mend,
}

impl Ability {
    fn name(self) -> &'static str {
        match self {
            Self::Melee => "melee",
            Self::Ranged => "ranged",
            Self::Bolt => "bolt",
            Self::Mend => "mend",
        }
    }
}

// Screen coordinates increase downwards. Recognize an upward stroke or a V
// with two diagonals, independent of the starting point and drawing speed.
fn recognize(points: &[[f32; 2]]) -> Option<Ability> {
    let [x, y] = points[0];
    let [end_x, end_y] = *points.last()?;
    if y - end_y >= 0.18
        && points.iter().all(|p| (p[0] - x).abs() <= 0.10)
        && points
            .windows(2)
            .all(|pair| pair[1][1] <= pair[0][1] + 0.02)
    {
        return Some(Ability::Bolt);
    }
    let turn = points
        .iter()
        .enumerate()
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))?
        .0;
    let [mid_x, mid_y] = points[turn];
    if mid_x - x >= 0.10
        && end_x - mid_x >= 0.10
        && mid_y - y >= 0.12
        && mid_y - end_y >= 0.12
        && points.windows(2).enumerate().all(|(i, pair)| {
            let dx = pair[1][0] - pair[0][0];
            let dy = pair[1][1] - pair[0][1];
            dx >= -0.02 && if i < turn { dy >= -0.02 } else { dy <= 0.02 }
        })
    {
        return Some(Ability::Mend);
    }
    None
}

pub(super) struct Health {
    pub hp: u32,
    pub last_hit: Option<u64>,
    pub respawn_at: u64,
}

impl Health {
    pub fn new(hp: u32) -> Self {
        Self {
            hp,
            last_hit: None,
            respawn_at: 0,
        }
    }

    pub fn damage(&mut self, amount: u32, tick: u64, delay: u64) -> u32 {
        let dealt = self.hp.min(amount);
        self.hp -= dealt;
        self.last_hit = Some(tick);
        if self.hp == 0 {
            self.respawn_at = tick + delay;
        }
        dealt
    }
}

pub(super) struct Combat {
    pub health: Health,
    pub(super) stamina: u32,
    pub(super) mana: u32,
    pub ready_at: u64,
    drawing_since: Option<u64>,
    pub(super) last_action: Option<ActionResult>,
}

impl Combat {
    pub fn new(hp: u32) -> Self {
        Self {
            health: Health::new(hp),
            stamina: MAX_RESOURCE,
            mana: MAX_RESOURCE,
            ready_at: 0,
            drawing_since: None,
            last_action: None,
        }
    }

    pub fn status(&self, tick: u64) -> AdventurerStatus {
        AdventurerStatus {
            stamina: self.stamina,
            mana: self.mana,
            cooldown_ticks: self.ready_at.saturating_sub(tick),
            drawing: self.drawing_since.is_some(),
            last_action: self.last_action.clone(),
            dialogue: None,
            can_talk: false,
        }
    }

    pub(super) fn report(
        &mut self,
        tick: u64,
        action: &'static str,
        result: &'static str,
        target_id: Option<u32>,
        amount: u32,
    ) {
        self.last_action = Some(ActionResult {
            tick,
            action,
            result,
            target_id,
            amount,
        });
    }

    pub fn forget(&mut self, id: u32) {
        if let Some(action) = &mut self.last_action {
            if action.target_id == Some(id) {
                action.target_id = None;
            }
        }
    }

    pub fn recover(&mut self, tick: u64) {
        if tick >= self.ready_at {
            self.stamina = (self.stamina + 2).min(MAX_RESOURCE);
            self.mana = (self.mana + 1).min(MAX_RESOURCE);
        }
        if self
            .drawing_since
            .is_some_and(|start| tick - start > DRAW_TICKS)
        {
            self.cancel_drawing(tick);
        }
    }

    pub fn cancel_drawing(&mut self, tick: u64) {
        if self.drawing_since.take().is_some() {
            self.report(tick, "gesture", "cancelled", None, 0);
        }
    }
}

pub(super) struct Strike {
    name: &'static str,
    range: f32,
    width: f32,
    pub damage: u32,
}

impl Strike {
    pub fn monster_melee() -> Self {
        Self {
            name: "melee",
            range: 1.6,
            width: 1.1,
            damage: 9,
        }
    }
}

impl Body {
    pub fn moving(&self, tick: u64) -> bool {
        self.movement.is_some_and(|(forward, strafe, received)| {
            tick - received <= super::INPUT_TIMEOUT_TICKS && (forward != 0. || strafe != 0.)
        })
    }
}

impl Npc {
    pub fn adventurer_action(
        &mut self,
        action: Input,
        map: &Map,
        tick: u64,
        id: u32,
    ) -> Option<Strike> {
        let moving = self.body.moving(tick);
        let combat = &mut self.body.combat;
        let ability = match action {
            Input::Start => {
                if !moving {
                    combat.drawing_since = Some(tick);
                }
                return None;
            }
            Input::Finish(points) => {
                combat.drawing_since.take()?;
                let Some(spell) = recognize(&points) else {
                    combat.report(tick, "gesture", "unrecognized", None, 0);
                    return None;
                };
                spell
            }
            Input::Attack(kind) => {
                combat.cancel_drawing(tick);
                match kind {
                    AttackKind::Melee => Ability::Melee,
                    AttackKind::Ranged => Ability::Ranged,
                }
            }
            _ => unreachable!(),
        };
        let name = ability.name();
        if tick < combat.ready_at {
            combat.report(tick, name, "cooldown", None, 0);
            return None;
        }
        if map.safe(self.body.position) && !matches!(ability, Ability::Mend) {
            combat.report(tick, name, "protected", None, 0);
            return None;
        }
        let (resource, cost, range, damage) = match ability {
            Ability::Melee => (&mut combat.stamina, 12, 2.5, 24),
            Ability::Ranged => (&mut combat.stamina, 18, 14.0, 15),
            Ability::Bolt => (&mut combat.mana, 25, 12.0, 30),
            Ability::Mend => (&mut combat.mana, 20, 0.0, 0),
        };
        if *resource < cost {
            combat.report(tick, name, "exhausted", None, 0);
            return None;
        }
        *resource -= cost;
        combat.ready_at = tick + COOLDOWN;
        if matches!(ability, Ability::Mend) {
            let restored = (PLAYER_HP - combat.health.hp).min(30);
            combat.health.hp += restored;
            combat.report(tick, name, "healed", Some(id), restored);
            return None;
        }
        let width = if matches!(ability, Ability::Melee) {
            1.1
        } else {
            RADIUS + 0.15
        };

        Some(Strike {
            name,
            range,
            width,
            damage,
        })
    }
}

impl Instance {
    pub(super) fn act(&mut self, id: u32, input: Input) {
        let entity = self.entities.get_mut(&id).unwrap();
        let Some(strike) = entity.receive_command(input, &self.map, self.tick, id) else {
            return;
        };
        let attacker = &self.entities[&id];
        let body = attacker.body();
        let target = self
            .entities
            .iter()
            .filter_map(|(&other, entity)| {
                let target = entity.body();
                if !attacker.can_target(entity.as_ref())
                    || target.combat.health.hp == 0
                    || self.map.safe(target.position)
                    || !body.in_pasture(&self.map, target.position)
                {
                    return None;
                }
                body.aim_distance(&self.map, target.position, strike.range, strike.width)
                    .map(|d| (d, other))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let hit = target.map(|(_, other)| {
            let dealt = self
                .entities
                .get_mut(&other)
                .unwrap()
                .damage(id, strike.damage, self.tick);
            if self.entities[&other].body().combat.health.hp == 0 {
                self.end_conversation(other);
            }
            (other, dealt)
        });
        let combat = &mut self.entities.get_mut(&id).unwrap().body_mut().combat;
        if let Some((other, dealt)) = hit {
            combat.report(self.tick, strike.name, "hit", Some(other), dealt);
        } else {
            combat.report(self.tick, strike.name, "miss", None, 0);
        }
    }
}
