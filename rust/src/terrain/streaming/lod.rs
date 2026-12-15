/// Pure LOD resolution function. No Godot types.
///
/// Computes the mesh resolution for a terrain chunk based on screen-space
/// pixel density. Returns exactly one of three levels: base_res, base_res/2,
/// base_res/4.
///
/// # Parameters
/// - `px_per_unit`: horizontal pixels per world unit
///   (viewport width px / visible width units)
/// - `chunk_size`: world size of one chunk edge
/// - `base_res`: the base (full) resolution, e.g. the exported chunk_resolution
/// - `target_spacing_px`: target pixel spacing between adjacent vertices
/// - `hysteresis`: hysteresis band to prevent flapping around thresholds
/// - `previous`: previous resolution tier, if any
pub fn lod_resolution(
    px_per_unit: f32,
    chunk_size: f32,
    base_res: usize,
    target_spacing_px: f32,
    hysteresis: f32,
    previous: Option<usize>,
) -> usize {
    // Exactly three LOD tiers: base, half, quarter.
    let level_high = base_res;
    let level_mid = base_res / 2;
    let level_low = base_res / 4;

    // Ideal resolution: vertices per chunk edge such that spacing = target_spacing_px.
    let ideal = chunk_size * px_per_unit / target_spacing_px;

    // Thresholds between adjacent tiers (midpoints).
    let threshold_high_mid = (level_high + level_mid) as f32 / 2.0;
    let threshold_mid_low = (level_mid + level_low) as f32 / 2.0;

    // Determine base tier from ideal value.
    let result = if ideal >= threshold_high_mid {
        level_high
    } else if ideal >= threshold_mid_low {
        level_mid
    } else {
        level_low
    };

    // Hysteresis: keep previous tier unless ideal is outside the hysteresis band.
    if let Some(p) = previous {
        if p == result {
            return p;
        }
        match p {
            p if p == level_high => {
                if ideal >= threshold_high_mid * (1.0 - hysteresis) {
                    return p;
                }
            }
            p if p == level_mid
                && ideal >= threshold_mid_low * (1.0 - hysteresis)
                && ideal <= threshold_high_mid * (1.0 + hysteresis) =>
            {
                return p;
            }
            p if p == level_low && ideal <= threshold_mid_low * (1.0 + hysteresis) => return p,
            _ => {}
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_resolution_only_three_levels() {
        let base_res = 128;
        let mut seen = std::collections::HashSet::new();
        for px in [
            0.01, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 30.0, 50.0, 100.0, 500.0,
        ] {
            let res = lod_resolution(px, 32.0, base_res, 16.0, 0.12, None);
            assert!(
                res == 128 || res == 64 || res == 32,
                "unexpected resolution {res} at px={px}"
            );
            seen.insert(res);
        }
        // All three levels should be reachable.
        assert!(seen.contains(&128), "high tier (128) never reached");
        assert!(seen.contains(&64), "mid tier (64) never reached");
        assert!(seen.contains(&32), "low tier (32) never reached");
    }

    #[test]
    fn lod_resolution_monotonic_zooming_out() {
        let base_res = 128;
        let mut prev: Option<usize> = None;
        let mut last_res: Option<usize> = None;
        // Zooming out means px_per_unit decreases; resolution should never increase.
        for px in [200.0, 100.0, 50.0, 25.0, 12.0, 6.0, 3.0, 1.0, 0.5] {
            let res = lod_resolution(px, 32.0, base_res, 16.0, 0.0, prev);
            if let Some(last) = last_res {
                assert!(
                    res <= last,
                    "resolution increased from {last} to {res} at px={px}"
                );
            }
            last_res = Some(res);
            prev = Some(res);
        }
    }

    #[test]
    fn lod_resolution_none_previous_uses_ideal() {
        // With high px_per_unit, ideal is high, should hit base_res.
        let res = lod_resolution(100.0, 32.0, 128, 16.0, 0.12, None);
        assert_eq!(res, 128, "expected base_res for high px_per_unit");

        // With low px_per_unit, ideal is low, should hit base_res/4.
        let res = lod_resolution(0.1, 32.0, 128, 16.0, 0.12, None);
        assert_eq!(res, 32, "expected base_res/4 for low px_per_unit");
    }

    #[test]
    fn lod_resolution_hysteresis_prevents_flapping() {
        let base_res = 128;
        // Start at resolution 64.
        let res = lod_resolution(32.0, 32.0, base_res, 16.0, 0.12, Some(64));
        // px=32: ideal = 32*32/16 = 64. Hysteresis band for p=64:
        // [48*0.88, 96*1.12] = [42.24, 107.52]. ideal=64 is inside, keep 64.
        assert_eq!(res, 64);

        // Small movement in px should not change resolution due to hysteresis.
        let res2 = lod_resolution(29.0, 32.0, base_res, 16.0, 0.12, Some(64));
        // ideal = 32*29/16 = 58. Band: [42.24, 107.52]. 58 is inside, keep 64.
        assert_eq!(
            res2, 64,
            "expected keep 64 when ideal inside hysteresis band"
        );

        // px=25: ideal = 50. Inside [42.24, 107.52], keep 64.
        let res3 = lod_resolution(25.0, 32.0, base_res, 16.0, 0.12, Some(64));
        assert_eq!(
            res3, 64,
            "expected keep 64 when ideal inside hysteresis band"
        );

        // px=20: ideal = 40. Below lower bound 42.24, snap down to 32.
        let res4 = lod_resolution(20.0, 32.0, base_res, 16.0, 0.12, Some(64));
        assert_eq!(
            res4, 32,
            "expected snap to 32 when ideal below hysteresis lower bound"
        );

        // px=35: ideal = 70. Inside [42.24, 107.52], keep 64.
        let res5 = lod_resolution(35.0, 32.0, base_res, 16.0, 0.12, Some(64));
        assert_eq!(
            res5, 64,
            "expected keep 64 when ideal inside hysteresis band"
        );

        // px=30: ideal = 60. From p=32, ideal=60 > 48*1.12=53.76, snap up to 64.
        let res6 = lod_resolution(30.0, 32.0, base_res, 16.0, 0.12, Some(32));
        assert_eq!(
            res6, 64,
            "expected snap to 64 when ideal above hysteresis upper bound"
        );
    }

    #[test]
    fn lod_resolution_hysteresis_upper_bound() {
        let base_res = 128;
        // p=32, upper threshold_mid_low * (1 + hysteresis) = 48 * 1.12 = 53.76.
        // ideal=60 > 53.76, so snap up to 64.
        // ideal = 32*30/16 = 60. threshold_mid_low = (64+32)/2 = 48. upper = 48*1.12 = 53.76.
        // 60 > 53.76, snap up to 64.
        let res = lod_resolution(30.0, 32.0, base_res, 16.0, 0.12, Some(32));
        assert_eq!(
            res, 64,
            "expected snap to 64 when ideal above hysteresis upper bound"
        );
    }

    #[test]
    fn lod_resolution_clamped_to_base_res() {
        // Very high px_per_unit should clamp to base_res.
        let res = lod_resolution(10000.0, 32.0, 128, 16.0, 0.12, None);
        assert_eq!(res, 128);
    }

    #[test]
    fn lod_resolution_clamped_to_low_res() {
        // Very low px_per_unit should clamp to base_res/4.
        let res = lod_resolution(0.001, 32.0, 128, 16.0, 0.12, None);
        assert_eq!(res, 32);
    }
}

/// Pure function: horizontal pixels per world unit from camera viewport.
///
/// For an orthographic camera: px_per_unit = viewport_width_px / viewport_width_world_units,
/// where viewport_width_world_units = camera_size * aspect.
///
/// # Parameters
/// - `viewport_width_px`: viewport width in pixels
/// - `camera_size`: orthographic camera size (half-height)
/// - `aspect`: viewport aspect ratio (width / height)
pub fn px_per_unit(viewport_width_px: f32, camera_size: f32, aspect: f32) -> f32 {
    let viewport_width_world = camera_size * aspect;
    if viewport_width_world > 0.0 {
        viewport_width_px / viewport_width_world
    } else {
        1.0
    }
}

#[cfg(test)]
mod px_per_unit_tests {
    use super::*;

    #[test]
    fn px_per_unit_halving_camera_size_doubles_px_per_unit() {
        let viewport_width_px = 800.0;
        let aspect = 16.0 / 9.0;

        let ppu_small = px_per_unit(viewport_width_px, 16.0, aspect);
        let ppu_large = px_per_unit(viewport_width_px, 8.0, aspect);

        assert!(
            (ppu_large - 2.0 * ppu_small).abs() < f32::EPSILON,
            "halving camera_size should double px_per_unit: {} vs {}",
            ppu_small,
            ppu_large
        );
    }

    #[test]
    fn px_per_unit_zero_viewport_returns_zero() {
        assert_eq!(px_per_unit(0.0, 16.0, 16.0 / 9.0), 0.0);
    }

    #[test]
    fn px_per_unit_zero_world_returns_one() {
        assert_eq!(px_per_unit(800.0, 0.0, 1.0), 1.0);
    }

    #[test]
    fn lod_resolution_decreases_as_camera_size_grows() {
        let viewport_width_px = 800.0;
        let aspect = 16.0 / 9.0;
        let chunk_size = 32.0;
        let base_res = 128;

        let res_small_camera = lod_resolution(
            px_per_unit(viewport_width_px, 8.0, aspect),
            chunk_size,
            base_res,
            16.0,
            0.12,
            None,
        );
        let res_large_camera = lod_resolution(
            px_per_unit(viewport_width_px, 32.0, aspect),
            chunk_size,
            base_res,
            16.0,
            0.12,
            None,
        );

        // Smaller camera size = more pixels per unit = higher resolution
        assert!(res_small_camera >= res_large_camera);
    }
}
