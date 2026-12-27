use super::{
    damage::{Damage, DamageType},
    entity::{distance, Body, Entity, Npc},
    orders::Attack,
    rpg::{Class, Derived, Gear},
    AreaKind, Input, Instance, Map, RADIUS, TICK_HZ,
};
use crate::protocol::{
    ActionResult, AdventurerStatus, AttackKind, EntityKind, ProjectileImpact, ProjectileState,
    SpellDraw,
};
pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
const MAX_RESOURCE: u32 = 100;

#[derive(Clone, Copy)]
pub(super) enum Ability {
    Melee,
    Arrow {
        strength: f32,
        offset: f32,
        double: bool,
    },
    Bolt,
    Mend,
    HeavyStrike,
    FireBolt,
    GreaterMend,
}

impl Ability {
    fn name(self) -> &'static str {
        match self {
            Self::Melee => "melee",
            Self::Arrow { double: false, .. } => "ranged",
            Self::Arrow { double: true, .. } => "double_shot",
            Self::Bolt => "bolt",
            Self::Mend => "mend",
            Self::HeavyStrike => "heavy_strike",
            Self::FireBolt => "fire_bolt",
            Self::GreaterMend => "greater_mend",
        }
    }

    fn class(self) -> Option<Class> {
        match self {
            Self::Arrow { double: true, .. } => Some(Class::Archer),
            Self::HeavyStrike => Some(Class::Warrior),
            Self::FireBolt => Some(Class::Mage),
            Self::GreaterMend => Some(Class::Cleric),
            _ => None,
        }
    }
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
    cooldown_fraction: f32,
    next_heal: Option<u64>,
    stamina_fraction: f32,
    mana_fraction: f32,
    pub(super) last_action: Option<ActionResult>,
    spell_draw: Option<SpellDraw>,
}

impl Combat {
    pub fn new(hp: u32) -> Self {
        Self {
            health: Health::new(hp),
            stamina: MAX_RESOURCE,
            mana: MAX_RESOURCE,
            ready_at: 0,
            cooldown_fraction: 0.,
            next_heal: None,
            stamina_fraction: 0.,
            mana_fraction: 0.,
            last_action: None,
            spell_draw: None,
        }
    }

    pub fn change_clock(&mut self, from: u64, to: u64) {
        self.ready_at = to + self.ready_at.saturating_sub(from);
        self.next_heal = self.next_heal.map(|tick| to + tick.saturating_sub(from));
        self.health.last_hit = None;
        self.last_action = None;
        self.spell_draw = None;
    }

    pub fn status(&self, tick: u64) -> AdventurerStatus {
        AdventurerStatus {
            stamina: self.stamina,
            mana: self.mana,
            cooldown_ticks: self.ready_at.saturating_sub(tick),
            spell_draw: self.spell_draw.clone(),
            last_action: self.last_action.clone(),
            dialogue: None,
            can_talk: false,
            invitation: None,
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
            damage_type: None,
            critical: false,
        });
    }

    pub fn forget(&mut self, id: u32) {
        if let Some(action) = &mut self.last_action {
            if action.target_id == Some(id) {
                action.target_id = None;
            }
        }
    }

    pub fn recover(&mut self, tick: u64, derived: Option<Derived>) {
        let Some(stats) = derived else { return };
        if self.health.hp >= stats.max_hp {
            self.next_heal = None;
        } else if tick >= *self.next_heal.get_or_insert(tick + 99) {
            self.health.hp += 1;
            self.next_heal = Some(tick + 100);
        }
        if tick >= self.ready_at {
            self.stamina_fraction += stats.stamina_per_second / TICK_HZ as f32;
            self.mana_fraction += stats.mana_per_second / TICK_HZ as f32;
            self.stamina = (self.stamina + self.stamina_fraction as u32).min(stats.max_stamina);
            self.mana = (self.mana + self.mana_fraction as u32).min(stats.max_mana);
            self.stamina_fraction = if self.stamina == stats.max_stamina {
                0.
            } else {
                self.stamina_fraction.fract()
            };
            self.mana_fraction = if self.mana == stats.max_mana {
                0.
            } else {
                self.mana_fraction.fract()
            };
        }
    }
}

pub(super) struct Strike {
    name: &'static str,
    range: f32,
    width: f32,
    pub damage: Damage,
    offset: f32,
    hits: u8,
    heal: bool,
    heal_party: bool,
    projectile: bool,
    gravity: bool,
    pitch: f32,
}

impl Strike {
    pub fn monster_melee() -> Self {
        Self {
            name: "melee",
            range: 1.6,
            width: 1.1,
            damage: Damage {
                kind: DamageType::Blunt,
                power: 9.,
            },
            offset: 0.,
            hits: 1,
            heal: false,
            heal_party: false,
            projectile: false,
            gravity: false,
            pitch: 0.,
        }
    }
}

pub(super) struct Projectile {
    id: u64,
    pub(super) source: u32,
    name: &'static str,
    position: [f32; 3],
    origin: [f32; 3],
    velocity: [f32; 3],
    remaining: f32,
    damage: Damage,
    multiplier: u8,
    critical: bool,
    gravity: bool,
    practice_only: bool,
    launched: u64,
}

impl Projectile {
    pub fn snapshot(&self) -> ProjectileState {
        ProjectileState {
            id: self.id,
            kind: self.name,
            position: self.position,
            velocity: self.velocity,
        }
    }
}

fn box_contact(from: [f32; 3], to: [f32; 3], min: [f32; 3], max: [f32; 3]) -> Option<f32> {
    let mut enter = 0.0_f32;
    let mut exit = 1.0_f32;
    for axis in 0..3 {
        let delta = to[axis] - from[axis];
        if delta == 0. {
            if from[axis] < min[axis] || from[axis] > max[axis] {
                return None;
            }
        } else {
            let a = (min[axis] - from[axis]) / delta;
            let b = (max[axis] - from[axis]) / delta;
            enter = enter.max(a.min(b));
            exit = exit.min(a.max(b));
        }
    }
    (enter <= exit).then_some(enter)
}

fn actor_contact(from: [f32; 3], to: [f32; 3], actor: &dyn Entity) -> Option<f32> {
    let center = actor.body().position;
    let height = match actor.kind() {
        EntityKind::Guard | EntityKind::Patrol | EntityKind::Cockroach => 0.5,
        _ => 1.8,
    };
    let dx = to[0] - from[0];
    let dz = to[2] - from[2];
    let x = from[0] - center[0];
    let z = from[2] - center[1];
    let a = dx * dx + dz * dz;
    let b = 2. * (x * dx + z * dz);
    let c = x * x + z * z - RADIUS * RADIUS;
    let (mut enter, mut exit) = if a == 0. {
        if c > 0. {
            return None;
        }
        (0., 1.)
    } else {
        let discriminant = b * b - 4. * a * c;
        if discriminant < 0. {
            return None;
        }
        let root = discriminant.sqrt();
        (
            ((-b - root) / (2. * a)).max(0.),
            ((-b + root) / (2. * a)).min(1.),
        )
    };
    let dy = to[1] - from[1];
    if dy == 0. {
        if !(0. ..=height).contains(&from[1]) {
            return None;
        }
    } else {
        let a = -from[1] / dy;
        let b = (height - from[1]) / dy;
        enter = enter.max(a.min(b));
        exit = exit.min(a.max(b));
    }
    (enter <= exit).then_some(enter)
}

impl Body {
    pub fn moving(&self, tick: u64) -> bool {
        self.movement.is_some_and(|(forward, strafe, received)| {
            tick - received <= super::INPUT_TIMEOUT_TICKS && (forward != 0. || strafe != 0.)
        })
    }
}

impl Npc {
    pub fn adventurer_action(&mut self, action: Input, map: &Map, tick: u64) -> Option<Strike> {
        let moving = self.body.moving(tick);
        let derived = self.body.derived().unwrap();
        let character = self.body.character.as_mut().unwrap();
        let combat = &mut self.body.combat;
        let equipment = character.equipment;
        let bow = equipment.bow();
        let safe = map.safe(self.body.position);
        if character.change.is_some() {
            combat.report(tick, "equipment", "changing", None, 0);
            return None;
        }
        let (ability, pitch, draw) = match action {
            Input::Equip(item, equip) => {
                let result = if character.switch(item, equip) {
                    "changing"
                } else {
                    "unavailable"
                };
                combat.report(tick, "equipment", result, None, 0);
                return None;
            }
            Input::Spend(attribute) => {
                let result = if !safe {
                    "safe_zone_required"
                } else if character.spend(&mut self.body.stats, attribute) {
                    "spent"
                } else {
                    "unavailable"
                };
                combat.report(tick, "attribute", result, None, 0);
                return None;
            }
            Input::Class(class) => {
                let result = if !safe {
                    "safe_zone_required"
                } else if self.body.level.get() < 5
                    || character.class != Class::Novice
                    || class == Class::Novice
                {
                    "unavailable"
                } else {
                    character.class = class;
                    "selected"
                };
                combat.report(tick, "class", result, None, 0);
                return None;
            }
            Input::Attack(Attack::Melee) => (Ability::Melee, 0., None),
            Input::Attack(Attack::HeavyStrike) => (Ability::HeavyStrike, 0., None),
            Input::Attack(Attack::Arrow {
                strength,
                offset,
                pitch,
                double,
            }) => (
                Ability::Arrow {
                    strength,
                    offset,
                    double,
                },
                pitch,
                None,
            ),
            Input::Attack(Attack::Spell {
                kind,
                pitch,
                started_at_ms,
                duration_ms,
            }) => {
                let ability = match kind {
                    AttackKind::Bolt => Ability::Bolt,
                    AttackKind::Mend => Ability::Mend,
                    AttackKind::FireBolt => Ability::FireBolt,
                    AttackKind::GreaterMend => Ability::GreaterMend,
                    _ => return None,
                };
                (ability, pitch, Some((started_at_ms, duration_ms)))
            }
            _ => return None,
        };
        let name = ability.name();
        let healing = matches!(ability, Ability::Mend | Ability::GreaterMend);
        let spell = healing || matches!(ability, Ability::Bolt | Ability::FireBolt);
        let blocked = if ability
            .class()
            .is_some_and(|required| character.class != required)
        {
            Some("class_required")
        } else if spell && moving {
            Some("moving")
        } else if spell && !equipment.has(Gear::Book) && !equipment.has(Gear::Wand) {
            Some("crystal_required")
        } else if matches!(ability, Ability::Arrow { .. }) && bow.is_none() {
            Some("bow_required")
        } else if matches!(ability, Ability::HeavyStrike) && equipment.melee().is_none() {
            Some("weapon_required")
        } else if bow.is_some() && matches!(ability, Ability::Melee) {
            Some("hands_occupied")
        } else if tick < combat.ready_at {
            Some("cooldown")
        } else if safe && !healing && map.area(AreaKind::Training, self.body.position).is_none() {
            Some("protected")
        } else {
            None
        };
        if let Some(reason) = blocked {
            combat.report(tick, name, reason, None, 0);
            return None;
        }
        let cost = match ability {
            Ability::Melee => 12,
            Ability::HeavyStrike => 24,
            Ability::Arrow { double: false, .. } => 18,
            Ability::Arrow { double: true, .. } => 30,
            Ability::Bolt => 25,
            Ability::Mend => 20,
            Ability::FireBolt | Ability::GreaterMend => 35,
        };
        let resource = if spell {
            &mut combat.mana
        } else {
            &mut combat.stamina
        };
        if *resource < cost {
            combat.report(tick, name, "exhausted", None, 0);
            return None;
        }
        *resource -= cost;
        if let Some((started_at_ms, duration_ms)) = draw {
            combat.spell_draw = Some(SpellDraw {
                started_at_ms,
                duration_ms,
                cast_tick: tick,
            });
        }
        let cooldown = if spell {
            derived.spell_cooldown
        } else {
            derived.physical_cooldown
        };
        // Carry fractional ticks forward so small speed bonuses affect repeated attacks.
        let duration = cooldown * TICK_HZ as f32 + combat.cooldown_fraction;
        combat.ready_at = tick + duration.round() as u64;
        combat.cooldown_fraction = duration - duration.round();
        let mut strike = Strike {
            name,
            range: 12.,
            width: RADIUS + 0.15,
            damage: Damage::spell(
                matches!(ability, Ability::FireBolt),
                self.body.stats,
                character.class,
            ),
            offset: 0.,
            hits: 1,
            heal: healing,
            heal_party: matches!(ability, Ability::GreaterMend),
            projectile: matches!(
                ability,
                Ability::Arrow { .. } | Ability::Bolt | Ability::FireBolt
            ),
            gravity: matches!(ability, Ability::Arrow { .. }),
            pitch,
        };
        if matches!(ability, Ability::Bolt | Ability::FireBolt) && equipment.has(Gear::Wand) {
            strike.damage.power *= 1.25;
        }
        match ability {
            Ability::Melee | Ability::HeavyStrike => {
                strike.range = 2.5;
                strike.width = 1.1;
                strike.damage = Damage::weapon(equipment.melee(), self.body.stats);
                if matches!(ability, Ability::HeavyStrike) {
                    strike.damage.power *= 1.75;
                }
            }
            Ability::Arrow {
                strength,
                offset,
                double,
            } => {
                strike.range = 14. * strength;
                strike.offset = offset;
                strike.hits = if double { 2 } else { 1 };
                strike.damage = Damage::weapon(bow, self.body.stats);
                strike.damage.power *= f64::from(strength);
            }
            Ability::Mend | Ability::GreaterMend => {
                strike.damage.power = if matches!(ability, Ability::Mend) {
                    30.
                } else {
                    60.
                };
                if character.class == Class::Cleric {
                    strike.damage.power *= 1.3;
                }
            }
            _ => {}
        }
        Some(strike)
    }
}

impl Instance {
    pub(super) fn advance_projectiles(&mut self) {
        while self
            .projectile_impacts
            .front()
            .is_some_and(|impact| self.tick.saturating_sub(impact.tick) > 20)
        {
            self.projectile_impacts.pop_front();
        }
        let projectiles = std::mem::take(&mut self.projectiles);
        for mut projectile in projectiles {
            if !self.entities.contains_key(&projectile.source) {
                continue;
            }
            let dt = projectile.remaining.min(super::DT);
            let from = projectile.position;
            let mut to = std::array::from_fn(|axis| from[axis] + projectile.velocity[axis] * dt);
            if projectile.gravity {
                to[1] -= 0.5 * 9.81 * dt * dt;
                projectile.velocity[1] -= 9.81 * dt;
            }
            projectile.remaining -= dt;
            let mut contact = 1.0_f32;
            let mut hit = None;
            let mut stopped = false;
            if to[1] <= 0. && from[1] > 0. {
                contact = from[1] / (from[1] - to[1]);
                stopped = true;
            }
            for axis in [0, 2] {
                let map_axis = axis / 2;
                let delta = to[axis] - from[axis];
                if delta != 0. {
                    let edge = if delta > 0. {
                        self.map.bounds.max[map_axis]
                    } else {
                        self.map.bounds.min[map_axis]
                    };
                    let t = (edge - from[axis]) / delta;
                    if (0. ..=contact).contains(&t) {
                        contact = t;
                        stopped = true;
                    }
                }
            }
            for obstacle in &self.map.obstacles {
                let min = [obstacle.rect.min[0], 0., obstacle.rect.min[1]];
                let max = [obstacle.rect.max[0], obstacle.height, obstacle.rect.max[1]];
                if let Some(t) = box_contact(from, to, min, max).filter(|&t| t <= contact) {
                    contact = t;
                    stopped = true;
                }
            }
            for (&id, entity) in &self.entities {
                if id == projectile.source || entity.body().combat.health.hp == 0 {
                    continue;
                }
                if let Some(t) = actor_contact(from, to, entity.as_ref())
                    .filter(|&t| t < contact || t == contact && !stopped)
                {
                    contact = t;
                    hit = Some(id);
                    stopped = true;
                }
            }
            stopped |= projectile.remaining <= 0.;
            let mut outcome = "miss";
            let mut amount = 0;
            if let Some(target_id) = hit {
                let target = &self.entities[&target_id];
                let protected = !target.kind().practice()
                    && (projectile.practice_only || self.map.safe(target.body().position));
                let dealt = if protected {
                    0
                } else {
                    self.resolve_hit(
                        projectile.source,
                        target_id,
                        projectile.damage,
                        projectile.critical,
                        projectile.multiplier,
                    )
                };
                outcome = if protected { "protected" } else { "hit" };
                amount = dealt;
                let combat = &mut self
                    .entities
                    .get_mut(&projectile.source)
                    .unwrap()
                    .body_mut()
                    .combat;
                if combat.last_action.as_ref().is_some_and(|action| {
                    action.tick == projectile.launched && action.result == "launched"
                }) {
                    combat.report(
                        self.tick,
                        projectile.name,
                        if protected { "protected" } else { "hit" },
                        Some(target_id),
                        dealt,
                    );
                    if let Some(result) = &mut combat.last_action {
                        if !protected {
                            result.damage_type = Some(projectile.damage.kind);
                            result.critical = projectile.critical;
                        }
                    }
                }
            } else if stopped {
                let combat = &mut self
                    .entities
                    .get_mut(&projectile.source)
                    .unwrap()
                    .body_mut()
                    .combat;
                if combat.last_action.as_ref().is_some_and(|action| {
                    action.tick == projectile.launched && action.result == "launched"
                }) {
                    combat.report(self.tick, projectile.name, "miss", None, 0);
                }
            }
            if stopped {
                let position =
                    std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * contact);
                self.projectile_impacts.push_back(ProjectileImpact {
                    id: projectile.id,
                    source_id: projectile.source,
                    kind: projectile.name,
                    origin: projectile.origin,
                    position,
                    tick: self.tick,
                    target_id: hit,
                    result: outcome,
                    amount,
                    critical: projectile.critical && outcome == "hit",
                });
            } else {
                projectile.position = to;
                self.projectiles.push(projectile);
            }
        }
    }

    pub(super) fn act(&mut self, id: u32, input: Input) {
        let Some(input) = input.validated() else {
            return;
        };
        let entity = self.entities.get_mut(&id).unwrap();
        let Some(strike) = entity.receive_command(input, &self.map, self.tick, id) else {
            return;
        };
        let attacker = &self.entities[&id];
        let body = attacker.body();
        if strike.projectile {
            let yaw = body.yaw + strike.offset;
            let critical = rand::random_range(0..100)
                < body.derived().map_or(0, |stats| stats.critical_percent);
            let speed = if strike.gravity { 20. } else { 8. };
            let projectile = Projectile {
                id: self.next_projectile_id,
                source: id,
                name: strike.name,
                position: [body.position[0], 1.65, body.position[1]],
                origin: [body.position[0], 1.65, body.position[1]],
                velocity: [
                    -yaw.sin() * strike.pitch.cos() * speed,
                    strike.pitch.sin() * speed,
                    -yaw.cos() * strike.pitch.cos() * speed,
                ],
                remaining: strike.range / speed,
                damage: strike.damage,
                multiplier: strike.hits,
                critical,
                gravity: strike.gravity,
                practice_only: self.map.safe(body.position),
                launched: self.tick,
            };
            self.next_projectile_id += 1;
            self.projectiles.push(projectile);
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .report(self.tick, strike.name, "launched", None, 0);
            return;
        }
        let target = self
            .entities
            .iter()
            .filter_map(|(&other, entity)| {
                let target = entity.body();
                if target.combat.health.hp == 0 || other == id {
                    return None;
                }
                if strike.heal {
                    if !strike.heal_party || !self.parties.members(id).contains(&other) {
                        return None;
                    }
                } else if !attacker.can_target(entity.as_ref())
                    || !body.in_pasture(&self.map, target.position)
                    || entity.kind() == EntityKind::Bullseye
                {
                    return None;
                }
                body.aim_offset(
                    &self.map,
                    target.position,
                    strike.range,
                    strike.width,
                    strike.offset,
                )
                .map(|d| (d, other))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, other)| other);
        if strike.heal {
            let other = target.unwrap_or(id);
            let target = self.entities.get_mut(&other).unwrap().body_mut();
            let max_hp = target.derived().unwrap().max_hp;
            let hp = &mut target.combat.health.hp;
            let restored = (max_hp - *hp).min(strike.damage.power as u32);
            *hp += restored;
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .report(self.tick, strike.name, "healed", Some(other), restored);
            return;
        }
        let Some(other) = target else {
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .report(self.tick, strike.name, "miss", None, 0);
            return;
        };
        let target = &self.entities[&other];
        if !target.kind().practice()
            && (self.map.safe(body.position) || self.map.safe(target.body().position))
        {
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .report(self.tick, strike.name, "protected", Some(other), 0);
            return;
        }
        let critical_percent = body.derived().map_or(0, |stats| stats.critical_percent);
        let critical = rand::random_range(0..100) < critical_percent;
        let total = self.resolve_hit(id, other, strike.damage, critical, strike.hits);
        let combat = &mut self.entities.get_mut(&id).unwrap().body_mut().combat;
        combat.report(self.tick, strike.name, "hit", Some(other), total);
        if let Some(result) = &mut combat.last_action {
            result.damage_type = Some(strike.damage.kind);
            result.critical = critical;
        }
    }

    pub(super) fn resolve_hit(
        &mut self,
        source: u32,
        target: u32,
        damage: Damage,
        critical: bool,
        multiplier: u8,
    ) -> u32 {
        let body = self.entities[&target].body();
        if self.map.safe(body.position) && !self.entities[&target].kind().practice() {
            return 0;
        }
        let amount = damage
            .resolve(body.derived(), body.resistances, critical)
            .saturating_mul(u32::from(multiplier));
        let dealt = self
            .entities
            .get_mut(&target)
            .unwrap()
            .damage(source, amount, self.tick);
        if self.entities[&target].body().combat.health.hp == 0 {
            self.end_conversation(target);
            if matches!(
                self.entities[&target].kind(),
                EntityKind::Guard | EntityKind::Patrol | EntityKind::Cockroach
            ) {
                self.award_kill(source, target);
            }
        }
        dealt
    }

    fn award_kill(&mut self, killer: u32, victim: u32) {
        let target = self.entities[&victim].body();
        let position = target.position;
        let (reward, gold) = if target.level.get() >= 5 {
            (50, 20)
        } else {
            (25, 10)
        };
        if self.entities[&killer].body().character.is_none() {
            return;
        }
        let mut eligible = vec![killer];
        for member in self.parties.members(killer) {
            let Some(entity) = self.entities.get(&member) else {
                continue;
            };
            let body = entity.body();
            if member != killer
                && body.combat.health.hp > 0
                && distance(body.position, position) <= 20.
            {
                eligible.push(member);
            }
        }
        let count = eligible.len() as u32;
        for member in eligible {
            let body = self.entities.get_mut(&member).unwrap().body_mut();
            let xp = reward / count + if member == killer { reward % count } else { 0 };
            let character = body.character.as_mut().unwrap();
            character.award(&mut body.level, xp);
            character.gold +=
                u64::from(gold / count + if member == killer { gold % count } else { 0 });
        }
    }
}
