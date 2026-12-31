use super::{
    damage::{Damage, DamageType},
    entity::{distance, Body, Npc},
    orders::Attack,
    rpg::{Class, Derived, Gear},
    shape::{dot, forward, right, scale, sub, Point},
    AreaKind, Input, Instance, Map, TICK_HZ,
};
use crate::protocol::{
    ActionResult, AdventurerStatus, AttackAnimation, CombatEvent, CombatHit, EntityKind,
    ImpactSurface, MonsterPush, ProjectileImpact, ProjectileState, SpellDraw,
};
pub(super) const PLAYER_HP: u32 = 100;
pub(super) const MOB_HP: u32 = 60;
const MAX_RESOURCE: u32 = 100;
pub(super) const LUNGE: f32 = 0.5;
const PUSH_PER_STRENGTH: f32 = 0.1;
const PUSH_DELAY: u64 = 3;

impl Attack {
    fn name(self) -> &'static str {
        match self {
            Self::Melee(_) | Self::AimedMelee(_) => "melee",
            Self::Ranged { .. } => "ranged",
            Self::DoubleShot { .. } => "double_shot",
            Self::Bolt { .. } => "bolt",
            Self::Mend { .. } => "mend",
            Self::HeavyStrike(_) => "heavy_strike",
            Self::FireBolt { .. } => "fire_bolt",
            Self::GreaterMend { .. } => "greater_mend",
        }
    }

    fn class(self) -> Option<Class> {
        match self {
            Self::DoubleShot { .. } => Some(Class::Archer),
            Self::HeavyStrike(_) => Some(Class::Warrior),
            Self::FireBolt { .. } => Some(Class::Mage),
            Self::GreaterMend { .. } => Some(Class::Cleric),
            _ => None,
        }
    }

    fn spell_draw(self, tick: u64) -> Option<SpellDraw> {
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
            _ => return None,
        };
        Some(SpellDraw {
            started_at_ms,
            duration_ms,
            cast_tick: tick,
        })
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
    push: Option<MonsterPush>,
    pub hostile_until: std::collections::BTreeMap<u32, u64>,
    pub animation: Option<AttackAnimation>,
    pub(super) weapon: super::weapons::WeaponState,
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
            push: None,
            hostile_until: Default::default(),
            animation: None,
            weapon: Default::default(),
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
    }

    pub fn in_lunge(&self, tick: u64) -> bool {
        self.lunge.is_some_and(|(start, _)| tick < start + 3)
    }

    pub fn push_at(&self, tick: u64) -> Option<MonsterPush> {
        self.push.filter(|push| tick < push.tick + PUSH_DELAY)
    }

    pub fn change_clock(&mut self, from: u64, to: u64) {
        self.cancel_attack();
        self.push = None;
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

    pub fn recover(&mut self, tick: u64, derived: Option<Derived>) {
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

#[derive(Clone, Copy)]
pub(super) struct Strike {
    pub(super) name: &'static str,
    pub(super) normal: bool,
    strength: Option<f32>,
    range: f32,
    pub(super) push: f32,
    pub(super) weapon: Option<Gear>,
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
            normal: false,
            strength: None,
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
    strike: Strike,
    origin: [f32; 3],
    position: [f32; 3],
    velocity: [f32; 3],
    remaining: f32,
    critical: bool,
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
    pub fn moving(&self, tick: u64) -> bool {
        self.movement.is_some_and(|(forward, strafe, received)| {
            tick - received <= super::INPUT_TIMEOUT_TICKS && (forward != 0. || strafe != 0.)
        })
    }
}

impl Npc {
    pub fn adventurer_action(&mut self, action: Input, map: &Map, tick: u64) -> Option<Strike> {
        let moving = self.body.moving(tick);
        let drawn = if matches!(action, Input::Attack(..) | Input::Equip(..)) {
            self.body.draw.take().map(|(_, draw)| draw)
        } else {
            None
        };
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
        let attack = match action {
            Input::Equip(item, equip) => {
                let result = if character.switch(item, equip) {
                    combat.weapon = Default::default();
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
        let draw = attack.spell_draw(tick);
        let spell = draw.is_some();
        let arrow = match attack {
            Attack::Ranged {
                strength,
                offset,
                pitch,
            } => Some((strength, offset, pitch)),
            Attack::DoubleShot { strength, pitch } => Some((strength, 0., pitch)),
            _ => None,
        };
        let blocked = if attack
            .class()
            .is_some_and(|required| character.class != required)
        {
            Some("class_required")
        } else if !healing && !self.body.parts.can_attack() {
            Some("blocked")
        } else if spell && moving {
            Some("moving")
        } else if spell && !equipment.has(Gear::Book) && !equipment.has(Gear::Wand) {
            Some("crystal_required")
        } else if arrow.is_some() && bow.is_none() {
            Some("bow_required")
        } else if arrow.is_some_and(|(strength, offset, pitch)| {
            !drawn.is_some_and(|pull| {
                pull.strength as f32 == strength
                    && pull.offset as f32 == offset
                    && pull.pitch as f32 == pitch
            })
        }) {
            Some("draw_required")
        } else if matches!(attack, Attack::HeavyStrike(_)) && equipment.melee().is_none() {
            Some("weapon_required")
        } else if bow.is_some() && matches!(attack, Attack::Melee(_) | Attack::AimedMelee(_)) {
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
        let cost = match attack {
            Attack::Melee(_) | Attack::AimedMelee(_) => 12,
            Attack::HeavyStrike(_) => 24,
            Attack::Ranged { .. } => 18,
            Attack::DoubleShot { .. } => 30,
            Attack::Bolt { .. } => 25,
            Attack::Mend { .. } => 20,
            Attack::FireBolt { .. } | Attack::GreaterMend { .. } => 35,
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
        if let Some(draw) = draw {
            combat.spell_draw = Some(draw);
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
            normal: matches!(attack, Attack::Melee(None) | Attack::AimedMelee(_)),
            strength: None,
            range: 12.,
            push: 0.,
            weapon: equipment.left,
            damage: Damage::spell(
                matches!(attack, Attack::FireBolt { .. }),
                self.body.stats,
                character.class,
            ),
            offset: 0.,
            hits: 1,
            heal: healing,
            heal_party: matches!(attack, Attack::GreaterMend { .. }),
            projectile: arrow.is_some() || (spell && !healing),
            gravity: arrow.is_some(),
            pitch: 0.,
        };
        match attack {
            Attack::Bolt { pitch, .. } | Attack::FireBolt { pitch, .. } => {
                strike.pitch = pitch;
                if equipment.has(Gear::Wand) {
                    strike.damage.power *= 1.25;
                }
            }
            Attack::Melee(_) | Attack::AimedMelee(_) | Attack::HeavyStrike(_) => {
                strike.weapon = equipment.melee();
                strike.push = f32::from(self.body.stats.strength) * PUSH_PER_STRENGTH;
                strike.damage = Damage::weapon(equipment.melee(), self.body.stats);
                if matches!(attack, Attack::HeavyStrike(_)) {
                    strike.damage.power *= 1.75;
                    strike.push += 4. * PUSH_PER_STRENGTH;
                }
            }
            Attack::Ranged { .. } | Attack::DoubleShot { .. } => {
                let (strength, offset, pitch) = arrow.unwrap();
                strike.pitch = pitch;
                strike.range = 14. * strength;
                strike.strength = Some(strength);
                strike.push = if bow == Some(Gear::Longbow) { 10. } else { 5. }
                    * strength
                    * PUSH_PER_STRENGTH;
                strike.offset = offset;
                strike.hits = if matches!(attack, Attack::DoubleShot { .. }) {
                    2
                } else {
                    1
                };
                strike.damage = Damage::weapon(bow, self.body.stats);
                strike.damage.power *= f64::from(strength);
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

fn event_position(body: &Body) -> [f32; 3] {
    let [x, z] = body.position;
    [x, body.shape.height * 0.5, z]
}

impl Instance {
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
            position: target.map_or(origin, |entity| event_position(entity.body())),
            target_id,
            target_type: target.map(|entity| entity.kind()),
            armored: target.is_some_and(|entity| {
                entity
                    .body()
                    .character
                    .as_ref()
                    .is_some_and(|character| character.equipment.has(Gear::Armor))
            }),
            result,
            surface: (target_id.is_some() && result != "healed").then_some(ImpactSurface::Entity),
            amount: 0,
            critical: false,
            from_behind: false,
            killed: target.is_some_and(|entity| entity.body().combat.health.hp == 0),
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
        let outcome = if let Some((id, parts)) = contact
            .as_ref()
            .and_then(|hit| hit.target.map(|id| (id, hit.parts.as_slice())))
        {
            let body = self.entities[&id].body();
            // Attach the mark in the target's local coordinates before knockback moves it.
            let offset = sub([position[0], position[2]], body.position);
            attached = Some([
                dot(offset, right(body.yaw)),
                position[1],
                -dot(offset, forward(body.yaw)),
            ]);
            if self.protected_contact(id, projectile.practice_only) {
                ActionResult::new(self.tick, projectile.strike.name, "protected", Some(id), 0)
            } else {
                let direction = [projectile.velocity[0], projectile.velocity[2]];
                from_behind = dot(direction, forward(body.yaw)) > 0.;
                self.resolve_hit(
                    projectile.source,
                    id,
                    projectile.strike,
                    projectile.critical || from_behind,
                    parts,
                )
            }
        } else {
            ActionResult::new(self.tick, projectile.strike.name, "miss", None, 0)
        };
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
        let event =
            self.record_contact(projectile.source, projectile.strike, &outcome, from_behind);
        event.origin = projectile.origin;
        event.projectile_id = Some(projectile.id);
        event.position = position;
        event.surface = Some(surface);
        if let Some(target) = impact.target_id {
            if impact.amount > 0 && projectile.strike.push > 0. {
                let direction = [projectile.velocity[0], projectile.velocity[2]];
                self.knockback(target, direction, projectile.strike.push);
            }
        }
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

    pub(super) fn record_contact(
        &mut self,
        source: u32,
        strike: Strike,
        outcome: &ActionResult,
        from_behind: bool,
    ) -> &mut CombatEvent {
        let event = self.record_event(
            source,
            strike,
            outcome.tick,
            outcome.result,
            outcome.target_id,
        );
        event.amount = outcome.amount;
        event.critical = outcome.critical;
        event.from_behind = from_behind;
        event.killed &= outcome.amount > 0;
        event
    }

    pub(super) fn act(&mut self, id: u32, input: Input) {
        if let Input::Aim(yaw) | Input::Draw(yaw, Some(_)) = input {
            let mut entity = self.entities.remove(&id).unwrap();
            let body = entity.body_mut();
            let turning = body.combat.health.hp > 0 && !body.combat.in_lunge(self.tick);
            let drawing = matches!(input, Input::Draw(..));
            if turning && (!drawing || !body.combat.weapon.active()) {
                body.turn(&self.map, &self.entities, yaw);
                if drawing {
                    entity.receive_command(input, &self.map, self.tick, id);
                }
            }
            self.entities.insert(id, entity);
            return;
        }
        let aim = match &input {
            Input::Attack(Attack::AimedMelee(aim)) => Some(*aim),
            Input::Attack(Attack::Melee(slash) | Attack::HeavyStrike(slash)) => *slash,
            _ => None,
        };
        let entity = self.entities.get_mut(&id).unwrap();
        if entity.body().combat.weapon.active()
            && !matches!(input, Input::Move(..) | Input::Draw(_, None))
        {
            return;
        }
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
                remaining: strike.range / speed,
                critical,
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
        } else if body.character.is_some() {
            self.start_slash(id, aim, strike);
        } else {
            self.begin_lunge(id, strike);
        }
    }

    pub(super) fn knockback(&mut self, id: u32, direction: Point, distance: f32) {
        self.knockback_with(id, direction, distance, |_, _| true);
    }

    pub(super) fn knockback_with(
        &mut self,
        id: u32,
        direction: Point,
        distance: f32,
        allows_push: impl FnOnce(&Map, Point) -> bool,
    ) {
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
        if position != body.position
            && allows_push(&self.map, position)
            && body.combat.weapon.shift_after_push(position, &self.map)
        {
            body.move_to(position);
        }
        if body.character.is_none() {
            // A controlled lunge may already have been scheduled for this
            // tick. A pinned monster still recoils from the impact.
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
            // A strike that already landed has only its non-damaging retreat
            // left. Let that motion finish while the recoil replaces the attack.
            body.combat.animation = None;
            body.combat.push = Some(MonsterPush {
                tick: self.tick,
                direction: scale(direction, 1. / length),
            });
        }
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
                super::physics::lunge(body, &self.map, &self.entities, delta)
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
            let outcome = self.resolve_hit(id, target, strike, from_behind, &hit.parts);
            self.record_contact(id, strike, &outcome, from_behind);
            if outcome.amount > 0 {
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
    ) -> ActionResult {
        let body = self.entities[&target].body();
        let amount = strike
            .damage
            .resolve(body.derived(), body.resistances, critical)
            .saturating_mul(u32::from(strike.hits));
        let entity = self.entities.get_mut(&target).unwrap();
        let body = entity.body_mut();
        let alive = body.combat.health.hp > 0;
        let parts = body.parts.damage(parts, amount);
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
        self.hits.push_back(CombatHit {
            tick: self.tick,
            source_id: source,
            target_id: target,
            amount: dealt,
            critical,
            parts,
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
        if alive && self.entities[&target].body().combat.health.hp == 0 {
            self.end_conversation(target);
            if matches!(
                self.entities[&target].kind(),
                EntityKind::Guard | EntityKind::Patrol | EntityKind::Cockroach
            ) {
                self.award_kill(source, target);
            }
        }
        ActionResult {
            tick: self.tick,
            action: strike.name,
            result: "hit",
            target_id: Some(target),
            amount: dealt,
            damage_type: Some(strike.damage.kind),
            critical,
        }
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
            power: 20.,
        };
        let strike = Strike {
            damage,
            hits: 2,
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
        world.act(id, Input::Attack(Attack::Melee(None)));
        let body = world.entities[&id].body();
        assert_eq!(body.combat.stamina, 100);
        assert!(!body.combat.weapon.active());
    }

    #[test]
    fn mend_works_at_full_actor_hp_and_revival_restores_all_parts() {
        let (mut world, id) = encounter();
        let body = world.entities.get_mut(&id).unwrap().body_mut();
        body.parts.damage(&[2, 4], 40);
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
                hits: 2,
                projectile: true,
                ..Strike::monster_melee()
            },
            origin: [-20., 1.65, -5.],
            position: [-20., 1.65, -5.],
            velocity: [0., 0., 20.],
            remaining: 0.1,
            critical: false,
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
