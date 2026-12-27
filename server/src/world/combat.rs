use super::{
    damage::{Damage, DamageType},
    entity::{distance, Body, Entity, Npc},
    orders::Attack,
    rpg::{Class, Derived, Gear},
    shape::{dot, forward, right, scale, sub, Point},
    AreaKind, Input, Instance, Map, TICK_HZ,
};
use crate::protocol::{
    ActionResult, AdventurerStatus, AttackAnimation, AttackKind, CombatHit, EntityKind,
    ProjectileImpact, ProjectileState, SpellDraw,
};
pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
const MAX_RESOURCE: u32 = 100;
pub(super) const LUNGE: f32 = 0.5;
const PUSH_PER_STRENGTH: f32 = 0.1;
const PUSH_DELAY: u64 = 3;

pub(super) fn reach(weapon: Option<Gear>) -> f32 {
    match weapon {
        Some(Gear::Dagger) => 0.945,
        Some(Gear::Sword) => 1.17,
        Some(Gear::Mace) => 1.05,
        _ => 0.58,
    }
}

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
    pub pushed_until: u64,
    pub hostile_until: std::collections::BTreeMap<u32, u64>,
    pub animation: Option<AttackAnimation>,
    pending: Option<Strike>,
    lunge: Option<(u64, f32)>,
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
            pushed_until: 0,
            hostile_until: Default::default(),
            animation: None,
            pending: None,
            lunge: None,
            cooldown_fraction: 0.,
            next_heal: None,
            stamina_fraction: 0.,
            mana_fraction: 0.,
            last_action: None,
            spell_draw: None,
        }
    }

    pub fn cancel_attack(&mut self) {
        self.animation = None;
        self.pending = None;
        self.lunge = None;
    }

    pub fn in_lunge(&self, tick: u64) -> bool {
        self.lunge.is_some_and(|(start, _)| tick < start + 3)
    }

    pub fn change_clock(&mut self, from: u64, to: u64) {
        self.cancel_attack();
        self.pushed_until = 0;
        self.hostile_until.clear();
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
        self.hostile_until.remove(&id);
        if let Some(action) = &mut self.last_action {
            if action.target_id == Some(id) {
                action.target_id = None;
            }
        }
    }

    pub fn recover(&mut self, tick: u64, derived: Option<Derived>) {
        self.hostile_until.retain(|_, until| *until > tick);
        if self.animation.as_ref().is_some_and(|a| tick > a.tick + 5) {
            self.animation = None;
        }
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
    push: f32,
    weapon: Option<Gear>,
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
            range: LUNGE,
            push: 0.,
            weapon: None,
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
    push: f32,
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
    let body = actor.body();
    body.footprint().projectile(from, to, body.shape.height)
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
            push: 0.,
            weapon: None,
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
                strike.weapon = equipment.melee();
                strike.range = reach(strike.weapon);
                strike.push = f32::from(self.body.stats.strength) * PUSH_PER_STRENGTH;
                strike.damage = Damage::weapon(equipment.melee(), self.body.stats);
                if matches!(ability, Ability::HeavyStrike) {
                    strike.damage.power *= 1.75;
                    strike.push += 4. * PUSH_PER_STRENGTH;
                }
            }
            Ability::Arrow {
                strength,
                offset,
                double,
            } => {
                strike.range = 14. * strength;
                strike.push = if bow == Some(Gear::Longbow) { 10. } else { 5. }
                    * strength
                    * PUSH_PER_STRENGTH;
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
        self.hits.retain(|hit| self.tick - hit.tick < 10);
        self.projectile_impacts.retain(|impact| {
            let arrow = matches!(impact.kind, "ranged" | "double_shot");
            let duration = if !impact.contact {
                1
            } else if arrow {
                310
            } else {
                50
            };
            self.tick - impact.tick < duration
                && impact.target_id.is_none_or(|id| {
                    self.entities
                        .get(&id)
                        .is_some_and(|e| e.body().combat.health.hp > 0)
                })
        });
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
            let surface = stopped;
            stopped |= projectile.remaining <= 0.;
            let position =
                std::array::from_fn(|axis| from[axis] + (to[axis] - from[axis]) * contact);
            let mut attached = None;
            let mut outcome = "miss";
            let mut amount = 0;
            if let Some(target_id) = hit {
                let target = &self.entities[&target_id];
                let body = target.body();
                let offset = sub([position[0], position[2]], body.position);
                attached = Some([
                    dot(offset, right(body.yaw)),
                    position[1],
                    -dot(offset, forward(body.yaw)),
                ]);
                let direction = [projectile.velocity[0], projectile.velocity[2]];
                projectile.critical |= dot(direction, forward(body.yaw)) > 0.;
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
                if dealt > 0 && projectile.push > 0. {
                    self.knockback(target_id, direction, projectile.push);
                }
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
                if hit.is_some_and(|id| self.entities[&id].body().combat.health.hp == 0) {
                    continue;
                }
                self.projectile_impacts.push_back(ProjectileImpact {
                    id: projectile.id,
                    source_id: projectile.source,
                    kind: projectile.name,
                    velocity: projectile.velocity,
                    contact: surface,
                    attached,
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
        if let Input::Aim(yaw) = input {
            let mut entity = self.entities.remove(&id).unwrap();
            let body = entity.body_mut();
            if body.combat.health.hp > 0 && !body.combat.in_lunge(self.tick) {
                body.turn(&self.map, &self.entities, yaw);
            }
            self.entities.insert(id, entity);
            return;
        }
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
                push: strike.push,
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
            let animation = AttackAnimation {
                tick: self.tick + 1,
                kind: strike.name,
                yaw,
                height: 1.65,
            };
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .animation = Some(animation);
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
        if strike.heal {
            let animation = AttackAnimation {
                tick: self.tick + 1,
                kind: strike.name,
                yaw: body.yaw,
                height: 1.65,
            };
            let other = if strike.heal_party {
                self.parties
                    .members(id)
                    .into_iter()
                    .filter(|&other| other != id)
                    .filter_map(|other| {
                        let target = self.entities.get(&other)?.body();
                        if target.combat.health.hp == 0 {
                            return None;
                        }
                        body.aim_distance(&self.map, target.position, strike.range, 0.5)
                            .map(|d| (d, other))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, other)| other)
                    .unwrap_or(id)
            } else {
                id
            };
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
                .animation = Some(animation);
            self.entities
                .get_mut(&id)
                .unwrap()
                .body_mut()
                .combat
                .report(self.tick, strike.name, "healed", Some(other), restored);
        } else if body.character.is_some() {
            let combat = &mut self.entities.get_mut(&id).unwrap().body_mut().combat;
            combat.report(self.tick, strike.name, "swing", None, 0);
            combat.pending = Some(strike);
        } else {
            self.begin_lunge(id, strike);
        }
    }

    pub(super) fn advance_melee(&mut self) {
        let swings: Vec<_> = self
            .entities
            .iter_mut()
            .filter_map(|(&id, entity)| {
                entity
                    .body_mut()
                    .combat
                    .pending
                    .take()
                    .map(|strike| (id, strike))
            })
            .collect();
        for (id, strike) in swings {
            self.swing(id, strike);
        }
    }

    fn swing(&mut self, id: u32, strike: Strike) {
        let attacker = &self.entities[&id];
        let body = attacker.body();
        let position = body.position;
        let yaw = body.yaw;
        let sword = strike.weapon == Some(Gear::Sword);
        let mut targets = Vec::new();
        for (&other, entity) in &self.entities {
            let victim = entity.body();
            if other == id
                || victim.combat.health.hp == 0
                || !attacker.can_target(entity.as_ref())
                || entity.kind() == EntityKind::Bullseye
                || !body.in_pasture(&self.map, victim.position)
                || !self.map.clear_path(position, victim.position, 0.)
            {
                continue;
            }
            let shape = victim.footprint();
            let nearest = shape.nearest(position);
            let delta = sub(nearest, position);
            let depth = dot(delta, forward(yaw));
            let lateral = dot(delta, right(yaw));
            if depth < 0. || distance(nearest, position) > strike.range + shape.radius {
                continue;
            }
            let angle = lateral.atan2(depth);
            let order = if sword { -angle } else { angle.abs() };
            targets.push((
                order,
                distance(position, nearest),
                other,
                angle,
                victim.shape.height,
            ));
        }
        targets.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)));
        let height = targets.first().map_or(1.34, |t| t.4 * 0.5);
        let aim = if sword {
            yaw
        } else {
            yaw - targets.first().map_or(0., |t| t.3)
        };
        let safe = self.map.safe(position);
        let mut result = "miss";
        let mut primary = None;
        let mut amount = 0;
        let mut critical = false;
        let chance = body.derived().map_or(0, |stats| stats.critical_percent);
        for (_, _, other, _, top) in targets {
            if top < height {
                continue;
            }
            let target = &self.entities[&other];
            let victim = target.body();
            if !target.kind().practice() && (safe || self.map.safe(victim.position)) {
                if primary.is_none() {
                    result = "protected";
                    primary = Some(other);
                }
                if !sword {
                    break;
                }
                continue;
            }
            let direction = sub(victim.position, position);
            let crit =
                dot(direction, forward(victim.yaw)) > 0. || rand::random_range(0..100) < chance;
            let dealt = self.resolve_hit(id, other, strike.damage, crit, 1);
            if dealt > 0 {
                self.knockback(other, direction, strike.push);
            }
            if result != "hit" {
                primary = Some(other);
                result = "hit";
                amount = dealt;
                critical = crit;
            }
            if !sword {
                break;
            }
        }
        let combat = &mut self.entities.get_mut(&id).unwrap().body_mut().combat;
        combat.animation = Some(AttackAnimation {
            tick: self.tick,
            kind: strike.name,
            yaw: aim,
            height,
        });
        combat.report(self.tick, strike.name, result, primary, amount);
        if result == "hit" {
            let report = combat.last_action.as_mut().unwrap();
            report.damage_type = Some(strike.damage.kind);
            report.critical = critical;
        }
    }

    fn knockback(&mut self, id: u32, direction: Point, distance: f32) {
        let length = direction[0].hypot(direction[1]);
        let target = &self.entities[&id];
        let body = target.body();
        if length == 0.
            || distance <= 0.
            || target.kind().practice()
            || body.immobilized
            || body.combat.health.hp == 0
        {
            return;
        }
        let delta = scale(direction, distance / length);
        let mut entity = self.entities.remove(&id).unwrap();
        let body = entity.body_mut();
        body.position = body.sweep(&self.map, &self.entities, delta).0;
        body.combat.pushed_until = self.tick + PUSH_DELAY;
        entity.on_pushed();
        self.entities.insert(id, entity);
    }

    pub(super) fn begin_lunge(&mut self, id: u32, strike: Strike) {
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        let yaw = body.yaw;
        let start = if body.controller.is_some() {
            self.tick + 1
        } else {
            self.tick
        };
        body.combat.lunge = Some((start, yaw));
        body.combat.animation = Some(AttackAnimation {
            tick: start,
            kind: strike.name,
            yaw,
            height: body.shape.height * 0.5,
        });
    }

    pub(super) fn advance_lunges(&mut self) {
        let active: Vec<_> = self
            .entities
            .iter()
            .filter_map(|(&id, entity)| {
                let (start, yaw) = entity.body().combat.lunge?;
                Some((id, self.tick.saturating_sub(start), yaw))
            })
            .collect();
        for (id, phase, yaw) in active {
            if phase == 1 {
                continue;
            }
            let mut monster = self.entities.remove(&id).unwrap();
            let body = monster.body_mut();
            let direction = forward(yaw);
            let distance = if phase == 0 { LUNGE } else { -LUNGE * 0.5 };
            let (position, hit) = body.sweep(&self.map, &self.entities, scale(direction, distance));
            body.position = position;
            if phase >= 3 {
                body.combat.lunge = None;
            }
            self.entities.insert(id, monster);
            if phase != 0 {
                continue;
            }
            let Some(target) = hit else {
                continue;
            };
            let victim = &self.entities[&target];
            if !self.entities[&id].can_target(victim.as_ref())
                || self.map.safe(victim.body().position)
            {
                continue;
            }
            let critical = dot(direction, forward(victim.body().yaw)) > 0.;
            let strength = self.entities[&id]
                .body()
                .stats
                .strength
                .saturating_sub(victim.body().stats.strength);
            let dealt = self.resolve_hit(id, target, Strike::monster_melee().damage, critical, 1);
            if dealt > 0 {
                self.knockback(target, direction, f32::from(strength) * PUSH_PER_STRENGTH);
            }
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
        self.hits.push_back(CombatHit {
            tick: self.tick,
            source_id: source,
            target_id: target,
            amount: dealt,
            critical,
        });
        if dealt > 0
            && self.entities[&source].kind() == EntityKind::Adventurer
            && self.entities[&target].kind() == EntityKind::Adventurer
            && !self.parties.members(source).contains(&target)
        {
            for (id, other) in [(source, target), (target, source)] {
                self.entities
                    .get_mut(&id)
                    .unwrap()
                    .body_mut()
                    .combat
                    .hostile_until
                    .insert(other, self.tick + 100);
            }
        }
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
