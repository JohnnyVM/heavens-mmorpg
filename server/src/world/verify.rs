use super::Instance;
use crate::command::{Conditions, Result, VerifyArgs};
use serde_json::{json, Value};

impl Instance {
    pub(super) fn verify(&self, args: VerifyArgs, paused: bool) -> Result<Value> {
        let Conditions {
            stats,
            tick,
            paused: expected_pause,
            exists,
            level,
            position,
            tolerance,
            angle,
            hp,
            mana,
            stamina,
            immobilized,
            state,
            target,
            distance_from,
            min_distance,
            max_distance,
            respawn_ticks,
            action,
            result,
            talking_to,
            options,
            reply,
        } = *args.conditions;
        let alias = args.alias.as_deref();
        macro_rules! check {
            ($name:literal,$expected:expr,$actual:expr) => {
                if let Some(expected) = $expected {
                    let actual = $actual;
                    if json!(expected) != json!(actual) {
                        return Err(format!(
                            "{} {} expected {}, actual {}",
                            alias.unwrap_or("clock"),
                            $name,
                            json!(expected),
                            json!(actual)
                        ));
                    }
                }
            };
        }
        check!("tick", tick, self.tick);
        check!("paused", expected_pause, paused);
        let entity_checks = stats.is_some()
            || level.is_some()
            || position.is_some()
            || angle.is_some()
            || hp.is_some()
            || mana.is_some()
            || stamina.is_some()
            || immobilized.is_some()
            || state.is_some()
            || target.is_some()
            || respawn_ticks.is_some()
            || action.is_some()
            || result.is_some()
            || talking_to.is_some()
            || options.is_some()
            || reply.is_some();
        let distance_check = min_distance.is_some() || max_distance.is_some();
        if distance_check != distance_from.is_some()
            || tolerance.is_some() && position.is_none()
            || [tolerance, min_distance, max_distance]
                .into_iter()
                .flatten()
                .any(|v| v < 0.)
            || min_distance
                .zip(max_distance)
                .is_some_and(|(lo, hi)| lo > hi)
        {
            return Err("invalid distance or tolerance".into());
        }
        let success = json!({"verified":true,"tick":self.tick});
        if !entity_checks && !distance_check && exists.is_none() {
            if alias.is_some() || tick.is_none() && expected_pause.is_none() {
                return Err("missing verification condition".into());
            }
            return Ok(success);
        }
        let name = alias.ok_or("entity alias required")?;
        let id = self.find(name);
        check!("exists", exists, id.is_some());
        if exists == Some(false) {
            if entity_checks || distance_check {
                return Err("absent entity has no state".into());
            }
            return Ok(success);
        }
        let id = id.ok_or_else(|| format!("{name} expected present, actual absent"))?;
        let entity = &self.entities[&id];
        let body = entity.body();
        let status = entity.snapshot(id, &self.map, self.tick);
        let adventurer = status.adventurer.as_ref();
        let last = body.combat.last_action.as_ref();
        check!("level", level, status.level);
        check!("stats", stats, status.stats);
        check!("hp", hp, status.hp);
        check!("angle", angle, status.yaw);
        check!("immobilized", immobilized, body.immobilized);
        check!("respawn_ticks", respawn_ticks, status.respawn_ticks);
        check!(
            "stamina",
            stamina,
            adventurer
                .map(|a| a.stamina)
                .or_else(|| status.mob.as_ref().and_then(|mob| mob.stamina))
        );
        check!("mana", mana, adventurer.map(|a| a.mana));
        check!("action", action, last.map(|a| a.action));
        check!("result", result, last.map(|a| a.result));
        check!("state", state, status.mob.as_ref().map(|m| m.state));
        let dialogue = self.conversations.get(&id).map(|c| c.dialogue());
        check!(
            "talking_to",
            talking_to,
            dialogue
                .as_ref()
                .map(|d| &self.entities[&d.partner_id].body().alias)
        );
        check!(
            "options",
            options,
            dialogue
                .as_ref()
                .map(|d| d.options.to_vec())
                .unwrap_or_default()
        );
        check!("reply", reply, dialogue.as_ref().and_then(|d| d.reply));
        check!(
            "target",
            target,
            status
                .mob
                .and_then(|m| m.target_id)
                .map(|id| &self.entities[&id].body().alias)
        );
        let distance = |pos: [f32; 2]| (body.position[0] - pos[0]).hypot(body.position[1] - pos[1]);
        if let Some(expected) = position {
            let tolerance = tolerance.unwrap_or(0.001);
            if distance(expected) > tolerance {
                return Err(format!(
                    "{name} position expected {expected:?} within {tolerance}, actual {:?}",
                    body.position
                ));
            }
        }
        if let Some(other) = distance_from {
            let actual = distance(self.entities[&self.id(&other)?].body().position);
            if min_distance.is_some_and(|v| actual < v) || max_distance.is_some_and(|v| actual > v)
            {
                return Err(format!("{name} distance from {other} expected {min_distance:?}..{max_distance:?}, actual {actual}"));
            }
        }
        Ok(success)
    }
}
