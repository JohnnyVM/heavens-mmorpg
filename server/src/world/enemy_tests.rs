use super::*;
use crate::protocol::{EntityKind, MobState};
use entity::distance;
use rpg::Gear;
use weapons::Direction;

fn sewer(elements: serde_json::Value) -> Instance {
    let definition = serde_json::from_value(json!({
        "map":"sewer", "spawn":[0,32], "elements":elements
    }))
    .unwrap();
    Instance::new(
        definition,
        include_bytes!("../../../resources/maps/sewer/sewer.json"),
    )
    .unwrap()
}

fn state(world: &Instance, id: u32) -> crate::protocol::MobStatus {
    world.entities[&id]
        .snapshot(id, &world.map, world.tick)
        .mob
        .unwrap()
}

fn duel() -> (Instance, u32, u32) {
    let mut world = sewer(json!([{"item":"goblin","alias":"g","position":[18,19.5]}]));
    let id = world.id("g").unwrap();
    let player = world.login().unwrap();
    let target = world.entities.get_mut(&player).unwrap().body_mut();
    target.position = [18., 18.75];
    (world, id, player)
}

#[test]
fn sewer_goblin_patrols_and_respawns_with_a_mace() {
    let mut world = Instance::new(
        serde_json::from_str(include_str!("../../../resources/instances/sewer.json")).unwrap(),
        include_bytes!("../../../resources/maps/sewer/sewer.json"),
    )
    .unwrap();
    let id = world.id("sewer-goblin").unwrap();
    let entity = &world.entities[&id];
    assert_eq!(entity.kind(), EntityKind::Goblin);
    assert_eq!(entity.route().unwrap().len(), 4);
    assert!(!entity.accepts(&Input::Lunge));
    assert!(entity.accepts(&Input::Guard(true)));
    assert!(entity.body().character.is_none());
    assert_eq!(entity.body().shape.height, 1.2);
    assert_eq!(
        entity.body().melee_equipment().unwrap().melee(),
        Some(Gear::Mace)
    );
    let start = entity.body().position;
    world.step();
    assert_eq!(state(&world, id).state, MobState::Patrol);
    assert!(world.entities[&id].body().position[1] < start[1]);
    let player = world.login().unwrap();
    world
        .entities
        .get_mut(&id)
        .unwrap()
        .damage(player, 60, world.tick);
    for _ in 0..99 {
        world.step();
    }
    assert_eq!(state(&world, id).state, MobState::Defeated);
    world.step();
    assert_eq!(state(&world, id).state, MobState::Patrol);
    assert_eq!(state(&world, id).stamina, Some(100));
    assert_eq!(world.entities[&id].body().combat.health.hp, 60);
    assert!(distance(world.entities[&id].body().position, start) < 0.3);
}

#[test]
fn goblin_resumes_the_interrupted_leg_and_completes_the_sewer_loop() {
    let mut definition: Definition =
        serde_json::from_str(include_str!("../../../resources/instances/sewer.json")).unwrap();
    definition
        .elements
        .retain(|p| matches!(p.item, Item::Goblin));
    let mut world = Instance::new(
        definition,
        include_bytes!("../../../resources/maps/sewer/sewer.json"),
    )
    .unwrap();
    let id = world.id("sewer-goblin").unwrap();
    let route = world.entities[&id].route().unwrap().to_vec();
    let player = world.login().unwrap();
    for _ in 0..10 {
        world.step();
    }
    let home = world.entities[&id].body().position;
    world.entities.get_mut(&player).unwrap().body_mut().position = [home[0] - 4., home[1]];
    for _ in 0..5 {
        world.step();
    }
    assert_eq!(state(&world, id).state, MobState::Chase);
    world.logout(player);
    world.step();
    assert_eq!(state(&world, id).state, MobState::Return);
    for _ in 0..12 {
        world.step();
    }
    assert_eq!(state(&world, id).state, MobState::Patrol);
    assert_eq!(world.entities[&id].body().position[0], home[0]);
    for &corner in route.iter().skip(1).chain(route.first()) {
        for _ in 0..200 {
            world.step();
            if world.entities[&id].body().position == corner {
                break;
            }
        }
        assert_eq!(world.entities[&id].body().position, corner);
    }
}

#[test]
fn goblin_alternates_diagonals_and_uses_four_overheads_per_ten_swings() {
    let (mut world, id, player) = duel();
    let mut directions = Vec::new();
    for _ in 0..350 {
        world
            .entities
            .get_mut(&player)
            .unwrap()
            .body_mut()
            .combat
            .health
            .hp = 100;
        world.step();
        let combat = &world.entities[&id].body().combat;
        if combat
            .animation
            .as_ref()
            .is_some_and(|a| a.tick == world.tick + 1)
        {
            directions.push(combat.state(world.tick, false).direction.unwrap());
            if directions.len() == 10 {
                break;
            }
        }
    }
    assert_eq!(directions.len(), 10);
    directions.retain(|d| *d != Direction::Overhead);
    assert_eq!(directions.len(), 6);
    for (index, cut) in directions.iter().enumerate() {
        assert!(match index % 2 {
            0 => matches!(cut, Direction::UpperLeft | Direction::LowerLeft),
            _ => matches!(cut, Direction::UpperRight | Direction::LowerRight),
        });
    }
}

#[test]
fn goblin_prepares_commits_hurts_and_guards_against_a_weapon() {
    let (mut world, id, player) = duel();
    world.step();
    assert_eq!(state(&world, id).state, MobState::Attack);
    assert_eq!(
        world.entities[&id].body().combat.preparing.unwrap().1,
        Direction::Overhead
    );
    assert_eq!(state(&world, id).stamina, Some(100));
    let mut swings = Vec::new();
    let mut guarded = false;
    let mut hit = false;
    for _ in 0..55 {
        world.step();
        let body = world.entities[&id].body();
        if body
            .combat
            .animation
            .as_ref()
            .is_some_and(|a| a.tick == world.tick + 1)
        {
            swings.push(body.combat.state(world.tick, false).direction.unwrap());
            if swings.len() == 1 {
                assert_eq!(state(&world, id).stamina, Some(84));
            }
        }
        hit |= world
            .hits
            .iter()
            .any(|h| h.source_id == id && h.target_id == player && h.amount > 0);
        guarded |= body.combat.guard_since.is_some();
        if guarded && hit {
            break;
        }
    }
    assert!(hit, "mace failed to contact a stationary opponent");
    assert!(guarded);
    assert!(swings.starts_with(&[Direction::Overhead, Direction::UpperLeft]));
    assert!(world.entities[&player].body().combat.health.hp < 100);
}

#[test]
fn controlled_goblin_rejects_invalid_attacks_and_releases_control_cleanly() {
    let (mut world, id, player) = duel();
    let controller = Controller::User(player);
    world.control(id, controller, ControlAction::Take).unwrap();
    let send = |world: &mut Instance, line: &str| {
        Command::parse(line, command::Privilege::Superuser)
            .and_then(|cmd| world.execute(cmd, controller, true))
    };
    send(&mut world, r#"/guard {"active":true}"#).unwrap();
    for line in [
        r#"/lunge {}"#,
        r#"/evade {"direction":"back"}"#,
        r#"/melee {"action":"release","direction":"thrust","yaw":0,"height":0.9}"#,
        r#"/melee {"action":"release","direction":"overhead","yaw":0,"height":1.3}"#,
        r#"/equip {"item":"dagger","equip":true}"#,
    ] {
        assert!(send(&mut world, line).is_err(), "{line}");
    }
    world.step();
    assert_eq!(state(&world, id).state, MobState::Controlled);
    assert!(world.entities[&id].body().combat.guard_since.is_some());
    let release = r#"/melee {"action":"release","direction":"overhead","yaw":0,"height":0.9}"#;
    send(&mut world, release).unwrap();
    let immobilize = |active| serde_json::from_value(json!({"immobilized":active})).unwrap();
    world.patch(id, immobilize(true)).unwrap();
    assert!(world.entities[&id].body().combat.guard_since.is_none());
    assert!(send(&mut world, release).is_err());
    assert!(send(&mut world, r#"/guard {"active":true}"#).is_err());
    world.step();
    assert_eq!(state(&world, id).stamina, Some(100));
    world.patch(id, immobilize(false)).unwrap();
    send(
        &mut world,
        r#"/melee {"action":"release","direction":"upper_right","yaw":0,"height":0.9}"#,
    )
    .unwrap();
    world.step();
    assert_eq!(state(&world, id).stamina, Some(84));
    world
        .control(id, controller, ControlAction::Release)
        .unwrap();
    assert!(!world.entities[&id].body().combat.weapon.active());
    world.step();
    assert_eq!(state(&world, id).target_id, Some(player));
}

#[test]
fn immobilization_cancels_an_autonomous_windup() {
    let (mut world, id, player) = duel();
    world.step();
    assert!(world.entities[&id].body().combat.preparing.is_some());
    world.entities.get_mut(&id).unwrap().body_mut().immobilized = true;
    for _ in 0..15 {
        world.step();
    }
    assert!(world.entities[&id].body().combat.preparing.is_none());
    assert_eq!(state(&world, id).stamina, Some(100));
    assert_eq!(world.entities[&player].body().combat.health.hp, 100);
}

#[test]
fn blocked_investigation_retries_before_searching() {
    let mut world = sewer(json!([{"item":"guard","alias":"enemy","position":[7,19.5]}]));
    let id = world.id("enemy").unwrap();
    let player = world.login().unwrap();
    world.entities.get_mut(&player).unwrap().body_mut().position = [3., 19.5];
    world.step();
    world.entities.get_mut(&player).unwrap().body_mut().position = [1., 14.];
    world.entities.get_mut(&id).unwrap().body_mut().immobilized = true;
    for _ in 0..10 {
        world.step();
    }
    world.entities.get_mut(&id).unwrap().body_mut().immobilized = false;
    for _ in 0..25 {
        world.step();
    }
    assert_eq!(state(&world, id).state, MobState::Investigate);
    assert!(distance(world.entities[&id].body().position, [3., 19.5]) < 0.36);
}

#[test]
fn goblin_recovers_stamina_instead_of_repeating_failed_attacks() {
    let (mut world, id, _) = duel();
    world
        .entities
        .get_mut(&id)
        .unwrap()
        .body_mut()
        .combat
        .stamina = 0;
    world.step();
    assert_eq!(state(&world, id).state, MobState::Flee);
    assert!(world.entities[&id].body().position[1] > 19.5);
    for _ in 0..32 {
        world.step();
    }
    assert!(state(&world, id).stamina.unwrap() >= combat::MACE_COST);
    assert_eq!(state(&world, id).state, MobState::Chase);
    assert_eq!(world.entities[&id].body().combat.exhaustion_count, 0);
}

#[test]
fn goblin_neither_gives_nor_receives_assistance() {
    for ally in ["guard", "cockroach"] {
        for (near, far) in [("goblin", ally), (ally, "goblin")] {
            let mut world = sewer(json!([
                {"item":near, "alias":"near", "position":[12,15]},
                {"item":far, "alias":"far", "position":[17,15]}
            ]));
            let player = world.login().unwrap();
            world.entities.get_mut(&player).unwrap().body_mut().position = [10., 15.];
            world.step();
            assert_eq!(
                state(&world, world.id("near").unwrap()).target_id,
                Some(player)
            );
            assert_eq!(state(&world, world.id("far").unwrap()).target_id, None);
        }
    }
}

#[test]
fn enemies_search_last_seen_position_for_three_seconds_then_return() {
    for kind in ["goblin", "guard", "cockroach"] {
        let mut world = sewer(json!([{"item":kind,"alias":"enemy","position":[7,19.5]}]));
        let id = world.id("enemy").unwrap();
        let player = world.login().unwrap();
        let seen = [3., 19.5];
        world.entities.get_mut(&player).unwrap().body_mut().position = seen;
        world.step();
        assert_eq!(state(&world, id).state, MobState::Chase);
        world.entities.get_mut(&player).unwrap().body_mut().position = [1., 14.];
        for _ in 0..20 {
            world.step();
            assert_eq!(state(&world, id).state, MobState::Investigate);
            if distance(world.entities[&id].body().position, seen) < 0.36 {
                break;
            }
        }
        let stopped = world.entities[&id].body().position;
        assert!(distance(stopped, seen) < 0.36);
        for _ in 0..29 {
            world.step();
            assert_eq!(world.entities[&id].body().position, stopped);
            assert_eq!(state(&world, id).state, MobState::Investigate);
        }
        world.step();
        assert_eq!(state(&world, id).state, MobState::Return);
        assert_eq!(state(&world, id).target_id, None);
        assert!(world.entities[&id].body().position[0] > stopped[0]);
    }
}

#[test]
fn pursuit_resumes_on_sight_and_stops_at_safe_stairs() {
    let mut world = sewer(json!([{"item":"goblin","alias":"g","position":[7,19.5]}]));
    let id = world.id("g").unwrap();
    let player = world.login().unwrap();
    for (point, expected) in [
        ([3., 19.5], MobState::Chase),
        ([1., 14.], MobState::Investigate),
        ([3., 19.5], MobState::Chase),
        ([0., 29.], MobState::Return),
    ] {
        world.entities.get_mut(&player).unwrap().body_mut().position = point;
        world.step();
        assert_eq!(state(&world, id).state, expected);
    }
    assert_eq!(state(&world, id).target_id, None);
}
