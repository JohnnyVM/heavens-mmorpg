use super::{Map, MoveInput, Player, World, RADIUS, TICK_HZ};
use crate::protocol::{ActionResult, AttackKind, PlayerStatus};

pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
pub(super) const MAX_RESOURCE: u32 = 100;
const DRAW_TICKS: u64 = 3 * TICK_HZ as u64;
const COOLDOWN: u64 = 6;

pub enum Action {
    Attack(AttackKind, f32),
    Start,
    Finish(f32, Vec<[f32; 2]>),
}

impl Action {
    pub fn valid(&self) -> bool {
        let valid_yaw = |yaw: f32| yaw.abs() <= std::f32::consts::TAU;
        match self {
            Self::Attack(_, yaw) => valid_yaw(*yaw),
            Self::Start => true,
            Self::Finish(yaw, points) => {
                valid_yaw(*yaw)
                    && (2..=64).contains(&points.len())
                    && points.iter().flatten().all(|v| v.abs() <= 1.0)
            }
        }
    }
}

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
    ready_at: u64,
    drawing_since: Option<u64>,
    last_action: Option<ActionResult>,
    sequence: Option<u32>,
}

impl Combat {
    pub fn new() -> Self {
        Self {
            health: Health::new(PLAYER_HP),
            stamina: MAX_RESOURCE,
            mana: MAX_RESOURCE,
            ready_at: 0,
            drawing_since: None,
            last_action: None,
            sequence: None,
        }
    }

    pub fn status(&self, tick: u64) -> PlayerStatus {
        PlayerStatus {
            stamina: self.stamina,
            mana: self.mana,
            cooldown_ticks: self.ready_at.saturating_sub(tick),
            drawing: self.drawing_since.is_some(),
            last_action: self.last_action.clone(),
        }
    }

    fn report(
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

    pub fn cancel_drawing(&mut self, tick: u64) {
        if self.drawing_since.take().is_some() {
            self.report(tick, "gesture", "cancelled", None, 0);
        }
    }
}

impl Player {
    pub fn advance(&mut self, map: &Map, tick: u64) {
        let combat = &mut self.combat;
        if combat.health.hp == 0 {
            if tick >= combat.health.respawn_at {
                self.position = map.spawn;
                // Preserve the movement sequence floor across respawn.
                self.input = self.input.map(|(input, _)| (input, 0));
                self.combat = Combat {
                    sequence: combat.sequence,
                    ..Combat::new()
                };
            }
            return;
        }
        if tick >= combat.ready_at {
            combat.stamina = (combat.stamina + 2).min(MAX_RESOURCE);
            combat.mana = (combat.mana + 1).min(MAX_RESOURCE);
        }
        if combat
            .drawing_since
            .is_some_and(|start| tick - start > DRAW_TICKS)
        {
            combat.cancel_drawing(tick);
        }
        let Some((input, received)) = self.input else {
            return;
        };
        if tick - received > super::INPUT_TIMEOUT_TICKS {
            return;
        }
        self.yaw = input.yaw;
        let length = input.forward.hypot(input.strafe).max(1.0);
        let (sin, cos) = self.yaw.sin_cos();
        let scale = super::PLAYER_SPEED * super::DT / length;
        let delta = [
            (-sin * input.forward + cos * input.strafe) * scale,
            (-cos * input.forward - sin * input.strafe) * scale,
        ];
        self.position = map.move_entity(self.position, delta);
    }

    fn moving(&self, tick: u64) -> bool {
        self.input.is_some_and(|(input, received)| {
            tick - received <= super::INPUT_TIMEOUT_TICKS && input.moving()
        })
    }
}

impl MoveInput {
    pub fn moving(&self) -> bool {
        self.forward != 0.0 || self.strafe != 0.0
    }
}

impl World {
    pub fn apply_action(&mut self, id: u32, sequence: u32, action: Action) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let combat = &mut player.combat;
        if !action.valid() || combat.sequence.is_some_and(|last| sequence <= last) {
            return;
        }
        combat.sequence = Some(sequence);
        let tick = self.tick;
        if combat.health.hp == 0 {
            return;
        }
        let (ability, yaw) = match action {
            Action::Start => {
                if !player.moving(tick) {
                    player.combat.drawing_since = Some(tick);
                }
                return;
            }
            Action::Finish(yaw, points) => {
                if combat.drawing_since.take().is_none() {
                    return;
                }
                let Some(spell) = recognize(&points) else {
                    combat.report(tick, "gesture", "unrecognized", None, 0);
                    return;
                };
                (spell, yaw)
            }
            Action::Attack(kind, yaw) => {
                combat.cancel_drawing(tick);
                (
                    match kind {
                        AttackKind::Melee => Ability::Melee,
                        AttackKind::Ranged => Ability::Ranged,
                    },
                    yaw,
                )
            }
        };
        let name = ability.name();
        if tick < combat.ready_at {
            combat.report(tick, name, "cooldown", None, 0);
            return;
        }
        if self.map.safe_zone.contains(player.position, 0.0) && !matches!(ability, Ability::Mend) {
            combat.report(tick, name, "protected", None, 0);
            return;
        }
        let (resource, cost, range, damage) = match ability {
            Ability::Melee => (&mut combat.stamina, 12, 2.5, 24),
            Ability::Ranged => (&mut combat.stamina, 18, 14.0, 15),
            Ability::Bolt => (&mut combat.mana, 25, 12.0, 30),
            Ability::Mend => (&mut combat.mana, 20, 0.0, 0),
        };
        if *resource < cost {
            combat.report(tick, name, "exhausted", None, 0);
            return;
        }
        *resource -= cost;
        combat.ready_at = tick + COOLDOWN;
        player.yaw = yaw;
        if matches!(ability, Ability::Mend) {
            let restored = (PLAYER_HP - combat.health.hp).min(30);
            combat.health.hp += restored;
            combat.report(tick, name, "healed", Some(id), restored);
            return;
        }
        let width = if matches!(ability, Ability::Melee) {
            1.1
        } else {
            RADIUS + 0.15
        };
        let (sin, cos) = yaw.sin_cos();
        let [x, z] = player.position;
        let target = self
            .mobs
            .iter_mut()
            .filter_map(|mob| {
                if mob.health.hp == 0 {
                    return None;
                }
                let dx = mob.position[0] - x;
                let dz = mob.position[1] - z;
                let distance = dx.hypot(dz);
                let forward = -dx * sin - dz * cos;
                if distance > range
                    || forward < 0.0
                    || (dx * cos - dz * sin).abs() > width
                    || !self.map.clear_path(player.position, mob.position, 0.0)
                {
                    return None;
                }
                Some((distance, mob))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, mob)) = target {
            let dealt = mob.hit(id, damage, tick);
            combat.report(tick, name, "hit", Some(mob.id), dealt);
        } else {
            combat.report(tick, name, "miss", None, 0);
        }
    }
}
