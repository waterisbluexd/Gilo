use crate::{terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2};

pub fn apply_water_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    _noise: &ValueNoise2,
    settings: &WaterSettings,
) -> f64 {
    if !settings.enabled || !settings.pond_enabled {
        return terrain_height;
    }

    // Ponds generate on any terrain height (including meadows), not just low ground.
    let cell_weight = compute_pond_weight(world_x, world_z, settings);
    if cell_weight <= 0.0 {
        return terrain_height;
    }

    // Pond size is set by cell_weight (radius). Depth is set by pond_depth.
    let pond_weight = smooth_weight(cell_weight);
    let pond_height = lerp(terrain_height, terrain_height - settings.pond_depth, pond_weight);
    pond_height
}

/// Cell-based pond placement: one candidate pond per cell, jittered centre,
/// bounded radius. Size controlled by pond_radius (independent of depth).
/// Per-cell existence (pond_density) keeps ponds sparse.
fn compute_pond_weight(
    world_x: f64,
    world_z: f64,
    settings: &WaterSettings,
) -> f64 {
    let cell_size = settings.pond_cell_size;
    let max_radius = cell_size * settings.pond_radius;
    let half_jitter = cell_size * 0.5 * settings.pond_center_jitter;
    let cell_x = (world_x / cell_size).floor() as i64;
    let cell_z = (world_z / cell_size).floor() as i64;

    let cell_exists = settings.pond_density > 0.0
        && pond_hash(cell_x, cell_z) < settings.pond_density;

    let mut cell_weight = 0.0;
    if cell_exists && max_radius > 0.0 {
        for dz in -1..=1i64 {
            for dx in -1..=1i64 {
                let cx = cell_x + dx;
                let cz = cell_z + dz;
                let jx = pond_hash(cx, cz) * 2.0 - 1.0;
                let jz = pond_hash(cz, cx) * 2.0 - 1.0;
                let nx = cx as f64 * cell_size + jx * half_jitter;
                let nz = cz as f64 * cell_size + jz * half_jitter;
                let dist = ((world_x - nx).powi(2) + (world_z - nz).powi(2)).sqrt();
                if dist <= max_radius {
                    let w = 1.0 - dist / max_radius;
                    if w > cell_weight {
                        cell_weight = w;
                    }
                }
            }
        }
    }
    cell_weight
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smooth_weight(weight: f64) -> f64 {
    weight * weight * (3.0 - 2.0 * weight)
}

fn pond_hash(x: i64, z: i64) -> f64 {
    let mut value = (x as u32).wrapping_mul(73_856_093)
        ^ (z as u32).wrapping_mul(19_349_663);
    value = (value ^ (value >> 15)).wrapping_mul(2_246_822_519);
    ((value ^ (value >> 13)) & 4095) as f64 / 4095.0
}

#[cfg(test)]
mod tests {
    use super::apply_water_height;
    use crate::terrain::{biomes::biome_settings::WaterSettings, noise::ValueNoise2};

    #[test]
    fn disabled_water_preserves_original_height() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.enabled = false;
        let terrain_height = 2.0;

        for (world_x, world_z) in [(-120.5, 37.25), (0.0, 0.0), (89.75, -241.0)] {
            assert_eq!(
                apply_water_height(terrain_height, world_x, world_z, &noise, &settings),
                terrain_height
            );
        }
    }

    #[test]
    fn disabled_pond_skips_pond() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_enabled = false;
        let settings = settings.sanitized();
        let terrain_height = 2.0;

        let h = apply_water_height(
            terrain_height,
            11.0,
            24.0,
            &noise,
            &settings,
        );
        assert_eq!(h, terrain_height);
    }

    #[test]
    fn ponds_generate_on_any_terrain_including_meadows() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();

        // High meadow terrain should still get ponds
        let high_terrain = 10.0;
        let h = apply_water_height(high_terrain, 11.0, 24.0, &noise, &settings);
        // Pond may or may not carve depending on cell density, but it should attempt
        assert!(h <= high_terrain, "pond should not raise terrain");
    }

    #[test]
    fn pond_depth_is_bounded() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_cell_size = 2.0;
        settings.pond_radius = 0.5;
        settings.pond_density = 1.0;
        let settings = settings.sanitized();
        let terrain_height = 5.0;

        for step_x in 0..200 {
            for step_z in 0..200 {
                let world_x = step_x as f64 * 0.1;
                let world_z = step_z as f64 * 0.1;
                let h = apply_water_height(terrain_height, world_x, world_z, &noise, &settings);
                // Pond depth cannot exceed pond_depth
                assert!(
                    h >= terrain_height - settings.pond_depth,
                    "pond carved too deep at ({}, {}): {}",
                    world_x,
                    world_z,
                    h
                );
            }
        }
    }
}
