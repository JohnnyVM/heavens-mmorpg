//! Presentation of authoritative entity transforms and shared skeleton poses.
//! The server remains the sole owner of gameplay state.

use heavens_physics::skeleton::{self, Input, Kind, LeftHand};
use std::cell::RefCell;

thread_local! {
    static BUFFER: RefCell<[f64; 128]> = const { RefCell::new([0.; 128]) };
}

/// Scratch storage owned by this WebAssembly instance. The caller writes
/// root XYZ, yaw, shoulder, elbow, grip, blade WXYZ and the left-hand pose before each call.
#[no_mangle]
pub extern "C" fn pose_buffer() -> *mut f64 {
    BUFFER.with(|buffer| buffer.borrow_mut().as_mut_ptr())
}

#[no_mangle]
pub extern "C" fn pose(
    kind: u32,
    distance: f64,
    speed: f64,
    gear: f64,
    strength: f64,
    offset: f64,
    pitch: f64,
    bow: u32,
    armed: u32,
) {
    BUFFER.with(|buffer| {
        let mut values = buffer.borrow_mut();
        let point = |index: usize| [values[index], values[index + 1], values[index + 2]];
        let input = Input {
            root: point(0),
            yaw: values[3],
            distance,
            speed,
            gear,
            draw: [strength, offset, pitch],
            bow: bow != 0,
            left_hand: match values[17] as u32 {
                1 => LeftHand::Raised,
                2 => LeftHand::Support,
                3 => LeftHand::Occupied,
                _ => LeftHand::Relaxed,
            },
            weapon: (armed != 0).then(|| {
                (
                    point(4),
                    point(7),
                    point(10),
                    values[13..17].try_into().unwrap(),
                )
            }),
        };
        let kind = match kind {
            0 => Kind::Adventurer,
            1 => Kind::Cockroach,
            2 => Kind::Goblin,
            _ => return,
        };
        for (joint, output) in skeleton::pose(kind, input).iter().zip(values.chunks_mut(7)) {
            output[..3].copy_from_slice(&joint.position);
            output[3..].copy_from_slice(&joint.rotation);
        }
    });
}

#[no_mangle]
pub extern "C" fn display_blend(dt_seconds: f64) -> f64 {
    1.0 - (-22.0 * dt_seconds.clamp(0.0, 0.1)).exp()
}

#[no_mangle]
pub extern "C" fn display_position(current: f64, target: f64, blend: f64) -> f64 {
    current + (target - current) * blend
}

#[no_mangle]
pub extern "C" fn display_yaw(current: f64, target: f64, blend: f64) -> f64 {
    let delta = target - current;
    current + delta.sin().atan2(delta.cos()) * blend
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goblin_pose_uses_the_scaled_humanoid_rig() {
        pose(2, 0., 0., 0., 0., 0., 0., 0, 0);
        BUFFER.with(|buffer| {
            let values = buffer.borrow();
            let scale = Kind::Goblin.scale();
            assert_eq!(values[1], 0.92 * scale);
            assert_eq!(values[4 * 7], 0.2 * scale);
            assert_eq!(values[5 * 7 + 1], -skeleton::ARM_LENGTH * scale);
        });
    }

    #[test]
    fn smoothing_is_frame_rate_independent() {
        let once = display_position(0.0, 10.0, display_blend(0.1));
        let half = display_position(0.0, 10.0, display_blend(0.05));
        let twice = display_position(half, 10.0, display_blend(0.05));
        assert!((once - twice).abs() < 1e-10);
        assert_eq!(display_blend(0.0), 0.0);
        assert_eq!(display_blend(1.0), display_blend(0.1));
    }

    #[test]
    fn yaw_takes_shortest_path_across_wrap() {
        let current = std::f64::consts::PI - 0.1;
        let target = -std::f64::consts::PI + 0.1;
        let result = display_yaw(current, target, 0.5);
        assert!((result - std::f64::consts::PI).abs() < 1e-10);
    }
}
