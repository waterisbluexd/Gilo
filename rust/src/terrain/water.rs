use crate::{terrain::biomes::biome_settings::WaterSettings, terrain::noise::ValueNoise2};

pub fn apply_water_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: WaterSettings,
) -> f64 {
    let settings = settings.sanitized();
    if !settings.enabled {
        return terrain_height;
    }

    let level = settings.water_level;
    let river_height = apply_pond_river_height(terrain_height, world_x, world_z, noise, settings);
    let ocean_signal = noise.fbm(world_x * 0.004 + 100.0, world_z * 0.004 + 100.0);
    let ocean_weight = 1.0
        - smoothstep(
            settings.ocean_threshold_low,
            settings.ocean_threshold_high,
            ocean_signal,
        );
    lerp(river_height, level - settings.ocean_depth, ocean_weight)
}

fn apply_pond_river_height(
    terrain_height: f64,
    world_x: f64,
    world_z: f64,
    noise: &ValueNoise2,
    settings: WaterSettings,
) -> f64 {
    let level = settings.water_level;
    let land_height = terrain_height.max(level + 0.15);
    let low_ground = 1.0
        - smoothstep(
            level + settings.low_ground_start_offset,
            level + settings.low_ground_end_offset,
            land_height,
        );
    let warp_x = noise.noise(
        world_x * settings.pond_warp_scale + 11.0,
        world_z * settings.pond_warp_scale + 5.0,
    );
    let warp_z = noise.noise(
        world_x * settings.pond_warp_scale + 31.0,
        world_z * settings.pond_warp_scale + 47.0,
    );
    let warped_x = world_x + (warp_x - 0.5) * 2.0 * settings.pond_warp_strength;
    let warped_z = world_z + (warp_z - 0.5) * 2.0 * settings.pond_warp_strength;
    let pond_signal =
        0.7 * noise.noise(
            warped_x * settings.pond_scale + 40.0,
            warped_z * settings.pond_scale + 70.0,
        ) + 0.3
            * noise.noise(
                warped_x * settings.pond_scale * 2.3 + 5.0,
                warped_z * settings.pond_scale * 2.3 + 9.0,
            );
    let pond_weight = smoothstep(
        settings.pond_threshold_low,
        settings.pond_threshold_high,
        pond_signal,
    ) * low_ground;
    let pond_weight = smooth_weight(pond_weight);
    let pond_height = lerp(land_height, level - settings.pond_depth, pond_weight);

    let bend = 14.0 * (world_z * 0.045).sin() + 6.0 * (world_z * 0.11 + 1.7).sin();
    let river_distance = (world_x - bend - settings.river_offset)
        .rem_euclid(settings.river_spacing)
        .min(
            settings.river_spacing
                - (world_x - bend - settings.river_offset).rem_euclid(settings.river_spacing),
        );
    let river_weight =
        (1.0 - smoothstep(
            settings.river_threshold_inner,
            settings.river_threshold_outer,
            river_distance,
        )) * low_ground;
    let river_weight = smooth_weight(river_weight);
    let river_height = lerp(pond_height, level - settings.river_depth, river_weight);
    river_height
}

fn lerp(start: f64, end: f64, weight: f64) -> f64 {
    start + (end - start) * weight
}

fn smoothstep(edge0: f64, edge1: f64, value: f64) -> f64 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn smooth_weight(weight: f64) -> f64 {
    weight * weight * (3.0 - 2.0 * weight)
}

#[cfg(test)]
mod tests {
    use super::apply_pond_river_height;
    use crate::terrain::{biomes::biome_settings::WaterSettings, noise::ValueNoise2};

    #[test]
    fn ponds_and_rivers_do_not_carve_above_low_ground_limit() {
        let noise = ValueNoise2::new(17);
        let settings = WaterSettings::default();
        let land_height = settings.water_level + settings.low_ground_end_offset + 0.5;

        assert_eq!(
            apply_pond_river_height(land_height, 11.0, 24.0, &noise, settings),
            land_height
        );
        assert_eq!(
            apply_pond_river_height(land_height, settings.river_offset, 0.0, &noise, settings,),
            land_height
        );
    }

    #[test]
    fn ponds_are_sparse_on_flat_low_ground() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let mut carved = 0;
        let mut samples = 0;

        for step_x in 0..400 {
            for step_z in 0..400 {
                let world_x = step_x as f64 * 0.5;
                let world_z = step_z as f64 * 0.5;
                let height =
                    apply_pond_river_height(terrain_height, world_x, world_z, &noise, settings);
                if height < settings.water_level {
                    carved += 1;
                }
                samples += 1;
            }
        }

        let carved_fraction = carved as f64 / samples as f64;
        assert!(
            (0.003..=0.05).contains(&carved_fraction),
            "expected sparse pond coverage, got {:.2}%",
            carved_fraction * 100.0
        );
    }

    #[test]
    fn no_carved_pond_region_is_wider_than_twelve_units() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let grid_size = 400;
        let mut carved = vec![false; grid_size * grid_size];

        for step_x in 0..grid_size {
            for step_z in 0..grid_size {
                let world_x = step_x as f64 * 0.5;
                let world_z = step_z as f64 * 0.5;
                let height =
                    apply_pond_river_height(terrain_height, world_x, world_z, &noise, settings);
                carved[step_z * grid_size + step_x] = height < settings.water_level;
            }
        }

        let mut visited = vec![false; carved.len()];
        let mut queue = Vec::new();
        for start in 0..carved.len() {
            if !carved[start] || visited[start] {
                continue;
            }
            visited[start] = true;
            queue.push(start);
            let mut min_x = start % grid_size;
            let mut max_x = min_x;
            let mut min_z = start / grid_size;
            let mut max_z = min_z;

            while let Some(index) = queue.pop() {
                let x = index % grid_size;
                let z = index / grid_size;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_z = min_z.min(z);
                max_z = max_z.max(z);

                for (next_x, next_z) in [
                    (x.wrapping_sub(1), z),
                    (x + 1, z),
                    (x, z.wrapping_sub(1)),
                    (x, z + 1),
                ] {
                    if next_x >= grid_size || next_z >= grid_size {
                        continue;
                    }
                    let next = next_z * grid_size + next_x;
                    if carved[next] && !visited[next] {
                        visited[next] = true;
                        queue.push(next);
                    }
                }
            }

            let width_x = (max_x - min_x + 1) as f64 * 0.5;
            let width_z = (max_z - min_z + 1) as f64 * 0.5;
            assert!(
                width_x <= 12.0 && width_z <= 12.0,
                "carved region reached {:.1} by {:.1} units",
                width_x,
                width_z
            );
        }
    }

    #[test]
    fn pond_cross_section_has_a_gentle_rim_slope() {
        let noise = ValueNoise2::new(17);
        let mut settings = WaterSettings::default();
        settings.river_spacing = 100_000.0;
        settings.river_offset = 50_000.0;
        let settings = settings.sanitized();
        let terrain_height = settings.water_level + settings.low_ground_start_offset;
        let z = 17.0;
        let mut heights = Vec::new();

        for step in 0..=2_000 {
            let x = step as f64 * 0.1;
            heights.push(apply_pond_river_height(
                terrain_height,
                x,
                z,
                &noise,
                settings,
            ));
        }

        assert!(
            heights.iter().any(|height| *height < settings.water_level),
            "the sample line must cross at least one pond"
        );
        let max_slope = heights
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs() / 0.1)
            .fold(0.0_f64, f64::max);
        assert!(max_slope < 0.6, "maximum pond rim slope was {max_slope:.3}");
    }
}
