use super::{
    damage::{Damage, DamageType},
    entity::{distance, Body, Npc},
    orders::Attack,
    rpg::{Class, Derived, Gear},
    shape::{dot, forward, right, scale, sub, Point},
    weapons::{Aim, Direction},
    AreaKind, Input, Instance, Map, TICK_HZ,
};
use crate::command::{Bow, Evade, Melee};
use crate::protocol::{
    ActionResult, AdventurerStatus, AttackAnimation, BowDraw, CombatEvent, CombatHit, CombatState,
    Defense, EntityKind, ImpactSurface, ProjectileImpact, ProjectileState, SpellDraw,
};
pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
pub(super) const MAX_RESOURCE: u32 = 100;
pub(super) const MACE_COST: u32 = 16;
pub(super) const LUNGE: f32 = 0.5;
const PUSH_PER_STRENGTH: f32 = 0.1;
const INTERRUPTION_TICKS: u64 = 3;
const STAMINA_PAUSE: u64 = 3;
const EXHAUSTION: u64 = 6;

impl Attack {
    fn name(self) -> &'static str {
        match self {
            Self::Bolt { .. } => "bolt",
            Self::Mend { .. } => "mend",
            Self::FireBolt { .. } => "fire_bolt",
            Self::GreaterMend { .. } => "greater_mend",
        }
    }

    fn class(self) -> Option<Class> {
        match self {
            Self::FireBolt { .. } => Some(Class::Mage),
            Self::GreaterMend { .. } => Some(Class::Cleric),
            _ => None,
        }
    }

    fn spell_draw(self, tick: u64) -> SpellDraw {
        let (started_at_ms, duration_ms) = match self {
            Self::Bolt {
                started_at_ms,
                duration_ms,
                ..
            }
            | Self::FireBolt {
                started_at_ms,
                duration_ms,
                ..
            }
            | Self::Mend {
                started_at_ms,
                duration_ms,
            }
            | Self::GreaterMend {
                started_at_ms,
                duration_ms,
            } => (started_at_ms, duration_ms),
        };
        SpellDraw {
            started_at_ms,
            duration_ms,
            cast_tick: tick,
        }
    }
}

impl CombatEvent {
    pub(super) fn action_result(&self, strike: Strike) -> ActionResult {
        ActionResult {
            tick: self.tick,
            action: self.kind,
            result: self.result,
            target_id: self.target_id,
            amount: self.amount,
            damage_type: (self.result == "hit").then_some(strike.damage.kind),
            critical: self.critical,
        }
    }
}

impl ActionResult {
    pub(super) fn new(
        tick: u64,
        action: &'static str,
        result: &'static str,
        target_id: Option<u32>,
        amount: u32,
    ) -> Self {
        Self {
            tick,
            action,
            result,
            target_id,
            amount,
            damage_type: None,
            critical: false,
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
    interrupted_at: Option<u64>,
    pub hostile_until: std::collections::BTreeMap<u32, u64>,
    pub animation: Option<AttackAnimation>,
    pub(super) weapon: super::weapons::WeaponState,
    pub(super) preparing: Option<(Aim, Direction)>,
    pub(super) guard_since: Option<u64>,
    pub(super) riposte_until: u64,
    pub(super) exhausted_until: u64,
    pub(super) exhaustion_count: u64,
    pub(super) evade: Option<(u64, Point)>,
    queued: Option<Melee>,
    started_tick: u64,
    held_at: Option<u64>,
    recover_at: u64,
    bow_pitch: f32,
    hold_fraction: f32,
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
            interrupted_at: None,
            hostile_until: Default::default(),
            animation: None,
            weapon: Default::default(),
            preparing: None,
            guard_since: None,
            riposte_until: 0,
            exhausted_until: 0,
            exhaustion_count: 0,
            evade: None,
            queued: None,
            started_tick: 0,
            held_at: None,
            recover_at: 0,
            bow_pitch: 0.,
            hold_fraction: 0.,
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
        self.weapon = Default::default();
        self.lunge = None;
        self.cancel_preparation();
        self.queued = None;
        self.evade = None;
        self.riposte_until = 0;
    }

    pub(super) fn cancel_preparation(&mut self) {
        self.preparing = None;
        self.guard_since = None;
        self.held_at = None;
    }

    pub(super) fn state(&self, tick: u64, drawing: bool) -> CombatState {
        let phase = if self.weapon.active() {
            self.weapon.phase()
        } else if self.evade.is_some_and(|(end, _)| end >= tick) {
            "evade"
        } else if drawing {
            "draw"
        } else if self.guard_since.is_some() {
            "guard"
        } else if self.preparing.is_some() {
            "preparing"
        } else {
            "ready"
        };
        CombatState {
            phase,
            direction: self
                .weapon
                .direction()
                .or(self.preparing.map(|(_, direction)| direction)),
            started_tick: self.started_tick,
            guard_since: self.guard_since,
            riposte_until: self.riposte_until,
            exhausted_until: self.exhausted_until,
            exhaustion_count: self.exhaustion_count,
        }
    }

    fn exhaust(&mut self, tick: u64, action: &'static str) {
        self.stamina = 0;
        self.stamina_fraction = 0.;
        self.exhausted_until = tick + EXHAUSTION;
        self.exhaustion_count += 1;
        self.riposte_until = 0;
        self.report(tick, action, "exhausted", None, 0);
    }

    fn spend(&mut self, tick: u64, action: &'static str, cost: u32) -> bool {
        if self.stamina < cost {
            self.exhaust(tick, action);
            return false;
        }
        if tick < self.exhausted_until {
            self.report(tick, action, "cooldown", None, 0);
            return false;
        }
        self.stamina -= cost;
        self.recover_at = tick + STAMINA_PAUSE;
        true
    }

    pub(super) fn guarding(&self, tick: u64) -> bool {
        self.guard_since.is_some() && tick >= self.exhausted_until
    }

    fn timed_guard(&self, tick: u64) -> bool {
        self.guard_since
            .is_some_and(|since| tick.saturating_sub(since) < 2)
    }

    fn intercept(&mut self, tick: u64, contacts: u32) -> bool {
        if !self.guarding(tick) {
            return false;
        }
        if self.timed_guard(tick) {
            self.riposte_until = tick + 3;
            self.report(tick, "guard", "parry", None, 0);
            return true;
        }
        if !self.spend(tick, "guard", 10 * contacts) {
            self.cancel_preparation();
            return false;
        }
        self.report(tick, "guard", "blocked", None, 0);
        true
    }

    pub fn in_lunge(&self, tick: u64) -> bool {
        self.lunge.is_some_and(|(start, _)| tick < start + 3)
    }

    pub fn interrupted_at(&self, tick: u64) -> Option<u64> {
        self.interrupted_at
            .filter(|&start| tick < start + INTERRUPTION_TICKS)
    }

    pub fn change_clock(&mut self, from: u64, to: u64) {
        self.cancel_attack();
        self.interrupted_at = None;
        self.hostile_until.clear();
        self.ready_at = to + self.ready_at.saturating_sub(from);
        self.recover_at = to + self.recover_at.saturating_sub(from);
        self.exhausted_until = to + self.exhausted_until.saturating_sub(from);
        self.started_tick = to;
        self.next_heal = self.next_heal.map(|tick| to + tick.saturating_sub(from));
        self.health.last_hit = None;
        self.last_action = None;
        self.spell_draw = None;
    }

    pub fn status(&self, tick: u64) -> AdventurerStatus {
        AdventurerStatus {
            stamina: self.stamina,
            mana: self.mana,
            cooldown_ticks: self.ready_at.max(self.exhausted_until).saturating_sub(tick),
            spell_draw: self.spell_draw.clone(),
            last_action: self.last_action.clone(),
            dialogue: None,
            can_talk: false,
            can_enter: false,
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
        self.last_action = Some(ActionResult::new(tick, action, result, target_id, amount));
    }

    pub fn forget(&mut self, id: u32) {
        self.hostile_until.remove(&id);
        if let Some(action) = &mut self.last_action {
            if action.target_id == Some(id) {
                action.target_id = None;
            }
        }
    }

    pub fn recover_stamina(&mut self, tick: u64, drawing: bool, max: u32, rate: f32) {
        if tick >= self.recover_at.max(self.exhausted_until)
            && !drawing
            && !self.weapon.active()
            && self.guard_since.is_none()
            && self.evade.is_none()
            && self.held_at.is_none()
        {
            self.stamina_fraction += rate / TICK_HZ as f32;
            self.stamina = (self.stamina + self.stamina_fraction as u32).min(max);
            self.stamina_fraction = if self.stamina == max {
                0.
            } else {
                self.stamina_fraction.fract()
            };
        }
    }

    pub fn recover(&mut self, tick: u64, derived: Option<Derived>, drawing: bool) {
        self.hostile_until.retain(|_, until| *until > tick);
        if !self.weapon.active() && self.animation.as_ref().is_some_and(|a| tick > a.tick + 5) {
            self.animation = None;
        }
        let Some(stats) = derived else { return };
        if self.health.hp >= stats.max_hp {
            self.next_heal = None;
        } else if tick >= *self.next_heal.get_or_insert(tick + 99) {
            self.health.hp += 1;
            self.next_heal = Some(tick + 100);
        }
        self.recover_stamina(tick, drawing, stats.max_stamina, stats.stamina_per_second);
        if tick >= self.ready_at {
            self.mana_fraction += stats.mana_per_second / TICK_HZ as f32;
            self.mana = (self.mana + self.mana_fraction as u32).min(stats.max_mana);
            self.mana_fraction = if self.mana == stats.max_mana {
                0.
            } else {
                self.mana_fraction.fract()
            };
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Strike {
    pub(super) name: &'static str,
    strength: Option<f32>,
    range: f32,
    pub(super) weapon: Option<Gear>,
    pub damage: Damage,
    offset: f32,
    heal: bool,
    heal_party: bool,
    projectile: bool,
    gravity: bool,
    pitch: f32,
}

impl Strike {
    fn weapon(weapon: Option<Gear>, damage: Damage) -> Self {
        Self {
            name: "melee",
            strength: None,
            range: 0.,
            weapon,
            damage,
            offset: 0.,
            heal: false,
            heal_party: false,
            projectile: false,
            gravity: false,
            pitch: 0.,
        }
    }

    pub fn monster_melee() -> Self {
        Self {
            name: "lunge",
            strength: None,
            range: LUNGE,
            weapon: None,
            damage: Damage {
                kind: DamageType::Blunt,
                power: 9.,
            },
            offset: 0.,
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
    strike: Strike,
    origin: [f32; 3],
    position: [f32; 3],
    velocity: [f32; 3],
    remaining: f32,
    practice_only: bool,
    launched: u64,
}

impl Projectile {
    fn flight_endpoint(&mut self) -> [f32; 3] {
        let dt = self.remaining.min(super::DT);
        let mut to = std::array::from_fn(|axis| self.position[axis] + self.velocity[axis] * dt);
        if self.strike.gravity {
            to[1] -= 0.5 * 9.81 * dt * dt;
            self.velocity[1] -= 9.81 * dt;
        }
        self.remaining -= dt;
        to
    }

    pub fn snapshot(&self) -> ProjectileState {
        ProjectileState {
            id: self.id,
            source_id: self.source,
            kind: self.strike.name,
            origin: self.origin,
            position: self.position,
            velocity: self.velocity,
        }
    }
}

impl Body {
    fn bow_pose(&self, tick: u64, started: u64) -> BowDraw {
        let duration = if self.character.as_ref().unwrap().equipment.bow() == Some(Gear::Longbow) {
            15
        } else {
            10
        };
        let elapsed = tick.saturating_sub(started);
        let strength = elapsed.min(duration) as f64 / duration as f64;
        let hold = elapsed.saturating_sub(duration) as f64;
        let motion = if self.moving(tick) { 2. } else { 1. };
        let sway = (0.004 + 0.001 * hold).min(0.06) * motion * strength;
        let time = elapsed as f64 * 0.45;
        BowDraw {
            strength,
            offset: sway * time.sin(),
            pitch: (f64::from(self.combat.bow_pitch) + sway * (time * 1.3).sin()).clamp(-1.5, 1.5),
        }
    }

    pub(super) fn advance_held(&mut self, tick: u64) {
        let combat = &mut self.combat;
        if matches!(self.controller, Some(super::Controller::User(_)))
            && combat
                .held_at
                .is_some_and(|held| tick - held > super::INPUT_TIMEOUT_TICKS)
        {
            combat.cancel_preparation();
            self.draw = None;
        }
        let Some((started, _)) = self.draw else {
            return;
        };
        let draw = self.bow_pose(tick, started);
        self.draw = Some((started, draw));
        let combat = &mut self.combat;
        if draw.strength >= 1. {
            combat.hold_fraction += 5. / TICK_HZ as f32;
            combat.stamina = combat.stamina.saturating_sub(combat.hold_fraction as u32);
            combat.hold_fraction = combat.hold_fraction.fract();
            if combat.stamina == 0 {
                self.draw = None;
                combat.held_at = None;
                combat.exhaust(tick, "ranged");
            }
        }
    }

    fn bow_action(&mut self, command: Bow, tick: u64) -> Option<Strike> {
        let weapon = self.character.as_ref()?.equipment.bow()?;
        let pitch = match command {
            Bow::Start { pitch, .. } => {
                if self.draw.is_none() {
                    self.combat.started_tick = tick;
                    self.combat.hold_fraction = 0.;
                    self.draw = Some((tick, self.bow_pose(tick, tick)));
                }
                pitch
            }
            Bow::Aim { pitch, .. } | Bow::Release { pitch, .. } => pitch,
            Bow::Cancel => {
                if self.draw.take().is_some() {
                    self.combat.held_at = None;
                }
                return None;
            }
        };
        let (started, _) = self.draw?;
        self.combat.held_at = Some(tick);
        self.combat.bow_pitch = pitch;
        let draw = self.bow_pose(tick, started);
        if !matches!(command, Bow::Release { .. }) {
            self.draw = Some((started, draw));
            return None;
        }
        self.draw = None;
        self.combat.held_at = None;
        if draw.strength < 0.1 {
            self.combat.report(tick, "ranged", "cancelled", None, 0);
            return None;
        }
        let cost = if weapon == Gear::Longbow { 24 } else { 18 };
        if !self.combat.spend(tick, "ranged", cost) {
            return None;
        }
        let mut damage = Damage::weapon(Some(weapon), self.stats, false);
        damage.power *= draw.strength;
        Some(Strike {
            name: "ranged",
            strength: Some(draw.strength as f32),
            offset: draw.offset as f32,
            pitch: draw.pitch as f32,
            gravity: true,
            projectile: true,
            ..Strike::weapon(Some(weapon), damage)
        })
    }

    fn evade(&mut self, direction: Evade, tick: u64) {
        if self.immobilized || self.parts.movement_scale() == 0. {
            return;
        }
        self.draw = None;
        self.combat.cancel_preparation();
        self.combat.riposte_until = 0;
        if !self.combat.spend(tick, "evade", 12) {
            return;
        }
        let step = match direction {
            Evade::Left => scale(right(self.yaw), -1.),
            Evade::Right => right(self.yaw),
            Evade::Back => scale(forward(self.yaw), -1.),
        };
        self.combat.started_tick = tick + 1;
        self.combat.evade = Some((tick + 2, scale(step, 0.45)));
    }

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
        let safe = map.safe(self.body.position);
        if character.change.is_some() {
            combat.report(tick, "equipment", "changing", None, 0);
            return None;
        }
        let attack = match action {
            Input::Equip(item, equip) => {
                let result = if character.switch(item, equip) {
                    self.body.draw = None;
                    combat.cancel_attack();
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
            Input::Attack(attack) => attack,
            _ => return None,
        };
        let name = attack.name();
        let healing = matches!(attack, Attack::Mend { .. } | Attack::GreaterMend { .. });
        let blocked = if attack
            .class()
            .is_some_and(|required| character.class != required)
        {
            Some("class_required")
        } else if !healing && !self.body.parts.can_attack() {
            Some("blocked")
        } else if moving {
            Some("moving")
        } else if !equipment.has(Gear::Book) && !equipment.has(Gear::Wand) {
            Some("crystal_required")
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
        let cost = match attack {
            Attack::Bolt { .. } => 25,
            Attack::Mend { .. } => 20,
            Attack::FireBolt { .. } | Attack::GreaterMend { .. } => 35,
        };
        if combat.mana < cost {
            combat.report(tick, name, "exhausted", None, 0);
            return None;
        }
        combat.mana -= cost;
        combat.spell_draw = Some(attack.spell_draw(tick));
        combat.cancel_preparation();
        let cooldown = derived.spell_cooldown;
        // Carry fractional ticks forward so small speed bonuses affect repeated attacks.
        let duration = cooldown * TICK_HZ as f32 + combat.cooldown_fraction;
        combat.ready_at = tick + duration.round() as u64;
        combat.cooldown_fraction = duration - duration.round();
        let mut strike = Strike {
            name,
            strength: None,
            range: 12.,
            weapon: equipment.left,
            damage: Damage::spell(
                matches!(attack, Attack::FireBolt { .. }),
                self.body.stats,
                character.class,
            ),
            offset: 0.,
            heal: healing,
            heal_party: matches!(attack, Attack::GreaterMend { .. }),
            projectile: !healing,
            gravity: false,
            pitch: 0.,
        };
        match attack {
            Attack::Bolt { pitch, .. } | Attack::FireBolt { pitch, .. } => {
                strike.pitch = pitch;
                if equipment.has(Gear::Wand) {
                    strike.damage.power *= 1.25;
                }
            }
            Attack::Mend { .. } | Attack::GreaterMend { .. } => {
                strike.damage.power = if matches!(attack, Attack::Mend { .. }) {
                    30.
                } else {
                    60.
                };
                if character.class == Class::Cleric {
                    strike.damage.power *= 1.3;
                }
            }
        }
        Some(strike)
    }
}

pub(super) fn unit_direction(vector: [f32; 3]) -> Option<[f32; 3]> {
    let length = vector[0].hypot(vector[1]).hypot(vector[2]);
    (length > 0.).then(|| vector.map(|axis| axis / length))
}

fn event_position(body: &Body) -> [f32; 3] {
    let [x, z] = body.position;
    [x, body.shape.height * 0.5, z]
}

impl Instance {
    pub(super) fn intercept_guard(&mut self, defender: u32, contacts: u32) -> Defense {
        let combat = &mut self.entities.get_mut(&defender).unwrap().body_mut().combat;
        let timed = combat.timed_guard(self.tick);
        if !combat.intercept(self.tick, contacts) {
            Defense::Break
        } else if timed {
            Defense::Parry
        } else {
            Defense::Guard
        }
    }

    pub(super) fn record_event(
        &mut self,
        source_id: u32,
        strike: Strike,
        tick: u64,
        result: &'static str,
        target_id: Option<u32>,
    ) -> &mut CombatEvent {
        let source = &self.entities[&source_id];
        let target = target_id.map(|id| &self.entities[&id]);
        let origin = event_position(source.body());
        let contact = (strike.name == "melee" && result != "swing")
            .then(|| source.body().combat.weapon.contact_display(tick, target_id))
            .flatten();
        self.combat_events.push_back(CombatEvent {
            id: self.next_combat_event_id,
            tick,
            kind: strike.name,
            source_id,
            source_type: source.kind(),
            origin,
            weapon: strike.weapon,
            strength: strike.strength,
            projectile_id: None,
            position: contact.map_or_else(
                || target.map_or(origin, |entity| event_position(entity.body())),
                |(position, _)| position,
            ),
            target_id,
            target_type: target.map(|entity| entity.kind()),
            defense: None,
            direction: contact.and_then(|(_, direction)| direction),
            parts: Vec::new(),
            armored: false,
            result,
            surface: (target_id.is_some() && result != "healed").then_some(ImpactSurface::Entity),
            amount: 0,
            critical: false,
            from_behind: false,
            killed: result == "hit"
                && target.is_some_and(|entity| entity.body().combat.health.hp == 0),
        });
        self.next_combat_event_id += 1;
        self.combat_events.back_mut().unwrap()
    }

    pub(super) fn advance_projectiles(&mut self) {
        self.expire_impacts();
        for projectile in std::mem::take(&mut self.projectiles) {
            if self.entities.contains_key(&projectile.source) {
                self.advance_projectile(projectile);
            }
        }
    }

    fn expire_impacts(&mut self) {
        self.hits.retain(|hit| self.tick - hit.tick < 10);
        self.projectile_impacts.retain(|impact| {
            let arrow = impact.kind == "ranged";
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
    }

    fn advance_projectile(&mut self, mut projectile: Projectile) {
        let from = projectile.position;
        let to = projectile.flight_endpoint();
        let contact = super::physics::projectile_contact(
            &self.map,
            &self.entities,
            projectile.source,
            from,
            to,
        );
        if contact.is_none() && projectile.remaining > 0. {
            projectile.position = to;
            self.projectiles.push(projectile);
            return;
        }

        let fraction = contact.as_ref().map_or(1., |hit| hit.fraction);
        let surface = contact
            .as_ref()
            .map_or(ImpactSurface::Expired, |hit| hit.surface);
        let position = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * fraction);
        let mut attached = None;
        let mut from_behind = false;
        let event = if let Some((id, parts)) = contact
            .as_ref()
            .and_then(|hit| hit.target.map(|id| (id, hit.parts.as_slice())))
        {
            let body = self.entities[&id].body();
            let offset = sub([position[0], position[2]], body.position);
            attached = Some([
                dot(offset, right(body.yaw)),
                position[1],
                -dot(offset, forward(body.yaw)),
            ]);
            if self.protected_contact(id, projectile.practice_only) {
                self.record_event(
                    projectile.source,
                    projectile.strike,
                    self.tick,
                    "protected",
                    Some(id),
                )
            } else {
                let direction = [projectile.velocity[0], projectile.velocity[2]];
                from_behind = dot(direction, forward(body.yaw)) > 0.;
                self.resolve_hit(
                    projectile.source,
                    id,
                    projectile.strike,
                    !projectile.strike.gravity && from_behind,
                    parts,
                )
            }
        } else {
            self.record_event(
                projectile.source,
                projectile.strike,
                self.tick,
                "miss",
                None,
            )
        };
        event.from_behind = from_behind;
        event.origin = projectile.origin;
        event.projectile_id = Some(projectile.id);
        event.position = position;
        event.surface = Some(surface);
        if contact.is_some() {
            event.direction = unit_direction(std::array::from_fn(|i| to[i] - from[i]));
        }
        let outcome = event.action_result(projectile.strike);
        let impact = ProjectileImpact {
            id: projectile.id,
            source_id: projectile.source,
            kind: outcome.action,
            velocity: projectile.velocity,
            contact: contact.is_some(),
            attached,
            position,
            tick: outcome.tick,
            target_id: outcome.target_id,
            result: outcome.result,
            amount: outcome.amount,
            critical: outcome.critical,
        };
        let combat = &mut self
            .entities
            .get_mut(&projectile.source)
            .unwrap()
            .body_mut()
            .combat;
        // A projectile still in flight may outlive the action that launched it.
        if combat
            .last_action
            .as_ref()
            .is_some_and(|action| action.tick == projectile.launched && action.result == "launched")
        {
            combat.last_action = Some(outcome);
        }
        if impact
            .target_id
            .is_none_or(|id| self.entities[&id].body().combat.health.hp > 0)
        {
            self.projectile_impacts.push_back(impact);
        }
    }

    pub(super) fn protected_contact(&self, target: u32, practice_only: bool) -> bool {
        let entity = &self.entities[&target];
        !entity.kind().practice() && (practice_only || self.map.safe(entity.body().position))
    }

    pub(super) fn start_queued_melee(&mut self) {
        let queued: Vec<_> = self
            .entities
            .iter_mut()
            .filter_map(|(&id, entity)| {
                let combat = &mut entity.body_mut().combat;
                if combat.weapon.active() {
                    return None;
                }
                combat.queued.take().map(|action| (id, action))
            })
            .collect();
        for (id, action) in queued {
            self.act(id, Input::Melee(action));
        }
    }

    fn melee(&mut self, id: u32, action: Melee) {
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        let Some(equipment) = body.melee_equipment() else {
            return;
        };
        let combat = &mut body.combat;
        let weapon = equipment.melee();
        let (aim, direction) = match action {
            Melee::Prepare {
                yaw,
                height,
                direction,
            }
            | Melee::Release {
                yaw,
                height,
                direction,
            } => (Aim { yaw, height }, direction),
            Melee::Cancel => {
                if combat.preparing.take().is_some() {
                    combat.held_at = None;
                }
                return;
            }
        };
        if equipment.hands_occupied()
            || !direction.valid_for(weapon)
            || !aim.reachable(weapon, body.parts.kind())
        {
            return;
        }
        combat.guard_since = None;
        let prepared = combat.held_at.is_some()
            && combat.started_tick <= self.tick
            && combat
                .preparing
                .is_some_and(|(_, selected)| selected == direction);
        if combat.preparing.is_none() || combat.held_at.is_none() {
            combat.started_tick = self.tick + 1;
        }
        combat.preparing = Some((aim, direction));
        if matches!(action, Melee::Prepare { .. }) {
            combat.held_at = Some(self.tick);
            return;
        }
        combat.held_at = None;
        let cost = match weapon {
            Some(Gear::Dagger) => 8,
            Some(Gear::Sword) => 12,
            Some(Gear::Mace) => MACE_COST,
            _ => 6,
        };
        if !combat.spend(self.tick, "melee", cost) {
            return;
        }
        let riposte = self.tick < combat.riposte_until;
        combat.riposte_until = 0;
        combat.preparing = None;
        combat.started_tick = self.tick + 1;
        let damage = Damage::weapon(weapon, body.stats, direction == Direction::Thrust);
        let strike = Strike::weapon(weapon, damage);
        self.start_melee(id, aim, direction, strike, riposte || prepared);
    }

    pub(super) fn act(&mut self, id: u32, input: Input) {
        let actor = &self.entities[&id];
        let body = actor.body();
        // An operator can change an actor's abilities while an order is pending.
        if body.combat.health.hp == 0 || !actor.accepts(&input) {
            return;
        }
        let facing = match &input {
            Input::Aim(yaw)
            | Input::Melee(Melee::Prepare { yaw, .. } | Melee::Release { yaw, .. })
            | Input::Bow(
                Bow::Start { yaw, .. } | Bow::Aim { yaw, .. } | Bow::Release { yaw, .. },
            ) => Some(*yaw),
            _ => None,
        };
        if let Some(yaw) = facing.filter(|_| !body.combat.in_lunge(self.tick)) {
            let mut entity = self.entities.remove(&id).unwrap();
            entity.body_mut().turn(&self.map, &self.entities, yaw);
            self.entities.insert(id, entity);
        }
        if matches!(input, Input::Aim(_)) {
            return;
        }
        let entity = self.entities.get_mut(&id).unwrap();
        let body = entity.body_mut();
        let equipment = body.melee_equipment();
        let combat = &mut body.combat;
        if matches!(
            input,
            Input::Melee(Melee::Release { .. })
                | Input::Guard(true)
                | Input::Evade(_)
                | Input::Bow(Bow::Start { .. })
                | Input::Equip(..)
                | Input::Attack(..)
        ) {
            combat.queued = None;
        }
        if !matches!(input, Input::Move(..))
            && (combat.weapon.active() || combat.evade.is_some_and(|(end, _)| end > self.tick))
        {
            if let Input::Melee(release @ Melee::Release { .. }) = input {
                combat.queued = Some(release);
            }
            return;
        }
        if matches!(
            input,
            Input::Melee(_) | Input::Bow(_) | Input::Guard(_) | Input::Evade(_)
        ) {
            if equipment.is_none() || combat.interrupted_at(self.tick).is_some() {
                return;
            }
            if !matches!(input, Input::Evade(_)) && !body.parts.can_attack() {
                let action = match input {
                    Input::Bow(_) => "ranged",
                    Input::Guard(_) => "guard",
                    _ => "melee",
                };
                combat.report(self.tick, action, "blocked", None, 0);
                return;
            }
            if matches!(input, Input::Melee(_) | Input::Bow(_))
                && self.map.safe(body.position)
                && self.map.area(AreaKind::Training, body.position).is_none()
            {
                combat.report(self.tick, "weapon", "protected", None, 0);
                body.draw = None;
                combat.cancel_preparation();
                return;
            }
        }
        let strike = match input {
            Input::Melee(action) => {
                self.melee(id, action);
                return;
            }
            Input::Bow(command) => body.bow_action(command, self.tick),
            Input::Guard(active) => {
                if !active {
                    combat.guard_since = None;
                    if combat.preparing.is_none() && body.draw.is_none() {
                        combat.held_at = None;
                    }
                } else if equipment.and_then(|gear| gear.melee()).is_some() {
                    combat.preparing = None;
                    combat.held_at = Some(self.tick);
                    if combat.guard_since.is_none() {
                        combat.started_tick = self.tick + 1;
                        combat.guard_since = Some(self.tick + 1);
                    }
                }
                return;
            }
            Input::Evade(direction) => {
                body.evade(direction, self.tick);
                return;
            }
            _ => entity.receive_command(input, &self.map, self.tick, id),
        };
        let Some(strike) = strike else { return };
        let attacker = &self.entities[&id];
        let body = attacker.body();
        if strike.projectile {
            let yaw = body.yaw + strike.offset;
            let speed = if strike.gravity {
                20. * strike.strength.unwrap()
            } else {
                8.
            };
            let origin = [body.position[0], 1.65, body.position[1]];
            let projectile = Projectile {
                id: self.next_projectile_id,
                source: id,
                strike,
                origin,
                position: origin,
                velocity: [
                    -yaw.sin() * strike.pitch.cos() * speed,
                    strike.pitch.sin() * speed,
                    -yaw.cos() * strike.pitch.cos() * speed,
                ],
                remaining: if strike.gravity {
                    0.7
                } else {
                    strike.range / speed
                },
                practice_only: self.map.safe(body.position),
                launched: self.tick,
            };
            let animation = AttackAnimation {
                tick: self.tick + 1,
                kind: strike.name,
                yaw,
                height: 1.65,
            };
            let event = self.record_event(id, strike, animation.tick, "launched", None);
            event.origin = origin;
            event.position = origin;
            event.projectile_id = Some(projectile.id);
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
            let power = strike.damage.power as u32;
            let restored = (max_hp - *hp).min(power);
            *hp += restored;
            target.parts.heal(max_hp, power);
            self.record_event(id, strike, animation.tick, "healed", Some(other))
                .amount = restored;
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
        } else {
            self.begin_lunge(id, strike);
        }
    }

    pub(super) fn knockback(&mut self, id: u32, direction: Point, distance: f32) {
        let length = direction[0].hypot(direction[1]);
        let target = &self.entities[&id];
        let body = target.body();
        if length == 0.
            || distance <= 0.
            || target.kind().practice()
            || body.immobilized
            || body.parts.movement_scale() == 0.
            || body.combat.health.hp == 0
        {
            return;
        }
        let delta = scale(direction, distance / length);
        let mut entity = self.entities.remove(&id).unwrap();
        let body = entity.body_mut();
        let position = body.sweep(&self.map, &self.entities, delta).0;
        if position != body.position && body.combat.weapon.shift_after_push(position, &self.map) {
            body.move_to(position);
        }
        entity.on_pushed();
        self.entities.insert(id, entity);
    }

    fn interrupt_monster(&mut self, id: u32) {
        let body = self.entities.get_mut(&id).unwrap().body_mut();
        if body
            .combat
            .lunge
            .is_some_and(|(start, _)| start >= self.tick)
        {
            self.combat_events.retain(|event| {
                event.source_id != id || event.tick != self.tick || event.result != "swing"
            });
            body.combat.lunge = None;
        }
        // A hit breaks preparation and guard. A released weapon still follows its locked path.
        body.combat.cancel_preparation();
        if !body.combat.weapon.active() {
            body.combat.animation = None;
        }
        body.combat.interrupted_at = Some(self.tick);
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
        self.record_event(id, strike, start, "swing", None);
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
            let distance = if phase == 0 {
                LUNGE + 0.00001
            } else {
                -LUNGE * 0.5
            };
            let delta = scale(direction, distance);
            let (position, hit) = if phase == 0 {
                super::physics::lunge(body, &self.map, &self.entities, delta, self.tick)
            } else {
                (body.sweep(&self.map, &self.entities, delta).0, None)
            };
            body.move_to(position);
            if phase >= 3 {
                body.combat.lunge = None;
            }
            self.entities.insert(id, monster);
            if phase != 0 {
                continue;
            }
            let Some(hit) = hit else {
                continue;
            };
            let target = hit.target;
            let victim = &self.entities[&target];
            if !self.entities[&id].can_target(victim.as_ref())
                || self.protected_contact(target, false)
            {
                continue;
            }
            let from_behind = dot(direction, forward(victim.body().yaw)) > 0.;
            let strength = self.entities[&id]
                .body()
                .stats
                .strength
                .saturating_sub(victim.body().stats.strength);
            let strike = Strike::monster_melee();
            let incoming = Some([direction[0], 0., direction[1]]);
            if hit.guard {
                let defense = self.intercept_guard(target, 1);
                let event = self.record_event(id, strike, self.tick, "blocked", Some(target));
                event.defense = Some(defense);
                event.direction = incoming;
                event.position = hit.position;
                if defense != Defense::Break || !hit.body_contact {
                    continue;
                }
            }
            let event = self.resolve_hit(id, target, strike, false, &hit.parts);
            event.from_behind = from_behind;
            event.direction = incoming;
            event.position = hit.position;
            if event.amount > 0 {
                self.knockback(target, direction, f32::from(strength) * PUSH_PER_STRENGTH);
            }
        }
    }

    // The caller has already checked protection and eligibility for the whole contact group.
    pub(super) fn resolve_hit(
        &mut self,
        source: u32,
        target: u32,
        strike: Strike,
        critical: bool,
        parts: &[usize],
    ) -> &mut CombatEvent {
        let body = self.entities[&target].body();
        let damage = |armored| {
            strike
                .damage
                .resolve(body.derived(), body.resistances, critical, armored)
        };
        let covered = body
            .character
            .as_ref()
            .filter(|character| character.equipment.has(Gear::Armor))
            .and_then(|_| body.parts.torso())
            .filter(|part| parts.contains(part))
            .map(|part| (part, damage(true)));
        let unprotected = damage(false);
        let amount = match covered {
            Some((part, value)) if parts.iter().all(|index| *index == part) => value,
            _ => unprotected,
        };
        let entity = self.entities.get_mut(&target).unwrap();
        let body = entity.body_mut();
        let alive = body.combat.health.hp > 0;
        let parts = body.parts.damage(parts, unprotected, covered);
        if body.parts.movement_scale() == 0. {
            body.movement = None;
        }
        if !body.parts.can_attack() {
            body.combat.cancel_attack();
            body.draw = None;
        }
        let dealt = if alive {
            entity.damage(source, amount, self.tick)
        } else {
            0
        };
        if dealt > 0
            && self.entities[&target].kind() != EntityKind::Adventurer
            && !self.entities[&target].kind().practice()
            && self.entities[&target].body().combat.health.hp > 0
        {
            self.interrupt_monster(target);
        }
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
        if alive && self.entities[&target].body().combat.health.hp == 0 {
            self.end_conversation(target);
            if matches!(
                self.entities[&target].kind(),
                EntityKind::Guard | EntityKind::Patrol | EntityKind::Cockroach | EntityKind::Goblin
            ) {
                self.award_kill(source, target);
            }
        }
        let event_id = self.next_combat_event_id;
        self.hits.push_back(CombatHit {
            event_id,
            tick: self.tick,
            source_id: source,
            target_id: target,
            amount: dealt,
            critical,
            parts: parts.clone(),
        });
        let event = self.record_event(source, strike, self.tick, "hit", Some(target));
        debug_assert_eq!(event.id, event_id);
        event.amount = dealt;
        event.critical = critical;
        event.parts = parts;
        event.armored = covered.is_some();
        event.killed &= dealt > 0;
        event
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

#[cfg(test)]
mod tests {
    use super::*;

    fn encounter() -> (Instance, u32) {
        let definition =
            serde_json::from_str(include_str!("../../../resources/instances/encounter.json"))
                .unwrap();
        let mut world = Instance::new(
            definition,
            include_bytes!("../../../resources/maps/test_world/test_world.json"),
        )
        .unwrap();
        let id = world.login().unwrap();
        world.entities.get_mut(&id).unwrap().body_mut().position = [-20., -4.3];
        (world, id)
    }

    #[test]
    fn one_hit_damages_actor_once_and_each_part_once() {
        let (mut world, id) = encounter();
        let damage = Damage {
            kind: DamageType::Blunt,
            power: 40.,
        };
        let strike = Strike {
            damage,
            ..Strike::monster_melee()
        };
        let dealt = world.resolve_hit(2, id, strike, false, &[2, 2, 4]).amount;
        let body = world.entities[&id].body();
        assert_eq!(dealt, 40);
        assert_eq!(body.combat.health.hp, 60);
        assert_eq!(world.hits.len(), 1);
        assert_eq!(world.hits[0].parts, ["left_arm", "left_leg"]);
        assert!(!body.parts.can_attack());
        assert_eq!(body.parts.movement_scale(), 0.5);
        world.act(
            id,
            Input::Melee(Melee::Release {
                direction: Direction::Thrust,
                yaw: 0.,
                height: 1.2,
            }),
        );
        let body = world.entities[&id].body();
        assert_eq!(body.combat.stamina, 100);
        assert!(!body.combat.weapon.active());
    }

    #[test]
    fn timed_guard_refresh_does_not_extend_window_and_break_exhausts() {
        let (mut world, id) = encounter();
        world.act(id, Input::Guard(true));
        world.step();
        let combat = &mut world.entities.get_mut(&id).unwrap().body_mut().combat;
        assert!(combat.intercept(world.tick, 1));
        assert_eq!(combat.stamina, 100);
        assert_eq!(combat.riposte_until, world.tick + 3);
        world.act(id, Input::Guard(true));
        world.step();
        world.act(id, Input::Guard(true));
        world.step();
        let combat = &mut world.entities.get_mut(&id).unwrap().body_mut().combat;
        assert!(combat.intercept(world.tick, 1));
        assert_eq!(combat.stamina, 90);
        assert!(!combat.intercept(world.tick, 10));
        assert_eq!(combat.stamina, 0);
        assert_eq!(combat.exhausted_until, world.tick + 6);
        assert_eq!(combat.exhaustion_count, 1);
        assert!(combat.guard_since.is_none());
        assert!(combat.held_at.is_none());
    }

    #[test]
    fn exposed_and_armored_parts_receive_distinct_damage_on_one_hit() {
        let (mut world, id) = encounter();
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        body.character.as_mut().unwrap().equipment.armor = Some(Gear::Armor);
        let strike = Strike::weapon(
            Some(Gear::Sword),
            Damage::weapon(Some(Gear::Sword), body.stats, false),
        );
        let dealt = world.resolve_hit(2, id, strike, false, &[0, 2, 2]).amount;
        let body = world.entities[&id].body();
        assert_eq!(dealt, 30);
        assert_eq!(body.combat.health.hp, 70);
        let parts = body.parts.snapshot(100);
        assert_eq!(parts[0].hp, 82);
        assert_eq!(parts[2].hp, 10);
    }

    #[test]
    fn mend_works_at_full_actor_hp_and_revival_restores_all_parts() {
        let (mut world, id) = encounter();
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        body.character.as_mut().unwrap().equipment.equip(Gear::Book);
        body.parts.damage(&[2, 4], 40, None);
        world.act(
            id,
            Input::Attack(Attack::Mend {
                started_at_ms: 1,
                duration_ms: 100,
            }),
        );
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        assert_eq!(body.combat.health.hp, 100);
        assert_eq!(body.parts.snapshot(100)[2].hp, 30);
        assert_eq!(body.parts.snapshot(100)[4].hp, 0);
        body.revive();
        assert!(body
            .parts
            .snapshot(100)
            .iter()
            .all(|part| part.hp == part.max_hp));
    }

    #[test]
    fn a_guard_reaches_a_stationary_leg_without_entering_the_movement_collider() {
        let (mut world, id) = encounter();
        world.entities.get_mut(&2).unwrap().body_mut().yaw = std::f32::consts::PI;
        world.begin_lunge(2, Strike::monster_melee());
        world.advance_lunges();
        assert_eq!(world.hits[0].target_id, id);
        assert!(!world.hits[0].parts.is_empty());
        let guard = world.entities[&2].body();
        let victim = world.entities[&id].body();
        assert!(super::super::entity::distance(guard.position, victim.position) >= 0.64);
    }

    #[test]
    fn projectile_and_lunge_damage_the_contacted_parts() {
        let (mut world, id) = encounter();
        world.advance_projectile(Projectile {
            id: 1,
            source: 2,
            strike: Strike {
                name: "ranged",
                damage: Damage {
                    kind: DamageType::Piercing,
                    power: 10.,
                },
                projectile: true,
                ..Strike::monster_melee()
            },
            origin: [-20., 1.65, -5.],
            position: [-20., 1.65, -5.],
            velocity: [0., 0., 20.],
            remaining: 0.1,
            practice_only: false,
            launched: 0,
        });
        assert_eq!(world.hits[0].parts, ["head"]);
        let impact = world.combat_events.back().unwrap();
        assert!(matches!(impact.surface, Some(ImpactSurface::Entity)));
        assert_eq!(impact.projectile_id, Some(1));
        assert_eq!(impact.amount, world.hits[0].amount);
        let body = world.entities[&id].body();
        assert_eq!(body.parts.snapshot(100)[1].hp, 50 - world.hits[0].amount);
        // A running foot reaches beyond the movement collider.
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        body.yaw = std::f32::consts::PI;
        body.travel = std::f64::consts::PI / 5.;
        body.travel_speed = 3.;
        world.entities.get_mut(&2).unwrap().body_mut().yaw = std::f32::consts::PI;
        world.begin_lunge(2, Strike::monster_melee());
        world.advance_lunges();
        assert_eq!(world.hits[1].target_id, id);
        assert_eq!(world.hits[1].parts, ["left_leg"]);
        let body = world.entities[&id].body();
        assert_eq!(
            body.combat.health.hp,
            100 - world.hits[0].amount - world.hits[1].amount
        );
    }
}
