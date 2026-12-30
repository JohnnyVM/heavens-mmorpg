use heavens_physics::skeleton::{pose, Input, Kind};

// The WASM smoke check reads these native results and supplies the same
// inputs through the browser's real buffer interface.
#[test]
fn pose_samples() {
    let walking = Input {
        root: [4., 0., -3.],
        yaw: 0.7,
        distance: 0.6,
        speed: 4.5,
        ..Input::default()
    };
    for (name, kind, input) in [
        ("walk", Kind::Adventurer, walking),
        ("cockroach", Kind::Cockroach, walking),
        (
            "stow",
            Kind::Adventurer,
            Input {
                gear: -0.75,
                ..walking
            },
        ),
        (
            "draw",
            Kind::Adventurer,
            Input {
                bow: true,
                draw: [0.8, -1.5, 0.4],
                ..walking
            },
        ),
        (
            "swing",
            Kind::Adventurer,
            Input {
                weapon: Some((
                    [4.2, 1.36, -3.],
                    [4.2, 1.1, -3.2],
                    [4.2, 1.2, -3.48],
                    [1., 0., 0., 0.],
                )),
                ..walking
            },
        ),
    ] {
        let joints = pose(kind, input);
        let count = if kind == Kind::Cockroach {
            6
        } else {
            joints.len()
        };
        let values = joints[..count]
            .iter()
            .flat_map(|joint| joint.position.into_iter().chain(joint.rotation))
            .collect::<Vec<_>>();
        assert!(values.iter().all(|v| v.is_finite()));
        println!("pose {name} {values:?}");
    }
}
