/// Pure LOD resolution function. No Godot types.
///
/// Computes the mesh resolution for a terrain chunk based on screen-space
/// pixel density. Returns a power of two in [min_res, base_res].
///
/// # Parameters
/// - `px_per_unit`: horizontal pixels per world unit
///   (viewport width px / visible width units)
/// - `chunk_size`: world size of one chunk edge
/// - `base_res`: the base (full) resolution, e.g. the exported chunk_resolution
/// - `min_res`: minimum allowed resolution (power of two)
/// - `target_spacing_px`: target pixel spacing between adjacent vertices
/// - `hysteresis`: hysteresis band to prevent flapping around thresholds
/// - `previous`: previous resolution tier, if any
pub fn lod_resolution(
    px_per_unit: f32,
    chunk_size: f32,
    base_res: usize,
    min_res: usize,
    target_spacing_px: f32,
    hysteresis: f32,
    previous: Option<usize>,
) -> usize {
    // Ideal resolution: vertices per chunk edge such that spacing = target_spacing_px.
    let ideal = chunk_size * px_per_unit / target_spacing_px;

    // Snap down to a power of two <= ideal.
    let mut snapped: usize = 1;
    let ideal_usize = ideal as usize;
    while snapped * 2 <= ideal_usize && snapped * 2 <= base_res {
        snapped *= 2;
    }

    // Clamp to [min_res, base_res].
    let mut clamped = snapped.clamp(min_res, base_res);

    // Hysteresis: keep previous unless ideal is outside
    // [p * (1 - hysteresis), p * 2 * (1 + hysteresis)].
    if let Some(p) = previous {
        let lower = p as f32 * (1.0 - hysteresis);
        let upper = (p as f32 * 2.0) * (1.0 + hysteresis);
        if ideal >= lower && ideal <= upper {
            clamped = p;
        }
    }

    clamped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lod_resolution_is_power_of_two() {
        let base_res = 32;
        let min_res = 4;
        for px in [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0] {
            let res = lod_resolution(px, 32.0, base_res, min_res, 16.0, 0.12, None);
            assert!(
                res.is_power_of_two(),
                "resolution {res} is not a power of two"
            );
            assert!(res >= min_res, "resolution {res} below min {min_res}");
            assert!(res <= base_res, "resolution {res} above base {base_res}");
        }
    }

    #[test]
    fn lod_resolution_monotonic_zooming_out() {
        let base_res = 32;
        let min_res = 4;
        let mut prev: Option<usize> = None;
        let mut last_res: Option<usize> = None;
        // Zooming out means px_per_unit decreases; resolution should never increase.
        for px in [100.0, 50.0, 25.0, 12.0, 6.0, 3.0, 1.0, 0.5] {
            let res = lod_resolution(px, 32.0, base_res, min_res, 16.0, 0.0, prev);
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
        let res = lod_resolution(100.0, 32.0, 32, 4, 16.0, 0.12, None);
        assert_eq!(res, 32, "expected base_res for high px_per_unit");

        // With low px_per_unit, ideal is low, should hit min_res.
        let res = lod_resolution(0.1, 32.0, 32, 4, 16.0, 0.12, None);
        assert_eq!(res, 4, "expected min_res for low px_per_unit");
    }

    #[test]
    fn lod_resolution_hysteresis_prevents_flapping() {
        let base_res = 32;
        let min_res = 4;
        // Start at resolution 16.
        let res = lod_resolution(8.0, 32.0, base_res, min_res, 16.0, 0.12, Some(16));
        // px=8: ideal = 32*8/16 = 16. Hysteresis band for p=16:
        // [16*0.88, 16*2*1.12] = [14.08, 35.84]. ideal=16 is inside, keep 16.
        assert_eq!(res, 16);

        // Small movement in px should not change resolution due to hysteresis.
        let res2 = lod_resolution(7.0, 32.0, base_res, min_res, 16.0, 0.12, Some(16));
        // ideal = 32*7/16 = 14. Band: [14.08, 35.84]. 14 < 14.08, so just outside.
        // But let's check: p=16, lower=14.08, upper=35.84. ideal=14 < 14.08.
        // So we should snap. ideal=14, snap to power of 2 <= 14 => 8. clamp to [4,32] => 8.
        // But hysteresis says keep p unless ideal outside band. ideal=14 < lower=14.08.
        // So we snap to 8.
        assert_eq!(
            res2, 8,
            "expected snap to 8 when ideal just below hysteresis lower bound"
        );

        // px=7.5: ideal = 15. Inside [14.08, 35.84], keep 16.
        let res3 = lod_resolution(7.5, 32.0, base_res, min_res, 16.0, 0.12, Some(16));
        assert_eq!(
            res3, 16,
            "expected keep 16 when ideal inside hysteresis band"
        );
    }

    #[test]
    fn lod_resolution_clamped_to_base_res() {
        // Very high px_per_unit should clamp to base_res.
        let res = lod_resolution(1000.0, 32.0, 32, 4, 16.0, 0.12, None);
        assert_eq!(res, 32);
    }

    #[test]
    fn lod_resolution_clamped_to_min_res() {
        // Very low px_per_unit should clamp to min_res.
        let res = lod_resolution(0.001, 32.0, 32, 4, 16.0, 0.12, None);
        assert_eq!(res, 4);
    }

    #[test]
    fn lod_resolution_hysteresis_upper_bound() {
        let base_res = 32;
        let min_res = 4;
        // p=8, upper = 8*2*1.12 = 17.92. ideal=18 > upper, so snap.
        // ideal=18, snap to 16, clamp to [4,32] => 16.
        let res = lod_resolution(9.0, 32.0, base_res, min_res, 16.0, 0.12, Some(8));
        // ideal = 32*9/16 = 18. upper = 8*2*1.12 = 17.92. 18 > 17.92, snap.
        // snap to power of 2 <= 18 => 16.
        assert_eq!(res, 16);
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
        let base_res = 32;
        let min_res = 4;

        let res_small_camera = lod_resolution(
            px_per_unit(viewport_width_px, 8.0, aspect),
            chunk_size,
            base_res,
            min_res,
            16.0,
            0.12,
            None,
        );
        let res_large_camera = lod_resolution(
            px_per_unit(viewport_width_px, 32.0, aspect),
            chunk_size,
            base_res,
            min_res,
            16.0,
            0.12,
            None,
        );

        // Smaller camera size = more pixels per unit = higher resolution
        assert!(res_small_camera >= res_large_camera);
    }
}
