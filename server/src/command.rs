use crate::protocol::{AttackData, AttackKind, MobState, Stats};
use crate::world::weapons::Direction;
use crate::world::{
    damage::Resistances,
    rpg::{Attribute, Class, Gear},
};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MeleeAction {
    Prepare,
    Release,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
pub enum Melee {
    Prepare {
        direction: Direction,
        yaw: f32,
        height: f32,
    },
    Release {
        direction: Direction,
        yaw: f32,
        height: f32,
    },
    Cancel,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BowAction {
    Start,
    Aim,
    Release,
    Cancel,
}

#[derive(Clone, Copy, Debug)]
pub enum Bow {
    Start { yaw: f32, pitch: f32 },
    Aim { yaw: f32, pitch: f32 },
    Release { yaw: f32, pitch: f32 },
    Cancel,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Evade {
    Left,
    Right,
    Back,
}
use std::num::NonZeroU32;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Privilege {
    Guest,
    Superuser,
    Operator,
}

#[derive(Default, Deserialize)]
pub struct Scope {
    pub world: Option<String>,
    pub instance: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstanceAction {
    List,
    Create,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockAction {
    Stop,
    Resume,
    Advance,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartyAction {
    Accept,
    Decline,
    Leave,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlAction {
    Take,
    Release,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    Adventurer,
    Guard,
    Cockroach,
    Goblin,
    Patrol,
    Dummy,
    Bullseye,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub item: Item,
    pub alias: String,
    pub position: [f32; 2],
    #[serde(default)]
    pub angle: f32,
    pub level: Option<NonZeroU32>,
    pub route: Option<Vec<[f32; 2]>>,
    pub dialogue: Option<DialogueKind>,
    #[serde(default)]
    pub stats: Stats,
    #[serde(default)]
    pub resistances: Resistances,
    #[serde(default)]
    pub peaceful: bool,
    pub team: Option<u16>,
}

#[derive(Clone, Copy, Debug, Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogueKind {
    Guide,
    Smith,
}

#[derive(Deserialize)]
pub struct Patch {
    pub stats: Option<Stats>,
    pub resistances: Option<Resistances>,
    pub level: Option<NonZeroU32>,
    pub position: Option<[f32; 2]>,
    pub angle: Option<f32>,
    pub hp: Option<u32>,
    pub mana: Option<u32>,
    pub stamina: Option<u32>,
    pub immobilized: Option<bool>,
}

#[derive(Deserialize)]
pub struct Conditions {
    pub stats: Option<Stats>,
    pub tick: Option<u64>,
    pub paused: Option<bool>,
    pub exists: Option<bool>,
    pub level: Option<NonZeroU32>,
    pub position: Option<[f32; 2]>,
    pub tolerance: Option<f32>,
    pub angle: Option<f32>,
    pub hp: Option<u32>,
    pub mana: Option<u32>,
    pub stamina: Option<u32>,
    pub immobilized: Option<bool>,
    pub state: Option<MobState>,
    pub target: Option<String>,
    pub distance_from: Option<String>,
    pub min_distance: Option<f32>,
    pub max_distance: Option<f32>,
    pub respawn_ticks: Option<u64>,
    pub action: Option<String>,
    pub result: Option<String>,
    pub talking_to: Option<String>,
    pub options: Option<Vec<crate::protocol::Choice>>,
    pub reply: Option<String>,
}

// The registry defines the argument schema, parser, help and access policy together.
macro_rules! commands {
    ($($name:literal => $variant:ident($args:ident, $access:ident) { $($fields:tt)* })*) => {
        $(#[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        pub struct $args { $($fields)* })*
        pub enum Command { $($variant($args)),* }
        impl Command {
            pub fn parse(line: &str, privilege: Privilege) -> Result<Self> {
                let line = line.trim();
                let (name, body) = line.split_once(char::is_whitespace).unwrap_or((line, "{}"));
                let body = body.trim();
                if !body.starts_with('{') { return Err("expected a JSON object".into()); }
                match name {
                    $($name => {
                        if privilege < Privilege::$access { return Err("permission denied".into()); }
                        serde_json::from_str::<$args>(body).map(Self::$variant).map_err(|e| e.to_string())
                    })*
                    _ => Err(format!("unknown command {name}")),
                }
            }
            pub fn help(privilege: Privilege) -> Vec<&'static str> {
                [$((Privilege::$access, $name)),*].into_iter()
                    .filter_map(|(access, name)| (privilege >= access).then_some(name)).collect()
            }
        }
    }
}

commands! {
    "/help" => Help(HelpArgs, Guest) {}
    "/world" => World(WorldArgs, Operator) { pub alias: String, pub resource: Option<String> }
    "/portal" => Portal(PortalArgs, Operator) { pub world: String, pub port: Option<u16> }
    "/instance" => Instance(InstanceArgs, Operator) {
        pub args: InstanceAction, pub world: Option<String>, pub alias: Option<String>,
        pub map: Option<String>, pub spawn: Option<[f32;2]>, pub entry: Option<bool>
    }
    "/time" => Time(TimeArgs, Operator) {
        #[serde(flatten)] pub scope: Scope, pub args: ClockAction, pub ticks: Option<u32>
    }
    "/create" => Create(CreateArgs, Superuser) {
        #[serde(flatten)] pub scope: Scope, #[serde(flatten)] pub placement: Placement
    }
    "/spawn" => Spawn(SpawnArgs, Superuser) {
        #[serde(flatten)] pub scope: Scope, #[serde(flatten)] pub placement: Placement
    }
    "/remove" => Remove(RemoveArgs, Superuser) { #[serde(flatten)] pub scope: Scope, pub alias: String }
    "/control" => Control(ControlArgs, Superuser) {
        #[serde(flatten)] pub scope: Scope, pub id: Option<u32>, pub alias: Option<String>, pub args: ControlAction
    }
    "/stats" => Stats(StatsArgs, Superuser) {
        #[serde(flatten)] pub scope: Scope,
        pub strength: Option<u16>, pub agility: Option<u16>, pub intelligence: Option<u16>,
        pub vitality: Option<u16>, pub dexterity: Option<u16>
    }
    "/grant" => Grant(GrantArgs, Operator) {
        #[serde(flatten)] pub scope: Scope, pub alias: String, pub item: Gear
    }
    "/equip" => Equip(EquipArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub item: Gear, pub equip: bool
    }
    "/spend" => Spend(SpendArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub attribute: Attribute
    }
    "/class" => Class(ClassArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub class: Class
    }
    "/party" => Party(PartyArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub action: PartyAction, pub inviter: Option<u32>
    }
    "/set" => Set(SetArgs, Operator) {
        #[serde(flatten)] pub scope: Scope, pub alias: String, #[serde(flatten)] pub patch: Patch
    }
    "/verify" => Verify(VerifyArgs, Operator) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, #[serde(flatten)] pub conditions: Box<Conditions>
    }
    "/move" => Move(MoveArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub forward: f32, pub strafe: f32
    }
    "/aim" => Aim(AimArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub angle: f32
    }
    "/melee" => Melee(MeleeArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub action: MeleeAction,
        pub direction: Option<Direction>, pub yaw: Option<f32>, pub height: Option<f32>
    }
    "/bow" => Bow(BowArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub action: BowAction,
        pub yaw: Option<f32>, pub pitch: Option<f32>
    }
    "/guard" => Guard(GuardArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub active: bool
    }
    "/evade" => Evade(EvadeArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub direction: Evade
    }
    "/lunge" => Lunge(LungeArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>
    }
    "/talk" => Talk(TalkArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>
    }
    "/enter" => Enter(EnterArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>
    }
    "/choose" => Choose(ChooseArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub choice: crate::protocol::Choice
    }
    "/attack" => Attack(AttackArgs, Guest) {
        #[serde(flatten)] pub scope: Scope, pub alias: Option<String>, pub kind: AttackKind,
        pub data: AttackData
    }
}
impl MeleeArgs {
    pub fn intent(&self) -> Result<Melee> {
        match (&self.action, self.direction, self.yaw, self.height) {
            (MeleeAction::Prepare, Some(direction), Some(yaw), Some(height)) => {
                Ok(Melee::Prepare {
                    direction,
                    yaw,
                    height,
                })
            }
            (MeleeAction::Release, Some(direction), Some(yaw), Some(height)) => {
                Ok(Melee::Release {
                    direction,
                    yaw,
                    height,
                })
            }
            (MeleeAction::Cancel, None, None, None) => Ok(Melee::Cancel),
            _ => Err("invalid melee action".into()),
        }
    }
}

impl BowArgs {
    pub fn intent(&self) -> Result<Bow> {
        match (&self.action, self.yaw, self.pitch) {
            (BowAction::Start, Some(yaw), Some(pitch)) => Ok(Bow::Start { yaw, pitch }),
            (BowAction::Aim, Some(yaw), Some(pitch)) => Ok(Bow::Aim { yaw, pitch }),
            (BowAction::Release, Some(yaw), Some(pitch)) => Ok(Bow::Release { yaw, pitch }),
            (BowAction::Cancel, None, None) => Ok(Bow::Cancel),
            _ => Err("invalid bow action".into()),
        }
    }
}

impl Command {
    pub fn scope(&self) -> Option<&Scope> {
        match self {
            Self::Time(a) => Some(&a.scope),
            Self::Create(a) => Some(&a.scope),
            Self::Spawn(a) => Some(&a.scope),
            Self::Talk(a) => Some(&a.scope),
            Self::Enter(a) => Some(&a.scope),
            Self::Choose(a) => Some(&a.scope),
            Self::Remove(a) => Some(&a.scope),
            Self::Control(a) => Some(&a.scope),
            Self::Stats(a) => Some(&a.scope),
            Self::Grant(a) => Some(&a.scope),
            Self::Equip(a) => Some(&a.scope),
            Self::Spend(a) => Some(&a.scope),
            Self::Party(a) => Some(&a.scope),
            Self::Class(a) => Some(&a.scope),
            Self::Set(a) => Some(&a.scope),
            Self::Verify(a) => Some(&a.scope),
            Self::Move(a) => Some(&a.scope),
            Self::Aim(a) => Some(&a.scope),
            Self::Melee(a) => Some(&a.scope),
            Self::Bow(a) => Some(&a.scope),
            Self::Guard(a) => Some(&a.scope),
            Self::Evade(a) => Some(&a.scope),
            Self::Lunge(a) => Some(&a.scope),
            Self::Attack(a) => Some(&a.scope),
            _ => None,
        }
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(format!("invalid name {name:?}"));
    }
    Ok(())
}
