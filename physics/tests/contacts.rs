use heavens_physics::{
    clear_path, contacts, first_contact_from, first_contacts, first_entry, Arm, Motion, Pose,
    Scalar, Time, Vector, WeaponMotion, WeaponPose,
};

fn vector(x: i64, y: i64, z: i64) -> Vector {
    [x.into(), y.into(), z.into()]
}

fn pose(pivot: Vector, x: i64, y: i64, z: i64) -> Pose {
    Pose {
        pivot,
        rotation: [1.into(), x.into(), y.into(), z.into()],
    }
}

fn stationary(center: Vector, half: Vector) -> Motion {
    let pose = pose(center, 0, 0, 0);
    Motion::new(half, vector(0, 0, 0), pose.clone(), pose).unwrap()
}

fn swing(half: Vector) -> Motion {
    let origin = vector(0, 0, 0);
    Motion::new(
        half,
        vector(2, 0, 0),
        pose(origin.clone(), 0, 0, 0),
        pose(origin, 0, 1, 0),
    )
    .unwrap()
}

fn at(n: i64, d: i64) -> Time {
    Time::at(Scalar::ratio(n, d))
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn arc() {
    // Unit endpoints at -60 and +60 degrees, scaled by two. Their
    // normalized midpoint is the identity. The pivot also translates.
    let a = Pose {
        pivot: vector(0, 0, 0),
        rotation: [Scalar::sqrt3(), 0.into(), (-1).into(), 0.into()],
    };
    let b = Pose {
        pivot: vector(0, 2, 0),
        rotation: [Scalar::sqrt3(), 0.into(), 1.into(), 0.into()],
    };
    let blade = Motion::new(vector(1, 1, 4), vector(2, 0, 0), a, b).unwrap();
    assert_eq!(
        blade.center(&0.into()),
        [1.into(), 0.into(), Scalar::sqrt3()]
    );
    assert_eq!(blade.center(&Scalar::ratio(1, 2)), vector(2, 1, 0));
    assert_eq!(
        blade.center(&1.into()),
        [1.into(), 2.into(), -&Scalar::sqrt3()]
    );
    // At a quarter of the duration the angle is not -30 degrees.
    assert_eq!(
        blade.center(&Scalar::ratio(1, 4)),
        [
            Scalar::ratio(22, 13),
            Scalar::ratio(1, 2),
            &Scalar::ratio(8, 13) * &Scalar::sqrt3()
        ]
    );
    // Both corners touch x=5, once on either side of the midpoint.
    // They separate between contacts. The times are (2 ± √3) / 4.
    let wall = stationary(vector(6, 0, 0), vector(1, 4, 6));
    assert!(blade.may_overlap(&wall));
    assert!(!blade.may_overlap(&stationary(vector(0, 9, 0), vector(1, 1, 1))));
    let hits = contacts(&blade, &wall);
    assert_eq!(hits.len(), 2);
    let offset = &Scalar::sqrt3() / &Scalar::from(4);
    let midpoint = Scalar::ratio(1, 2);
    assert_eq!(hits[0].start, Time::at(&midpoint - &offset));
    assert_eq!(hits[1].start, Time::at(&midpoint + &offset));
    assert!(hits.iter().all(|hit| hit.start == hit.end));
    // Starting between the two grazes must find the second one at its
    // original time, even when the first contact was an isolated root.
    assert_eq!(
        first_contact_from(&blade, &wall, &at(1, 2)),
        Some(hits[1].start.clone())
    );
    assert_eq!(
        first_contact_from(&blade, &wall, &hits[1].start),
        Some(hits[1].start.clone())
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn contact_from_keeps_tick_time_and_includes_existing_overlap() {
    let path = Motion::segment(vector(0, 0, 0), vector(8, 0, 0));
    let target = stationary(vector(4, 0, 0), vector(1, 1, 1));
    // The point is inside the box from 3/8 through 5/8.
    assert_eq!(
        first_contact_from(&path, &target, &at(1, 4)),
        Some(at(3, 8))
    );
    assert_eq!(
        first_contact_from(&path, &target, &at(1, 2)),
        Some(at(1, 2))
    );
    assert_eq!(
        first_contact_from(&path, &target, &at(5, 8)),
        Some(at(5, 8))
    );
    assert_eq!(first_contact_from(&path, &target, &at(3, 4)), None);
    let endpoint = stationary(vector(9, 0, 0), vector(1, 1, 1));
    assert_eq!(
        first_contact_from(&path, &endpoint, &at(1, 1)),
        Some(at(1, 1))
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn revised_part_uses_the_original_tick_clock() {
    let start = stationary(vector(0, 0, 0), vector(1, 1, 1));
    let end = stationary(vector(8, 0, 0), vector(1, 1, 1));
    let change = at(1, 2);
    let revised = start.retarget(&change, &end);
    let incoming = Motion::segment(vector(9, 0, 0), vector(1, 0, 0));
    assert_eq!(
        first_contact_from(&incoming, &revised, &change),
        Some(at(2, 3))
    );
    assert_eq!(first_contact_from(&start, &revised, &change), Some(change));
    let shifted = revised.translated(&vector(1, 0, 0));
    let again = shifted.retarget(&at(3, 4), &start);
    assert_eq!(again.pose(&at(3, 4).exact_value()).pivot, vector(5, 0, 0));
    assert_eq!(
        first_contact_from(&start, &again, &at(3, 4)),
        Some(at(9, 10))
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn revised_part_keeps_the_exact_graze_at_the_change() {
    let path = Motion::segment(vector(0, 0, 0), vector(3, 0, 0));
    let target = Motion::segment(vector(1, 0, 0), vector(1, 0, 0));
    let end = Motion::segment(vector(0, 0, 0), vector(0, 0, 0));
    let change = at(1, 3);
    let revised = path.retarget(&change, &end);
    assert_eq!(
        first_contact_from(&revised, &target, &change),
        Some(change.clone())
    );
    assert_eq!(
        first_contact_from(&target, &revised, &change),
        Some(change.clone())
    );
    assert_eq!(first_contact_from(&revised, &target, &at(1, 2)), None);
    assert_eq!(revised.pose(&change.exact_value()).pivot, vector(1, 0, 0));
    let first = end.retarget(&at(1, 4), &path);
    let second = first.retarget(&at(1, 2), &end);
    assert_eq!(second.pose(&at(1, 2).exact_value()).pivot, vector(1, 0, 0));
    assert_eq!(
        first_contact_from(&second, &target, &at(1, 2)),
        Some(at(1, 2))
    );
    let shift = vector(0, 1, 0);
    assert_eq!(
        first_contact_from(
            &revised.translated(&shift),
            &target.translated(&shift),
            &change
        ),
        Some(change)
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn revised_part_keeps_an_irrational_contact_time() {
    let incoming = swing(vector(1, 1, 1));
    let target = stationary(vector(0, 0, -3), vector(1, 1, 1));
    let change = first_contact_from(&incoming, &target, &at(0, 1)).unwrap();
    assert_ne!(change.bounds().0, change.bounds().1);
    let end = stationary(vector(5, 0, -3), vector(1, 1, 1));
    let revised = target.retarget(&change, &end);
    let outgoing = incoming.retarget(&change, &stationary(vector(0, 0, 0), vector(1, 1, 1)));
    assert_eq!(
        first_contact_from(&outgoing, &target, &change),
        Some(change.clone())
    );
    assert_eq!(
        first_contact_from(&outgoing, &revised, &change),
        Some(change.clone())
    );
    assert_eq!(
        first_contact_from(&incoming, &revised, &change),
        Some(change.clone())
    );
    let contact = first_contact_from(&incoming, &revised, &at(3, 4));
    assert_eq!(contact, None);
    let another = Motion::new(
        vector(1, 1, 1),
        vector(0, 0, 0),
        pose(vector(9, 0, -3), 0, 0, 0),
        pose(vector(0, 0, -3), 0, 1, 0),
    )
    .unwrap();
    let hit = first_contact_from(&another, &revised, &change).unwrap();
    assert!(hit > change && hit < at(1, 1));
    let delta = vector(0, 3, 0);
    let shifted = revised.translated(&delta);
    let shifted_blade = another.translated(&delta);
    assert_eq!(
        first_contact_from(&shifted_blade, &shifted, &change),
        Some(hit.clone())
    );
    assert_eq!(
        first_contact_from(&another, &revised, &hit),
        Some(hit.clone())
    );
    let revised = revised.retarget(&hit, &target);
    assert_eq!(first_contact_from(&another, &revised, &hit), Some(hit));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn revised_part_preserves_the_short_arc_and_unchanged_joints() {
    let original = swing(vector(1, 1, 1));
    let change = at(1, 3);
    let unchanged = original.retarget(&change, &original);
    assert_eq!(
        unchanged.center(&change.exact_value()),
        original.center(&change.exact_value())
    );
    let mut end = pose(vector(0, 0, 0), 0, 1, 0);
    end.rotation = end.rotation.map(|v| -&v);
    let opposite = Motion::new(vector(1, 1, 1), vector(2, 0, 0), end.clone(), end).unwrap();
    let unchanged = original.retarget(&change, &opposite);
    assert_eq!(
        unchanged.center(&change.exact_value()),
        original.center(&change.exact_value())
    );
    let revised = opposite.retarget(&at(1, 2), &stationary(vector(0, 0, 0), vector(1, 1, 1)));
    assert_eq!(
        revised.pose(&at(1, 1).exact_value()).rotation,
        [(-1).into(), 0.into(), 0.into(), 0.into()]
    );
    let finished = original.retarget(&at(1, 1), &opposite.translated(&vector(1, 0, 0)));
    assert_eq!(
        finished.center(&at(1, 1).exact_value()),
        original.center(&at(1, 1).exact_value())
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn grazing() {
    // The corner (3, 0, 4) reaches x=5 exactly once. The gap has a
    // double root at t=1/2, with no penetration on either side.
    let blade = swing(vector(1, 1, 4));
    let wall = stationary(vector(6, 0, 0), vector(1, 2, 6));
    let hits = contacts(&blade, &wall);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start, at(1, 2));
    assert_eq!(hits[0].end, at(1, 2));
    assert_eq!(first_contact_from(&blade, &wall, &at(1, 3)), Some(at(1, 2)));
    assert_eq!(first_contact_from(&blade, &wall, &at(2, 3)), None);
    let miss = stationary(
        [
            &Scalar::from(6) + &Scalar::ratio(1, 1_000_000_000),
            0.into(),
            0.into(),
        ],
        vector(1, 2, 6),
    );
    assert!(contacts(&blade, &miss).is_empty());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn order_and_ties() {
    let blade = swing(vector(1, 2, 1));
    let near = stationary(vector(0, -2, -3), vector(5, 1, 1));
    // The Z wall is reached at the first root of 3t² - 6t + 1.
    // The moving X wall has a different equation, with the same root:
    // 5(3 - 3t² + 2t) - (18 - 12t)(1 + t²) = (4t - 3)(3t² - 6t + 1).
    let tied = Motion::new(
        vector(1, 1, 5),
        vector(0, 0, 0),
        pose([Scalar::ratio(23, 5), 2.into(), 0.into()], 0, 0, 0),
        pose([Scalar::ratio(11, 5), 2.into(), 0.into()], 0, 0, 0),
    )
    .unwrap();
    // Shift the Z wall by 10^-36, below floating-point resolution.
    let unit = Scalar::ratio(1, 1_000_000_000_000_000_000);
    let far = stationary(
        [0.into(), 2.into(), &Scalar::from(-3) - &(&unit * &unit)],
        vector(5, 1, 1),
    );
    let t = contacts(&blade, &near)[0].start.clone();
    assert!(at(18, 100) < t && t < at(19, 100));
    assert!(t < contacts(&blade, &far)[0].start);
    let group = first_contacts(&[far, blade.clone(), near.clone()]).unwrap();
    assert_eq!(group.pairs, [(1, 2)]);
    let group = first_contacts(&[tied, blade, near]).unwrap();
    assert_eq!(group.time, t);
    assert_eq!(group.pairs, [(0, 1), (1, 2)]);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn reverse_at_contact() {
    let blade = swing(vector(1, 1, 1));
    let wall = stationary(vector(0, 0, -4), vector(5, 2, 1));
    let later = stationary(
        [0.into(), 0.into(), Scalar::ratio(-41, 10)],
        vector(5, 2, 1),
    );
    let hit = contacts(&blade, &wall).remove(0);
    assert_eq!(hit.start, at(1, 2));
    assert!(contacts(&blade, &later)[0].start > hit.start);
    let weapon = WeaponMotion::new(blade, vector(1, 0, 0));
    let returning = weapon.returning(&hit.start, vector(0, 0, 0)).unwrap();
    assert!(returning.contacts(&later).is_empty());
    let contact = returning.contacts(&wall);
    assert_eq!(contact.len(), 1);
    assert_eq!(contact[0].start, at(0, 1));
    assert_eq!(contact[0].end, at(0, 1));
}

fn assert_close(a: [f64; 3], b: [f64; 3]) {
    for (x, y) in a.into_iter().zip(b) {
        assert!((x - y).abs() < 1e-12, "{x} != {y}");
    }
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn irrational_return_with_moving_shoulder() {
    let weapon = WeaponMotion::new(swing(vector(1, 1, 1)), vector(1, 0, 0));
    let wall = stationary(vector(0, 0, -3), vector(5, 2, 1));
    let contact = contacts(weapon.body(), &wall).remove(0).start;
    let returning = weapon.returning(&contact, vector(1, 0, 0)).unwrap();
    assert_eq!(returning.phase(&0.into()).unwrap(), contact);
    assert_eq!(returning.phase(&1.into()).unwrap(), at(0, 1));
    // Independently obtain the halfway phase from a second sweep with
    // quaternion [1, 0, 2t, 0]. Its first contact solves the original
    // equation at twice the parameter, without approximating either time.
    let twice = Motion::new(
        vector(1, 1, 1),
        vector(2, 0, 0),
        pose(vector(0, 0, 0), 0, 0, 0),
        pose(vector(0, 0, 0), 0, 2, 0),
    )
    .unwrap();
    assert_eq!(
        returning.phase(&Scalar::ratio(1, 2)).unwrap(),
        contacts(&twice, &wall)[0].start
    );
    let initial = weapon.sample(&contact).unwrap();
    assert_eq!(returning.sample(&at(0, 1)).unwrap(), initial);
    let hit = returning.contacts(&wall);
    assert_eq!(hit.len(), 1);
    assert_eq!(hit[0].start, at(0, 1));
    assert_eq!(hit[0].end, at(0, 1));
    let arm = Arm {
        upper_length: 0.75,
        forearm_length: 0.75,
        bend_direction: [0.0, -1.0, 0.0],
    };
    for i in 0..=4 {
        let progress = Scalar::ratio(i, 4);
        let shoulder = [i as f64 / 4.0, 0.0, 0.0];
        let pose = returning.sample(&Time::at(progress.clone())).unwrap();
        let expected = weapon.sample(&returning.phase(&progress).unwrap()).unwrap();
        assert_eq!(pose.rotation, expected.rotation);
        assert_close(
            pose.grip,
            [
                expected.grip[0] + shoulder[0],
                expected.grip[1],
                expected.grip[2],
            ],
        );
        let joints = arm.solve(shoulder, &pose).unwrap();
        assert_eq!(joints.wrist, pose.grip);
        assert_eq!(joints.wrist_rotation, pose.rotation);
        assert!((distance(joints.elbow, shoulder) - arm.upper_length).abs() < 1e-12);
        assert!((distance(joints.elbow, joints.wrist) - arm.forearm_length).abs() < 1e-12);
    }
    assert_close(returning.sample(&at(1, 1)).unwrap().grip, [2.0, 0.0, 0.0]);
    assert!(returning.phase(&Scalar::ratio(5, 4)).is_err());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn world_collision_during_return() {
    let origin = vector(10, 4, 20);
    let blade = Motion::new(
        vector(1, 1, 1),
        vector(2, 0, 0),
        pose(origin.clone(), 0, 0, 0),
        pose(origin.clone(), 0, 1, 0),
    )
    .unwrap();
    let weapon = WeaponMotion::new(blade, vector(1, 0, 0));
    let trigger = stationary(vector(10, 4, 17), vector(5, 2, 1));
    let contact = contacts(weapon.body(), &trigger)[0].start.clone();
    let wall = stationary(vector(15, 4, 20), vector(1, 2, 5));
    let still = weapon.returning(&contact, origin).unwrap();
    assert!(still.contacts(&wall).is_empty());

    // At reversal the blade is clear of x=14. Walking two units in +X
    // puts it through the wall, even though its arc is turning back.
    let walking = weapon.returning(&contact, vector(12, 4, 20)).unwrap();
    let hits = walking.contacts(&wall);
    assert_eq!(hits.len(), 1);
    assert!(at(2, 5) < hits[0].start && hits[0].start < at(1, 2));
    assert_eq!(hits[0].end, at(1, 1));
    let at_hit = walking.sample(&hits[0].start).unwrap();
    let [w, _, y, _] = at_hit.rotation;
    let cos = w * w - y * y;
    let sin = 2.0 * w * y;
    assert!((at_hit.grip[0] + 2.0 * cos + sin - 14.0).abs() < 1e-12);

    // A wall moving away by one unit is reached only at the end.
    let moving = Motion::new(
        vector(1, 2, 5),
        vector(0, 0, 0),
        pose(vector(15, 4, 20), 0, 0, 0),
        pose(vector(16, 4, 20), 0, 0, 0),
    )
    .unwrap();
    let hits = walking.contacts(&moving);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start, at(1, 1));
    assert_eq!(hits[0].end, at(1, 1));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn moving_shoulder_at_reversal() {
    let blade = Motion::new(
        vector(1, 1, 1),
        vector(2, 0, 0),
        pose(vector(2, 4, 8), 0, 0, 0),
        pose(vector(2, 6, 8), 0, 1, 0),
    )
    .unwrap();
    let weapon = WeaponMotion::new(blade, vector(1, 0, 0));
    let wall = stationary(vector(2, 4, 5), vector(5, 3, 1));
    let contact = contacts(weapon.body(), &wall)[0].start.clone();
    let returning = weapon.returning(&contact, vector(2, 8, 8)).unwrap();
    assert_eq!(returning.contacts(&wall)[0].end, at(0, 1));
    assert_eq!(
        returning.sample(&at(0, 1)).unwrap(),
        weapon.sample(&contact).unwrap()
    );
    let ceiling = stationary(vector(2, 8, 8), vector(5, 1, 5));
    let hits = returning.contacts(&ceiling);
    assert_eq!(hits.len(), 1);
    // Initial shoulder height = 4+2α. Its top face reaches y=7
    // at u=(1-α)/(2-α), so u is irrational and strictly below 1/2.
    assert!(at(449, 1000) < hits[0].start && hits[0].start < at(9, 20));
    assert!((returning.sample(&hits[0].start).unwrap().grip[1] - 6.0).abs() < 1e-12);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn stop_slide_and_retreat() {
    let blade = Motion::new(
        vector(1, 1, 1),
        vector(2, 0, 0),
        pose(vector(0, 0, 0), 0, 0, 0),
        pose([0.into(), 0.into(), Scalar::ratio(-48, 17)], 0, 1, 0),
    )
    .unwrap();
    let weapon = WeaponMotion::new(blade, vector(1, 0, 0));
    let far = stationary(vector(0, 0, -6), vector(10, 4, 1));
    let wall = stationary(vector(0, 0, -4), vector(10, 4, 1));
    let walls = [far, wall];
    let hit = at(1, 4);
    let z = Scalar::ratio(-12, 17);
    let initial = weapon.sample(&hit).unwrap();
    let rest = weapon.sample(&at(0, 1)).unwrap();
    for (request, expected) in [
        (vector(0, 0, -4), [0.into(), 0.into(), z.clone()]),
        (vector(2, 0, -4), [2.into(), 0.into(), z.clone()]),
        (vector(2, 0, 1), vector(2, 0, 1)),
    ] {
        let response = weapon.swing_against_walls(&walls, request).unwrap();
        assert_eq!(response.turnaround, hit);
        assert_eq!(response.walls, [1]);
        assert!(response.returning.completed);
        let (start, pose) = response.returning.sample(&at(0, 1)).unwrap();
        assert_eq!(start, [0.into(), 0.into(), z.clone()]);
        assert_eq!(pose, initial);
        let (end, pose) = response.returning.sample(&at(1, 1)).unwrap();
        assert_eq!(end, expected);
        assert_eq!(pose.rotation, rest.rotation);
        let (mid, pose) = response.returning.sample(&at(1, 2)).unwrap();
        assert_eq!(mid[2], &(&z + &expected[2]) / &Scalar::from(2));
        assert_eq!(pose.rotation, weapon.sample(&at(1, 8)).unwrap().rotation);
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn return_meets_another_wall() {
    // The blade is already returning from an actor hit. The shoulder
    // rises and moves sideways, bringing the weapon against a ceiling.
    let weapon = WeaponMotion::new(swing(vector(1, 1, 1)), vector(1, 0, 0));
    let ceiling = stationary(vector(0, 3, 0), vector(10, 1, 10));
    let returning = weapon.returning(&at(1, 2), vector(4, 2, 0)).unwrap();
    let resolved = returning.resolve_walls(&[ceiling]).unwrap();
    assert!(resolved.completed);
    for (t, expected) in [
        (at(1, 4), [1.into(), Scalar::ratio(1, 2), 0.into()]),
        (at(1, 2), vector(2, 1, 0)),
        (at(3, 4), vector(3, 1, 0)),
        (at(1, 1), vector(4, 1, 0)),
    ] {
        let (shoulder, pose) = resolved.sample(&t).unwrap();
        assert_eq!(shoulder, expected);
        assert_eq!(pose.rotation, returning.sample(&t).unwrap().rotation);
    }
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn blocked_rotation_holds_at_contact() {
    // At x=3 the returning blade would extend further into the wall even
    // with the shoulder stationary. Keep its last clear angle while sliding.
    let weapon = WeaponMotion::new(swing(vector(1, 1, 1)), vector(1, 0, 0));
    let wall = stationary(vector(4, 0, 0), vector(1, 10, 10));
    let returning = weapon.returning(&at(1, 2), vector(0, 2, 0)).unwrap();
    let resolved = returning.resolve_walls(&[wall]).unwrap();
    assert!(!resolved.completed);
    let (shoulder, pose) = resolved.sample(&at(1, 1)).unwrap();
    assert_eq!(shoulder, vector(0, 2, 0));
    assert_eq!(pose.rotation, returning.sample(&at(1, 3)).unwrap().rotation);
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn new_path_from_contact() {
    let weapon = WeaponMotion::new(swing(vector(1, 1, 1)), vector(1, 0, 0));
    let wall = stationary(vector(0, 0, -3), vector(5, 2, 1));
    let contact = contacts(weapon.body(), &wall).remove(0).start;
    let starting = weapon.sample(&contact).unwrap();
    let next = weapon
        .restart(&contact, pose(vector(1, 4, 0), 0, 0, 0))
        .unwrap();
    let restarted = next.sample(&at(0, 1)).unwrap();
    assert_eq!(starting.grip, restarted.grip);
    for (a, b) in starting.rotation.iter().zip(restarted.rotation) {
        assert!((a - b).abs() < 1e-15);
    }
    let midpoint = next.sample(&at(1, 2)).unwrap();
    assert_close(
        midpoint.grip,
        [(starting.grip[0] + 1.0) / 2.0, 2.0, starting.grip[2] / 2.0],
    );
    assert_close(next.sample(&at(1, 1)).unwrap().grip, [1.0, 4.0, 0.0]);
    let ceiling = stationary(vector(0, 4, 0), vector(8, 1, 8));
    assert_eq!(contacts(next.body(), &ceiling)[0].start, at(1, 2));
    let arm = Arm {
        upper_length: 0.75,
        forearm_length: 0.75,
        bend_direction: [0.0, -1.0, 0.0],
    };
    let joints = arm.solve([0.0, 2.0, 0.0], &midpoint).unwrap();
    assert_eq!(joints.wrist, midpoint.grip);
    assert!(arm.solve([0.0; 3], &midpoint).is_err());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn arm_reach_and_singularities() {
    let arm = Arm {
        upper_length: 1.0,
        forearm_length: 1.0,
        bend_direction: [1.0, 0.0, 0.0],
    };
    let mut weapon = WeaponPose {
        grip: [2.0, 0.0, 0.0],
        rotation: [1.0, 0.0, 0.0, 0.0],
    };
    assert_close(arm.solve([0.0; 3], &weapon).unwrap().elbow, [1.0, 0.0, 0.0]);
    weapon.grip = [0.0; 3];
    assert_close(arm.solve([0.0; 3], &weapon).unwrap().elbow, [1.0, 0.0, 0.0]);
    weapon.grip = [1.0, 0.0, 0.0];
    let elbow = arm.solve([0.0; 3], &weapon).unwrap().elbow;
    assert!((distance(elbow, [0.0; 3]) - 1.0).abs() < 1e-12);
    assert!((distance(elbow, weapon.grip) - 1.0).abs() < 1e-12);
    let unequal = Arm {
        upper_length: 2.0,
        ..arm
    };
    weapon.grip = [0.5, 0.0, 0.0];
    assert!(unequal.solve([0.0; 3], &weapon).is_err());
    weapon.grip = [f64::NAN, 0.0, 0.0];
    assert!(unequal.solve([0.0; 3], &weapon).is_err());
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn independent_rotation() {
    // Both boxes move and rotate around different axes. At t=1/2
    // the x support of B is 3/5 + 4/5, and A's is exactly 1.
    let a = Motion::new(
        vector(1, 1, 1),
        vector(0, 0, 0),
        pose(vector(0, 0, 0), 0, 0, 0),
        pose(vector(2, 0, 0), 1, 0, 0),
    )
    .unwrap();
    let b = Motion::new(
        vector(1, 1, 1),
        vector(0, 0, 0),
        pose([Scalar::ratio(22, 5), 0.into(), 0.into()], 0, 0, 0),
        pose([Scalar::ratio(12, 5), 0.into(), 0.into()], 0, 1, 0),
    )
    .unwrap();
    let hits = contacts(&a, &b);
    assert_eq!(hits, contacts(&b, &a));
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start, at(1, 2));
    assert_eq!(hits[0].end, at(1, 1));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn edge_cross_product() {
    // Two long boxes with skew long axes. Their face projections already
    // overlap when the cross product of the long axes still separates them.
    let a = Pose {
        pivot: vector(0, 0, 0),
        rotation: [2.into(), 0.into(), 0.into(), 1.into()],
    };
    let b = Pose {
        pivot: vector(4, -3, -3),
        rotation: [2.into(), 0.into(), (-1).into(), 0.into()],
    };
    let mut end = b.clone();
    end.pivot = vector(0, 0, 0);
    let a = Motion::new(vector(10, 1, 1), vector(0, 0, 0), a.clone(), a).unwrap();
    let b = Motion::new(vector(10, 1, 1), vector(0, 0, 0), b, end).unwrap();
    // On the unnormalized axis (16, -12, -12) the center distance
    // is 136(1-t), and the combined support is 64.
    assert_eq!(contacts(&a, &b)[0].start, at(9, 17));
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn initial_wall_contact_distinguishes_entry_from_retreat() {
    let wall = stationary(vector(2, 0, 0), vector(1, 4, 4));
    let start = pose(vector(0, 0, 0), 0, 0, 0);
    let moving =
        |end: Pose| Motion::new(vector(1, 1, 1), vector(0, 0, 0), start.clone(), end).unwrap();
    assert!(!clear_path(&moving(pose(vector(0, 0, 0), 0, 1, 0)), &wall));
    assert!(clear_path(&moving(pose(vector(-2, 0, 0), 0, 1, 0)), &wall));
    assert!(clear_path(&moving(pose(vector(0, 1, 0), 0, 0, 0)), &wall));
    assert!(!clear_path(&moving(pose(vector(4, 0, 0), 0, 0, 0)), &wall));
    assert_eq!(
        first_entry(&moving(pose(vector(0, 0, 0), 0, 1, 0)), &wall),
        Ok(Some(at(0, 1)))
    );
    assert_eq!(
        first_entry(&moving(pose(vector(-2, 0, 0), 0, 1, 0)), &wall),
        Ok(None)
    );
    assert_eq!(
        first_entry(&moving(pose(vector(0, 1, 0), 0, 0, 0)), &wall),
        Ok(None)
    );
}

#[cfg_attr(not(target_arch = "wasm32"), test)]
fn persistent_and_invalid() {
    let blade = swing(vector(1, 1, 1));
    let floor = stationary(vector(0, -2, 0), vector(10, 1, 10));
    let hits = contacts(&floor, &blade);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].start, at(0, 1));
    assert_eq!(hits[0].end, at(1, 1));
    let p = pose(vector(0, 0, 0), 0, 0, 0);
    let mut invalid = p.clone();
    invalid.rotation[0] = 0.into();
    assert!(Motion::new(vector(1, 1, 1), vector(0, 0, 0), p.clone(), invalid).is_err());
    assert!(Motion::new(vector(0, 1, 1), vector(0, 0, 0), p.clone(), p).is_err());
}

// Compile the same assertions into the native test harness and the
// wasm32-unknown-unknown test executable, which has no native test runner.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub fn check_contacts() {
    arc();
    contact_from_keeps_tick_time_and_includes_existing_overlap();
    revised_part_uses_the_original_tick_clock();
    revised_part_keeps_the_exact_graze_at_the_change();
    revised_part_keeps_an_irrational_contact_time();
    revised_part_preserves_the_short_arc_and_unchanged_joints();
    grazing();
    order_and_ties();
    reverse_at_contact();
    irrational_return_with_moving_shoulder();
    world_collision_during_return();
    moving_shoulder_at_reversal();
    stop_slide_and_retreat();
    return_meets_another_wall();
    blocked_rotation_holds_at_contact();
    new_path_from_contact();
    arm_reach_and_singularities();
    independent_rotation();
    edge_cross_product();
    initial_wall_contact_distinguishes_entry_from_retreat();
    persistent_and_invalid();
}
