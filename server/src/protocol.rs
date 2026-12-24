use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
pub const INSTANCE_ID: &str = "instance_001";

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Player,
    Observer,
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
        instance_id: String,
    },
    MoveInput {
        sequence: u32,
        forward: f32,
        strafe: f32,
        yaw: f32,
    },
    Attack {
        sequence: u32,
        kind: AttackKind,
        yaw: f32,
    },
    GestureStart {
        sequence: u32,
    },
    GestureFinish {
        sequence: u32,
        yaw: f32,
        points: Vec<[f32; 2]>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AttackKind {
    Melee,
    Ranged,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MobState {
    Patrol,
    Guard,
    Chase,
    Attack,
    Flee,
    Return,
    Defeated,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActionResult {
    pub tick: u64,
    pub action: &'static str,
    pub result: &'static str,
    pub target_id: Option<u32>,
    pub amount: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PlayerStatus {
    pub stamina: u32,
    pub mana: u32,
    pub cooldown_ticks: u64,
    pub drawing: bool,
    pub last_action: Option<ActionResult>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MobStatus {
    pub state: MobState,
    pub target_id: Option<u32>,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Player,
    Mob,
}

#[derive(Clone, Debug, Serialize)]
pub struct EntityState {
    pub id: u32,
    pub level: std::num::NonZeroU32,
    #[serde(rename = "type")]
    pub kind: EntityKind,
    pub position: [f32; 3],
    pub yaw: f32,
    pub zone: String,
    pub safe_zone: bool,
    pub hp: u32,
    pub max_hp: u32,
    pub respawn_ticks: u64,
    pub last_hit_tick: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<PlayerStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mob: Option<MobStatus>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Snapshot {
    pub tick: u64,
    pub instance_id: &'static str,
    pub map_id: String,
    pub map_revision: u32,
    pub entities: Vec<EntityState>,
}

#[derive(Clone, Debug, Serialize)]
pub struct DebugState {
    pub mob_state: MobState,
    pub patrol_target: usize,
    pub tick_ms: f64,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage<'a> {
    #[cfg(feature = "scenarios")]
    InputQueued,
    Welcome {
        version: u32,
        role: Role,
        tick_hz: u32,
    },
    Joined {
        instance_id: &'static str,
        player_id: Option<u32>,
    },
    Snapshot {
        #[serde(flatten)]
        world: &'a Snapshot,
        #[serde(skip_serializing_if = "Option::is_none")]
        debug: Option<&'a DebugState>,
    },
    Error {
        code: &'static str,
        message: &'a str,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movement_messages_reject_client_positions() {
        let valid = r#"{"type":"move_input","sequence":1,"forward":1.0,"strafe":0.0,"yaw":0.0}"#;
        assert!(matches!(
            serde_json::from_str::<ClientMessage>(valid),
            Ok(ClientMessage::MoveInput { sequence: 1, .. })
        ));
        let position = r#"{"type":"move_input","sequence":1,"forward":1.0,"strafe":0.0,"yaw":0.0,"position":[0,0,0]}"#;
        assert!(serde_json::from_str::<ClientMessage>(position).is_err());
    }

    #[test]
    fn welcome_serializes_the_tick_rate() {
        let msg = ServerMessage::Welcome {
            version: VERSION,
            role: Role::Player,
            tick_hz: crate::world::TICK_HZ,
        };
        let json = serde_json::to_value(msg).unwrap();
        assert_eq!(json["type"], "welcome");
        assert_eq!(json["tick_hz"], 10);
    }
}
