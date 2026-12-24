//! Presentation-only interpolation of authoritative entity transforms.
//! The server remains the sole owner of gameplay state.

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
