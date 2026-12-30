use crate::world::{
    damage::{DamageType, Resistances},
    rpg::{Character, Derived, Gear},
};
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 10;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Player,
    Observer,
    Superuser,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ClientMessage {
    Hello {
        version: u32,
        role: Role,
        token: Option<String>,
    },
    JoinInstance {
        instance_id: Option<String>,
    },
    Command {
        line: String,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackKind {
    Melee,
    Ranged,
    Bolt,
    Mend,
    HeavyStrike,
    DoubleShot,
    FireBolt,
    GreaterMend,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttackData {
    pub strength: Option<f32>,
    pub offset: Option<f32>,
    pub pitch: Option<f32>,
    pub draw_started_at_ms: Option<u64>,
    pub draw_ms: Option<u32>,
}

impl AttackData {
    pub fn valid_for(self, kind: AttackKind) -> bool {
        let valid_pitch = self
            .pitch
            .is_some_and(|pitch| pitch.is_finite() && pitch.abs() <= 1.5);
        let valid_draw =
            self.draw_started_at_ms.is_some() && self.draw_ms.is_some_and(|ms| ms <= 3000);
        match kind {
            AttackKind::Ranged => {
                self.strength
                    .is_some_and(|value| (0.1..=1.).contains(&value))
                    && self.offset.is_some_and(|value| {
                        value.is_finite() && value.abs() <= std::f32::consts::PI
                    })
                    && valid_pitch
                    && self.draw_started_at_ms.is_none()
                    && self.draw_ms.is_none()
            }
            AttackKind::DoubleShot => {
                self.strength
                    .is_some_and(|value| (0.1..=1.).contains(&value))
                    && self.offset.is_none()
                    && valid_pitch
                    && self.draw_started_at_ms.is_none()
                    && self.draw_ms.is_none()
            }
            AttackKind::Bolt | AttackKind::FireBolt => {
                valid_pitch && valid_draw && self.strength.is_none() && self.offset.is_none()
            }
            AttackKind::Mend | AttackKind::GreaterMend => {
                valid_draw
                    && self.pitch.is_none()
                    && self.strength.is_none()
                    && self.offset.is_none()
            }
            AttackKind::Melee | AttackKind::HeavyStrike => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MobState {
    Patrol,
    Guard,
    Chase,
    Attack,
    Flee,
    Return,
    Defeated,
    Controlled,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActionResult {
    pub tick: u64,
    pub action: &'static str,
    pub result: &'static str,
    pub target_id: Option<u32>,
    pub amount: u32,
    pub damage_type: Option<DamageType>,
    pub critical: bool,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Choice {
    Information,
    Another,
    Again,
    Invite,
    BuySword,
    BuyLongbow,
    BuyWand,
    Exit,
}

#[derive(Clone, Debug, Serialize)]
pub struct Dialogue {
    pub partner_id: u32,
    pub question: Option<&'static str>,
    pub reply: Option<&'static str>,
    pub options: Vec<Choice>,
    pub price: Option<u64>,
}

#[derive(Clone, Debug, Serialize)]
pub struct AdventurerStatus {
    pub stamina: u32,
    pub mana: u32,
    pub cooldown_ticks: u64,
    pub spell_draw: Option<SpellDraw>,
    pub last_action: Option<ActionResult>,
    pub dialogue: Option<Dialogue>,
    pub can_talk: bool,
    pub invitation: Option<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SpellDraw {
    pub started_at_ms: u64,
    pub duration_ms: u32,
    pub cast_tick: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobStatus {
    pub state: MobState,
    pub target_id: Option<u32>,
    pub push: Option<MonsterPush>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct MonsterPush {
    pub tick: u64,
    pub direction: [f32; 2],
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Adventurer,
    Guard,
    Patrol,
    Cockroach,
    Dummy,
    Bullseye,
}

impl EntityKind {
    pub fn practice(self) -> bool {
        matches!(self, Self::Dummy | Self::Bullseye)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stats {
    pub strength: u16,
    pub agility: u16,
    pub intelligence: u16,
    pub luck: u16,
    pub vitality: u16,
    pub dexterity: u16,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            strength: 1,
            agility: 1,
            intelligence: 1,
            luck: 1,
            vitality: 1,
            dexterity: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct MotionState {
    pub distance: f64,
    pub speed: f64,
    pub draw: Option<BowDraw>,
    pub gear: f64,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct BowDraw {
    pub strength: f64,
    pub offset: f64,
    pub pitch: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PartState {
    pub name: &'static str,
    pub hp: u32,
    pub max_hp: u32,
    pub on_zero: heavens_physics::skeleton::Response,
}

#[derive(Clone, Debug, Serialize)]
pub struct EntityState {
    pub id: u32,
    pub alias: String,
    pub level: std::num::NonZeroU32,
    pub stats: Stats,
    pub resistances: Resistances,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<CharacterState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub derived: Option<Derived>,
    #[serde(rename = "type")]
    pub kind: EntityKind,
    pub position: [f32; 3],
    pub yaw: f32,
    pub motion: MotionState,
    pub zone: String,
    pub safe_zone: bool,
    pub hp: u32,
    pub max_hp: u32,
    pub parts: Vec<PartState>,
    pub movement_scale: f32,
    pub can_attack: bool,
    pub respawn_ticks: u64,
    pub last_hit_tick: Option<u64>,
    pub body_height: f32,
    pub control_radius: f32,
    pub hostile_zones: Vec<u32>,
    pub slowed: bool,
    pub in_combat: bool,
    pub attack: Option<AttackAnimation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adventurer: Option<AdventurerStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mob: Option<MobStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CharacterState {
    #[serde(flatten)]
    pub character: Character,
    pub party: Vec<u32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProjectileState {
    pub id: u64,
    pub source_id: u32,
    pub kind: &'static str,
    pub origin: [f32; 3],
    pub position: [f32; 3],
    pub velocity: [f32; 3],
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactSurface {
    Ground,
    Edge,
    Obstacle,
    Entity,
    Expired,
}

#[derive(Clone, Debug, Serialize)]
pub struct CombatEvent {
    pub id: u64,
    pub tick: u64,
    pub kind: &'static str,
    pub source_id: u32,
    pub source_type: EntityKind,
    pub origin: [f32; 3],
    pub weapon: Option<Gear>,
    pub strength: Option<f32>,
    pub projectile_id: Option<u64>,
    pub position: [f32; 3],
    pub target_id: Option<u32>,
    pub target_type: Option<EntityKind>,
    pub armored: bool,
    pub result: &'static str,
    pub surface: Option<ImpactSurface>,
    pub amount: u32,
    pub critical: bool,
    pub from_behind: bool,
    pub killed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AttackAnimation {
    pub tick: u64,
    pub kind: &'static str,
    pub yaw: f32,
    pub height: f32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CombatHit {
    pub tick: u64,
    pub source_id: u32,
    pub target_id: u32,
    pub amount: u32,
    pub critical: bool,
    pub parts: Vec<&'static str>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ProjectileImpact {
    pub id: u64,
    pub source_id: u32,
    pub kind: &'static str,
    pub velocity: [f32; 3],
    pub attached: Option<[f32; 3]>,
    pub contact: bool,
    pub position: [f32; 3],
    pub tick: u64,
    pub target_id: Option<u32>,
    pub result: &'static str,
    pub amount: u32,
    pub critical: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub tick: u64,
    pub revision: u64,
    pub paused: bool,
    pub instance_id: String,
    pub map_id: String,
    pub map_revision: u32,
    pub entities: Vec<EntityState>,
    pub projectiles: Vec<ProjectileState>,
    pub projectile_impacts: Vec<ProjectileImpact>,
    pub hits: Vec<CombatHit>,
    pub combat_events: Vec<CombatEvent>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugState {
    pub physics: crate::world::weapons::PhysicsDebug,
    pub routes: Vec<Vec<[f32; 2]>>,
    pub tick_ms: f64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage<'a> {
    CommandResult {
        result: serde_json::Value,
    },
    Welcome {
        version: u32,
        role: Role,
        tick_hz: u32,
    },
    Joined {
        instance_id: &'a str,
        npc_id: Option<u32>,
    },
    Snapshot {
        #[serde(flatten)]
        world: &'a Snapshot,
        controlled_id: Option<u32>,
        #[serde(skip_serializing_if = "Option::is_none")]
        debug: Option<&'a DebugState>,
        #[serde(skip_serializing_if = "Option::is_none")]
        physics: Option<&'a crate::world::weapons::PhysicsDebug>,
    },
    Error {
        code: &'static str,
        message: &'a str,
    },
}
