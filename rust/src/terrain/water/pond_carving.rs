use crate::{terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2};

use super::pond_placement::compute_pond_weight;

pub fn apply_water_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: &WaterSettings,
) -> f64 {
    if !settings.enabled || !settings.pond_enabled {
        return terrain_height;
    }
    let cell_weight = compute_pond_weight(world_x, world_z, noise, settings);
    if cell_weight <= 0.0 {
        return terrain_height;
    }
    let pond_weight = smooth_weight(cell_weight);
    let bed = settings.water_level - settings.pond_depth;
    lerp(terrain_height, terrain_height.min(bed), pond_weight)
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smooth_weight(weight: f64) -> f64 {
    weight * weight * (3.0 - 2.0 * weight)
}

#[cfg(test)]
mod tests {
    use super::{apply_water_height, smooth_weight};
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

        let h = apply_water_height(terrain_height, 11.0, 24.0, &noise, &settings);
        assert_eq!(h, terrain_height);
    }

    #[test]
    fn invalid_pond_settings_fall_back_to_defaults() {
        let defaults = WaterSettings::default();
        let invalid = WaterSettings {
            water_level: f64::NAN,
            pond_warp_strength: f64::NAN,
            pond_warp_scale: f64::NAN,
            pond_depth: f64::NAN,
            pond_cell_size: f64::NAN,
            pond_radius: f64::NAN,
            pond_center_jitter: f64::NAN,
            pond_density: f64::NAN,
            ..defaults
        }
        .sanitized();

        assert_eq!(invalid, defaults);
    }

    #[test]
    fn ponds_generate_on_any_terrain_including_meadows() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();

        let high_terrain = 10.0;
        let h = apply_water_height(high_terrain, 11.0, 24.0, &noise, &settings);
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
        let terrain_height: f64 = 5.0;
        let minimum_height = terrain_height.min(settings.water_level - settings.pond_depth);

        for step_x in 0..200 {
            for step_z in 0..200 {
                let world_x = step_x as f64 * 0.1;
                let world_z = step_z as f64 * 0.1;
                let h = apply_water_height(terrain_height, world_x, world_z, &noise, &settings);
                assert!(
                    h >= minimum_height,
                    "pond carved too deep at ({}, {}): {}",
                    world_x,
                    world_z,
                    h
                );
            }
        }
    }

    #[test]
    fn high_ground_ponds_reach_the_water_bed() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.pond_density = 1.0;
        settings.pond_center_jitter = 0.0;
        settings.pond_warp_strength = 0.0;
        let settings = settings.sanitized();
        let terrain_height = 10.0;
        let bed = settings.water_level - settings.pond_depth;
        let x = settings.pond_cell_size * 0.5;
        let z = settings.pond_cell_size * 0.5;
        let height = apply_water_height(terrain_height, x, z, &noise, &settings);
        assert!((height - bed).abs() < 1e-12);
    }

    #[test]
    fn pond_rims_have_no_hard_height_edge() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.water_level = 2.75;
        let settings = settings.sanitized();
        let terrain_height = 3.0;
        let mut max_jump: f64 = 0.0;

        for step_z in -200..=200 {
            for step_x in -200..=200 {
                let x = step_x as f64 * 0.1;
                let z = step_z as f64 * 0.1;
                let height = apply_water_height(terrain_height, x, z, &noise, &settings);
                for (next_x, next_z) in [(x + 0.1, z), (x, z + 0.1)] {
                    let next_height =
                        apply_water_height(terrain_height, next_x, next_z, &noise, &settings);
                    max_jump = max_jump.max((height - next_height).abs());
                }
            }
        }

        assert!(max_jump < 0.15, "maximum adjacent height jump: {max_jump}");
    }

    #[test]
    fn smooth_weight_uses_smoothstep() {
        assert!((smooth_weight(0.0) - 0.0).abs() < 1e-12);
        assert!((smooth_weight(1.0) - 1.0).abs() < 1e-12);
        assert!((smooth_weight(0.5) - 0.5).abs() < 1e-12);
    }
}
