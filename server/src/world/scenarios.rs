use super::{
    combat::{MAX_RESOURCE, MOB_HP, PLAYER_HP},
    World,
};
use crate::scenario::Request;

impl World {
    pub fn tick(&self) -> u64 {
        self.tick
    }

    // Only completed steps publish a frame. Validate each patch before mutation.
    pub fn scenario(&mut self, request: Request) -> Result<bool, &'static str> {
        match request {
            Request::Advance { ticks } => {
                if !(1..=1000).contains(&ticks) {
                    return Err("advance requires 1 through 1000 ticks");
                }
                for _ in 0..ticks {
                    self.step();
                }
                return Ok(true);
            }
            Request::Player {
                id,
                level,
                position,
                yaw,
                hp,
                mana,
                stamina,
                immobilized,
            } => {
                let player = self.players.get_mut(&id).ok_or("unknown player")?;
                if player.combat.health.hp == 0 {
                    return Err("cannot edit a defeated player");
                }
                if position.is_some_and(|p| !self.map.walkable(p)) {
                    return Err("position is outside walkable space");
                }
                if yaw.is_some_and(|v| v.abs() > std::f32::consts::TAU) {
                    return Err("invalid yaw");
                }
                if hp.is_some_and(|v| !(1..=PLAYER_HP).contains(&v))
                    || mana.is_some_and(|v| v > MAX_RESOURCE)
                    || stamina.is_some_and(|v| v > MAX_RESOURCE)
                {
                    return Err("invalid player resources");
                }
                if position.is_some() || yaw.is_some() || immobilized.is_some() {
                    if let Some((input, _)) = &mut player.input {
                        input.forward = 0.0;
                        input.strafe = 0.0;
                        input.yaw = yaw.unwrap_or(player.yaw);
                    }
                }
                player.level = level.unwrap_or(player.level);
                player.position = position.unwrap_or(player.position);
                player.yaw = yaw.unwrap_or(player.yaw);
                player.immobilized = immobilized.unwrap_or(player.immobilized);
                player.combat.health.hp = hp.unwrap_or(player.combat.health.hp);
                player.combat.mana = mana.unwrap_or(player.combat.mana);
                player.combat.stamina = stamina.unwrap_or(player.combat.stamina);
            }
            Request::Monster { id, level, hp } => {
                let mob = self
                    .mobs
                    .iter_mut()
                    .find(|mob| mob.id == id)
                    .ok_or("unknown monster")?;
                if mob.health.hp == 0 || hp.is_some_and(|v| !(1..=MOB_HP).contains(&v)) {
                    return Err("invalid monster health");
                }
                mob.level = level.unwrap_or(mob.level);
                mob.health.hp = hp.unwrap_or(mob.health.hp);
            }
        }
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU32;

    #[test]
    fn invalid_patch_leaves_player_untouched() {
        let mut world = World::new(NonZeroU32::MIN);
        let id = world.join().unwrap();
        let patch = serde_json::from_str(&format!(
            r#"{{"type":"player","id":{id},"level":7,"hp":101,"immobilized":true}}"#
        ))
        .unwrap();
        assert!(world.scenario(patch).is_err());
        let player = &world.players[&id];
        assert_eq!(player.level.get(), 1);
        assert!(!player.immobilized);
    }
}
